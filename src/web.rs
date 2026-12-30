use super::{Action, parse};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    sync::{Arc, Mutex, mpsc::SyncSender},
    thread,
    time::Duration,
};
#[derive(Default)]
pub struct Data {
    state: String,
    spy: String,
    pll: String,
    clients: Vec<SyncSender<String>>,
}
#[derive(Clone)]
pub struct Hub(pub Arc<Mutex<Data>>);
impl Hub {
    pub fn pll(&self, status: &str) {
        let mut d = self.0.lock().unwrap();
        if status != d.pll {
            d.pll = status.to_owned();
            d.clients
                .retain(|c| c.try_send(format!("pll|{status}")).is_ok());
        }
    }
    pub fn spy(&self, s: String) {
        let mut d = self.0.lock().unwrap();
        if d.spy != s {
            d.spy = s.clone();
            d.clients.retain(|c| c.try_send(s.clone()).is_ok());
        }
    }
    pub fn state(&self, s: String) {
        let mut d = self.0.lock().unwrap();
        if s != d.state {
            d.state = s.clone();
            d.clients.retain(|c| c.try_send(s.clone()).is_ok());
        }
    }
    pub fn send(&self, s: String) {
        self.0
            .lock()
            .unwrap()
            .clients
            .retain(|c| c.try_send(s.clone()).is_ok());
    }
}
fn route(headers: &str, host: &str, tx: &SyncSender<Action>) -> u16 {
    let mut lines = headers.lines();
    let Some(first) = lines.next() else {
        return 400;
    };
    let field = |key: &str| {
        lines
            .clone()
            .filter_map(|x| x.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.trim())
    };
    if field("Host") != Some(host) {
        return 403;
    }
    match first {
        "GET / HTTP/1.1" => 200,
        "GET /events HTTP/1.1" => 201,
        _ => {
            if field("Origin") != Some(&format!("http://{host}")) || field("X-SimpSDR") != Some("1")
            {
                return 403;
            }
            let Some(cmd) = first
                .strip_prefix("POST /")
                .and_then(|x| x.strip_suffix(" HTTP/1.1"))
                .and_then(parse)
            else {
                return 400;
            };
            if tx.try_send(cmd).is_ok() { 204 } else { 503 }
        }
    }
}
fn handle(
    stream: impl Read + Write,
    host: &str,
    hub: Hub,
    tx: SyncSender<Action>,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream.take(8192));
    let mut headers = String::new();
    loop {
        let n = reader.read_line(&mut headers)?;
        if n == 0 {
            return Ok(());
        }
        if headers.ends_with("\r\n\r\n") {
            break;
        }
    }
    let mut out = reader.into_inner().into_inner();
    let ok = "HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\n";
    match route(&headers, host, &tx) {
        200 => write!(
            out,
            "{ok}Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\n\r\n{}",
            include_str!("index.html")
        ),
        201 => {
            let (sender, rx) = std::sync::mpsc::sync_channel(128);
            {
                let mut d = hub.0.lock().unwrap();
                sender.send(d.state.clone()).unwrap();
                if !d.spy.is_empty() {
                    sender.send(d.spy.clone()).unwrap();
                }
                sender.send(format!("pll|{}", d.pll)).unwrap();
                d.clients.push(sender);
            }
            write!(out, "{ok}Content-Type: text/event-stream\r\n\r\n")?;
            loop {
                match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(s) => writeln!(out, "data: {}\n", s.replace(['\r', '\n'], " "))?,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => writeln!(out, ": ping\n")?,
                    Err(_) => return Ok(()),
                }
                out.flush()?;
            }
        }
        n => write!(out, "HTTP/1.1 {n} Response\r\nConnection: close\r\n\r\n"),
    }
}
pub fn serve(hub: Hub, tx: SyncSender<Action>) -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let host = listener.local_addr()?.to_string();
    let url = format!("http://{host}/");
    println!("SimpSDR V7   {url}");
    let server = thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let hub = hub.clone();
            let tx = tx.clone();
            let host = host.clone();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
            thread::spawn(move || {
                let _ = handle(&mut stream, &host, hub, tx);
            });
        }
    });
    if !std::env::args().any(|s| s == "--headless") {
        if !std::env::args().any(|s| s == "--browser") {
            let python = if cfg!(windows) { "python" } else { "python3" };
            if Command::new(python)
                .args(["-c", include_str!("window.py"), &url])
                .status()
                .is_ok_and(|s| s.success())
            {
                return Ok(());
            }
        }
        #[cfg(target_os = "linux")]
        let _ = Command::new("xdg-open").arg(&url).spawn();
        #[cfg(target_os = "macos")]
        let _ = Command::new("open").arg(&url).spawn();
        #[cfg(windows)]
        let _ = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &url])
            .spawn();
    }
    let _ = server.join();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http() {
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let req = "POST /filter/40 HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\nX-SimpSDR: 1\r\n\r\n";
        assert_eq!(route(req, "localhost", &tx), 204);
        assert_eq!(rx.recv().unwrap(), Action::Filter(40));
        assert_eq!(
            route(
                &req.replace("http://localhost", "http://elsewhere"),
                "localhost",
                &tx
            ),
            403
        );
        assert_eq!(
            route("GET /events HTTP/1.1\r\nHost: localhost", "localhost", &tx),
            201
        );
    }
}
