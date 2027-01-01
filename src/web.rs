use super::{Action, cluster, parse, validation};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    sync::{Arc, Mutex, mpsc::SyncSender},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[derive(Default)]
pub struct Data {
    pub listeners: Vec<crate::listen::Sink>,
    pub options: crate::settings::Options,
    pub links: Option<SyncSender<crate::links::Event>>,
    pub demo: bool,
    extra: std::collections::BTreeMap<String, String>,
    state: String,
    spy: String,
    cluster: String,
    report: String,
    spots: Option<SyncSender<cluster::Event>>,
    pll: String,
    validation: validation::Validator,
    history: VecDeque<String>,
    pin: Option<String>,
    pub clients: Vec<Arc<SyncSender<String>>>,
    cw: Vec<Arc<SyncSender<Arc<str>>>>,
}
#[derive(Clone)]
pub struct Hub(pub Arc<Mutex<Data>>);
impl Hub {
    pub fn status(&self, s: String) {
        let mut d = self.0.lock().unwrap();
        let key = s.split('|').next().unwrap().to_owned();
        if d.extra.get(&key) == Some(&s) {
            return;
        }
        d.extra.insert(key, s.clone());
        d.clients.retain(|c| c.try_send(s.clone()).is_ok());
    }
    pub fn tuning(&self) -> (u32, bool) {
        let d = self.0.lock().unwrap();
        let mut f = d.state.split('|');
        let hz = if matches!(f.next(), Some("demo" | "live")) {
            f.next().and_then(|v| v.parse().ok()).unwrap_or(0)
        } else {
            0
        };
        (
            hz,
            d.spy.starts_with("spy|Connected|1|") || d.spy.starts_with("spy|Streaming|1|"),
        )
    }
    pub fn link(&self, event: crate::links::Event) {
        if let Some(tx) = &self.0.lock().unwrap().links {
            let _ = tx.try_send(event);
        }
    }
    pub fn configure(&self, opts: crate::settings::Options) {
        self.link(crate::links::Event::Ports(opts.rig, opts.udp));
        self.0.lock().unwrap().options = opts.clone();
        self.status(opts.event());
    }
    pub fn sound(&self, iq: &[f32], offset: i32, rate: u32) {
        let mut d = self.0.lock().unwrap();
        if !d.listeners.is_empty() {
            let f = Arc::new(crate::listen::Frame {
                iq: iq.to_vec(),
                offset,
                rate,
            });
            d.listeners.retain(|s| s.try_send(f.clone()).is_ok());
        }
    }

