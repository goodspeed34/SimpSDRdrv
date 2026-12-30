use rustfft::{Fft, FftPlanner, num_complex::Complex32 as C};
use std::{
    io::{self, BufRead, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
};

// Primary centers, then USB dials in FT8, FT4, WSPR order (Hz).
pub const BANDS: [[u32; 4]; 4] = [
    [7042000, 7074000, 7047500, 7038600],
    [14054000, 14074000, 14080000, 14095600],
    [21054000, 21074000, 21140000, 21094600],
    [28042000, 28074000, 28180000, 28124600],
];
pub const MODES: [&str; 4] = ["CW", "FT8", "FT4", "WSPR"];
pub fn band(hz: u32) -> usize {
    match hz {
        ..11000000 => 0,
        11000000..19000000 => 1,
        19000000..24000000 => 2,
        _ => 3,
    }
}
pub fn covered(hz: u32, rate: u32, dial: u32) -> bool {
    dial >= hz - rate / 2 + 1000 && dial + 4000 <= hz + rate / 2 - 1000
}
// A longer transform of the actual 12 kHz sideband resolves individual
// digital signals that would share one bin on the wideband display.
struct Detail {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    history: Vec<f32>,
    pos: usize,
    range: std::ops::RangeInclusive<usize>,
}
impl Detail {
    fn new(wspr: bool) -> Self {
        let (n, range) = if wspr {
            (24000, 2800..=3200)
        } else {
            (4800, 0..=1200)
        };
        Self {
            fft: FftPlanner::new().plan_fft_forward(n),
            window: (0..n)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
                .collect(),
            history: vec![0.; n],
            pos: 0,
            range,
        }
    }
    fn push(&mut self, sample: f32) {
        self.history[self.pos] = sample;
        self.pos = (self.pos + 1) % self.history.len();
    }
    fn levels(&self) -> Vec<i16> {
        let mut frame: Vec<_> = self.history[self.pos..]
            .iter()
            .chain(&self.history[..self.pos])
            .zip(&self.window)
            .map(|(x, w)| C::new(x * w, 0.))
            .collect();
        self.fft.process(&mut frame);
        let scale = (frame.len() as f32 / 4.).powi(2);
        frame[self.range.clone()]
            .iter()
            .map(|z| (10. * (z.norm_sqr() / scale).log10()).clamp(-155., 0.) as i16)
            .collect()
    }
}
#[test]
fn sideband_resolution() {
    for (wspr, hz, bin) in [(false, 1350., 540), (true, 1503.5, 207)] {
        let mut d = Detail::new(wspr);
        for t in 0..25000 {
            d.push(0.001 * (std::f32::consts::TAU * hz * t as f32 / 12000.).sin());
        }
        let levels = d.levels();
        assert_eq!(
            levels
                .iter()
                .enumerate()
                .max_by_key(|(_, db)| *db)
                .unwrap()
                .0,
            bin
        );
        assert!((levels[bin] + 60).abs() <= 1);
    }
}

struct Worker {
    detail: Option<Detail>,
    child: Child,
    input: SyncSender<Vec<u8>>,
    mode: usize,
    tail: [C; 120],
    phase: i32,
    residual: i32,
    bin: i32,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Worker {
    fn new(mode: usize, center: u32, rate: u32, tx: SyncSender<String>) -> io::Result<Self> {
        let iq = mode == 0;
        let dial = if iq {
            center
        } else {
            BANDS[band(center)][mode]
        };
        let exe = std::env::current_exe()?;
        #[cfg(test)]
        let exe = exe.parent().unwrap().to_path_buf();
        let exe = exe.with_file_name(format!(
            "{}dec{}",
            ["morse", "ft8", "ft4", "wspr"][mode],
            std::env::consts::EXE_SUFFIX
        ));
        let mut cmd = Command::new(exe);
        if iq {
            cmd.env("SIMP_CW_PIN", "1").args(["--snr", "0"]);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        #[cfg(test)]
        if !iq {
            cmd.arg("--aligned");
        }
        let mut child = cmd
            .env("SKIM_STREAM", if iq { "iq" } else { "af" })
            .env("SKIM_FORMAT", if iq { "cf32" } else { "s16le" })
            .env("SKIM_CENTER_HZ", dial.to_string())
            .env(
                "SKIM_SAMPLE_RATE",
                if iq { rate } else { 12000 }.to_string(),
            )
            .env("SKIM_SIDEBAND", "usb")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut writer = child.stdin.take().unwrap();
        let reader = io::BufReader::new(child.stdout.take().unwrap());
        let (input, rx) = mpsc::sync_channel::<Vec<u8>>(50);
        thread::spawn(move || {
            for b in rx {
                if writer.write_all(&b).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                if line.starts_with("PIN|")
                    || line.starts_with("TEXT|")
                    || line.starts_with("MSG|")
                    || line.starts_with("END|")
                {
                    let _ = tx.try_send(format!("{}|{}", MODES[mode], line));
                }
            }
        });
        Ok(Self {
            detail: (!iq).then(|| Detail::new(mode == 3)),
            child,
            input,
            mode,
            tail: [C::default(); 120],
            phase: 0,
            residual: (dial as i32 - center as i32) % 100,
            bin: (dial as i32 - center as i32) / 100 * 2,
        })
    }
}

pub struct Skim {
    workers: Vec<Worker>,
    rx: Receiver<String>,
    fft: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    prev: Vec<C>,
    frame: Vec<C>,
    peak: Vec<f32>,
    pub pin: u32,
    pub modes: String,
}
impl Skim {
    pub fn new(hz: u32, rate: u32, enabled: bool) -> Self {
        let (tx, rx) = mpsc::sync_channel(512);
        let mut workers = vec![];
        let mut modes = String::new();
        for (i, m) in MODES.iter().enumerate() {
            if !enabled {
                break;
            }
            if i != 0 && !covered(hz, rate, BANDS[band(hz)][i]) {
                continue;
            }
            match Worker::new(i, hz, rate, tx.clone()) {
                Ok(w) => {
                    workers.push(w);
                    modes += &format!("{m} ")
                }
                Err(e) => {
                    eprintln!("{m}: {e}");
                    modes += &format!("{m}! ")
                }
            }
        }
        let n = rate as usize / 50;
        let mut plan = FftPlanner::new();
        Self {
            workers,
            rx,
            fft: plan.plan_fft_forward(n),
            inverse: plan.plan_fft_inverse(240),
            window: (0..n)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
                .collect(),
            prev: vec![C::default(); n / 2],
            frame: vec![C::default(); n],
            peak: vec![0.; n / 2],
            pin: 0,
            modes,
        }
    }
    pub fn process(&mut self, iq: &[f32]) -> Result<(), &'static str> {
        let n = self.frame.len();
        for (i, p) in iq.chunks_exact(2).enumerate() {
            self.frame[i] = self.prev[i] * self.window[i];
            self.prev[i] = C::new(p[0], p[1]);
            self.frame[i + n / 2] = self.prev[i] * self.window[i + n / 2];
        }
        self.fft.process(&mut self.frame);
        self.frame.rotate_left(n / 2);
        for (p, b) in self.peak.iter_mut().zip(self.frame.chunks_exact(2)) {
            *p = p.max(b[0].norm_sqr()).max(b[1].norm_sqr());
        }
        for w in &mut self.workers {
            let bytes = if w.mode == 0 {
                self.pin
                    .to_le_bytes()
                    .into_iter()
                    .chain(iq.iter().flat_map(|x| x.to_le_bytes()))
                    .collect()
            } else {
                usb(&self.frame, w, &*self.inverse)
            };
            #[cfg(test)]
            w.input.send(bytes).map_err(|_| "Decoder stopped")?;
            #[cfg(not(test))]
            w.input
                .try_send(bytes)
                .map_err(|_| "Decoder stalled. Restarting…")?;
        }
        Ok(())
    }
    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.rx.try_iter()
    }
    pub fn details(&self) -> impl Iterator<Item = String> + '_ {
        self.workers.iter().filter_map(|w| {
            let bins = w.detail.as_ref()?.levels();
            Some(format!(
                "detail|{}|{}",
                MODES[w.mode],
                bins.iter()
                    .map(i16::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ))
        })
    }
    pub fn spectrum(&mut self) -> String {
        let scale = (self.frame.len() as f32 / 2.).powi(2);
        let s = self
            .peak
            .iter()
            .map(|x| (10. * (x / scale).log10()).clamp(-155., 0.) as i16)
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",");
        self.peak.fill(0.);
        s
    }
}

