// Interleaved IQ, float32 WAV or 24-bit FLAC. A bounded queue isolates
// writes from capture. Checkpoint WAV lengths once a second for abrupt exits.
use crate::Hub;
use std::{
    fs::{self, File},
    io::{self, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::mpsc::{SyncSender, sync_channel},
    thread,
};
fn header(rate: u32, bytes: u32) -> Vec<u8> {
    let mut h = b"RIFF".to_vec();
    h.extend((36 + bytes).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(3u16.to_le_bytes());
    h.extend(2u16.to_le_bytes());
    h.extend(rate.to_le_bytes());
    h.extend((rate * 8).to_le_bytes());
    h.extend(8u16.to_le_bytes());
    h.extend(32u16.to_le_bytes());
    h.extend(b"data");
    h.extend(bytes.to_le_bytes());
    h
}
pub fn folder() -> PathBuf {
    std::env::var_os("SIMPSDR_RECORDINGS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::home_dir()
                .unwrap_or_default()
                .join("SimpSDRdrv")
                .join("Recordings")
        })
}
enum Writer {
    Wav(File),
    Flac(crate::flac::Encoder),
}
impl Writer {
    fn finish(&mut self, rate: u32, bytes: u32) -> io::Result<()> {
        match self {
            Self::Wav(f) => {
                f.rewind()?;
                f.write_all(&header(rate, bytes))?;
                f.sync_data()
            }
            Self::Flac(e) => e.finish(),
        }
    }
}
fn open(hz: u32, rate: u32, flac: bool) -> io::Result<(Writer, String)> {
    let dir = folder();
    fs::create_dir_all(&dir)?;
    let now = time::OffsetDateTime::now_utc();
    let name = format!(
        "IQ_{}_{:02}_{:02}_{:02}{:02}{:02}_{:09}Z_{}Hz.{}",
        now.year(),
        now.month() as u8,
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
        now.nanosecond(),
        hz,
        if flac { "flac" } else { "wav" }
    );
    let mut f = File::create_new(dir.join(&name))?;
    if flac {
        return Ok((Writer::Flac(crate::flac::Encoder::new(f, rate)?), name));
    }
    f.write_all(&header(rate, 0))?;
    Ok((Writer::Wav(f), name))
}
pub struct Recorder(SyncSender<Vec<f32>>, thread::JoinHandle<()>);
impl Recorder {
    pub fn start(hub: Hub, hz: u32, rate: u32, flac: bool) -> Self {
        let (tx, rx) = sync_channel::<Vec<f32>>(150);
        let task = thread::spawn(move || {
            let run = || -> io::Result<()> {
                let (mut f, mut name) = open(hz, rate, flac)?;
                let mut bytes = 0u32;
                let mut data = Vec::new();
                for iq in rx {
                    if bytes > 2_000_000_000 {
                        f.finish(rate, bytes)?;
                        (f, name) = open(hz, rate, flac)?;
                        bytes = 0;
                    }
                    let update = bytes == 0;
                    bytes += iq.len() as u32 * 4;
                    let update = update || bytes.is_multiple_of(rate * 8);
                    match &mut f {
                        Writer::Wav(file) => {
                            data.clear();
                            data.extend(iq.iter().flat_map(|v| v.to_le_bytes()));
                            file.write_all(&data)?;
                            if update {
                                file.rewind()?;
                                file.write_all(&header(rate, bytes))?;
                                file.seek(SeekFrom::End(0))?;
                            }
                        }
                        Writer::Flac(e) => e.push(&iq)?,
                    }
                    if update {
                        hub.status(format!("record|1|{name}|{}", bytes / (rate * 8)));
                    }
                }
                f.finish(rate, bytes)?;
                hub.status(format!("record|0|Saved {name}|{}", bytes / (rate * 8)));
                Ok(())
            };
            if let Err(e) = run() {
                hub.status(format!("record|0|Recording failed: {e}|0"));
            }
        });
        Self(tx, task)
    }
    pub fn push(&self, iq: &[f32]) -> bool {
        self.0.try_send(iq.to_vec()).is_ok()
    }
    pub fn finish(self) {
        drop(self.0);
        let _ = self.1.join();
    }
}
#[test]
fn wav_header() {
    let h = header(96000, 768000);
    assert_eq!(h.len(), 44);
    assert_eq!(&h[40..], &768000u32.to_le_bytes());
}
