// Receive-only interoperability. All network work runs off the IQ thread.
use crate::{
    Action, Hub, parse,
    skim::{BANDS, MODES, band, covered},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub enum Event {
    Ports(u16, u16),
    Tune(u32, u32, bool),
    Decode(String),
}
pub fn start(hub: Hub, tx: SyncSender<Action>, demo: bool) -> SyncSender<Event> {
    let (send, rx) = mpsc::sync_channel(512);
    thread::spawn(move || {
        let mut listener = None;
        let mut udp = None;
        let mut radio = (0, 0, false);
        let mut enabled = Arc::new(AtomicBool::new(true));
        let mut last = Instant::now();
        let mut ports = (0, 0);
        let mut status = String::new();
        loop {
            let mut announce = false;
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Event::Ports(r, u)) => {
                    if r != ports.0 || listener.is_none() {
                        enabled.store(false, Ordering::Release);
                        enabled = Arc::new(AtomicBool::new(true));
                        listener = None;
                        if r != 0 {
                            listener = TcpListener::bind(("127.0.0.1", r))
                                .and_then(|s| {
                                    s.set_nonblocking(true)?;
                                    Ok(s)
                                })
                                .ok();
                        }
                    }
                    if u != ports.1 || udp.is_none() {
                        udp = if u == 0 {
                            None
                        } else {
                            UdpSocket::bind("127.0.0.1:0")
                                .and_then(|s| {
                                    s.connect(("127.0.0.1", u))?;
                                    Ok(s)
                                })
                                .ok()
                        };
                    }
                    ports = (r, u);
                    announce = true;
                }
                Ok(Event::Tune(hz, rate, on)) => {
                    radio = (hz, rate, on);
                    announce = true;
                }
                Ok(Event::Decode(line)) => {
                    if let Some(sock) = &udp
                        && radio.2
                        && let Some(data) = decode(&line, radio.0, demo)
                    {
                        let _ = sock.send(&data);
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            if let Some(s) = &listener
                && let Ok((c, _)) = s.accept()
                && Arc::strong_count(&enabled) <= 8
            {
                let flag = enabled.clone();
                let tx = tx.clone();
                let hub = hub.clone();
                thread::spawn(move || rig(c, flag, hub, tx));
            }
            let next = format!(
                "links|{}|{}|{}",
                if listener.is_some() {
                    ports.0 as i32
                } else {
                    -(ports.0 as i32)
                },
                if udp.is_some() {
                    ports.1 as i32
                } else {
                    -(ports.1 as i32)
                },
                Arc::strong_count(&enabled) - 1
            );
            if next != status {
                hub.status(next.clone());
                status = next;
            }
            if (announce || last.elapsed() >= Duration::from_secs(15))
                && let Some(sock) = &udp
                && radio.2
            {
                last = Instant::now();
                for (i, &dial) in BANDS[band(radio.0)].iter().enumerate().skip(1) {
                    if covered(radio.0, radio.1, dial) {
                        for data in announce_mode(MODES[i], dial) {
                            let _ = sock.send(&data);
                        }
                    }
                }
            }
        }
    });
    send
}
fn rig(socket: TcpStream, flag: Arc<AtomicBool>, hub: Hub, tx: SyncSender<Action>) {
    let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = socket.set_write_timeout(Some(Duration::from_secs(2)));
    let mut stream = BufReader::new(socket);
    let mut line = String::new();
    while flag.load(Ordering::Acquire) {
        match (&mut stream).take(512).read_line(&mut line) {
            Ok(0) => break,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
            _ => {}
        }
        if !line.ends_with('\n') || line.len() > 512 || !flag.load(Ordering::Acquire) {
            break;
        }
        let cmd = line.trim();
        let ext = cmd.starts_with('+');
        let mut words = cmd.trim_start_matches('+').split_whitespace();
        let key = words.next().unwrap_or("");
        let (hz, remote) = hub.tuning();
        let answer = match key {
            "q" | "Q" => break,
            "\\chk_vfo" => "CHKVFO 0\n".into(),
            // Hamlib protocol 0. One receive VFO, USB, one Hz tuning step.
            "\\dump_state" => concat!(
                "0\n2\n0\n4762000 90000000 0x4 -1 -1 0x1 0x0\n",
                "0 0 0 0 0 0 0\n0 0 0 0 0 0 0\n0x4 1\n0 0\n0x4 3000\n0 0\n",
                "0\n0\n0\n0\n0\n0\n0\n0\n0\n0\n0\n0\n"
            )
            .into(),
            "f" | "\\get_freq" if hz != 0 => {
                if ext {
                    format!("get_freq:\nFrequency: {hz}\nRPRT 0\n")
                } else {
                    format!("{hz}\n")
                }
            }
            "F" | "\\set_freq" if !remote && hz != 0 => {
                let new = words
                    .last()
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|f| f.round() as u32);
                if let Some(n) = new
                    && let Some(action) = parse(&format!("tune/{n}"))
                    && (n == hz || tx.try_send(action).is_ok())
                {
                    for _ in 0..100 {
                        if hub.tuning().0 == n {
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    let result = if hub.tuning().0 == n { 0 } else { -5 };
                    if ext {
                        format!("set_freq: {n}\nRPRT {result}\n")
                    } else {
                        format!("RPRT {result}\n")
                    }
                } else {
                    "RPRT -1\n".into()
                }
            }
            "m" | "\\get_mode" => if ext {
                "get_mode:\nMode: USB\nPassband: 3000\nRPRT 0\n"
            } else {
                "USB\n3000\n"
            }
            .into(),
            "v" | "\\get_vfo" => "VFOA\n".into(),
            "t" | "\\get_ptt" => "0\n".into(),
            "\\get_info" => "SimpSDR V7\n".into(),
            _ => "RPRT -4\n".into(),
        };
        if stream.get_mut().write_all(answer.as_bytes()).is_err() {
            break;
        }
        line.clear();
    }
}
// WSJT-X QDataStream schema 2, UTF-8 QByteArrays and big-endian doubles.
fn string(b: &mut Vec<u8>, s: &str) {
    b.extend((s.len() as u32).to_be_bytes());
    b.extend(s.as_bytes())
}
fn header(kind: u32, mode: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for n in [0xadbccbda, 2, kind] {
        b.extend(n.to_be_bytes());
    }
    string(&mut b, &format!("SimpSDRdrv-{mode}"));
    b
}
fn announce_mode(mode: &str, dial: u32) -> [Vec<u8>; 2] {
    let mut h = header(0, mode);
    h.extend(2u32.to_be_bytes());
    string(&mut h, env!("CARGO_PKG_VERSION"));
    string(&mut h, "");
    let mut s = header(1, mode);
    s.extend(u64::from(dial).to_be_bytes());
    for v in [mode, "", "", mode] {
        string(&mut s, v)
    }
    s.extend([0, 0, 1]);
    s.extend(1500u32.to_be_bytes());
    s.extend(u32::MAX.to_be_bytes());
    for _ in 0..3 {
        string(&mut s, "")
    }
    s.push(0);
    string(&mut s, "");
    s.extend([0, 0]);
    s.extend(u32::MAX.to_be_bytes());
    s.extend(u32::MAX.to_be_bytes());
    string(&mut s, "SimpSDRdrv");
    string(&mut s, "");
    [h, s]
}
fn decode(line: &str, hz: u32, demo: bool) -> Option<Vec<u8>> {
    let f = line.split('|').collect::<Vec<_>>();
    let [mode, "MSG", freq, snr, dt, msg, slot, drift] = f.as_slice() else {
        return None;
    };
    let i = MODES.iter().position(|v| v == mode)?;
    let wspr = *mode == "WSPR";
    let mut b = header(if wspr { 10 } else { 2 }, mode);
    b.push(1);
    b.extend(((slot.parse::<u64>().ok()? % 86400000) as u32).to_be_bytes());
    b.extend((snr.parse::<f32>().ok()?.round() as i32).to_be_bytes());
    b.extend(dt.parse::<f64>().ok()?.to_be_bytes());
    let rf = freq.parse::<u32>().ok()?;
    if wspr {
        b.extend(u64::from(rf).to_be_bytes());
        b.extend(drift.parse::<i32>().ok()?.to_be_bytes());
        let mut parts = msg.split_whitespace();
        string(&mut b, parts.next()?);
        let power = parts.next_back()?.parse::<i32>().ok()?;
        string(&mut b, parts.next().unwrap_or(""));
        b.extend(power.to_be_bytes());
    } else {
        b.extend(rf.checked_sub(BANDS[band(hz)][i])?.to_be_bytes());
        string(&mut b, if i == 1 { "~" } else { "+" });
        string(&mut b, msg);
        b.push(0);
    }
    b.push(demo as u8);
    Some(b)
}
pub fn check_clock(hub: Hub) {
    thread::spawn(move || {
        let stamp = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64()
                + 2208988800.
        };
        let check = || -> Option<f64> {
            let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
            socket.connect("pool.ntp.org:123").ok()?;
            socket.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
            let mut p = [0u8; 48];
            p[0] = 0x23;
            let t = stamp();
            let nonce = ((t * 4294967296.) as u64).to_be_bytes();
            p[40..].copy_from_slice(&nonce);
            socket.send(&p).ok()?;
            if socket.recv(&mut p).ok()? != 48
                || p[24..32] != nonce
                || p[0] & 7 != 4
                || p[0] >> 6 == 3
                || !(1..16).contains(&p[1])
            {
                return None;
            }
            let end = stamp();
            let time =
                |x: usize| u64::from_be_bytes(p[x..x + 8].try_into().unwrap()) as f64 / 4294967296.;
            Some(((time(32) - t) + (time(40) - end)) * 500.)
        };
        let result = check().map_or("NTP unavailable".into(), |ms| {
            format!(
                "{ms:+.0} ms UTC offset{}",
                if ms.abs() > 500. {
                    " · Check system clock"
                } else {
                    ""
                }
            )
        });
        hub.status(format!("clock|{result}"));
    });
}
#[test]
fn messages() {
    let b = decode(
        "FT8|MSG|7075500|-15|0.3|CQ HA0DU KN07|1700000025000|0",
        7042000,
        false,
    )
    .unwrap();
    assert_eq!(&b[..4], &0xadbccbdau32.to_be_bytes());
    assert!(b.windows(4).any(|s| s == 1500u32.to_be_bytes()));
    assert_eq!(
        decode(
            "WSPR|MSG|7040064|-22|0.1|K2GP BL11 30|1700000040000|2",
            7042000,
            true
        )
        .unwrap()
        .last(),
        Some(&1)
    );
}