// Coarse mixing on a 100 Hz grid keeps phase continuous between 10 ms
// hops. Remove the remaining offset at 12 kHz for single-Hz client tuning.
fn usb(frame: &[C], worker: &mut Worker, inverse: &dyn Fft<f32>) -> Vec<u8> {
    let mut bins = [C::default(); 240];
    let start = (frame.len() as i32 / 2 + worker.bin) as usize;
    bins[2..=75].copy_from_slice(&frame[start + 2..=start + 75]);
    inverse.process(&mut bins);
    let mut bytes = Vec::with_capacity(240);
    for i in 0..120 {
        let z = worker.tail[i] + bins[i];
        worker.tail[i] = bins[i + 120];
        let phase = worker.phase as f32 * std::f32::consts::TAU / 12000.;
        let sample = (z.re * phase.cos() + z.im * phase.sin()) / frame.len() as f32;
        worker.phase = (worker.phase + worker.residual) % 12000;
        worker.detail.as_mut().unwrap().push(sample);
        bytes.extend_from_slice(&((sample * 32768. * 64.) as i16).to_le_bytes());
    }
    bytes
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage() {
        for (i, b) in BANDS.iter().enumerate() {
            assert_eq!(band(b[0]), i);
            for (j, d) in b[1..].iter().enumerate() {
                assert_eq!(
                    covered(b[0], 96000, *d),
                    i < 2 || j == 0 || (i == 2 && j == 2)
                );
                assert!(covered(d - 12000, 96000, *d));
            }
        }
    }
}

