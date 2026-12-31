use rustfft::num_complex::Complex32 as C;
use std::f32::consts::TAU;
// Estimate gain and quadrature error from long-term channel covariance.
// Limit the correction so a narrow carrier cannot drive the matrix singular.
pub struct Balance {
    ii: f64,
    qq: f64,
    iq: f64,
    gain: f32,
    leak: f32,
}
impl Default for Balance {
    fn default() -> Self {
        Self {
            ii: 0.,
            qq: 0.,
            iq: 0.,
            gain: 1.,
            leak: 0.,
        }
    }
}
impl Balance {
    pub fn correct(&mut self, data: &mut [f32]) {
        let (mut a, mut b, mut c) = (0., 0., 0.);
        for p in data.as_chunks_mut::<2>().0 {
            let (i, q) = (p[0] as f64, p[1] as f64);
            a += i * i;
            b += q * q;
            c += i * q;
            p[1] = (p[1] - self.leak * p[0]) * self.gain;
        }
        self.ii = self.ii * 0.997 + a;
        self.qq = self.qq * 0.997 + b;
        self.iq = self.iq * 0.997 + c;
        if self.ii > 1e-12 && self.qq > 1e-12 {
            let leak = (self.iq / self.ii).clamp(-0.15, 0.15);
            let gain = (self.ii / (self.qq - leak * self.iq).max(1e-12))
                .sqrt()
                .clamp(0.8, 1.25);
            self.leak += 0.01 * (leak as f32 - self.leak);
            self.gain += 0.01 * (gain as f32 - self.gain);
        }
    }
}
// Compare the phase of successive coherent 10 ms integrations of a known carrier.
#[derive(Default)]
pub struct Reference {
    prev: C,
    sum: C,
    power: f32,
    n: u32,
    phase: f32,
}
impl Reference {
    pub fn measure(&mut self, iq: &[f32], offset: i32, rate: u32) -> Option<f32> {
        let rot = C::from_polar(1., -TAU * offset as f32 / rate as f32);
        let mut mix = C::from_polar(1., self.phase);
        let mut z = C::default();
        for p in iq.as_chunks::<2>().0 {
            z += mix * C::new(p[0], p[1]);
            mix *= rot;
        }
        self.phase = mix.arg();
        self.sum += z * self.prev.conj();
        self.power += z.norm_sqr();
        self.prev = z;
        self.n += 1;
        if self.n < 100 {
            return None;
        }
        let result = (self.power > 1e-9 && self.sum.norm() > 0.8 * self.power)
            .then(|| self.sum.arg() * 100. / TAU);
        self.sum = C::default();
        self.power = 0.;
        self.n = 0;
        result
    }
}
#[test]
fn reference_and_balance() {
    let mut r = Reference::default();
    let mut eq = Balance::default();
    let mut offset = None;
    for k in 0..600 {
        let mut samples = Vec::new();
        for i in 0..480 {
            let (s, c) = (TAU * 1003. * (k * 480 + i) as f32 / 48000.).sin_cos();
            samples.extend([c, 0.9 * s + 0.1 * c]);
        }
        eq.correct(&mut samples);
        offset = r.measure(&samples, 1000, 48000);
    }
    assert!((eq.leak - 0.1).abs() < 0.01 && (eq.gain - 1.111).abs() < 0.01);
    assert!((offset.unwrap() - 3.).abs() < 0.05);
}
