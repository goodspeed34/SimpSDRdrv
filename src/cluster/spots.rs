// Extract the transmitter, not the station being called. Vail can split
// a word anywhere between TEXT events, even in the middle of a callsign.
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn grid(s: &str) -> bool {
    matches!(
        s.as_bytes(),
        [b'A'..=b'R', b'A'..=b'R', b'0'..=b'9', b'0'..=b'9']
            | [
                b'A'..=b'R',
                b'A'..=b'R',
                b'0'..=b'9',
                b'0'..=b'9',
                b'A'..=b'X',
                b'A'..=b'X'
            ]
    )
}
pub(super) fn valid_call(call: &str) -> bool {
    if !(3..=12).contains(&call.len())
        || call
            .split('/')
            .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return false;
    }
    if matches!(
        call.as_bytes(),
        [
            b'A'..=b'R',
            b'A'..=b'R',
            b'0'..=b'9',
            b'0'..=b'9',
            b'A'..=b'X',
            b'A'..=b'X'
        ]
    ) {
        return false;
    }
    call.split('/').any(|part| {
        let Some(i) = part.rfind(|c: char| c.is_ascii_digit()) else {
            return false;
        };
        (1..=4).contains(&i)
            && part[..i].bytes().any(|b| b.is_ascii_alphabetic())
            && (1..=4).contains(&(part.len() - i - 1))
            && !matches!(part, "RR73" | "73" | "R73")
    })
}

#[derive(Debug, Clone)]
pub(super) struct Spot {
    pub call: String,
    pub hz: u32,
    pub comment: String,
    pub utc: u64,
    pub mode: &'static str,
    pub role: &'static str,
    pub locator: String,
    pub snr: i8,
    pub wspr: Option<(f32, i32, u8)>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Spot {
    pub fn format(&self, identity: &str) -> String {
        let header = format!("DX de {identity}-#:");
        let freq = format!("{:.1}", self.hz as f64 / 1000.);
        let width = (24usize.saturating_sub(header.len())).max(freq.len() + 1);
        // Legacy cluster clients use fixed columns and kHz to one decimal.
        format!(
            "{header}{freq:>width$}  {:<12} {:<30.30} {:02}{:02}Z\r\n",
            self.call,
            self.comment,
            self.utc / 3600 % 24,
            self.utc / 60 % 60
        )
    }
}
fn digital(fields: &[&str]) -> Option<Spot> {
    let [mode, "MSG", freq, snr, _, message, ref rest @ ..] = *fields else {
        return None;
    };
    let mode = match mode {
        "FT8" => "FT8",
        "FT4" => "FT4",
        "WSPR" => "WSPR",
        _ => return None,
    };
    let message = message.to_ascii_uppercase();
    let mut words = message.split_whitespace();
    let first = words.next()?;
    let call = match mode {
        "WSPR" => first,
        "FT8" | "FT4" => match first {
            "CQ" | "QRZ" | "DE" => words
                .take(2)
                .find(|w| valid_call(w.trim_matches(['<', '>'])))?,
            // A directed message is "destination sender report". A hashed
            // destination is fine, but an unresolved sender cannot be spotted.
            _ if valid_call(first.trim_matches(['<', '>'])) || first == "<...>" => words.next()?,
            _ => return None,
        },
        _ => return None,
    }
    .trim_matches(['<', '>']);
    if !valid_call(call) {
        return None;
    }
    let db = snr.parse::<f32>().ok()?;
    if !db.is_finite() {
        return None;
    }
    let info = message
        .split_whitespace()
        .skip(1)
        .filter(|w| w.trim_matches(['<', '>']) != call)
        .collect::<Vec<_>>()
        .join(" ");
    let role = match first {
        "CQ" | "QRZ" | "DE" => format!("{first} "),
        _ => String::new(),
    };
    let info = info.replace(|c: char| !c.is_ascii_graphic(), " ");
    let unit = if mode == "WSPR" { " dBm" } else { "" };
    let comment = format!("{mode} {db:.0} dB {role}{info}{unit}");
    let locator = message
        .split_whitespace()
        .skip_while(|s| s.trim_matches(['<', '>']) != call)
        .nth(1)
        .filter(|v| *v != "RR73" && grid(v))
        .unwrap_or("")
        .to_owned();
    let wspr = (|| {
        if mode != "WSPR" || rest.first()?.parse::<u64>().ok()? == 0 {
            return None;
        }
        let dt = fields[4].parse::<f32>().ok()?;
        let power = message.split_whitespace().nth(2)?.parse::<u8>().ok()?;
        if !dt.is_finite() || power > 60 {
            return None;
        }
        Some((dt, rest.get(1)?.parse().ok()?, power))
    })();
    Some(Spot {
        mode,
        role: "",
        snr: db.round() as i8,
        locator,
        wspr,
        call: call.into(),
        hz: freq.parse().ok()?,
        comment,
        utc: rest
            .first()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v > 0)
            .map(|v| v / 1000)
            .unwrap_or_else(now),
    })
}
#[derive(Default)]
struct Track {
    word: String,
    hz: u32,
    db: i32,
    wpm: u32,
    role: &'static str,
}
impl Track {
    fn finish(&mut self, spots: &mut Vec<Spot>) {
        let word = std::mem::take(&mut self.word);
        match word.as_str() {
            "CQ" | "TEST" | "QRZ" => self.role = "CQ",
            "DE" if self.role != "CQ" => self.role = "DE",
            _ if valid_call(&word) => {
                spots.push(cw(word, self.hz, self.db, self.wpm, self.role));
                self.role = "";
            }
            "K" | "BK" | "SK" | "73" => self.role = "",
            _ => {}
        }
    }
}
fn cw(call: String, hz: u32, db: i32, wpm: u32, role: &'static str) -> Spot {
    Spot {
        mode: "CW",
        role,
        snr: db.clamp(-128, 127) as i8,
        locator: String::new(),
        wspr: None,
        call,
        hz,
        comment: format!("CW {db} dB {wpm} WPM {role}"),
        utc: now(),
    }
}
#[derive(Default)]
pub(super) struct Extractor {
    tracks: HashMap<u32, Track>,
}
impl Extractor {
    pub fn decode(&mut self, line: &str) -> Vec<Spot> {
        let fields: Vec<_> = line.split('|').collect();
        let mut spots = Vec::new();
        match fields.as_slice() {
            ["CW", "TEXT", id, hz, db, wpm, text @ ..] => {
                let (Ok(id), Ok(hz), Ok(db), Ok(wpm)) =
                    (id.parse(), hz.parse(), db.parse(), wpm.parse())
                else {
                    return spots;
                };
                if self.tracks.len() >= 2048 && !self.tracks.contains_key(&id) {
                    self.tracks.clear();
                }
                let t = self.tracks.entry(id).or_default();
                if t.hz.abs_diff(hz) > 100 {
                    *t = Track::default();
                }
                (t.hz, t.db, t.wpm) = (hz, db, wpm);
                for c in text.join(" ").chars() {
                    if c.is_ascii_alphanumeric() || c == '/' {
                        if t.word.len() < 13 {
                            t.word.push(c.to_ascii_uppercase());
                        }
                    } else {
                        t.finish(&mut spots);
                    }
                }
            }
            ["CW", "END", id] => {
                if let Ok(id) = id.parse::<u32>()
                    && let Some(mut t) = self.tracks.remove(&id)
                {
                    t.finish(&mut spots);
                }
            }
            _ => spots.extend(digital(&fields)),
        }
        spots
    }
}
