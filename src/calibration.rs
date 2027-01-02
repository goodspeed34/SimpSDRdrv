// Fixed image rejection from SimpSDR V7 Bridge (profile.h and iq.h).
use rustfft::{Fft, FftPlanner, num_complex::Complex64 as C};
use std::{f64::consts::TAU, sync::Arc};

const PROFILE: &[(u32, i32, f64, f64)] = include!("profile.inc");
const N: usize = 512;
const HOP: usize = N / 4;

fn coefficient(hz: u32, filter: u32, offset: i32) -> C {
    // Each section has 16 measurements on either side of DC, sorted by offset.
    let section = PROFILE
        .chunks_exact(32)
        .filter(|s| [40, 20, 15, 10][crate::skim::band(s[0].0)] == filter)
        .min_by_key(|s| s[0].0.abs_diff(hz.wrapping_add_signed(offset)))
        .unwrap();
    let side = if offset < 0 {
        &section[..16]
    } else {
        &section[16..]
    };
    let i = side.partition_point(|p| p.1 < offset);
    let (_, x, a, b) = side[i.saturating_sub(1)];
    let (_, y, c, d) = side[i.min(side.len() - 1)];
    if x == y {
        return C::new(a, b);
    }
    C::new(a, b) + C::new(c - a, d - b) * (f64::from(offset - x) / f64::from(y - x))
}

pub struct Calibration {
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: Vec<C>,
    window: [f64; N],
    leakage: [C; N],
    input: [C; N],
    bins: [C; N],
    tail: [C; N],
    pos: usize,
}

impl Calibration {
    pub fn new(hz: u32, rate: u32, filter: u32) -> Self {
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(N);
        let inverse = planner.plan_fft_inverse(N);
        let len = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        let mut leakage = [C::default(); N];
        for k in 1..N / 2 {
            let offset = ((k * rate as usize + N / 2) / N) as i32;
            leakage[k] = coefficient(hz, filter, offset);
            leakage[N - k] = coefficient(hz, filter, -offset);
        }
        Self {
            forward,
            inverse,
            scratch: vec![C::default(); len],
            leakage,
            window: std::array::from_fn(|k| 0.5 - 0.5 * (TAU * k as f64 / N as f64).cos()),
            input: [C::default(); N],
            bins: [C::default(); N],
            tail: [C::default(); N],
            pos: 0,
        }
    }

    pub fn reset(&mut self) {
        self.input.fill(C::default());
        self.tail.fill(C::default());
        self.pos = 0;
    }

    pub fn correct(&mut self, data: &mut [f32]) {
        // Capture blocks can end mid-hop. Emit the previous hop while filling
        // the next, giving a constant N-frame delay at either sample rate.
        for p in data.as_chunks_mut::<2>().0 {
            self.input[N - HOP + self.pos] = C::new(p[0] as f64, p[1] as f64);
            let out = self.tail[self.pos];
            *p = [out.re as f32, out.im as f32];
            self.pos += 1;
            if self.pos == HOP {
                self.process_hop();
                self.pos = 0;
            }
        }
    }

    fn process_hop(&mut self) {
        for j in 0..N {
            self.bins[j] = self.input[j] * self.window[j];
        }
        self.input.copy_within(HOP.., 0);
        self.forward
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        // Solve both sides together so a real signal in the mirror bin survives.
        for k in 1..N / 2 {
            let (a, b) = (self.leakage[k], self.leakage[N - k]);
            let (pos, neg) = (self.bins[k], self.bins[N - k]);
            let det = 1.0 - b * a.conj();
            self.bins[k] = (pos - b * neg.conj()) / det;
            self.bins[N - k] = (neg - a * pos.conj()) / det.conj();
        }
        self.inverse
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        self.tail.copy_within(HOP.., 0);
        self.tail[N - HOP..].fill(C::default());
        // Four overlapping squared periodic Hann windows sum to 1.5.
        for j in 0..N {
            self.tail[j] += self.bins[j] * (self.window[j] / (1.5 * N as f64));
        }
    }
}

#[test]
fn bridge_impulse_response() {
    // V7 bridge/replay 7050000, IQ24 impulse at frame 600, aligned by latency.
    let expected = [
        1058, 1653, -2871, -965, 4788, 3593, 4227940, -2087418, -6914, -5106, 1784, 1700, -2728,
        -1343,
    ];
    let mut data = vec![0.; 1920 * 2];
    data[1200..1202].copy_from_slice(&[0.5, -0.25]);
    let mut eq = Calibration::new(7050000, 96000, 40);
    for block in data.chunks_mut(960 * 2) {
        eq.correct(block);
    }
    for (sample, value) in data[2 * (600 + N - 3)..].iter().zip(expected) {
        assert!((sample * 8388608. - value as f32).abs() <= 1.);
    }
}

#[test]
fn suppress_images_across_capture_blocks() {
    for rate in [48000, 96000] {
        for offset in [-12000, 12000] {
            let mut eq = Calibration::new(21050000, rate, 15);
            let leak = coefficient(21050000, 15, offset);
            let tone = |j: usize| C::from_polar(1., TAU * offset as f64 * j as f64 / rate as f64);
            let mut data = Vec::new();
            for j in 0..8192 {
                let v = tone(j) + leak * tone(j).conj();
                data.extend([v.re as f32, v.im as f32]);
            }
            for block in data.chunks_mut(rate as usize / 50) {
                eq.correct(block);
            }
            for (j, p) in data.chunks_exact(2).enumerate().skip(2 * N) {
                assert!(
                    (C::new(p[0] as f64, p[1] as f64) - tone(j - N)).norm() < leak.norm() * 0.01
                );
            }
            eq.reset();
            data.fill(0.);
            eq.correct(&mut data);
            assert!(data.iter().all(|&x| x == 0.));
        }
    }
}
