#![allow(dead_code)]
include!("../src/skim.rs");
#[path = "../src/cluster/spots.rs"]
mod spots;
#[path = "../src/validation.rs"]
mod validation;

// Offline only. Supply the RF center and milliseconds since the last
// 15-second boundary. ffmpeg preserves the two channels as I and Q.
#[test]
#[ignore = "requires a local timestamped stereo IQ WAV and ffmpeg"]
fn replay() {
    use std::{env, io::Read, time::Duration};
    let number = |key| env::var(key).unwrap().parse::<u32>().unwrap();
    let hz = number("CENTER");
    let skip = (15000 - number("PHASE_MS") % 15000) % 15000;
    let mut source = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(env::var_os("IQ").unwrap())
        .args(["-ar", "96000", "-ac", "2", "-f", "f32le", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut buf = io::BufReader::new(source.stdout.take().unwrap());
    let mut skim = Skim::new(hz, 96000, true);
    assert!(!skim.modes.contains('!') && skim.modes.contains("FT8"));
    assert!(
        !skim.modes.contains("WSPR"),
        "use 120-second alignment for WSPR"
    );
    let mut validator = validation::Validator::default();
    let mut counts = [0usize; 4];
    let mut candidates = [0usize; 4];
    let mut first_slots = [0; 2];
    let mut record = |line: String| {
        let i = MODES.iter().position(|m| line.starts_with(m)).unwrap();
        if line.contains("|TEXT|") || line.contains("|MSG|") {
            if i == 0 {
                let freq = line.split('|').nth(3).unwrap().parse::<u32>().unwrap();
                assert!(cw_span(hz, 96000).contains(&freq), "{line}");
            }
            counts[i] += 1;
            if i == 1
                && let Some(t @ 0..=1) = line
                    .split('|')
                    .nth(6)
                    .and_then(|s| s.parse::<usize>().ok())
                    .map(|ms| ms / 15000)
            {
                first_slots[t] += 1;
            }
        }
        let Some(line) = validator.process(line) else {
            return;
        };
        for spot in spots::decode(&line) {
            assert!(spot.hz.abs_diff(hz) <= 48000);
            candidates[i] += 1;
        }
    };
    buf.read_exact(&mut vec![0; skip as usize * 96 * 8])
        .unwrap();
    let mut block = 0;
    let mut finished = Vec::new();
    let cw_blocks = env::var("CW_SECONDS").map_or(60, |v| v.parse::<usize>().unwrap()) * 100;

    let mut bytes = [0; 7680];
    let mut samples = [0.; 1920];
    let sign = if env::var_os("INVERT_Q").is_some() {
        -1.
    } else {
        1.
    };
    let paced = env::var_os("PACE_CW").is_some();
    let start = std::time::Instant::now();
    let mut lag = Duration::ZERO;
    while buf.read_exact(&mut bytes).is_ok() {
        for (i, b) in bytes.chunks_exact(4).enumerate() {
            samples[i] =
                f32::from_le_bytes(b.try_into().unwrap()) * if i % 2 == 0 { 1. } else { sign };
        }
        if block == cw_blocks {
            let mut w = skim.workers.remove(0);
            assert_eq!(w.mode, 0);
            drop(std::mem::replace(&mut w.input, mpsc::sync_channel(1).0));
            finished.push(w);
        }
        skim.process(&samples).unwrap();
        if paced && block < cw_blocks {
            let deadline = start + Duration::from_millis(10 * (block as u64 + 1));
            let now = std::time::Instant::now();
            lag = lag.max(now.saturating_duration_since(deadline));
            thread::sleep(deadline.saturating_duration_since(now));
        }
        skim.lines().for_each(&mut record);
        block += 1;
        if block.is_multiple_of(30000) {
            eprintln!("processed {}s", block / 100);
        }
    }
    assert!(source.wait().unwrap().success());
    for w in &mut skim.workers {
        drop(std::mem::replace(&mut w.input, mpsc::sync_channel(1).0));
    }
    for w in skim.workers.iter_mut().chain(&mut finished) {
        loop {
            match w.output.recv_timeout(Duration::from_secs(30)) {
                Ok(line) => record(line),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(e) => panic!("{e}"),
            }
        }
        assert!(w.child.wait().unwrap().success());
    }
    eprintln!(
        "{} Hz, {} blocks, {}: first FT8 {first_slots:?}, events {:?}, candidates {:?}",
        hz, block, skim.modes, counts, candidates
    );
    assert!(block >= 1500);
    if paced {
        eprintln!("CW maximum input delay {lag:?}");
        assert!(lag < Duration::from_millis(100));
        assert!(counts[0] > 0);
    }
    if env::var_os("EXPECT_FT8").is_some() {
        assert!(counts[1] > 0 && candidates[1] > 0);
    }
}
