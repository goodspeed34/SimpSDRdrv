// Frequency runs vertically in the CW chart. Produce one full passband
// column for all viewers. This FFT is display-only and never decodes text.
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::sync::Arc;

pub struct Waterfall {
    samples: Vec<Complex32>,
    window: Vec<f32>,
    frame: Vec<Complex32>,
    fft: Arc<dyn Fft<f32>>,
    cursor: usize,
}
impl Waterfall {
    pub fn new(rate: u32) -> Self {
        let n = rate as usize / 10; // 100 ms, 10 Hz bins at both V7 rates
        Self {
            samples: vec![Complex32::default(); n],
            frame: vec![Complex32::default(); n],
            window: (0..n)
                .map(|i| (1.0 - (std::f32::consts::TAU * i as f32 / n as f32).cos()) / n as f32)
                .collect(),
            fft: FftPlanner::new().plan_fft_forward(n),
            cursor: 0,
        }
    }
    pub fn push(&mut self, iq: &[f32]) {
        for pair in iq.as_chunks::<2>().0 {
            self.samples[self.cursor] = Complex32::new(pair[0], pair[1]);
            self.cursor = (self.cursor + 1) % self.samples.len();
        }
    }
    pub fn column(&mut self, center: u32) -> String {
        let (before, after) = self.samples.split_at(self.cursor);
        for ((v, x), w) in self
            .frame
            .iter_mut()
            .zip(after.iter().chain(before))
            .zip(&self.window)
        {
            *v = *x * *w;
        }
        self.fft.process(&mut self.frame);
        let (upper, lower) = self.frame.split_at(self.frame.len() / 2);
        // Printable ASCII, one character per 2 dB step from -160 to 0 dBFS.
        let mut line = format!("{center}|");
        line.reserve(self.frame.len());
        for value in lower.iter().chain(upper) {
            let code = (5. * value.norm_sqr().log10() + 80.).round().clamp(0., 80.) as u8;
            line.push((33 + code) as char);
        }
        line
    }
}

#[test]
fn rf_and_levels() {
    for rate in [48000, 96000] {
        let mut chart = Waterfall::new(rate);
        let tone: Vec<_> = (0..rate / 100)
            .flat_map(|i| {
                let (s, c) = (std::f32::consts::TAU * 12500. * i as f32 / rate as f32).sin_cos();
                [c * 0.001, s * 0.001]
            })
            .collect();
        for _ in 0..13 {
            chart.push(&tone);
        }
        let msg = chart.column(7042000);
        let (center, data) = msg.split_once('|').unwrap();
        assert_eq!(center, "7042000");
        assert_eq!(data.len(), rate as usize / 10);
        let (bin, level) = data.bytes().enumerate().max_by_key(|x| x.1).unwrap();
        assert_eq!(bin, data.len() / 2 + 1250);
        assert_eq!(level, 33 + 50);
    }
}
