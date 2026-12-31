// One narrowband receiver per listener. No duplicate Vail session.
use crate::Hub;
use rustfft::num_complex::Complex32 as C;
use std::{
    f32::consts::TAU,
    io::{self, Write},
    sync::{Arc, mpsc},
    time::Duration,
};
pub struct Frame {
    pub iq: Vec<f32>,
    pub offset: i32,
    pub rate: u32,
}
pub type Sink = Arc<mpsc::SyncSender<Arc<Frame>>>;
#[derive(Default)]
struct Filter {
    phase: f32,
    pitch: f32,
    stages: [C; 6],
    envelope: f32,
    offset: Option<i32>,
}
impl Filter {
    fn demod(&mut self, f: &Frame, tone: u32, bw: u32) -> [f32; 120] {
        if self.offset != Some(f.offset) {
            *self = Self::default();
            self.offset = Some(f.offset);
        }
        let mut out = [0.; 120];
        let stride = f.rate as usize / 12000;
        let alpha = 1. - (-TAU * bw as f32 * 1.43 / f.rate as f32).exp();
        let mut mixer = C::from_polar(1., self.phase);
        let delta = C::from_polar(1., -TAU * f.offset as f32 / f.rate as f32);
        for (i, p) in f.iq.as_chunks::<2>().0.iter().enumerate() {
            let mut z = C::new(p[0], p[1]) * mixer;
            mixer *= delta;
            for stage in &mut self.stages {
                *stage += (z - *stage) * alpha;
                z = *stage;
            }
            if i % stride == 0 {
                self.envelope = (self.envelope * 0.9997).max(z.norm()).max(1e-6);
                out[i / stride] = 0.48 * (z * C::from_polar(1., self.pitch)).re / self.envelope;
                self.pitch = (self.pitch + TAU * tone as f32 / 12000.) % TAU;
            }
        }
        self.phase = mixer.arg();
        out
    }
}
pub fn stream(out: &mut impl Write, hub: &Hub, tone: u32, bw: u32) -> io::Result<()> {
    let (tx, rx) = mpsc::sync_channel(20);
    let tx = Arc::new(tx);
    {
        let mut d = hub.0.lock().unwrap();
        if d.listeners.len() >= 8 {
            return out.write_all(b"HTTP/1.1 503 Busy\r\nConnection: close\r\n\r\n");
        }
        d.listeners.push(tx.clone());
    }
    let _sub = crate::web::Subscription::new(hub, &tx, |d| &mut d.listeners);
    out.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
    let mut filter = Filter::default();
    while let Ok(frame) = rx.recv_timeout(Duration::from_secs(2)) {
        let mut bytes = [0u8; 240];
        for (pair, s) in bytes
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(filter.demod(&frame, tone, bw))
        {
            pair.copy_from_slice(&((s * 32767.) as i16).to_le_bytes());
        }
        out.write_all(&bytes)?;
        out.flush()?;
    }
    Ok(())
}
