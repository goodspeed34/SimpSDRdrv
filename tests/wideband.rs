#![allow(dead_code)]
include!("../src/skim.rs");

#[test]
fn wideband_decode() {
    // Feed the actual workers a complete two-minute 40 m passband, accelerated.
    let mut skim = Skim::new(7042037, 96000, true);
    assert_eq!(skim.workers.len(), 4);
    let tones = include_str!("../engines/tests/tones.txt")
        .split_whitespace()
        .collect::<Vec<_>>();
    let mut angles = [0f64; 3];
    let mut messages = Vec::new();
    for block in 0..12000 {
        let mut iq = [0f32; 1920];
        for (i, (index, delay, symbol, offset)) in [
            (0, 48000, 15360, 33000.),
            (1, 48000, 4608, 6500.),
            (4, 96000, 65536, -1900.),
        ]
        .into_iter()
        .enumerate()
        {
            for (j, sample) in iq.chunks_exact_mut(2).enumerate() {
                let pos = block * 960 + j;
                if pos < delay {
                    continue;
                }
                let Some(d) = tones[index].as_bytes().get((pos - delay) / symbol) else {
                    break;
                };
                let tone = (d - b'0') as f64 - if i == 2 { 1.5 } else { 0. };
                let (q, r) = angles[i].sin_cos();
                sample[0] += r as f32 * 0.003;
                sample[1] += q as f32 * 0.003;
                angles[i] +=
                    std::f64::consts::TAU * ((offset - 37.) / 96000. + tone / symbol as f64);
            }
        }
        skim.process(&iq).unwrap();
        messages.extend(skim.lines().filter(|s| s.contains("|MSG|")));
        if block == 1800 {
            skim.workers.retain(|w| w.mode == 3);
        }
    }
    for _ in 0..100 {
        if messages.iter().any(|s| s.starts_with("WSPR|")) {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(50));
        messages.extend(skim.lines());
    }
    for (mode, expected) in [("FT8", 7075000), ("FT4", 7048500), ("WSPR", 7040100)] {
        assert!(
            messages.iter().any(|s| s.starts_with(mode)
                && s.contains("K1ABC FN42")
                && s.split('|')
                    .nth(2)
                    .unwrap()
                    .parse::<i32>()
                    .unwrap()
                    .abs_diff(expected)
                    < 10),
            "{messages:?}"
        );
    }
}
