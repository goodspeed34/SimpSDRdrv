use std::ffi::{CString, c_char, c_int};

unsafe extern "C" {
    fn simpsdr_cw(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_ft8(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_ft4(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_wspr(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_attach();
    fn simpsdr_window(argc: c_int, argv: *mut *mut c_char) -> c_int;
}

pub fn dispatch() {
    let mut args = std::env::args();
    let exe = args.next().unwrap();
    let entry = match args.next().as_deref() {
        Some("--decoder") => match args.next().as_deref() {
            Some("CW") => simpsdr_cw,
            Some("FT8") => simpsdr_ft8,
            Some("FT4") => simpsdr_ft4,
            Some("WSPR") => simpsdr_wspr,
            _ => std::process::exit(2),
        },
        Some("--morse-window") => {
            unsafe { simpsdr_attach() };
            simpsdr_window
        }
        Some(s) if s.starts_with("--profile-id=") => {
            args = std::env::args();
            args.next();
            simpsdr_window
        }
        _ => return,
    };
    let mut strings: Vec<_> = std::iter::once(exe)
        .chain(args)
        .map(|s| CString::new(s).unwrap().into_bytes_with_nul())
        .collect();
    let mut argv: Vec<_> = strings.iter_mut().map(|s| s.as_mut_ptr().cast()).collect();
    let argc = argv.len() as c_int;
    argv.push(std::ptr::null_mut());
    // C and wxWidgets may edit argv. Keep its backing buffers alive through return.
    std::process::exit(unsafe { entry(argc, argv.as_mut_ptr()) });
}

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc::{self, SyncSender},
    thread,
};

/// A slow or paused chart must never hold up the V7 audio reader.
#[derive(Default)]
pub struct MorseWindow {
    pipe: Option<SyncSender<Vec<u8>>>,
    activation: u32,
    reset: bool,
    tunes: Option<mpsc::Receiver<u32>>,
}
impl MorseWindow {
    pub fn open(&mut self, hub: crate::web::Hub) {
        self.activation = self.activation.wrapping_add(1);
        if self.pipe.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(30);
        self.reset = false;
        self.pipe = Some(tx);
        let (request, tunes) = mpsc::sync_channel(4);
        self.tunes = Some(tunes);
        thread::spawn(move || {
            let result = (|| -> std::io::Result<()> {
                let mut child = Command::new(std::env::current_exe()?)
                    .arg("--morse-window")
                    .stdout(Stdio::piped())
                    .stdin(Stdio::piped())
                    .spawn()?;
                let output = child.stdout.take().unwrap();
                thread::spawn(move || {
                    for line in BufReader::new(output).lines().map_while(Result::ok) {
                        if line.starts_with("CW|SPOT|") {
                            hub.cluster_event(crate::cluster::Event::Decode(line));
                            continue;
                        }
                        if let Some(crate::Action::Tune(hz)) =
                            line.strip_prefix("V7/").and_then(crate::parse)
                        {
                            let _ = request.try_send(hz);
                        }
                    }
                });
                let mut input = child.stdin.take().unwrap();
                for block in rx {
                    if input.write_all(&block).is_err() {
                        break;
                    }
                }
                drop(input);
                child.wait()?;
                Ok(())
            })();
            if let Err(e) = result {
                eprintln!("Morse Skimmer: {e}");
            }
        });
    }
    pub fn clear(&mut self) {
        if self.pipe.is_some() {
            self.reset = !self.reset;
        }
    }
    pub fn tune(&self) -> Option<u32> {
        self.tunes.as_ref()?.try_recv().ok()
    }
    pub fn feed(&mut self, hz: u32, rate: u32, pin: u32, remote: bool, iq: &[f32]) {
        let Some(tx) = &self.pipe else { return };
        // Fixed size local native-endian records at either V7 sample rate.
        let mut block = Vec::with_capacity(3856);
        for value in [
            hz,
            rate,
            pin,
            (self.activation & 0x3fff_ffff) | ((self.reset as u32) << 30) | ((remote as u32) << 31),
        ] {
            block.extend(value.to_ne_bytes());
        }
        for sample in iq {
            block.extend(((*sample * 32768.).round() as i16).to_ne_bytes());
        }
        block.resize(3856, 0);
        if let Err(mpsc::TrySendError::Disconnected(_)) = tx.try_send(block) {
            self.pipe = None;
        }
    }
}
