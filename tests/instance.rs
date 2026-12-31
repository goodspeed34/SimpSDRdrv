// Exercise the actual startup path with a private account directory and no radio.
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
};
struct Driver(Child);
impl Drop for Driver {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[test]
fn duplicate_launch_and_crash_recovery() {
    let root = std::env::temp_dir().join(format!("simpsdr-instance-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let command = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_SimpSDRdrv"));
        c.env("HOME", &root)
            .env("LOCALAPPDATA", &root)
            .args(["--headless", "--demo"])
            .stdout(Stdio::piped());
        c
    };
    let start = || {
        let mut driver = Driver(command().spawn().unwrap());
        let mut status = String::new();
        BufReader::new(driver.0.stdout.take().unwrap())
            .read_line(&mut status)
            .unwrap();
        let url = status.split_whitespace().last().unwrap().to_owned();
        assert!(url.starts_with("http://127.0.0.1:"));
        (driver, url)
    };
    let (mut first, url) = start();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    for port in ["0", address.rsplit(':').next().unwrap()] {
        let output = command().args(["--port", port]).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let warning = String::from_utf8(output.stderr).unwrap();
        assert!(warning.contains("already running"), "{warning}");
        #[cfg(unix)]
        assert!(warning.contains(&url));
    }
    let mut stream = TcpStream::connect(address).unwrap();
    write!(stream, "GET / HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    let mut response = String::new();
    BufReader::new(stream).read_line(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(first.0.try_wait().unwrap().is_none());
    drop(first);
    let (restarted, _) = start();
    drop(restarted);
    std::fs::remove_dir_all(root).unwrap();
}
