// SpyServer 2.0, one local client. Never wait for network I/O on the audio thread.
use crate::web::Hub;
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};
const VERSION: u32 = 0x020006a4;
const MIN: u32 = 4_762_000;
const MAX: u32 = 90_000_000;
const ADDRESS: &str = "127.0.0.1:5555";

#[derive(Default)]
pub struct Server {
    listener: Option<TcpListener>,
    peer: Option<Peer>,
    client_control: bool,
}
impl Server {
    pub fn remote(&self) -> bool {
        self.client_control && self.peer.as_ref().is_some_and(|p| p.hello)
    }
    pub fn publish(&self, hub: &Hub, error: &str) {
        let state = match &self.peer {
            Some(p) if p.hello && p.enabled && p.iq => "Streaming",
            Some(p) if p.hello => "Connected",
            _ if self.listener.is_some() => "Listening",
            _ => "Stopped",
        };
        hub.spy(format!(
            "spy|{state}|{}|{ADDRESS}|{error}",
            self.client_control as u8
        ));
    }
    pub fn start(&mut self, enable: bool, hub: &Hub) {
        if !enable {
            self.peer = None;
            self.listener = None;
        } else if self.listener.is_none() {
            match TcpListener::bind(ADDRESS).and_then(|s| {
                s.set_nonblocking(true)?;
                Ok(s)
            }) {
                Ok(s) => self.listener = Some(s),
                Err(_) => {
                    return self.publish(
                        hub,
                        "Cannot open port 5555. Close the other server and try again.",
                    );
                }
            }
        }
        self.publish(hub, "");
    }
    pub fn control(&mut self, client: bool, hub: &Hub) {
        self.client_control = client;
        self.publish(hub, "");
    }
    pub fn pump(&mut self, hub: &Hub, hz: u32, rate: u32, iq: &[f32]) -> Option<u32> {
        let listener = self.listener.as_ref()?;
        if let Ok((s, _)) = listener.accept()
            && self.peer.is_none()
        {
            self.peer = Peer::new(s).ok();
        }
        let p = self.peer.as_mut()?;
        let before = (p.hello, p.enabled, p.iq);
        match p.step(hz, rate, iq, self.client_control) {
            Ok(tune) => {
                if before != (p.hello, p.enabled, p.iq) {
                    self.publish(hub, "");
                }
                tune
            }
            Err(_) => {
                self.peer = None;
                self.publish(hub, "");
                None
            }
        }
    }
}

