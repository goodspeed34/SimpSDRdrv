// Some PortAudio backends spin inside Pa_ReadStream after a USB unplug.
// Isolate the blocking driver in this executable so it can be stopped without
// racing a close against a read, or leaving a hung thread on every reconnect.
use crate::device::{InputStream, Result};
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::Duration,
};

const START_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TIMEOUT: Duration = Duration::from_millis(750);
const LOST: &str = "V7 audio disconnected. Scanning for the receiver…";
const WAIT: &str = "Waiting for V7 stereo audio. Check microphone access and close other SDR apps.";

pub fn dispatch() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--capture-v7") {
        return;
    }
    let rate = match args.next().as_deref() {
        Some("96000") => 96000,
        Some("48000") => 48000,
        _ => std::process::exit(2),
    };
    // The parent keeps the control pipe open. EOF also terminates this process
    // when the parent exits while the host audio backend is stuck.
    thread::spawn(|| {
        let _ = std::io::stdin().read_exact(&mut [0]);
        std::process::exit(0);
    });
    if let Err(msg) = capture(rate) {
        eprintln!("{msg}");
        std::process::exit(1);
    }
}
fn capture(rate: u32) -> Result<()> {
    let input = InputStream::open(rate)?;
    let mut samples = vec![0f32; rate as usize / 50];
    let mut bytes = vec![0u8; samples.len() * 4];
    let mut pipe = std::io::stdout().lock();
    loop {
        let overflow = input.read(&mut samples)?;
        pipe.write_all(&[overflow as u8]).map_err(|_| LOST)?;
        for (out, value) in bytes.chunks_exact_mut(4).zip(&samples) {
            out.copy_from_slice(&value.to_ne_bytes());
        }
        if pipe.write_all(&bytes).and_then(|_| pipe.flush()).is_err() {
            return Ok(());
        }
    }
}

pub struct Audio {
    child: Child,
    blocks: Receiver<Vec<u8>>,
    first: bool,
}
impl Audio {
    pub fn open(rate: u32) -> Result<Self> {
        let mut cmd = Command::new(std::env::current_exe().map_err(|_| WAIT)?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .args(["--capture-v7", &rate.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| WAIT)?;
        let mut pipe = child.stdout.take().unwrap();
        // Keep the capture pipe draining during short USB status requests.
        let (tx, blocks) = mpsc::sync_channel(10);
        thread::spawn(move || {
            loop {
                let mut block = vec![0u8; rate as usize / 50 * 4 + 1];
                if pipe.read_exact(&mut block).is_err() || tx.send(block).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            blocks,
            first: true,
        })
    }
    pub fn read(&mut self, iq: &mut [f32]) -> Result<bool> {
        let timeout = if self.first {
            START_TIMEOUT
        } else {
            READ_TIMEOUT
        };
        let block = self.blocks.recv_timeout(timeout).map_err(|err| match err {
            _ if self.first => WAIT,
            RecvTimeoutError::Timeout => "V7 audio stalled. Reconnecting…",
            RecvTimeoutError::Disconnected => LOST,
        })?;
        self.first = false;
        for (sample, b) in iq.iter_mut().zip(block[1..].chunks_exact(4)) {
            *sample = f32::from_ne_bytes(b.try_into().unwrap());
        }
        Ok(block[0] != 0)
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
