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
            for (j, sample) in iq.as_chunks_mut::<2>().0.iter_mut().enumerate() {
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

#[test]
fn failed_cw_worker_leaves_digital_slots_running() {
    let mut skim = Skim::new(7042000, 96000, true);
    let ids = |s: &Skim| s.workers.iter().map(|w| w.child.id()).collect::<Vec<_>>();
    let before = ids(&skim);
    assert_eq!(before.len(), 4);
    skim.pin = 7029500;
    skim.workers[0].child.kill().unwrap();
    skim.workers[0].child.wait().unwrap();
    let mut failed = None;
    for _ in 0..100 {
        if let Err(mode) = skim.process(&[0.; 1920]) {
            failed = Some(mode);
            break;
        }
        thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(failed, Some(0));
    skim.restart(0, 7042000, 96000).unwrap();
    let after = ids(&skim);
    assert_ne!(before[0], after[0]);
    assert_eq!(&before[1..], &after[1..]);
    for _ in 0..10 {
        skim.process(&[0.; 1920]).unwrap();
    }
    assert_eq!(
        skim.workers[0]
            .output
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        "CW|PIN|7029500"
    );
}
