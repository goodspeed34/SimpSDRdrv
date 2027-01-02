// Only explicit, validated settings are restored. Never resume recording automatically.
use crate::{Action, Settings, parse};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::Mutex,
};
static WRITE: Mutex<()> = Mutex::new(());
pub fn directory() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or(home);
    #[cfg(target_os = "macos")]
    let base = home.join("Library/Application Support");
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    base.join("SimpSDRdrv")
}
pub fn read(key: &str) -> String {
    fs::read_to_string(directory().join(key)).unwrap_or_default()
}
pub fn save(key: &str, value: &str) -> io::Result<()> {
    let _guard = WRITE.lock().unwrap();
    let dir = directory();
    fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{key}.tmp"));
    fs::write(&tmp, value)?;
    fs::rename(tmp, dir.join(key))
}
pub fn log(msg: &str) {
    let dir = directory();
    let path = dir.join("receiver.log");
    let _guard = WRITE.lock().unwrap();
    let _ = fs::create_dir_all(&dir);
    if path.metadata().is_ok_and(|m| m.len() > 512000) {
        let _ = fs::rename(&path, dir.join("receiver.previous.log"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {msg}", time::OffsetDateTime::now_utc());
    }
}
impl Settings {
    pub fn restore(&mut self) {
        for line in read("radio").lines() {
            match parse(line) {
                Some(Action::Tune(v)) => self.hz = v,
                Some(Action::Pad(v)) => self.pad = v,
                Some(Action::Filter(v)) => self.filter = v,
                Some(Action::Correction(v)) => self.tenth_ppm = v,
                Some(Action::Skim(v)) => self.skim = v,
                _ => {}
            }
        }
    }
    pub fn persist(&self) {
        let text = format!(
            "tune/{}\npad/{}\nfilter/{}\nppm/{}\nskim/{}",
            self.hz, self.pad, self.filter, self.tenth_ppm, self.skim as u8
        );
        if read("radio") != text
            && let Err(e) = save("radio", &text)
        {
            eprintln!("Saving settings: {e}");
        }
    }
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Options {
    pub iq: bool,
    pub bypass_profile: bool,
    pub rig: u16,
    pub udp: u16,
    pub reference: u32,
    pub schedule: Vec<(u16, u32)>,
}
impl Options {
    pub fn parse(text: &str) -> Option<Self> {
        let fields = text.split('/').collect::<Vec<_>>();
        let [iq, rig, udp, reference, times, profile @ ..] = fields.as_slice() else {
            return None;
        };
        let port = |s: &str| s.parse::<u16>().ok().filter(|p| *p == 0 || *p >= 1024);
        let mut schedule = Vec::new();
        for pair in times.split(',').filter(|s| !s.is_empty()) {
            let (m, b) = pair.split_once(':')?;
            let minute = m.parse::<u16>().ok()?;
            let band = b.parse::<u32>().ok()?;
            if minute >= 1440
                || ![40, 20, 15, 10].contains(&band)
                || schedule.iter().any(|(k, _)| *k == minute)
            {
                return None;
            }
            schedule.push((minute, band));
        }
        let reference = reference.parse().ok()?;
        if reference != 0 && !(4762000..=90000000).contains(&reference) {
            return None;
        }
        Some(Self {
            bypass_profile: match profile {
                [] | ["1"] => false,
                ["0"] => true,
                _ => return None,
            },
            iq: match *iq {
                "0" => false,
                "1" => true,
                _ => return None,
            },
            rig: port(rig)?,
            udp: port(udp)?,
            reference,
            schedule,
        })
    }
    pub fn event(&self) -> String {
        let schedule = self
            .schedule
            .iter()
            .map(|(m, b)| format!("{m}:{b}"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "options|{}|{}|{}|{}|{schedule}|{}",
            self.iq as u8, self.rig, self.udp, self.reference, !self.bypass_profile as u8
        )
    }
}
#[cfg(test)]
#[test]
fn validation() {
    assert_eq!(Options::default().event(), "options|0|0|0|0||1");
    assert_eq!(Options::parse("0/0/0/0/"), Some(Options::default()));
    assert_eq!(
        Options::parse("1/0/0/0//0").unwrap().event(),
        "options|1|0|0|0||0"
    );
    assert!(Options::parse("0/0/0/0//2").is_none());
    assert!(Options::parse("1/4532/2237/0/10:40,60:20").is_some());
    for v in [
        "1/53/2237/0/",
        "0/0/0/0/1440:10",
        "1/0/0/0/10:15,10:20",
        "x/0/0/0/",
    ] {
        assert!(Options::parse(v).is_none())
    }
}
