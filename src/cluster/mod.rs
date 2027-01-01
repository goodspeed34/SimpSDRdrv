// A single bounded event queue isolates all Telnet work from audio capture.
mod client;
pub mod report;
mod spots;
use crate::validation::Rules;
use crate::web::Hub;
use client::Client;
use std::{
    collections::VecDeque,
    net::TcpListener,
    sync::mpsc::{self, SyncSender},
    thread,
    time::{Duration, Instant},
};

pub enum Event {
    Decode(String),
    Validation(Rules),
    History(SyncSender<String>),
    Limits(u32, u32),
    Aggregator(String),
    Disconnect(String),
    Reset,
    Clear,
    Configure(Config),
    Report(report::Config),
}
#[derive(Clone)]
pub struct Config {
    enabled: bool,
    lan: bool,
    port: u16,
    identity: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            lan: false,
            port: 7300,
            identity: "SIMPSDR".into(),
        }
    }
}
impl Config {
    pub fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split('/');
        let enabled = match fields.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let lan = match fields.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let port = fields.next()?.parse::<u16>().ok()?;
        let identity = fields.next()?.to_ascii_uppercase();
        if fields.next().is_some()
            || port < 1024
            || identity.len() > 9
            || identity.is_empty()
            || !identity.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return None;
        }
        Some(Self {
            enabled,
            lan,
            port,
            identity,
        })
    }
}
#[derive(Default)]
struct Server {
    config: Config,
    listener: Option<TcpListener>,
    clients: Vec<Client>,
    limits: (u32, u32),
    aggregator: Option<TcpListener>,
    rbn_call: String,
    rbn_grid: String,
    rbn_error: String,
    history: VecDeque<String>,
    rules: Rules,
    reporting: report::Reporting,
    recent: VecDeque<(Instant, String, u32, bool)>,
    total: u64,
    last: String,
    error: String,
}
impl Server {
    fn configure(&mut self, next: Config) {
        self.error.clear();
        if !next.enabled {
            self.listener = None;
            self.clients.retain(|c| c.aggregator);
        } else if self.listener.is_none()
            || next.port != self.config.port
            || next.lan != self.config.lan
        {
            let addr = if next.lan { "0.0.0.0" } else { "127.0.0.1" };
            // Changing between loopback and all interfaces on the same port
            // requires releasing the old binding before opening the new one.
            if next.port == self.config.port {
                self.listener = None;
            }
            match TcpListener::bind((addr, next.port)).and_then(|s| {
                s.set_nonblocking(true)?;
                Ok(s)
            }) {
                Ok(listener) => self.listener = Some(listener),
                Err(_) => {
                    self.error = format!(
                        "Cannot listen on {addr}:{}. Choose another port.",
                        next.port
                    );
                    if self.listener.is_some() {
                        return;
                    }
                }
            }
            self.clients.retain(|c| c.aggregator);
        }
        if self.config.identity != next.identity {
            self.recent.clear()
        }
        self.config = next;
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Validation(rules) => {
                if self.rules.cq_only != rules.cq_only {
                    self.recent.clear()
                }
                self.rules = rules
            }
            Event::Limits(lo, hi) => {
                self.limits = (lo, hi);
            }
            Event::Disconnect(name) => self.clients.retain(|c| c.name != name),
            Event::Aggregator(identity) => {
                self.clients.retain(|c| !c.aggregator);
                self.aggregator = None;
                self.rbn_error.clear();
                self.rbn_call.clear();
                self.rbn_grid.clear();
                if let Some((call, grid)) = identity.split_once(' ')
                    && spots::valid_call(call)
                    && spots::grid(grid)
                {
                    if self.reporting.demo {
                        self.rbn_error = "Unavailable in demo mode".into();
                    } else if let Ok(s) = TcpListener::bind(("127.0.0.1", 7301)).and_then(|s| {
                        s.set_nonblocking(true)?;
                        Ok(s)
                    }) {
                        self.aggregator = Some(s);
                        self.rbn_call = call.into();
                        self.rbn_grid = grid.into();
                    } else {
                        self.rbn_error = "Port 7301 unavailable".into();
                    }
                }
            }
            Event::History(tx) => {
                let _ = tx.try_send(self.history.iter().rev().cloned().collect());
            }
            Event::Configure(config) => self.configure(config),
            Event::Report(settings) => self.reporting.configure(settings),
            Event::Reset => {
                self.limits = (0, 0);
                self.reporting.reset();
            }
            Event::Clear => {
                self.reporting.reset();
                self.history.clear();
                self.recent.clear();
                self.total = 0;
                self.last.clear();
            }
            Event::Decode(line) => {
                for spot in spots::decode(&line) {
                    if spot.hz == 0 {
                        continue;
                    }
                    self.reporting.submit(&spot);
                    if line.starts_with("CW|") {
                        // A repeated call may drift slightly between Vail tracks.
                        let cq = spot.role == "CQ";
                        if self.rules.cq_only && !cq {
                            continue;
                        }
                        let now = Instant::now();
                        while self
                            .recent
                            .front()
                            .is_some_and(|r| now.duration_since(r.0) >= Duration::from_secs(300))
                        {
                            self.recent.pop_front();
                        }
                        if self.recent.iter().any(|r| {
                            r.1 == spot.call && r.2.abs_diff(spot.hz) <= 100 && (r.3 || !cq)
                        }) {
                            continue;
                        }
                        self.recent.push_back((now, spot.call.clone(), spot.hz, cq));
                    }
                    let text = spot.format(&self.config.identity);
                    self.last = text.trim_end().to_owned();
                    self.total += 1;
                    for client in &mut self.clients {
                        if client.active && client.live && client.accepts(&text) {
                            if client.aggregator {
                                client.queue(&spot.format(&self.rbn_call));
                            } else {
                                client.queue(&text);
                            }
                        }
                    }
                    if self.history.len() == 500 {
                        self.history.pop_front();
                    }
                    self.history.push_back(text);
                }
            }
        }
    }
    fn pump(&mut self) {
        if let Some(s) = &self.listener
            && let Ok((socket, _)) = s.accept()
            && self.clients.len() < 16
            && socket.set_nonblocking(true).is_ok()
        {
            self.clients.push(Client::new(socket));
        }
        if let Some(s) = &self.aggregator
            && let Ok((socket, _)) = s.accept()
            && self.clients.len() < 16
            && socket.set_nonblocking(true).is_ok()
        {
            self.clients
                .push(Client::aggregator(socket, &self.rbn_call, &self.rbn_grid));
        }
        self.clients.retain_mut(|c| {
            c.limits = self.limits;
            c.rules = self.rules;
            c.pump(&self.history)
        });
    }
    fn status(&self) -> String {
        format!(
            "cluster|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.listener.is_some() as u8,
            self.config.lan as u8,
            self.config.port,
            self.config.identity,
            self.clients.iter().filter(|c| c.active).count(),
            self.total,
            self.error,
            self.last,
            self.rbn_call,
            self.rbn_grid,
            self.rbn_error,
            self.clients
                .iter()
                .filter(|c| c.active)
                .map(|c| format!("{}{}", c.name, if c.aggregator { " (RBN)" } else { "" }))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

pub fn start(hub: &Hub, demo: bool) -> SyncSender<Event> {
    let (tx, rx) = mpsc::sync_channel(4096);
    let weak = std::sync::Arc::downgrade(&hub.0);
    thread::spawn(move || {
        let mut server = Server::default();
        server.reporting.demo = demo;
        server.configure(Config::default());
        let mut previous = String::new();
        let mut last_report = String::new();
        loop {
            server.pump();
            let status = server.status();
            if status != previous {
                let Some(hub) = weak.upgrade() else { break };
                Hub(hub).cluster_status(status.clone());
                previous = status;
            }
            let report = server.reporting.status();
            if report != last_report {
                let Some(hub) = weak.upgrade() else {
                    break;
                };
                Hub(hub).report_status(report.clone());
                last_report = report;
            }
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(event) => {
                    server.event(event);
                    for item in rx.try_iter().take(255) {
                        server.event(item);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpStream,
    };

    fn receive(reader: &mut BufReader<TcpStream>) -> String {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        line
    }

    fn pump_until_reply(server: &mut Server, client: &BufReader<TcpStream>) {
        let socket = client.get_ref();
        socket.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            server.pump();
            if socket.peek(&mut [0]).is_ok() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "no cluster reply");
            thread::sleep(Duration::from_millis(2));
        }
        socket.set_nonblocking(false).unwrap();
    }

    #[test]
    fn aggregator_limits_and_cw_filter() {
        let mut server = Server {
            aggregator: Some(TcpListener::bind("127.0.0.1:0").unwrap()),
            rbn_call: "N0ABC".into(),
            rbn_grid: "FN42".into(),
            ..Default::default()
        };
        let s = server.aggregator.as_ref().unwrap();
        s.set_nonblocking(true).unwrap();
        let socket = TcpStream::connect(s.local_addr().unwrap()).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut client = BufReader::new(socket);
        server.event(Event::Limits(7000000, 7040000));
        server.pump();
        client
            .get_mut()
            .write_all(b"N0TEST\r\nSKIMMER/SETT\r\n")
            .unwrap();
        for _ in 0..5 {
            server.pump();
            thread::sleep(Duration::from_millis(10));
        }
        assert!(receive(&mut client).contains("SimpSDRdrv"));
        assert!(receive(&mut client).contains("N0ABC (FN42)"));
        for _ in 0..3 {
            receive(&mut client);
        }
        assert!(receive(&mut client).contains("vlNormal CQ 7000.0-7040.0"));
        receive(&mut client);
        server.event(Event::Decode(
            "FT8|MSG|7075197|-3|0|CQ F5RXL IN94|1700000010000|0".into(),
        ));
        server.event(Event::Decode(
            "CW|CALL|7|7005100|12|24|K1ABC:2:0:CQ:1".into(),
        ));
        server.pump();
        assert!(receive(&mut client).contains("K1ABC"));
        server.event(Event::Disconnect("N0TEST".into()));
        assert!(server.clients.is_empty());
    }
    #[test]
    fn cw_suppression_and_cq_upgrade() {
        let mut server = Server::default();
        let send = |s: &mut Server, hz, role: &str| {
            s.event(Event::Decode(format!(
                "CW|CALL|7|{hz}|12|24|K1ABC:2:0:{role}:1"
            )))
        };
        send(&mut server, 7005000, "DE");
        assert_eq!(server.total, 0);
        server.event(Event::Validation(Rules::parse("1/0/0/60").unwrap()));
        send(&mut server, 7005000, "DE");
        send(&mut server, 7005100, "DE");
        assert_eq!(server.total, 1);
        send(&mut server, 7005000, "CQ");
        send(&mut server, 7004900, "CQ");
        assert_eq!(server.total, 2);
        send(&mut server, 7005101, "CQ");
        assert_eq!(server.total, 3);
        for spot in &mut server.recent {
            spot.0 -= Duration::from_secs(300)
        }
        send(&mut server, 7005000, "CQ");
        assert_eq!(server.total, 4);
    }
    #[test]
    fn transmitters_and_fragments() {
        let mut server = Server::default();
        for line in [
            "CW|TEXT|7|7005100|12|24|CQ CQ DE K1",
            "CW|TEXT|8|7012100|15|20|W9",
            "CW|CALL|7|7005100|12|24|K1ABC:2:0:CQ:1",
            "CW|CALL|9|7005108|14|24|K1ABC:2:0:CQ:1",
            "CW|CALL|8|7012100|15|20|W9XYZ:2:0:CQ:1",
            "CW|END|8",
            "CW|END|7",
            "FT8|MSG|7075197|-3.1|0.8|CQ DX F5RXL IN94|1700000010000|0",
            "FT4|MSG|7048016|-5.3|0.3|K1ABC AD9DU R-12|1700000027500|0",
            "WSPR|MSG|7040064|-22|0.1|K2GP BL11 30|1700000040000|2",
            "FT4|MSG|7048016|-5.3|0.3|K1ABC <...> RR73|1700000027500|0",
            "FT8|MSG|7075000|5|0.0|CQ IN94 FN42|0|0",
        ] {
            server.event(Event::Decode(line.into()));
        }
        let calls: Vec<_> = server.history.iter().map(|s| s[26..38].trim()).collect();
        assert_eq!(calls, ["K1ABC", "W9XYZ", "F5RXL", "AD9DU", "K2GP"]);
        assert!(server.history[0].contains("CW 12 dB 24 WPM CQ"));
        assert!(server.history[2].ends_with("2213Z\r\n"));
        assert!(server.history[3].contains("7048.0  AD9DU"));
        assert!(server.history[4].contains("WSPR -22 dB"));
        server.event(Event::Clear);
        assert!(server.history.is_empty());
    }

    #[test]
    fn telnet_clients_and_history() {
        let mut server = Server::default();
        server.configure(Config {
            port: 0,
            ..Config::default()
        });
        let addr = server.listener.as_ref().unwrap().local_addr().unwrap();
        let mut clients = Vec::new();
        for name in ["N0CALL", "W1AW"] {
            let socket = TcpStream::connect(addr).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            socket.set_nodelay(true).unwrap();
            let mut client = BufReader::new(socket);
            pump_until_reply(&mut server, &client);
            let mut greeting = vec![];
            client.read_until(b':', &mut greeting).unwrap();
            assert!(greeting.ends_with(b"callsign:"));
            client.get_mut().write_all(&[255, 251, 1]).unwrap();
            write!(client.get_mut(), "{name}\r\n").unwrap();
            for _ in 0..4 {
                server.pump();
                thread::sleep(Duration::from_millis(5));
            }
            let mut ack = [0; 6];
            client.read_exact(&mut ack).unwrap();
            assert_eq!(ack, [32, 255, 254, 1, 13, 10]);
            assert!(receive(&mut client).starts_with(name));
            assert!(receive(&mut client).contains('>'));
            clients.push(client);
        }
        server.event(Event::Decode(
            "FT8|MSG|7075123|-3|0|CQ K1ABC FN42|1700000010000|0".into(),
        ));
        server.pump();
        for client in &mut clients {
            assert!(receive(client).starts_with("DX de SIMPSDR-#:  7075.1  K1ABC"));
        }
        clients[0].get_mut().write_all(b"SET/NODX\r\n").unwrap();
        pump_until_reply(&mut server, &clients[0]);
        assert!(receive(&mut clients[0]).contains("disabled"));
        receive(&mut clients[0]);
        server.event(Event::Decode(
            "WSPR|MSG|7040064|-22|0|K2GP BL11 30|1700000040000|2".into(),
        ));
        server.pump();
        assert!(receive(&mut clients[1]).contains("K2GP"));
        clients[0].get_mut().write_all(b"SH/DX 1\r\n").unwrap();
        pump_until_reply(&mut server, &clients[0]);
        assert!(receive(&mut clients[0]).contains("K2GP"));
        assert!(receive(&mut clients[0]).contains('>'));
        server.configure(Config {
            enabled: false,
            ..Config::default()
        });
        assert!(server.clients.is_empty());
        assert!(TcpStream::connect(addr).is_err());
    }
}