    pub fn desktop_state(&self) -> crate::desktop::State {
        let d = self.0.lock().unwrap();
        crate::desktop::State::from_events(&d.state, &d.spy)
    }
    pub fn cw_active(&self) -> bool {
        !self.0.lock().unwrap().cw.is_empty()
    }
    pub fn cw_column(&self, column: String) {
        let frame: Arc<str> = column.into();
        self.0.lock().unwrap().cw.retain(|tx| {
            // Drop display columns for a slow viewer without losing text.
            !matches!(
                tx.try_send(frame.clone()),
                Err(std::sync::mpsc::TrySendError::Disconnected(_))
            )
        });
    }
    pub fn start_cluster(&self, demo: bool) {
        let tx = cluster::start(self, demo);
        self.0.lock().unwrap().spots = Some(tx);
        let rules = if demo {
            None
        } else {
            validation::Rules::parse(&crate::settings::read("validation"))
        };
        self.install_calls(Some(rules.unwrap_or_default()), (!demo).then(load_calls));
    }
    fn install_calls(&self, rules: Option<validation::Rules>, db: Option<validation::Database>) {
        let mut d = self.0.lock().unwrap();
        if let Some(rules) = rules {
            if let Some(tx) = &d.spots {
                let _ = tx.try_send(cluster::Event::Validation(rules));
            }
            d.validation.rules = rules;
        }
        if let Some(db) = db {
            d.validation.db = db
        }
        let event = d.validation.rules.event(d.validation.db.len());
        d.extra.insert("validation".into(), event.clone());
        d.clients.retain(|c| c.try_send(event.clone()).is_ok());
        d.history.retain(|line| !line.contains("|CW|CALL|"));
        for line in d.validation.refresh() {
            Self::publish(&mut d, line);
        }
    }
    pub fn cluster_event(&self, event: cluster::Event) -> bool {
        self.0
            .lock()
            .unwrap()
            .spots
            .as_ref()
            .is_some_and(|tx| tx.try_send(event).is_ok())
    }
    pub fn report_status(&self, status: String) {
        let mut d = self.0.lock().unwrap();
        d.report = status.clone();
        d.clients.retain(|c| c.try_send(status.clone()).is_ok());
    }
    pub fn cluster_status(&self, status: String) {
        let mut d = self.0.lock().unwrap();
        d.cluster = status.clone();
        d.clients.retain(|c| c.try_send(status.clone()).is_ok());
    }
    pub fn pll(&self, status: &str) {
        let mut d = self.0.lock().unwrap();
        if status != d.pll {
            d.pll = status.to_owned();
            d.clients
                .retain(|c| c.try_send(format!("pll|{status}")).is_ok());
        }
    }
    pub fn spy(&self, s: String) {
        let mut d = self.0.lock().unwrap();
        if d.spy != s {
            d.spy = s.clone();
            d.clients.retain(|c| c.try_send(s.clone()).is_ok());
        }
    }
    pub fn state(&self, s: String) {
        self.update(s, false);
    }
    // A replacement Vail worker starts numbering tracks from scratch even
    // when every receiver setting is unchanged.
    pub fn session(&self, s: String) {
        self.update(s, true);
    }
    fn update(&self, s: String, restart: bool) {
        let mut d = self.0.lock().unwrap();
        if restart || s != d.state {
            if let Some(tx) = &d.spots {
                let _ = tx.try_send(cluster::Event::Reset);
            }
            d.validation.clear();
            d.history.clear();
            d.pin = None;
            d.state = s.clone();
            d.clients.retain(|c| c.try_send(s.clone()).is_ok());
        }
    }
    // A decoder opened after reception starts needs the current tuning's
    // recent messages and selected station. Never retain spectrum frames.
    pub fn activity(&self, line: String) {
        let mut d = self.0.lock().unwrap();
        let Some(line) = d.validation.process(line) else {
            return;
        };
        if let Some(tx) = &d.spots {
            let _ = tx.try_send(if line == "clear" {
                cluster::Event::Clear
            } else if line == "cw-reset" {
                cluster::Event::Reset
            } else {
                cluster::Event::Decode(line.clone())
            });
        }
        Self::publish(&mut d, line);
    }
    fn publish(d: &mut Data, line: String) {
        if line == "clear" {
            d.history.clear();
            d.pin = None;
        } else if line == "cw-reset" {
            d.history.retain(|item| {
                !item
                    .splitn(3, '|')
                    .nth(2)
                    .is_some_and(|line| line.starts_with("CW|"))
            });
            d.pin = None;
        } else if line.starts_with("CW|PIN|") {
            d.pin = Some(line.clone());
        } else {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            if d.history.len() == 900 {
                d.history.pop_front();
            }
            d.history.push_back(format!("history|{now}|{line}"));
        }
        d.clients.retain(|c| c.try_send(line.clone()).is_ok());
    }
    pub fn send(&self, s: String) {
        self.0
            .lock()
            .unwrap()
            .clients
            .retain(|c| c.try_send(s.clone()).is_ok());
    }
}
fn load_calls() -> validation::Database {
    let dir = crate::settings::directory();
    let mut calls = validation::Database::new();
    let scp = dir.join("SuperCheckPartial.scp");
    #[cfg(target_os = "linux")]
    let scp = if !scp.exists()
        && let Some(home) = std::env::home_dir()
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("morseskimmer/SuperCheckPartial.scp")
    } else {
        scp
    };
    for path in [scp, dir.join("Master.dta"), dir.join("calls.txt")] {
        if path
            .metadata()
            .is_ok_and(|m| m.len() <= validation::LIMIT as u64)
            && let Ok(data) = std::fs::read(&path)
            && let Some(db) = validation::database(&data, path.ends_with("Master.dta"))
        {
            calls.extend(db)
        }
    }
    calls
}
static CALLS_WRITE: Mutex<()> = Mutex::new(());
fn calls_request(headers: &str, reader: impl Read, hub: &Hub) -> u16 {
    let field = |key: &str| {
        headers
            .lines()
            .filter_map(|x| x.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.trim())
            .unwrap_or("")
    };
    let value = field("X-Settings");
    let demo = hub.0.lock().unwrap().demo;
    if headers.starts_with("POST /calls ") {
        let Some(rules) = validation::Rules::parse(value) else {
            return 400;
        };
        let _guard = CALLS_WRITE.lock().unwrap();
        if !demo && crate::settings::save("validation", value).is_err() {
            return 500;
        }
        hub.install_calls(Some(rules), None);
        return 204;
    }
    let (key, data) = match value {
        "update" if !demo => {
            let Ok(mut res) = ureq::get("https://www.supercheckpartial.com/MASTER.SCP")
                .config()
                .timeout_global(Some(Duration::from_secs(30)))
                .build()
                .call()
            else {
                return 502;
            };
            let Ok(data) = res
                .body_mut()
                .with_config()
                .limit(validation::LIMIT as u64)
                .read_to_vec()
            else {
                return 502;
            };
            ("SuperCheckPartial.scp", data)
        }
        "text" | "dta" => {
            let Ok(len) = field("Content-Length").parse::<usize>() else {
                return 400;
            };
            if len > validation::LIMIT {
                return 413;
            }
            let mut data = vec![0; len];
            if reader.take(len as u64).read_exact(&mut data).is_err() {
                return 400;
            }
            ("calls.txt", data)
        }
        "remove" => ("calls.txt", vec![]),
        _ => return 400,
    };
    let calls = if value == "remove" {
        validation::Database::new()
    } else {
        let Some(db) = validation::database(&data, value == "dta") else {
            return 400;
        };
        db
    };
    let _guard = CALLS_WRITE.lock().unwrap();
    let db = if demo {
        calls
    } else {
        let text = calls.into_iter().collect::<Vec<_>>().join("\n");
        if crate::settings::save(key, &text).is_err() {
            return 500;
        }
        load_calls()
    };
    hub.install_calls(None, Some(db));
    204
}
fn route(headers: &str, host: &str, tx: &SyncSender<Action>, hub: &Hub) -> u16 {
    let mut lines = headers.lines();
    let Some(first) = lines.next() else {
        return 400;
    };
    let field = |key: &str| {
        lines
            .clone()
            .filter_map(|x| x.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.trim())
    };
    if field("Host") != Some(host) {
        return 403;
    }
    match first {
        "GET / HTTP/1.1" => 200,
        _ if audio_params(first).is_some()
            && field("Sec-Fetch-Site").is_none_or(|v| v == "same-origin" || v == "none") =>
        {
            205
        }
        "GET /spots HTTP/1.1" => 206,
        "GET /diagnostics HTTP/1.1" => 207,
        "GET /events HTTP/1.1" => 201,
        "GET /events/cw HTTP/1.1" => 203,
        "GET /cty.dat HTTP/1.1" => 202,
        _ => {
            if field("Origin") != Some(&format!("http://{host}")) || field("X-SimpSDR") != Some("1")
            {
                return 403;
            }
            if matches!(first, "POST /calls HTTP/1.1" | "POST /calls/file HTTP/1.1") {
                return 208;
            }
            if first == "POST /rbn HTTP/1.1" || first == "POST /disconnect HTTP/1.1" {
                let v = field("X-Settings").unwrap_or("").to_ascii_uppercase();
                let event = if first.starts_with("POST /rbn ") {
                    if v != "OFF" && cluster::report::Config::parse(&format!("{v} 0 0")).is_none() {
                        return 400;
                    }
                    cluster::Event::Aggregator(v)
                } else {
                    cluster::Event::Disconnect(v)
                };
                return if hub.cluster_event(event) { 204 } else { 503 };
            }
            if first == "POST /clock HTTP/1.1" {
                crate::links::check_clock(hub.clone());
                return 204;
            }
            if first == "POST /options HTTP/1.1" {
                let value = field("X-Settings").unwrap_or("");
                let Some(opts) = crate::settings::Options::parse(value) else {
                    return 400;
                };
                if !hub.0.lock().unwrap().demo && crate::settings::save("options", value).is_err() {
                    return 500;
                }
                hub.configure(opts);
                return 204;
            }
            if first == "POST /language HTTP/1.1" {
                let Some(value @ ("system" | "en" | "zh-CN")) = field("X-Settings") else {
                    return 400;
                };
                if !hub.0.lock().unwrap().demo && crate::settings::save("language", value).is_err()
                {
                    return 500;
                }
                hub.status(format!("language|{value}"));
                return 204;
            }
            for key in ["display", "decoder"] {
                if first == format!("POST /{key} HTTP/1.1") {
                    let value = field("X-Settings").unwrap_or("");
                    if value.len() > 4096
                        || !value.bytes().all(|b| b.is_ascii_graphic() && b != b'|')
                    {
                        return 400;
                    }
                    if !hub.0.lock().unwrap().demo && crate::settings::save(key, value).is_err() {
                        return 500;
                    }
                    hub.0
                        .lock()
                        .unwrap()
                        .extra
                        .insert(key.into(), format!("{key}|{value}"));
                    return 204;
                }
            }
            if first == "POST /report HTTP/1.1" {
                let Some(settings) = field("X-Station").and_then(cluster::report::Config::parse)
                else {
                    return 400;
                };
                return if hub.cluster_event(cluster::Event::Report(settings)) {
                    204
                } else {
                    503
                };
            }
            if let Some(value) = first
                .strip_prefix("POST /cluster/")
                .and_then(|s| s.strip_suffix(" HTTP/1.1"))
            {
                let Some(config) = cluster::Config::parse(value) else {
                    return 400;
                };
                return if hub.cluster_event(cluster::Event::Configure(config)) {
                    204
                } else {
                    503
                };
            }
            let Some(cmd) = first
                .strip_prefix("POST /")
                .and_then(|x| x.strip_suffix(" HTTP/1.1"))
                .and_then(parse)
            else {
                return 400;
            };
            if tx.try_send(cmd).is_ok() { 204 } else { 503 }
        }
    }
}
// Unsubscribe on every exit, including a failed initial write while the
// receiver is idle. A weak reference lets a full queue disconnect the reader.
pub struct Subscription<'a, T> {
    hub: &'a Hub,
    sender: std::sync::Weak<SyncSender<T>>,
    list: fn(&mut Data) -> &mut Vec<Arc<SyncSender<T>>>,
}
fn audio_params(first: &str) -> Option<(u32, u32)> {
    let (pitch, width) = first
        .strip_prefix("GET /listen/")?
        .strip_suffix(" HTTP/1.1")?
        .split_once('/')?;
    let pitch = pitch.parse().ok()?;
    let width = width.parse().ok()?;
    ((300..=1200).contains(&pitch) && (50..=1000).contains(&width)).then_some((pitch, width))
}
impl<'a, T> Subscription<'a, T> {
    pub fn new(
        hub: &'a Hub,
        tx: &Arc<SyncSender<T>>,
        list: fn(&mut Data) -> &mut Vec<Arc<SyncSender<T>>>,
    ) -> Self {
        Self {
            hub,
            sender: Arc::downgrade(tx),
            list,
        }
    }
}
impl<T> Drop for Subscription<'_, T> {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.upgrade() {
            (self.list)(&mut self.hub.0.lock().unwrap())
                .retain(|other| !Arc::ptr_eq(other, &sender));
        }
    }
}
fn handle(
    stream: impl Read + Write,
    host: &str,
    hub: Hub,
    tx: SyncSender<Action>,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut headers = String::new();
    loop {
        let n = (&mut reader)
            .take(8192 - headers.len() as u64)
            .read_line(&mut headers)?;
        if n == 0 {
            return Ok(());
        }
        if headers.ends_with("\r\n\r\n") {
            break;
        }
    }
    let mut code = route(&headers, host, &tx, &hub);
    if code == 208 {
        code = calls_request(&headers, &mut reader, &hub)
    }
    let mut out = reader.into_inner();
    let ok = "HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\n";
    match code {
        200 => write!(
            out,
            "{ok}Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\n\r\n{}",
            include_str!("index.html")
                .replace("/* LANGUAGE_JS */", include_str!("language.js"))
                .replace("/* RESULTS_JS */", include_str!("results.js"))
                .replace("/* CW_JS */", include_str!("cw.js"))
                .replace("/* TOOLS_JS */", include_str!("tools.js"))
        ),
        202 => write!(
            out,
            "{ok}Content-Type: text/plain; charset=utf-8\r\n\r\n{}",
            include_str!("../engines/vendor/cty.dat")
        ),
        205 => {
            let (tone, bw) = audio_params(headers.lines().next().unwrap()).unwrap();
            crate::listen::stream(&mut out, &hub, tone, bw)
        }
        206 => {
            let (reply, rx) = std::sync::mpsc::sync_channel(1);
            hub.cluster_event(cluster::Event::History(reply));
            write!(
                out,
                "{ok}Content-Type: text/plain; charset=utf-8\r\n\r\n{}",
                rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
            )
        }
        207 => write!(
            out,
            "{ok}Content-Type: text/plain; charset=utf-8\r\n\r\n{}",
            crate::settings::read("receiver.log")
        ),
        203 => {
            let (tx, rx) = std::sync::mpsc::sync_channel(4);
            let tx = Arc::new(tx);
            let _subscription = Subscription {
                hub: &hub,
                sender: Arc::downgrade(&tx),
                list: |d| &mut d.cw,
            };
            hub.0.lock().unwrap().cw.push(tx);
            write!(
                out,
                "{ok}Content-Type: text/event-stream\r\n\r\n: connected\n\n"
            )?;
            loop {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(frame) => writeln!(out, "data: {frame}\n")?,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => writeln!(out, ": ping\n")?,
                    Err(_) => return Ok(()),
                }
                out.flush()?;
            }
        }
        201 => {
            let (sender, rx) = std::sync::mpsc::sync_channel(128);
            let sender = Arc::new(sender);
            let _subscription = Subscription {
                hub: &hub,
                sender: Arc::downgrade(&sender),
                list: |d| &mut d.clients,
            };
            let history = {
                let mut d = hub.0.lock().unwrap();
                let mut initial = vec![d.state.clone(), format!("pll|{}", d.pll)];
                if !d.report.is_empty() {
                    initial.push(d.report.clone());
                }
                if !d.cluster.is_empty() {
                    initial.push(d.cluster.clone());
                }
                if !d.spy.is_empty() {
                    initial.push(d.spy.clone());
                }
                initial.extend(d.extra.values().cloned());
                initial.extend(d.history.iter().chain(d.pin.iter()).cloned());
                d.clients.push(sender);
                initial
            };
            write!(out, "{ok}Content-Type: text/event-stream\r\n\r\n")?;
            // Initial status, replay, then live events in order. Write only
            // after releasing the shared lock so a slow page cannot stall I/Q.
            for item in history {
                writeln!(out, "data: {}\n", item.replace(['\r', '\n'], " "))?;
            }
            writeln!(out, "data: ready\n")?;
            loop {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(s) => writeln!(out, "data: {}\n", s.replace(['\r', '\n'], " "))?,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => writeln!(out, ": ping\n")?,
                    Err(_) => return Ok(()),
                }
                out.flush()?;
            }
        }
        n => write!(out, "HTTP/1.1 {n} Response\r\nConnection: close\r\n\r\n"),
    }
}
pub fn stop_recording(hub: &Hub, tx: &SyncSender<Action>) {
    let active = || {
        hub.0
            .lock()
            .unwrap()
            .extra
            .get("record")
            .is_some_and(|s| s.starts_with("record|1|"))
    };
    if active() && tx.try_send(Action::Record(0)).is_ok() {
        for _ in 0..200 {
            if !active() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
pub fn serve(hub: Hub, tx: SyncSender<Action>, start: impl FnOnce()) -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut port = 0u16;
    let mut browser = false;
    let mut headless = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                port = args.next().and_then(|s| s.parse().ok()).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Expected --port PORT")
                })?
            }
            "--browser" => browser = true,
            "--headless" => headless = true,
            _ => {}
        }
    }
    let mut instance = crate::instance::Instance::acquire(headless)?;
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    instance.publish(listener.local_addr()?.port())?;
    let host = listener.local_addr()?.to_string();
    let url = format!("http://{host}/");
    start();
    println!("SimpSDR V7   {url}");
    let desktop = crate::desktop::Desktop {
        url: url.clone(),
        hub: hub.clone(),
        tx: tx.clone(),
    };
    let exit_tx = tx.clone();
    let exit_hub = hub.clone();
    let server = thread::spawn(move || {
        let connections = Arc::new(());
        for mut stream in listener.incoming().flatten() {
            if Arc::strong_count(&connections) > 64 {
                continue;
            }
            let connection = connections.clone();
            let hub = hub.clone();
            let tx = tx.clone();
            let host = host.clone();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
            let _ = thread::Builder::new().spawn(move || {
                let _connection = connection;
                let _ = handle(&mut stream, &host, hub, tx);
            });
        }
    });
    if !browser && !headless {
        match crate::desktop::run(desktop) {
            Ok(()) => {
                stop_recording(&exit_hub, &exit_tx);
                return Ok(());
            }
            Err(e) => eprintln!("Desktop unavailable ({e}). Receiver running at {url}"),
        }
    }
    if browser && !headless {
        #[cfg(target_os = "linux")]
        let _ = Command::new("xdg-open").arg(&url).spawn();
        #[cfg(target_os = "macos")]
        let _ = Command::new("open").arg(&url).spawn();
        #[cfg(windows)]
        let _ = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn();
    }
    let _ = server.join();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_sse_disconnects_are_removed() {
        let hub = Hub(Arc::default());
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        for path in ["/events", "/events/cw"] {
            let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
            // Fixed-size cursor has no space for the response.
            let mut bytes = request.into_bytes();
            let stream = io::Cursor::new(bytes.as_mut_slice());
            assert!(handle(stream, "localhost", hub.clone(), tx.clone()).is_err());
        }
        assert!(!hub.cw_active());
        assert!(hub.0.lock().unwrap().clients.is_empty());
    }
    #[test]
    fn cw_restart_keeps_digital_replay() {
        let hub = Hub(Arc::default());
        hub.activity("FT8|MSG|7075000|-4|0.1|test".into());
        hub.activity("CW|PIN|7005000".into());
        hub.activity("CW|TEXT|1|7005000|3|22|CQ".into());
        hub.activity("cw-reset".into());
        let d = hub.0.lock().unwrap();
        assert!(d.pin.is_none());
        assert_eq!(d.history.len(), 1);
        assert!(d.history[0].contains("|FT8|"));
    }
    #[test]
    fn same_frequency_restart_expires_track_ids() {
        let hub = Hub(Arc::default());
        hub.session("live|7042000".into());
        hub.activity("CW|PIN|7005000".into());
        hub.activity("CW|TEXT|1|7005000|3|22|CQ".into());
        hub.session("live|7042000".into());
        let d = hub.0.lock().unwrap();
        assert!(d.history.is_empty() && d.pin.is_none());
    }
    #[test]
    fn decoder_replay_is_bounded_and_follows_tuning() {
        let hub = Hub(Arc::default());
        hub.state("live|7042000".into());
        for i in 0..910 {
            hub.activity(format!("FT8|MSG|7075000|-4|0.1|test {i}"));
        }
        hub.send("fft|1,2".into());
        hub.activity("CW|PIN|7005000".into());
        {
            let d = hub.0.lock().unwrap();
            assert_eq!(d.history.len(), 900);
            assert!(d.history.front().unwrap().ends_with("test 10"));
            assert_eq!(d.pin.as_deref(), Some("CW|PIN|7005000"));
        }
        hub.state("live|14054000".into());
        assert!(hub.0.lock().unwrap().pin.is_none());
        assert!(hub.0.lock().unwrap().history.is_empty());
        hub.activity("CW|TEXT|1|14012000|3|22|CQ".into());
        hub.activity("clear".into());
        assert!(hub.0.lock().unwrap().history.is_empty());
    }
    #[test]
    fn cluster_forwarding_and_configuration() {
        let hub = Hub(Arc::default());
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let (spots, events) = std::sync::mpsc::sync_channel(8);
        hub.0.lock().unwrap().spots = Some(spots);
        let request = "POST /cluster/1/0/7301/W1AW HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nX-SimpSDR: 1\r\n\r\n";
        assert_eq!(route(request, "localhost", &tx, &hub), 204);
        assert!(matches!(
            events.try_recv(),
            Ok(cluster::Event::Configure(_))
        ));
        assert!(rx.try_recv().is_err());
        assert_eq!(
            route(&request.replace("7301", "99999"), "localhost", &tx, &hub),
            400
        );
        assert_eq!(
            route(
                &request.replace("http://localhost", "http://remote"),
                "localhost",
                &tx,
                &hub
            ),
            403
        );
        let line = "FT8|MSG|7075123|-5|0.2|CQ K1ABC FN42|1700000010000|0";
        hub.activity(line.into());
        assert!(matches!(events.try_recv(),Ok(cluster::Event::Decode(s)) if s==line));
        hub.state("live|14054000".into());
        assert!(matches!(events.try_recv(), Ok(cluster::Event::Reset)));
        hub.activity("clear".into());
        assert!(matches!(events.try_recv(), Ok(cluster::Event::Clear)));
    }

    #[test]
    fn http() {
        let hub = Hub(Arc::default());
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let req = "POST /filter/40 HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nX-SimpSDR: 1\r\n\r\n";
        assert_eq!(route(req, "localhost", &tx, &hub), 204);
        assert_eq!(rx.recv().unwrap(), Action::Filter(40));
        assert_eq!(
            route(
                &req.replace("http://localhost", "http://elsewhere"),
                "localhost",
                &tx,
                &hub
            ),
            403
        );
        assert_eq!(
            route(
                "GET /events HTTP/1.1\r\nHost: localhost",
                "localhost",
                &tx,
                &hub
            ),
            201
        );
    }
}
