// MS5351M status is sampled independently of the LO programming result.
// SYS_INIT can pulse even at a steady frequency. Confirm it before touching
// the clocks. The V7 firmware uses PLLA, so LOL_B (0x40) is irrelevant.
use crate::device::Result;
use std::{thread, time::Duration};

pub const LO_FAILED: &str = "V7 oscillator programming failed.";
const BAD_FLAGS: u8 = 0x80 | 0x20 | 0x08;
const UNLOCKED: &str = "V7 oscillator did not settle after reset. Retrying…";
const RATE_ERROR: &str = "Unsupported or changed V7 sample rate.";

fn readback(reply: &str, hz: u32) -> Result<Option<u32>> {
    let field = |key: &str| reply.split_whitespace().find_map(|s| s.strip_prefix(key));
    let actual = field("LO=").and_then(|v| v.parse::<u32>().ok());
    let flags = field("MS=0x").and_then(|v| u8::from_str_radix(v, 16).ok());
    let rate = match field("RATE=") {
        Some("96000") => 96000,
        Some("48000") => 48000,
        _ => return Err(RATE_ERROR),
    };
    Ok((actual == Some(hz) && flags.is_some_and(|f| f & BAD_FLAGS == 0)).then_some(rate))
}

// Two good readbacks before starting capture. A real transport error still
// goes through normal USB rediscovery rather than repeated oscillator writes.
pub fn tune(mut ask: impl FnMut(&str) -> Result<String>, hz: u32, reset: bool) -> Result<u32> {
    for hard in [false, true] {
        if reset && !hard {
            continue;
        }
        if hard {
            // Repeating the frequency alone can take the firmware's cached fast path.
            match ask("lo off") {
                Ok(_) | Err(LO_FAILED) => {}
                Err(e) => return Err(e),
            }
        }
        let mut reply = match ask(&format!("lo {hz}")) {
            Ok(s) => s,
            Err(LO_FAILED) => continue,
            Err(e) => return Err(e),
        };
        let mut previous = None;
        for attempt in 0..=12 {
            let good = readback(&reply, hz)?;
            if let Some(rate) = good
                && previous == good
            {
                return Ok(rate);
            }
            previous = good;
            if attempt == 12 {
                break;
            }
            thread::sleep(Duration::from_millis(if good.is_some() { 8 } else { 25 }));
            reply = ask("radio")?;
        }
        eprintln!("Unstable V7 LO at {hz} Hz, last reply: {reply}");
    }
    Err(UNLOCKED)
}

#[derive(Default)]
pub struct Monitor {
    failures: u8,
    next: u64,
}
#[derive(Debug, PartialEq)]
pub enum State {
    Locked,
    Checking,
    Recover,
}
impl Monitor {
    pub fn due(&self, tick: u64) -> bool {
        tick >= self.next
    }
    // Schedule the next read in 10 ms audio blocks. Do not sleep or stop
    // delivery of I/Q while confirming a transient status.
    pub fn observe(&mut self, tick: u64, reply: &str, hz: u32, rate: u32) -> Result<State> {
        if let Some(actual) = readback(reply, hz)? {
            if actual != rate {
                return Err(RATE_ERROR);
            }
            self.failures = 0;
            self.next = tick + 50;
            return Ok(State::Locked);
        }
        self.next = tick + 3;
        self.failures += 1;
        if self.failures >= 5 {
            eprintln!("V7 LO failed five checks at {hz} Hz, last reply: {reply}");
            return Ok(State::Recover);
        }
        Ok(State::Checking)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const GOOD: &str = "OK LO=7042000 MS=0x41 RATE=96000";
    const INIT: &str = "OK LO=7042000 MS=0xC1 RATE=96000";
    #[test]
    fn isolated_init_does_not_retune() {
        let mut m = Monitor::default();
        for tick in [1, 54, 107] {
            assert_eq!(m.observe(tick, INIT, 7042000, 96000), Ok(State::Checking));
            assert!(!m.due(tick + 2));
            assert!(m.due(tick + 3));
            assert_eq!(m.observe(tick + 3, GOOD, 7042000, 96000), Ok(State::Locked));
        }
    }
    #[test]
    fn persistent_faults_recover() {
        for bad in [
            INIT,
            "OK LO=7042000 MS=0x61 RATE=96000",
            "OK LO=7042000 MS=0x49 RATE=96000",
            "OK LO=0 MS=0x41 RATE=96000",
            "OK LO=7042000 MS=ERR RATE=96000",
        ] {
            let mut m = Monitor::default();
            for n in 0..5 {
                assert_eq!(
                    m.observe(n * 3, bad, 7042000, 96000),
                    Ok(if n == 4 {
                        State::Recover
                    } else {
                        State::Checking
                    })
                );
            }
        }
        assert_eq!(
            Monitor::default().observe(1, GOOD, 7042000, 48000),
            Err(RATE_ERROR)
        );
    }
    #[test]
    fn settling_uses_reads_only() {
        let mut replies = [GOOD, INIT, GOOD, GOOD].into_iter();
        let mut cmds = vec![];
        assert_eq!(
            tune(
                |c| {
                    cmds.push(c.to_string());
                    Ok(replies.next().unwrap().into())
                },
                7042000,
                false
            ),
            Ok(96000)
        );
        assert_eq!(cmds, ["lo 7042000", "radio", "radio", "radio"]);
    }
    #[test]
    fn failed_tune_bypasses_cached_lo() {
        let mut cmds = vec![];
        assert_eq!(
            tune(
                |c| {
                    cmds.push(c.to_string());
                    if cmds.len() == 1 {
                        Err(LO_FAILED)
                    } else {
                        Ok(GOOD.into())
                    }
                },
                7042000,
                false
            ),
            Ok(96000)
        );
        assert_eq!(cmds, ["lo 7042000", "lo off", "lo 7042000", "radio"]);
        assert_eq!(
            tune(|_| Err("USB disconnected"), 7042000, false),
            Err("USB disconnected")
        );
    }
}
