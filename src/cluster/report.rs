// Public reception reports share the cluster's transmitter extraction. All
// network operations (including DNS) run outside the cluster and audio loops.
use super::spots::{Spot, grid, valid_call};
use std::{
    collections::HashMap,
    net::UdpSocket,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use time::OffsetDateTime;

const VERSION: &str = concat!("SimpSDRdrv ", env!("CARGO_PKG_VERSION"));
const PSK: &str = "report.pskreporter.info:4739";
const WSPR: &str = "https://wsprnet.org/post/";
const INTERVAL: Duration = Duration::from_secs(300);

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Config {
    call: String,
    grid: String,
    psk: bool,
    wspr: bool,
}
impl Config {
    pub fn parse(value: &str) -> Option<Self> {
        if value == "off" {
            return Some(Self::default());
        }
        let fields = value.split_whitespace().collect::<Vec<_>>();
        let [call, loc, psk, wspr] = fields.as_slice() else {
            return None;
        };
        let call = call.to_ascii_uppercase();
        let loc = loc.to_ascii_uppercase();
        let flag = |v: &str| match v {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        };
        if !valid_call(&call) || !grid(&loc) {
            return None;
        }
        Some(Self {
            call,
            grid: loc,
            psk: flag(psk)?,
            wspr: flag(wspr)?,
        })
    }
}

#[derive(Default)]
pub(super) struct Reporting {
    pub demo: bool,
    config: Config,
    worker: Option<Worker>,
    cw: HashMap<String, (Instant, u32, bool)>,
    dropped: u64,
}
struct Worker {
    tx: SyncSender<Spot>,
    stop: Arc<AtomicBool>,
    status: Arc<std::sync::Mutex<String>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Reporting {
    pub fn configure(&mut self, config: Config) {
        if config == self.config {
            return;
        }
        self.worker = None;
        self.cw.clear();
        self.dropped = 0;
        self.config = config.clone();
        if self.demo || !(config.psk || config.wspr) {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(512);
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(std::sync::Mutex::new(String::new()));
        self.worker = Some(Worker {
            tx,
            stop: stop.clone(),
            status: status.clone(),
        });
        thread::spawn(move || {
            let mut sender = Sender::new(config);
            while !stop.load(Ordering::Acquire) {
                let item = rx.recv_timeout(Duration::from_secs(1));
                if stop.load(Ordering::Acquire) {
                    break;
                }
                match item {
                    Ok(spot) => sender.spot(spot),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => {}
                }
                if stop.load(Ordering::Acquire) {
                    break;
                }
                sender.flush_if_due();
                *status.lock().unwrap() = sender.status();
            }
        });
    }
    pub fn reset(&mut self) {
        self.cw.clear();
    }
    pub fn submit(&mut self, spot: &Spot) {
        let Some(worker) = &self.worker else {
            return;
        };
        if spot.call == self.config.call
            || !(if spot.mode == "WSPR" {
                self.config.wspr
            } else {
                self.config.psk
            })
        {
            return;
        }
        if spot.mode == "CW" && !(spot.copies >= 2 && matches!(spot.role, "CQ" | "DE")) {
            if spot.upgrade {
                return;
            }
            // A single plausible word in noisy text is insufficient evidence.
            let now = Instant::now();
            self.cw
                .retain(|_, (t, _, _)| now.duration_since(*t) < Duration::from_secs(90));
            if self.cw.len() >= 4096 {
                self.cw.clear();
            }
            let identified = matches!(spot.role, "CQ" | "DE");
            let Some((_, hz, prior)) = self
                .cw
                .insert(spot.call.clone(), (now, spot.hz, identified))
            else {
                return;
            };
            if hz.abs_diff(spot.hz) > 20 || !(prior || identified) {
                return;
            }
        }
        if worker.tx.try_send(spot.clone()).is_err() {
            self.dropped += 1;
        }
    }
    pub fn status(&self) -> String {
        let c = &self.config;
        let summary = self
            .worker
            .as_ref()
            .map(|w| w.status.lock().unwrap().clone())
            .unwrap_or_default();
        format!(
            "report|{}|{}|{}|{}|{}|{}|{}",
            c.call, c.grid, c.psk as u8, c.wspr as u8, self.demo as u8, self.dropped, summary
        )
    }
}

struct Sender {
    config: Config,
    psk_addr: String,
    wspr_url: String,
    socket: Option<UdpSocket>,
    agent: ureq::Agent,
    session: u32,
    sequence: u32,
    last: Instant,
    pending: Vec<Spot>,
    seen: HashMap<(String, u32), Instant>,
    wspr_seen: HashMap<(String, u64), Instant>,
    accepted: u64,
    failed: u64,
    error: &'static str,
}
impl Sender {
    fn new(config: Config) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .max_redirects(0)
            .build()
            .into();
        Self {
            config,
            psk_addr: PSK.into(),
            wspr_url: WSPR.into(),
            socket: None,
            agent,
            session: std::hash::BuildHasher::hash_one(
                &std::collections::hash_map::RandomState::new(),
                Instant::now(),
            ) as u32,
            sequence: 0,
            last: Instant::now(),
            pending: vec![],
            seen: HashMap::new(),
            wspr_seen: HashMap::new(),
            accepted: 0,
            failed: 0,
            error: "",
        }
    }
    fn status(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}",
            self.pending.len(),
            self.sequence,
            self.accepted,
            self.failed,
            self.error
        )
    }
    fn spot(&mut self, s: Spot) {
        let now = Instant::now();
        if s.mode == "WSPR" {
            let Some(form) = wspr_form(&self.config, &s) else {
                return;
            };
            self.wspr_seen.retain(|_, t| t.elapsed() < INTERVAL);
            let key = (s.call, s.utc);
            if self.wspr_seen.contains_key(&key) {
                return;
            }
            self.wspr_seen.insert(key, now);
            let result = self
                .agent
                .post(&self.wspr_url)
                .send_form(form)
                .and_then(|mut r| {
                    if !r.status().is_success() {
                        return Ok(String::new());
                    }
                    r.body_mut().with_config().limit(65536).read_to_string()
                });
            if result.is_ok_and(|s| s.contains("1 spot(s) added")) {
                self.accepted += 1;
            } else {
                self.failed += 1;
                self.error = "Last error · WSPRnet did not confirm an upload";
            }
            return;
        }
        self.seen.retain(|_, t| t.elapsed() < INTERVAL);
        let key = (s.call.clone(), crate::skim::band(s.hz) as u32);
        if self.seen.contains_key(&key) {
            return;
        }
        self.seen.insert(key, now);
        self.pending.push(s);
    }
    fn flush_if_due(&mut self) {
        // Reserve room for the next maximum-length sender record.
        if self.pending.is_empty()
            || (self.last.elapsed() < INTERVAL
                && (self.pending.len() < 36 || self.packet().len() + 36 <= 1400))
        {
            return;
        }
        let packet = self.packet();
        let sent = self.send_udp(&packet);
        if sent.is_ok() {
            self.sequence = self.sequence.wrapping_add(self.pending.len() as u32);
        } else {
            self.failed += self.pending.len() as u64;
            self.socket = None;
            self.error = "Last error · PSK Reporter UDP send failed";
        }
        self.pending.clear();
        self.last = Instant::now();
    }
    fn send_udp(&mut self, packet: &[u8]) -> std::io::Result<()> {
        if self.socket.is_none() {
            let socket = UdpSocket::bind("0.0.0.0:0")?;
            socket.set_write_timeout(Some(Duration::from_secs(3)))?;
            socket.connect(&self.psk_addr)?;
            self.socket = Some(socket);
        }
        self.socket.as_ref().unwrap().send(packet)?;
        Ok(())
    }
    // PSK Reporter IPFIX templates. All integers use network byte order.
    fn packet(&self) -> Vec<u8> {
        let mut b = vec![0, 10, 0, 0];
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as u32;
        for v in [now, self.sequence, self.session] {
            b.extend(v.to_be_bytes());
        }
        set(&mut b, 3, |b| {
            b.extend([0x99, 0x92, 0, 3, 0, 1]);
            for id in [2, 4, 8] {
                field(b, id, 65535);
            }
        });
        set(&mut b, 2, |b| {
            b.extend([0x99, 0x93, 0, 7]);
            for (id, n) in [(1, 65535), (5, 4), (6, 1), (10, 65535), (11, 1), (3, 65535)] {
                field(b, id, n);
            }
            b.extend([0, 150, 0, 4]);
        });
        set(&mut b, 0x9992, |b| {
            for v in [self.config.call.as_str(), &self.config.grid, VERSION] {
                string(b, v);
            }
        });
        set(&mut b, 0x9993, |b| {
            for s in &self.pending {
                string(b, &s.call);
                b.extend(s.hz.to_be_bytes());
                b.push(s.snr as u8);
                string(b, s.mode);
                b.push(1);
                string(b, &s.locator);
                b.extend((s.utc as u32).to_be_bytes());
            }
        });
        let n = b.len() as u16;
        b[2..4].copy_from_slice(&n.to_be_bytes());
        b
    }
}
fn set(b: &mut Vec<u8>, id: u16, fill: impl FnOnce(&mut Vec<u8>)) {
    let start = b.len();
    b.extend(id.to_be_bytes());
    b.extend([0, 0]);
    fill(b);
    while !b.len().is_multiple_of(4) {
        b.push(0);
    }
    let n = (b.len() - start) as u16;
    b[start + 2..start + 4].copy_from_slice(&n.to_be_bytes());
}
fn field(b: &mut Vec<u8>, id: u8, n: u16) {
    b.extend([0x80, id]);
    b.extend(n.to_be_bytes());
    b.extend(30351u32.to_be_bytes());
}
fn string(b: &mut Vec<u8>, s: &str) {
    b.push(s.len() as u8);
    b.extend(s.as_bytes());
}