#[cfg(test)]
#[test]
fn wideband_decode() {
    // Feed the actual workers a complete two-minute 40 m passband, accelerated.
    let mut skim = Skim::new(7042037, 96000, true);
    assert_eq!(skim.workers.len(), 4);
    let tones = include_str!("../engines/tests/tones.txt")
        .split_whitespace()
        .collect::<Vec<_>>();
    let mut angles = [0f64; 3];
    let mut messages = Vec::new();
    for block in 0..12000 {
        let mut iq = [0f32; 1920];
        for (i, (index, delay, symbol, offset)) in [
            (0, 48000, 15360, 33000.),
            (1, 48000, 4608, 6500.),
            (4, 96000, 65536, -1900.),
        ]
        .into_iter()
        .enumerate()
        {
            for (j, sample) in iq.chunks_exact_mut(2).enumerate() {
                let pos = block * 960 + j;
                if pos < delay {
                    continue;
                }
                let Some(d) = tones[index].as_bytes().get((pos - delay) / symbol) else {
                    break;
                };
                let tone = (d - b'0') as f64 - if i == 2 { 1.5 } else { 0. };
                let (q, r) = angles[i].sin_cos();
                sample[0] += r as f32 * 0.003;
                sample[1] += q as f32 * 0.003;
                angles[i] +=
                    std::f64::consts::TAU * ((offset - 37.) / 96000. + tone / symbol as f64);
            }
        }
        skim.process(&iq).unwrap();
        messages.extend(skim.lines().filter(|s| s.contains("|MSG|")));
        if block == 1800 {
            skim.workers.retain(|w| w.mode == 3);
        }
    }
    for _ in 0..100 {
        if messages.iter().any(|s| s.starts_with("WSPR|")) {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(50));
        messages.extend(skim.lines());
    }
    for (mode, expected) in [("FT8", 7075000), ("FT4", 7048500), ("WSPR", 7040100)] {
        assert!(
            messages.iter().any(|s| s.starts_with(mode)
                && s.contains("K1ABC FN42")
                && s.split('|')
                    .nth(2)
                    .unwrap()
                    .parse::<i32>()
                    .unwrap()
                    .abs_diff(expected)
                    < 10),
            "{messages:?}"
        );
    }
}
