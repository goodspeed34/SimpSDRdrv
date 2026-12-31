// One receiver per user, irrespective of executable path or HTTP port.
// The OS releases this lock even if the driver crashes. Never unlink the
// file on exit: a concurrent starter may already have opened the same inode.
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::PathBuf,
};

fn directory() -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    // A headless service and desktop login can have different runtime
    // environments. Use the account's home for both when available.
    let root = std::env::home_dir()
        .map(|home| home.join(".cache"))
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from));
    #[cfg(target_os = "macos")]
    let root = std::env::home_dir().map(|home| home.join("Library/Caches"));
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(std::env::home_dir);
    let dir = root
        .ok_or_else(|| io::Error::other("No user directory for SimpSDRdrv"))?
        .join("SimpSDRdrv");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub struct Instance(File);

impl Instance {
    pub fn acquire(headless: bool) -> io::Result<Self> {
        let mut file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory()?.join("receiver.lock"))?;
        match file.try_lock() {
            Ok(()) => {
                file.set_len(0)?;
                Ok(Self(file))
            }
            Err(TryLockError::Error(err)) => Err(err),
            Err(TryLockError::WouldBlock) => {
                // Advisory locks allow the second launch to read the URL.
                // Mandatory locks and launches during startup may not.
                let mut buf = [0; 5];
                let port = file
                    .read(&mut buf)
                    .ok()
                    .and_then(|n| std::str::from_utf8(&buf[..n]).ok())
                    .and_then(|s| s.parse::<u16>().ok())
                    .filter(|p| *p != 0);
                let mut message = String::from("SimpSDRdrv is already running.");
                if !headless {
                    message.push_str(
                        "\nChoose Show receiver from the tray menu to reopen the window.",
                    );
                }
                message.push_str("\nQuit the first instance before starting another.");
                if let Some(port) = port {
                    message.push_str(&format!("\n\nExisting receiver: http://127.0.0.1:{port}/"));
                }
                eprintln!("{message}");
                if !headless {
                    crate::desktop::warn_duplicate(&message);
                }
                std::process::exit(1)
            }
        }
    }
    pub fn publish(&mut self, port: u16) -> io::Result<()> {
        write!(self.0, "{port}")
    }
}