fn wspr_form(c: &Config, s: &Spot) -> Option<Vec<(&'static str, String)>> {
    let (dt, drift, power) = s.wspr?;
    let date = OffsetDateTime::from_unix_timestamp(s.utc.try_into().ok()?).ok()?;
    let dial = crate::skim::BANDS[crate::skim::band(s.hz)][3];
    if !(1400..=1600).contains(&s.hz.checked_sub(dial)?) || !grid(&s.locator) {
        return None;
    }
    Some(vec![
        ("function", "wspr".into()),
        ("mode", "2".into()),
        ("version", VERSION.into()),
        ("rcall", c.call.clone()),
        ("rgrid", c.grid.clone()),
        ("rqrg", format!("{:.6}", dial as f64 / 1e6)),
        (
            "date",
            format!(
                "{:02}{:02}{:02}",
                date.year() % 100,
                date.month() as u8,
                date.day()
            ),
        ),
        ("time", format!("{:02}{:02}", date.hour(), date.minute())),
        ("sig", s.snr.to_string()),
        ("dt", format!("{dt:.1}")),
        ("drift", drift.to_string()),
        ("tqrg", format!("{:.6}", s.hz as f64 / 1e6)),
        ("tcall", s.call.clone()),
        ("tgrid", s.locator.clone()),
        ("dbm", power.to_string()),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::spots;
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    fn config() -> Config {
        Config::parse("n0abc fn42ab 1 1").unwrap()
    }
    fn spot(line: &str) -> Spot {
        spots::decode(line).pop().unwrap()
    }
    const FT: &str = "FT8|MSG|7075123|-12.2|0.1|CQ DX W9XYZ EN50|1704067200000|0";
    const W: &str = "WSPR|MSG|7040064|-22|0.1|K2GP BL11 30|1704067200000|-2";

    #[test]
    fn settings_and_demo_guard() {
        for value in [
            "ABC FN42 1 1",
            "W1ABC ZZ22 1 1",
            "N0ABC FN42YZ 1 1",
            "W1ABC FN42 2 1",
            "K1ABC FN42 1 1 extra",
        ] {
            assert!(Config::parse(value).is_none());
        }
        let mut r = Reporting {
            demo: true,
            ..Default::default()
        };
        r.configure(config());
        assert!(r.worker.is_none());
        assert!(r.status().starts_with("report|N0ABC|FN42AB|1|1|1|"));
        r.configure(Config::parse("off").unwrap());
        assert_eq!(r.config, Config::default());
    }
    #[test]
    fn routes_only_selected_modes_and_repeated_cw() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut r = Reporting {
            config: Config::parse("N0ABC FN42 1 0").unwrap(),
            worker: Some(Worker {
                tx,
                stop: Arc::default(),
                status: Arc::default(),
            }),
            ..Default::default()
        };
        r.submit(&spot(W));
        r.submit(&spot(&FT.replace("W9XYZ", "N0ABC")));
        r.submit(&spot("CW|CALL|1|7010000|13|21|K1ABC:1:1:CQ:1"));
        assert!(rx.try_recv().is_err());
        r.submit(&spot("CW|CALL|1|7010004|13|21|K1ABC:2:1:CQ:1"));
        assert_eq!(rx.try_recv().unwrap().mode, "CW");
        r.submit(&spot(FT));
        assert_eq!(rx.try_recv().unwrap().locator, "EN50");
        r.config.psk = false;
        r.config.wspr = true;
        r.submit(&spot(FT));
        r.submit(&spot(W));
        assert_eq!(rx.try_recv().unwrap().mode, "WSPR");
    }
    #[test]
    fn psk_loopback_templates_dedup_and_sequence() {
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        udp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut s = Sender::new(config());
        s.psk_addr = udp.local_addr().unwrap().to_string();
        s.spot(spot(FT));
        s.spot(spot(FT));
        s.flush_if_due();
        assert_eq!(s.pending.len(), 1);
        assert!(s.socket.is_none());
        s.last -= INTERVAL;
        s.flush_if_due();
        let mut buf = [0; 1500];
        let (n, addr) = udp.recv_from(&mut buf).unwrap();
        assert_eq!(n % 4, 0);
        assert_eq!(u16::from_be_bytes([buf[2], buf[3]]) as usize, n);
        assert_eq!(&buf[8..12], &[0; 4]);
        assert_eq!(&buf[16..24], &[0, 3, 0, 36, 0x99, 0x92, 0, 3]);
        assert_eq!(&buf[52..60], &[0, 2, 0, 60, 0x99, 0x93, 0, 7]);
        assert_eq!(&buf[116..129], b"\x05N0ABC\x06FN42AB");
        let start = 112 + u16::from_be_bytes([buf[114], buf[115]]) as usize;
        let mut expected = b"\x05W9XYZ".to_vec();
        expected.extend(7075123u32.to_be_bytes());
        expected.extend(b"\xf4\x03FT8\x01\x04EN50");
        expected.extend(1704067200u32.to_be_bytes());
        assert_eq!(&buf[start + 4..start + 4 + expected.len()], expected);
        for i in 0..100 {
            s.spot(spot(&FT.replace("W9XYZ", &format!("K{i}ABC"))));
            s.flush_if_due();
        }
        let (n, next) = udp.recv_from(&mut buf).unwrap();
        assert!(n <= 1400);
        assert_eq!(addr, next);
        assert_eq!(&buf[8..12], &1u32.to_be_bytes());
    }
    #[test]
    fn wspr_loopback_upload() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut s = Sender::new(config());
        s.wspr_url = format!("http://{}/post/", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let (mut socket, _) = loop {
                match listener.accept() {
                    Ok(pair) => break pair,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("No local WSPR request: {e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            assert!(headers.starts_with("POST /post/ HTTP/1.1"));
            let len = headers
                .to_lowercase()
                .lines()
                .find_map(|l| {
                    l.strip_prefix("content-length: ")
                        .map(|s| s.parse::<usize>().unwrap())
                })
                .unwrap();
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let body = String::from_utf8(bytes).unwrap();
            for pair in [
                "function=wspr",
                "mode=2",
                "rcall=N0ABC",
                "rgrid=FN42AB",
                "rqrg=7.038600",
                "tqrg=7.040064",
                "dbm=30",
                "sig=-22",
                "drift=-2",
                "tcall=K2GP",
                "tgrid=BL11",
                "date=240101",
                "time=0000",
                "dt=0.1",
            ] {
                assert!(body.split('&').any(|v| v == pair), "{body}");
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n1 spot(s) added")
                .unwrap();
        });
        s.spot(spot(W));
        s.spot(spot(W));
        handle.join().unwrap();
        assert_eq!((s.accepted, s.failed), (1, 0));
        assert!(wspr_form(&config(), &spot(&W.replace("BL11", "ZZ99"))).is_none());
    }
}
