use std::{
    collections::VecDeque,
    io::{ErrorKind, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

enum Telnet {
    Data,
    Escape,
    Option(u8),
    Sub,
    SubEscape,
}
pub(super) struct Client {
    socket: TcpStream,
    state: Telnet,
    input: Vec<u8>,
    output: VecDeque<u8>,
    login: Instant,
    pub active: bool,
    pub live: bool,
    closing: bool,
    pub name: String,
    pub filter: String,
    pub aggregator: bool,
    pub rules: super::Rules,
    pub limits: (u32, u32),
}
impl Client {
    pub fn new(socket: TcpStream) -> Self {
        Self {
            socket,
            state: Telnet::Data,
            input: vec![],
            output: VecDeque::from(
                b"Welcome to SimpSDRdrv DX Cluster\r\nPlease enter your callsign: ".to_vec(),
            ),
            login: Instant::now(),
            active: false,
            live: true,
            closing: false,
            name: String::new(),
            filter: String::new(),
            aggregator: false,
            limits: (0, 0),
            rules: super::Rules::default(),
        }
    }
    pub fn aggregator(socket: TcpStream, call: &str, grid: &str) -> Self {
        let mut c = Self::new(socket);
        c.aggregator = true;
        c.filter = "CW".into();
        c.output.clear();
        c.queue(&format!("Welcome to the SimpSDRdrv Telnet cluster port!\r\nSimpSDRdrv is operated by {call} ({grid})\r\nPlease enter your callsign: "));
        c
    }
    pub fn accepts(&self, text: &str) -> bool {
        self.filter.is_empty()
            || text
                .get(39..)
                .is_some_and(|s| s.trim_start().starts_with(&format!("{} ", self.filter)))
    }
    pub fn queue(&mut self, line: &str) {
        self.output.extend(line.as_bytes());
    }
    fn command(&mut self, history: &VecDeque<String>) {
        let cmd = String::from_utf8_lossy(&self.input)
            .trim()
            .to_ascii_uppercase();
        self.input.clear();
        if cmd.is_empty() {
            return;
        }
        if !self.active {
            if cmd.len() > 20
                || !cmd
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/-".contains(&b))
            {
                self.queue("Please enter your callsign: ");
                return;
            }
            self.active = true;
            self.name = cmd.clone();
            self.queue(&format!(
                "\r\n{cmd} de SimpSDRdrv  DX spots enabled. Type HELP for commands.\r\n"
            ));
        } else {
            let mut parts = cmd.split_whitespace();
            match parts.next().unwrap() {
                "BYE" | "QUIT" | "EXIT" => {
                    self.closing = true;
                    self.queue("73\r\n");
                    return;
                }
                "SKIMMER/SETT"=>{
                    let (lo,hi)=self.limits;
                    self.queue(&format!("SETT: {} {}{:.1}-{:.1}\r\n",self.rules.name(),if self.rules.cq_only{"CQ "}else{""},lo as f64/1000.,hi as f64/1000.));
                }
                "SET/FILTER" if !self.aggregator=>{
                    match parts.next(){
                        Some(mode @ ("CW" | "FT8" | "FT4" | "WSPR")) => {
                            self.filter = mode.into();
                            self.queue("Mode filter set.\r\n");
                        }
                        _=>self.queue("Use SET/FILTER CW, FT8, FT4 or WSPR.\r\n"),
                    }
                }
                "CLEAR/FILTER" if !self.aggregator=>{self.filter.clear();self.queue("All modes enabled.\r\n");}
                "SET/DX" => {
                    self.live = true;
                    self.queue("DX spots enabled.\r\n");
                }
                "SET/NODX" | "UNSET/DX" => {
                    self.live = false;
                    self.queue("DX spots disabled.\r\n");
                }
                "SH/DX" | "SHOW/DX" if !self.aggregator => {
                    let count = parts.next().unwrap_or("50").parse::<usize>().unwrap_or(0);
                    if count == 0 || parts.next().is_some() {
                        self.queue("Usage: SH/DX [count]\r\n");
                    } else {
                        let mut left=count;
                        for line in history.iter().rev(){
                            if self.accepts(line){self.queue(line);left-=1;if left==0{break}}
                        }
                    }
                }
                _ => self.queue("Read only. Commands: SH/DX [count], SET/DX, SET/NODX, SET/FILTER mode, CLEAR/FILTER, SKIMMER/SETT, BYE\r\n"),
            }
        }
        self.queue("SimpSDRdrv >\r\n");
    }
    fn byte(&mut self, b: u8, history: &VecDeque<String>) {
        use Telnet::*;
        self.state = match (&self.state, b) {
            (Data, 255) => Escape,
            (Escape, 250) => Sub,
            (Escape, 251..=254) => Option(b),
            (Option(cmd), _) => {
                if matches!(cmd, 251 | 253) {
                    self.output
                        .extend([255, if *cmd == 251 { 254 } else { 252 }, b]);
                }
                Data
            }
            (Sub, 255) => SubEscape,
            (SubEscape, 240) => Data,
            (Sub | SubEscape, _) => Sub,
            (Data, 10 | 13) => {
                self.command(history);
                Data
            }
            (Data, 8 | 127) => {
                self.input.pop();
                Data
            }
            (Data, 32..=126) => {
                self.input.push(b);
                Data
            }
            _ => Data,
        };
    }
    pub fn pump(&mut self, history: &VecDeque<String>) -> bool {
        if !self.active && self.login.elapsed() > Duration::from_secs(60) {
            return false;
        }
        if !self.closing {
            let mut buf = [0; 1024];
            match self.socket.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => {
                    for &b in &buf[..n] {
                        self.byte(b, history);
                        if self.input.len() > 256 || self.output.len() > 128 * 1024 {
                            return false;
                        }
                        if self.closing {
                            break;
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                _ => return false,
            }
        }
        if self.output.len() > 128 * 1024 {
            return false;
        }
        if !self.output.is_empty() {
            match self.socket.write(self.output.as_slices().0) {
                Ok(0) => return false,
                Ok(n) => {
                    self.output.drain(..n);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                _ => return false,
            }
        }
        !self.closing || !self.output.is_empty()
    }
}