struct Peer {
    socket: TcpStream,
    deadline: Instant,
    input: Vec<u8>,
    out: Vec<u8>,
    sent: usize,
    seq: u32,
    format: u32,
    hello: bool,
    enabled: bool,
    iq: bool,
    last: Option<(u32, bool)>,
}
fn word(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
impl Peer {
    fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            socket,
            deadline: Instant::now() + Duration::from_secs(5),
            input: vec![],
            out: Vec::with_capacity(8192),
            sent: 0,
            seq: 0,
            format: 4,
            hello: false,
            enabled: false,
            iq: true,
            last: None,
        })
    }
    fn header(&mut self, kind: u32, stream: u32, size: usize) {
        for v in [VERSION, kind, stream, self.seq, size as u32] {
            self.out.extend(v.to_le_bytes())
        }
        self.seq = self.seq.wrapping_add(1);
    }
    fn packet(&mut self, kind: u32, words: &[u32]) {
        self.header(kind, 0, words.len() * 4);
        for v in words {
            self.out.extend(v.to_le_bytes());
        }
    }
    fn sync(&mut self, hz: u32, client: bool) {
        self.packet(1, &[client as u32, 0, hz, hz, hz, MIN, MAX, MIN, MAX]);
        self.last = Some((hz, client));
    }
    fn samples(&mut self, iq: &[f32]) {
        self.header(99 + self.format, 1, iq.len() * self.format as usize);
        for &x in iq {
            match self.format {
                1 => self.out.push((128. + 128. * x) as u8),
                2 => self.out.extend(((x * 32768.) as i16).to_le_bytes()),
                3 => self
                    .out
                    .extend(&((x * 8388608.).clamp(-8388608., 8388607.) as i32).to_le_bytes()[..3]),
                _ => self.out.extend(x.to_le_bytes()),
            }
        }
    }
    fn step(&mut self, hz: u32, rate: u32, iq: &[f32], client: bool) -> io::Result<Option<u32>> {
        if !self.hello && Instant::now() > self.deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        let mut buf = [0; 1024];
        match self.socket.read(&mut buf) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => self.input.extend(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        let mut tune = None;
        let mut offset = 0;
        while self.input.len() - offset >= 8 {
            let b = &self.input[offset..];
            let kind = word(b);
            let size = word(&b[4..]) as usize;
            if size > 256 {
                return Err(ErrorKind::InvalidData.into());
            }
            if b.len() < 8 + size {
                break;
            }
            offset += 8 + size;
            if !self.hello {
                if kind != 0 || size < 4 || word(&b[8..]) >> 16 != 0x0200 {
                    return Err(ErrorKind::InvalidData.into());
                }
                self.hello = true;
                self.packet(0, &[3, 0, rate, rate, 0, 1, 0, MIN, MAX, 1, 0, 0]);
                self.sync(hz, client);
            } else if kind == 3 {
                self.packet(2, &[])
            } else if kind == 2 && size == 8 {
                let value = word(&b[12..]);
                match word(&b[8..]) {
                    0 => self.iq = value & 1 != 0,
                    1 => self.enabled = value != 0,
                    100 if (1..=4).contains(&value) => self.format = value,
                    101 if client && (MIN..=MAX).contains(&value) => {
                        tune = (value != hz).then_some(value)
                    }
                    _ => {}
                }
                if tune.is_none() {
                    self.sync(hz, client)
                }
            }
        }
        self.input.drain(..offset);
        if self.hello && tune.is_none() {
            if self.last != Some((hz, client)) {
                self.sync(hz, client)
            }
            if self.enabled && self.iq {
                self.samples(iq)
            }
        }
        // Bound latency and disconnect stalled readers instead of blocking capture.
        if self.out.len() > 256 * 1024 {
            return Err(ErrorKind::TimedOut.into());
        }
        if self.sent < self.out.len() {
            match self.socket.write(&self.out[self.sent..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => self.sent += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            if self.sent == self.out.len() {
                self.out.clear();
                self.sent = 0
            } else if self.sent > 32768 {
                self.out.drain(..self.sent);
                self.sent = 0;
            }
        }
        Ok(tune)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_tuning_and_samples() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut peer = Peer::new(listener.accept().unwrap().0).unwrap();
        let mut hz = 7042000;
        let mut seq = 0;
        let mut sender = client.try_clone().unwrap();
        sender.set_nodelay(true).unwrap();
        let mut read = |kind: u32| {
            let mut head = [0; 20];
            client.read_exact(&mut head).unwrap();
            assert_eq!(word(&head), VERSION);
            assert_eq!(word(&head[4..]), kind);
            assert_eq!(word(&head[12..]), seq);
            seq += 1;
            let mut data = vec![0; word(&head[16..]) as usize];
            client.read_exact(&mut data).unwrap();
            data
        };
        let incoming = peer.socket.try_clone().unwrap();
        let mut command = |words: &[u32]| {
            let b = words
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>();
            sender.write_all(&b).unwrap();
            // A successful write doesn't guarantee the nonblocking peer can
            // read the whole command on its very next step.
            let deadline = Instant::now() + Duration::from_secs(2);
            while incoming.peek(&mut [0; 16]).ok() != Some(b.len()) {
                assert!(Instant::now() < deadline, "command did not arrive");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let iq = [-0.5, 0.5];
        command(&[0, 4, VERSION]);
        peer.step(hz, 96000, &iq, false).unwrap();
        assert_eq!(word(&read(0)[8..]), 96000);
        assert_eq!(word(&read(1)), 0);
        command(&[2, 8, 101, 14054037]);
        assert_eq!(peer.step(hz, 96000, &iq, false).unwrap(), None);
        assert_eq!(word(&read(1)[8..]), hz);
        command(&[2, 8, 101, 14054037]);
        hz = peer.step(hz, 96000, &iq, true).unwrap().unwrap();
        assert_eq!(hz, 14054037);
        peer.step(hz, 96000, &iq, true).unwrap();
        let sync = read(1);
        assert_eq!(word(&sync), 1);
        assert_eq!(word(&sync[8..]), hz);
        command(&[2, 8, 1, 1]);
        peer.step(hz, 96000, &iq, true).unwrap();
        read(1);
        assert_eq!(
            read(103),
            iq.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>()
        );
        for (format, expected) in [
            (1, vec![64, 192]),
            (2, vec![0, 192, 0, 64]),
            (3, vec![0, 0, 192, 0, 0, 64]),
        ] {
            command(&[2, 8, 100, format]);
            peer.step(hz, 96000, &iq, true).unwrap();
            read(1);
            assert_eq!(read(99 + format), expected);
        }
    }
}
