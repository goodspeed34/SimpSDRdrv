#![cfg_attr(windows, windows_subsystem = "windows")]

mod balance;
mod boot;
mod calibration;
mod capture;
mod cluster;
mod cw;
mod desktop;
mod device;
mod flac;
mod instance;
mod links;
mod listen;
mod native;
mod pll;
mod record;
mod settings;
mod skim;
mod spy;
mod validation;
mod web;
use capture::Audio;
use device::{Radio, Result};
use skim::{BANDS, Skim, band};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};
use web::Hub;
#[derive(Debug, PartialEq)]
enum Action {
    Tune(u32),
    Record(u32),
    Relock,
    Clear,
    Pin(u32),
    Server(bool),
    Control(bool),
    Skim(bool),
    Pad(u32),
    Filter(u32),
    Flash(u64),
    Correction(i32),
}
fn parse(s: &str) -> Option<Action> {
    let (key, val) = s.split_once('/')?;
    if key == "flash" {
        return Some(Action::Flash(val.parse().ok()?));
    }
    if key == "ppm" {
        let tenth = val.parse::<i32>().ok()?;
        return (-2000..=2000)
            .contains(&tenth)
            .then_some(Action::Correction(tenth));
    }
    let n = val.parse::<u32>().ok()?;
    match key {
        "clear" if n == 1 => Some(Action::Clear),
        "pin" if n <= 90100000 => Some(Action::Pin(n)),
        "record" if n <= 2 => Some(Action::Record(n)),
        "server" if n <= 1 => Some(Action::Server(n != 0)),
        "control" if n <= 1 => Some(Action::Control(n != 0)),
        "skim" if n <= 1 => Some(Action::Skim(n != 0)),
        "relock" if n == 1 => Some(Action::Relock),
        "tune" if (4762000..=90000000).contains(&n) => Some(Action::Tune(n)),
        "pad" if matches!(n, 0 | 20) => Some(Action::Pad(n)),
        "filter" if matches!(n, 0 | 40 | 20 | 15 | 10) => Some(Action::Filter(n)),
        _ => None,
    }
}
struct Settings {
    hz: u32,
    pad: u32,
    filter: u32,
    tenth_ppm: i32,
    skim: bool,
    // Keep SpyServer preferences through a USB outage, only for this run.
    server: bool,
    remote: bool,
}
fn configure(r: &Radio, prefs: &Settings, lo: u32, reset: bool) -> Result<u32> {
    let rate = pll::tune(|cmd| r.ask(cmd), lo, reset)?;
    if prefs.filter != 0 {
        r.ask(&format!("bpf {}", prefs.filter))?;
    }
    let switches = r.ask(&format!("att {}", prefs.pad))?;
    let filter = if prefs.filter == 0 {
        [40, 20, 15, 10][band(lo)]
    } else {
        prefs.filter
    };
    if switches != format!("OK BPF={filter}m ATT={}", prefs.pad) {
        return Err("Filter or attenuator did not respond.");
    }
    Ok(rate)
}
fn receive(r: Option<Radio>, prefs: &mut Settings, hub: &Hub, rx: &Receiver<Action>) -> Result<()> {
    let mut server = spy::Server::default();
    let mut handled = None;
    let mut recording = 0;
    let mut losses = 0u64;
    let mut restarts = 0u64;
    let mut relocks = 0u64;
    server.control(prefs.remote, hub);
    if prefs.server {
        server.start(true, hub);
    }
    loop {
        let lo = (prefs.hz as f64 / (1. + prefs.tenth_ppm as f64 / 1e7))
            .round()
            .clamp(4761905., 90000000.) as u32;
        let rate = if let Some(r) = &r {
            configure(r, prefs, lo, false)?
        } else {
            96000
        };

        let filter = if prefs.filter == 0 {
            [40, 20, 15, 10][band(lo)]
        } else {
            prefs.filter
        };
        let mut profile = r
            .as_ref()
            .map(|_| calibration::Calibration::new(prefs.hz, rate, filter));
        let mut balance = balance::Balance::default();
        let mut reference = balance::Reference::default();
        let mut options = hub.0.lock().unwrap().options.clone();
        let mut drift = None;
        let mut reference_ticks = 0;
        let mut backlog = 0;
        let cw = skim::cw_span(prefs.hz, rate);
        let mut skim = Skim::new(prefs.hz, rate, prefs.skim);
        let mut audio = if r.is_some() {
            Some(Audio::open(rate)?)
        } else {
            None
        };
        let mut recorder = (recording != 0)
            .then(|| record::Recorder::start(hub.clone(), prefs.hz, rate, recording == 2));
        let mut iq = vec![0.; rate as usize / 50];
        let mut chart = cw::Waterfall::new(rate);
        let mut monitor = pll::Monitor::default();
        let mut blocks = 0u64;
        let mut reset = false;
        let mut tick = 0u64;
        let mut next = Instant::now();
        loop {
            if blocks.is_multiple_of(50) {
                let next = hub.0.lock().unwrap().options.clone();
                let change = options.bypass_profile != next.bypass_profile || options.iq != next.iq;
                if change {
                    balance = Default::default();
                    if let Some(eq) = &mut profile {
                        eq.reset();
                    }
                }
                if change || options.reference != next.reference {
                    reference = Default::default();
                    reference_ticks = 0;
                    drift = None;
                }
                options = next;
                let minute = time::OffsetDateTime::now_utc().unix_timestamp() / 60;
                if handled != Some(minute)
                    && !server.remote()
                    && let Some((_, b)) = options
                        .schedule
                        .iter()
                        .find(|(m, _)| i64::from(*m) == minute % 1440)
                {
                    handled = Some(minute);
                    let i = [40, 20, 15, 10].iter().position(|v| v == b).unwrap();
                    if prefs.hz != BANDS[i][0] {
                        prefs.hz = BANDS[i][0];
                        prefs.filter = 0;
                        break;
                    }
                }
            }
            match rx.try_recv() {
                Ok(Action::Record(on)) if on != recording => {
                    recording = on;
                    if let Some(w) = recorder.take() {
                        w.finish();
                    }
                    if on != 0 {
                        recorder = Some(record::Recorder::start(
                            hub.clone(),
                            prefs.hz,
                            rate,
                            recording == 2,
                        ));
                    }
                }
                Ok(Action::Pin(hz)) if hz == 0 || cw.contains(&hz) => skim.pin = hz,
                Ok(Action::Clear) => {
                    skim.pin = 0;
                    hub.activity("clear".into());
                }
                Ok(Action::Relock) => reset = true,
                Ok(Action::Server(on)) => {
                    prefs.server = on;
                    server.start(on, hub);
                }
                Ok(Action::Control(on)) => {
                    prefs.remote = on;
                    server.control(on, hub);
                }
                Ok(Action::Skim(on)) if prefs.skim != on => {
                    drop(skim);
                    prefs.skim = on;
                    skim = Skim::new(prefs.hz, rate, on);
                    tick = 0;
                    next = Instant::now();
                }
                Ok(Action::Tune(hz)) if !server.remote() => {
                    prefs.hz = hz;
                    prefs.filter = 0;
                    break;
                }
                Ok(Action::Correction(n)) if !server.remote() => {
                    prefs.tenth_ppm = n;
                    break;
                }
                Ok(Action::Pad(n)) => {
                    prefs.pad = n;
                    break;
                }
                Ok(Action::Filter(n)) => {
                    prefs.filter = n;
                    break;
                }
                _ => {}
            }
            if let Some(audio) = &mut audio {
                if audio.read(&mut iq)? {
                    losses += 1;
                }
                if tick == 0 {
                    hub.pll("Locked");
                }
            } else {
                for (i, p) in iq.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let t = (tick as f64 * 0.01 + i as f64 / rate as f64) * std::f64::consts::TAU;
                    let x = t * -12500.;
                    p[0] = (0.001 * x.cos()) as f32;
                    p[1] = (0.001 * x.sin()) as f32;
                }
                next += Duration::from_millis(10);
                thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            if recorder.as_ref().is_some_and(|w| !w.push(&iq)) {
                recorder.take().unwrap().finish();
                recording = 0;
                hub.status(
                    "record|0|Recording stopped · Check disk space and write speed|0".into(),
                );
            }
            if !options.bypass_profile
                && let Some(eq) = &mut profile
            {
                eq.correct(&mut iq);
            }
            if options.iq {
                balance.correct(&mut iq);
            }
            if options.reference.abs_diff(prefs.hz) < rate / 2 {
                let sample =
                    reference.measure(&iq, options.reference as i32 - prefs.hz as i32, rate);
                reference_ticks += 1;
                if reference_ticks == 100 {
                    reference_ticks = 0;
                    drift = sample;
                }
            }
            if skim.pin != 0 {
                hub.sound(&iq, skim.pin as i32 - prefs.hz as i32, rate);
            }
            if let Some(hz) = server.pump(hub, prefs.hz, rate, &iq) {
                prefs.hz = hz;
                prefs.filter = 0;
                break;
            }
            // An overloaded decoder must not tear down the USB stream or SpyServer.
            if let Err(mode) = skim.process(&iq) {
                restarts += 1;
                settings::log(&format!(
                    "{} decoder stalled. Restarting",
                    skim::MODES[mode]
                ));
                if let Err(err) = skim.restart(mode, prefs.hz, rate) {
                    eprintln!("Decoder launch failed: {err}");
                    drop(skim);
                    skim = Skim::new(prefs.hz, rate, prefs.skim);
                    tick = 0;
                    next = Instant::now();
                } else if mode == 0 {
                    hub.activity("cw-reset".into());
                }
            }
            tick += 1;
            chart.push(&iq);
            if tick.is_multiple_of(3) && hub.cw_active() {
                hub.cw_column(chart.column(prefs.hz));
            }
            backlog = backlog.max(skim.backlog());
            if tick == 1 || tick.is_multiple_of(100) {
                let d = hub.0.lock().unwrap();
                let (viewers, listeners) = (d.clients.len(), d.listeners.len());
                drop(d);
                hub.status(format!(
                    "health|{losses}|{backlog}|{restarts}|{relocks}|{viewers}|{listeners}|{}",
                    drift.map(|x| format!("{x:+.2}")).unwrap_or_default()
                ));
                backlog = 0;
            }
            if tick == 1 {
                if r.is_some() {
                    prefs.persist();
                }
                hub.link(links::Event::Tune(prefs.hz, rate, prefs.skim));
                let mode = if r.is_some() { "live" } else { "demo" };
                hub.session(format!(
                    "{mode}|{}|{rate}|{}|{}|{}|{}|{}|{},{}|{}",
                    prefs.hz,
                    prefs.pad,
                    prefs.filter,
                    skim.modes,
                    BANDS[band(prefs.hz)]
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                    prefs.tenth_ppm,
                    cw.start,
                    cw.end,
                    u8::from(prefs.skim)
                ));
            }
            if (tick == 1 || tick.is_multiple_of(100))
                && skim.modes.split_whitespace().any(|m| m == "CW")
            {
                hub.cluster_event(cluster::Event::Limits(cw.start, cw.end));
            }
            for line in skim.lines() {
                if options.udp != 0 && line.contains("|MSG|") {
                    hub.link(links::Event::Decode(line.clone()));
                }
                hub.activity(line);
            }
            if tick.is_multiple_of(6) {
                hub.send(format!("fft|{}", skim.spectrum()));
            }
            if tick.is_multiple_of(10) {
                for detail in skim.details() {
                    hub.send(detail);
                }
            }
            blocks += 1;
            if let Some(r) = &r {
                if !reset && monitor.due(blocks) {
                    match monitor.observe(blocks, &r.ask("radio")?, lo, rate)? {
                        pll::State::Locked => hub.pll("Locked"),
                        pll::State::Checking => hub.pll("Checking"),
                        pll::State::Recover => reset = true,
                    }
                }
                if reset {
                    relocks += 1;
                    settings::log("PLL relocking");
                    hub.pll("Relocking");
                    // Discard audio captured while the synthesizer is muted. Keep
                    // the server, tuning owner, Vail lock and decoder processes.
                    drop(audio.take());
                    if configure(r, prefs, lo, true)? != rate {
                        return Err("V7 rate changed. Reconnecting…");
                    }
                    audio = Some(Audio::open(rate)?);
                    monitor = pll::Monitor::default();
                    if let Some(eq) = &mut profile {
                        eq.reset();
                    }
                    balance = Default::default();
                    reset = false;
                    hub.pll("Locked");
                }
            }
        }
        if let Some(w) = recorder.take() {
            w.finish();
        }
    }
}
fn run(hub: Hub, rx: Receiver<Action>, demo: bool) {
    let mut prefs = Settings {
        hz: BANDS[0][0],
        pad: 0,
        filter: 0,
        tenth_ppm: 0,
        skim: true,
        server: false,
        remote: false,
    };
    if !demo {
        prefs.restore();
    }
    let mut prior = String::new();
    let mut offered = None;
    let mut id = 0u64;
    loop {
        let radio = if demo { Ok(None) } else { Radio::find() };
        let msg = match radio {
            Ok(None) if !demo => {
                let drives = boot::drives();
                if let [p] = drives.as_slice() {
                    if offered.as_ref() != Some(p) {
                        id += 1;
                        offered = Some(p.clone());
                        hub.state(format!("boot|{id}"));
                    }
                    if rx.recv_timeout(Duration::from_millis(800)) == Ok(Action::Flash(id)) {
                        offered = None;
                        if matches!(Radio::find(), Ok(None)) && boot::drives() == drives {
                            hub.state(
                                "wait|Installing V7 firmware. Keep the USB cable connected…".into(),
                            );
                            let ok = boot::install(p).is_ok();
                            hub.state(
                                if ok {
                                    "wait|Waiting for V7 to restart…"
                                } else {
                                    "wait|Write not confirmed. Checking for V7… "
                                }
                                .into(),
                            );
                            thread::sleep(Duration::from_secs(4));
                        }
                    }
                    continue;
                }
                if drives.len() > 1 {
                    "Disconnect other RP2040 boot drives."
                } else {
                    "Connect SimpSDR V7 by USB. Scanning automatically…"
                }
            }
            Ok(r) => {
                hub.state("wait|Starting receiver…".into());
                if !demo && prior.is_empty() {
                    settings::log("Opening receiver");
                }
                prior.clear();
                receive(r, &mut prefs, &hub, &rx).unwrap_err()
            }
            Err(e) => e,
        };
        offered = None;
        if !demo && msg != prior {
            settings::log(msg);
            prior = msg.to_string();
        }
        hub.link(links::Event::Tune(0, 0, false));
        hub.pll("");
        spy::Server::default().publish(&hub, "");
        hub.state(format!("wait|{msg}"));
        thread::sleep(Duration::from_secs(1));
    }
}
fn main() -> std::io::Result<()> {
    native::dispatch();
    capture::dispatch();
    #[cfg(windows)]
    if std::env::args().any(|arg| matches!(arg.as_str(), "--headless" | "--browser")) {
        // Reuse a calling terminal for the URL and diagnostics. Never create
        // a console, or replace redirected handles used by scripts.
        use std::os::windows::io::AsRawHandle;
        if std::io::stdout().as_raw_handle().is_null() {
            unsafe extern "system" {
                fn AttachConsole(process_id: u32) -> i32;
            }
            unsafe { AttachConsole(u32::MAX) };
        }
    }
    let (tx, rx) = mpsc::sync_channel(8);
    let hub = Hub(Arc::new(Mutex::new(Default::default())));
    let demo = std::env::args().any(|x| x == "--demo");
    let worker = hub.clone();
    let link_tx = tx.clone();
    web::serve(hub, tx, move || {
        let links = links::start(worker.clone(), link_tx, demo);
        {
            let mut d = worker.0.lock().unwrap();
            d.demo = demo;
            d.links = Some(links);
        }
        worker.configure(if demo {
            Default::default()
        } else {
            settings::Options::parse(&settings::read("options")).unwrap_or_default()
        });
        if !demo {
            for key in ["display", "decoder", "language"] {
                let v = settings::read(key);
                if !v.is_empty() && !v.contains(['\r', '\n', '|']) {
                    worker.status(format!("{key}|{v}"));
                }
            }
        }
        worker.start_cluster(demo);
        thread::spawn(move || run(worker, rx, demo));
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands() {
        assert_eq!(parse("pad/20"), Some(Action::Pad(20)));
        assert_eq!(parse("tune/7100000"), Some(Action::Tune(7100000)));
        for s in ["pad/1", "tune/0", "filter/30", "tune/90000001", "bootsel/1"] {
            assert!(parse(s).is_none())
        }
    }
}
