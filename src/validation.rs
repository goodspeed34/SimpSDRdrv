// SPDX-License-Identifier: GPL-3.0-or-later
// Ported from Morse Skimmer 0.5.0 (7684738), settings.cpp,
// bandmap_labels.cpp and spot_filter.h.
use std::collections::{HashMap, HashSet};

pub const LIMIT: usize = 16 * 1024 * 1024;
pub type Database = HashSet<String>;

fn plausible(call: &str) -> bool {
    (3..=19).contains(&call.len())
        && !call.starts_with('/')
        && !call.ends_with('/')
        && call
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/')
        && call.split('/').any(|part| {
            part.len() >= 3
                && part.as_bytes().last().unwrap().is_ascii_uppercase()
                && part.bytes().any(|b| b.is_ascii_digit())
                && part.bytes().filter(u8::is_ascii_uppercase).count() >= 2
        })
}

pub fn database(bytes: &[u8], binary: bool) -> Option<Database> {
    if bytes.len() > LIMIT {
        return None;
    }
    let (data, separator) = if binary {
        (bytes.get(5480..)?, 0)
    } else {
        (bytes, b'\n')
    };
    let calls: Database = data
        .split(|&b| b == separator)
        .filter_map(|s| std::str::from_utf8(s).ok())
        .map(|s| s.trim_matches([' ', '\r', '\n', '\t']).to_ascii_uppercase())
        .filter(|s| plausible(s))
        .collect();
    (!calls.is_empty()).then_some(calls)
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    level: u8,
    context: bool,
    pub cq_only: bool,
    hold: u16,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            level: 1,
            context: false,
            cq_only: true,
            hold: 60,
        }
    }
}
impl Rules {
    pub fn parse(s: &str) -> Option<Self> {
        let mut fields = s.split('/');
        let level = fields.next()?.parse().ok()?;
        let flag = |s| match s {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let context = flag(fields.next()?)?;
        let cq_only = flag(fields.next()?)?;
        let hold = fields.next()?.parse().ok()?;
        (level <= 3 && (1..=3600).contains(&hold) && fields.next().is_none()).then_some(Self {
            level,
            context,
            cq_only,
            hold,
        })
    }
    pub fn event(self, count: usize) -> String {
        format!(
            "validation|{}|{}|{}|{}|{count}",
            self.level, self.context as u8, self.cq_only as u8, self.hold
        )
    }
    pub fn name(self) -> &'static str {
        ["vlMinimal", "vlNormal", "vlAggressive", "vlParanoid"][self.level as usize]
    }
    fn accepts(self, word: &str, copies: usize, known: bool) -> bool {
        copies > 0
            && plausible(word)
            && match self.level {
                0 => true,
                1 => known || copies >= 2,
                2 => known || copies >= 3,
                _ => known && copies >= 2,
            }
    }
}

const QUALIFIERS: &str = "DX dx AF AS EU NA OC SA JA USA VK ZL TEST CONTEST FD SS WW WWA WPX NAQP CWT QRP QRS POTA SOTA WWFF SKCC FISTS 160M 80M 60M 40M 30M 20M 17M 15M 12M 10M 6M 2M";

#[derive(Default, PartialEq, Copy, Clone)]
enum Over<'a> {
    #[default]
    Start,
    Thanks,
    Call(&'a str),
    BeforeTest(&'a str),
    Other,
}
#[derive(Default)]
struct Contest<'a> {
    over: Over<'a>,
    candidate: &'a str,
    age: usize,
    confirmed: bool,
    exchange: bool,
    previous_test: bool,
}
impl<'a> Contest<'a> {
    fn observe(
        &mut self,
        word: &'a str,
        trusted: bool,
        call: bool,
        report: bool,
        explicit: bool,
        end: bool,
    ) {
        use Over::*;
        let full = trusted && report && word.len() >= 3;
        let prior = match self.over {
            Call(w) | BeforeTest(w) => Some(w),
            _ => None,
        };
        self.age += 1;
        if self.age > 32 || explicit || (full && prior == Some(self.candidate)) {
            *self = Self {
                over: self.over,
                ..Self::default()
            };
        }
        self.exchange |= full || (trusted && call && word != self.candidate);
        self.over = match (trusted, end, self.over) {
            (false, true, _) => Start,
            (false, _, _) => Other,
            (_, true, over) => {
                if over == Thanks && call {
                    self.identify(word, false)
                }
                if word == "TEST"
                    && let Some(w) = prior
                {
                    self.identify(w, true)
                }
                Start
            }
            (_, _, Start) if matches!(word, "TU" | "TNX" | "TKS") => Thanks,
            (_, _, Start) if call => Call(word),
            (_, _, over) if call && (over == Thanks || over == Call(word)) => BeforeTest(word),
            _ => Other,
        };
    }
    fn identify(&mut self, word: &'a str, test: bool) {
        if self.candidate != word {
            self.candidate = word;
            self.confirmed = false
        } else if self.exchange || self.previous_test || test {
            self.confirmed = true
        }
        self.age = 0;
        self.previous_test = test;
        self.exchange = false;
    }
}

#[derive(Default)]
struct Call {
    copies: usize,
    cq: bool,
    de: bool,
    last: u64,
}
fn parse_words(words: &str, mut ordinal: u64, context: bool) -> HashMap<&str, Call> {
    let mut calls = HashMap::new();
    let mut contest = Contest::default();
    let (mut cq, mut de, mut test, mut vs) = (false, false, false, 0);
    for token in words.split_ascii_whitespace() {
        let Some(word) = token.get(2..).filter(|s| !s.is_empty()) else {
            continue;
        };
        let class = token.as_bytes()[0];
        let clear = class.is_ascii_uppercase();
        let end = token.as_bytes()[1] == b'2';
        ordinal += word.len() as u64;
        let qualifier = cq && clear && QUALIFIERS.split_ascii_whitespace().any(|q| q == word);
        let call = class.eq_ignore_ascii_case(&b'C')
            && !qualifier
            && word
                .bytes()
                .take(word.len() - 1)
                .any(|c| c.is_ascii_digit());
        let explicit = call && clear && (cq || vs >= 3 || test);
        if context {
            let report =
                class.eq_ignore_ascii_case(&b'R') || matches!(word, "599" | "5NN" | "59N" | "5N9");
            contest.observe(word, clear, call, report, explicit, end);
        }
        if call && clear {
            let c = calls.entry(word).or_insert_with(Call::default);
            c.copies += 1;
            c.cq |= explicit;
            c.de |= de;
            c.last = ordinal;
        }
        let next = clear && !end;
        let next_de = next && word == "DE";
        test = next && word == "TEST";
        cq = next
            && (matches!(word, "CQ" | "cq")
                || (cq && !de && (qualifier || next_de))
                || (vs >= 3 && next_de));
        vs = if next && word.bytes().all(|b| b == b'V') {
            vs + word.len()
        } else {
            0
        };
        de = next_de;
    }
    if contest.confirmed
        && let Some(c) = calls.get_mut(contest.candidate)
    {
        c.cq = true
    }
    calls
}

#[derive(Default)]
struct Track {
    snapshot: String,
    cleared_through: u64,
    last_ordinal: u64,
    seen: HashMap<String, (u64, bool)>,
    labels: String,
}
impl Track {
    fn evaluate(&mut self, rules: Rules, db: &Database, refresh: bool) -> Option<String> {
        let mut f = self.snapshot.splitn(8, '|').skip(2);
        let (id, hz, snr, wpm) = (f.next()?, f.next()?, f.next()?, f.next()?);
        let mut offset: u64 = f.next()?.parse().ok()?;
        let mut words = f.next()?;
        // Clear activity leaves Vail running. Its next snapshot still includes
        // earlier words, which must not count toward a new verification.
        while offset < self.cleared_through && !words.is_empty() {
            let (token, rest) = words.split_once(' ').unwrap_or((words, ""));
            offset += token.len().saturating_sub(2) as u64;
            words = rest;
        }
        self.last_ordinal = offset
            + words
                .split_ascii_whitespace()
                .map(|t| t.len().saturating_sub(2) as u64)
                .sum::<u64>();
        let mut calls: Vec<_> = parse_words(words, offset, rules.context)
            .into_iter()
            .collect();
        calls.sort_unstable_by_key(|(_, c)| std::cmp::Reverse(c.last));
        let mut labels = Vec::new();
        let mut changed = false;
        for (word, c) in calls {
            let word = word.to_ascii_uppercase();
            let known = db.contains(&word);
            if !rules.accepts(&word, c.copies, known) {
                continue;
            }
            let seen = self.seen.entry(word.clone()).or_default();
            // A revised CQ designation upgrades the prior local spot. It
            // does not give a public reporter another independent copy.
            let upgrade = c.last == seen.0 && c.cq && !seen.1;
            let fresh = c.last > seen.0 || upgrade;
            if fresh {
                *seen = (c.last, c.cq);
                changed = true
            }
            let role = if c.cq {
                "CQ"
            } else if c.de {
                "DE"
            } else {
                ""
            };
            labels.push(format!(
                "{word}:{}:{}:{role}:{}",
                c.copies,
                known as u8,
                if refresh || !fresh {
                    0
                } else if upgrade {
                    2
                } else {
                    1
                }
            ));
        }
        let labels = labels.join(",");
        if !refresh && !changed && self.labels == labels {
            return None;
        }
        self.labels = labels;
        Some(format!("CW|CALL|{id}|{hz}|{snr}|{wpm}|{}", self.labels))
    }
}
#[derive(Default)]
pub struct Validator {
    pub rules: Rules,
    pub db: Database,
    tracks: HashMap<u32, Track>,
}
impl Validator {
    pub fn clear(&mut self) {
        self.tracks.clear()
    }
    pub fn refresh(&mut self) -> Vec<String> {
        self.tracks
            .values_mut()
            .filter_map(|t| t.evaluate(self.rules, &self.db, true))
            .collect()
    }
    pub fn process(&mut self, line: String) -> Option<String> {
        if let Some(raw) = line.strip_prefix("CW|WORDS|") {
            let id = raw.split('|').next()?.parse().ok()?;
            let track = self.tracks.entry(id).or_default();
            track.snapshot = line;
            return track.evaluate(self.rules, &self.db, false);
        }
        if let Some(id) = line.strip_prefix("CW|END|") {
            self.tracks.remove(&id.parse::<u32>().ok()?);
        }
        if line == "clear" {
            for t in self.tracks.values_mut() {
                t.cleared_through = t.last_ordinal;
                t.seen.clear();
                t.labels.clear();
            }
        } else if line == "cw-reset" {
            self.clear()
        }
        Some(line)
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    #[test]
    fn master_files_and_levels() {
        let db = database(b"  k1abc\r\nK1ABC\nA1\nW1AW/P\n", false).unwrap();
        assert_eq!(db.len(), 2);
        let mut dta = vec![0; 5480];
        dta.extend_from_slice(b"K1ABC\0w1aw/p\0");
        assert_eq!(database(&dta, true).unwrap(), db);
        assert!(database(&dta[..5000], true).is_none());
        for s in [
            "/W1AW",
            "A1",
            "W1AW/",
            "ABC1",
            "W1-AW",
            "123456789012345678AB",
        ] {
            assert!(!plausible(s))
        }
        for s in ["3DA", "ZL/K1ABC/P", "FN42AA", "W1AW/4"] {
            assert!(plausible(s))
        }
        for (level, known, unknown) in [(0, 1, 1), (1, 1, 2), (2, 1, 3), (3, 2, 4)] {
            let rules = Rules {
                level,
                ..Rules::default()
            };
            for n in 0..=3 {
                assert_eq!(rules.accepts("K1ABC", n, true), n >= known);
                assert_eq!(rules.accepts("W1AW", n, false), n >= unknown);
                assert!(!rules.accepts("A1", n, true));
            }
        }
    }
    #[test]
    fn cq_preambles_and_contest() {
        for prefix in [
            "G1CQ C140M G1DE",
            "G1V G1V G1V",
            "G1VVV G1DE",
            "G1TEST",
            "G1CQ G1POTA",
        ] {
            let line = format!("{prefix} C2W1AW");
            let c = parse_words(&line, 0, false);
            assert_eq!(c.len(), 1);
            assert!(c["W1AW"].cq);
        }
        for prefix in [
            "G2CQ",
            "g1CQ",
            "G1CQ G1OTHER",
            "G1VV G1DE",
            "G1CQ G1DE G1DX",
        ] {
            assert!(!parse_words(&format!("{prefix} C2W1AW"), 0, false)["W1AW"].cq)
        }
        let words = "C1JH1FNU R15NN G2A8 G1TU C2RM9I C19A4NA R15NN G2A8 G1TU C2RM9I";
        assert!(parse_words(words, 0, true)["RM9I"].cq);
        assert!(!parse_words(words, 0, false)["RM9I"].cq);
    }
    #[test]
    fn clear_excludes_old_copies_without_restarting_vail() {
        let mut v = Validator::default();
        let s = "CW|WORDS|7|7005000|10|23|0|G1CQ C1W1AW C2W1AW ";
        assert!(v.process(s.into()).unwrap().ends_with("W1AW:2:0:CQ:1"));
        v.process("clear".into());
        assert!(v.process(format!("{s}G1DE C1W1AW ")).is_none());
        assert!(
            v.process(format!("{s}G1DE C1W1AW C2W1AW "))
                .unwrap()
                .ends_with("W1AW:2:0:DE:1")
        );
        v.process("cw-reset".into());
        assert!(v.process(s.into()).unwrap().ends_with("W1AW:2:0:CQ:1"));
    }
    #[test]
    fn snapshots_do_not_accumulate_copies_or_cross_tracks() {
        let mut v = Validator::default();
        let snapshot = |id, words: &str| format!("CW|WORDS|{id}|7001000|9|21|0|{words}");
        for id in [1, 1, 2] {
            assert!(
                v.process(snapshot(id, "G1CQ G1K1ABC C1K1ABC c2K1ABC"))
                    .is_none()
            );
        }
        let line = snapshot(1, "G1CQ G1K1ABC C1K1ABC C2K1ABC");
        assert!(v.process(line.clone()).unwrap().ends_with("K1ABC:2:0::1"));
        let revision = snapshot(1, "G1CQ G1AAAAA C1K1ABC C2K1ABC");
        assert!(!v.process(revision).unwrap().ends_with(":1"));
        assert!(v.process(line.clone()).is_none());
        assert!(
            v.process(snapshot(1, "G1CQ G1K1ABC C1K1ABC c2K1ABC"))
                .unwrap()
                .ends_with('|')
        );
        v.process("CW|END|1".into());
        assert!(v.process(line).unwrap().ends_with(":1"));
        v.db.insert("K1ABC".to_string());
        assert!(v.refresh().iter().all(|s| s.ends_with(":0")));
        let mut v = Validator::default();
        v.rules.context = true;
        let text = "C1W1AW G2TEST C1W1AW";
        assert!(
            v.process(snapshot(1, text))
                .unwrap()
                .ends_with("W1AW:2:0::1")
        );
        assert!(
            v.process(snapshot(1, &format!("{text} G2TEST")))
                .unwrap()
                .ends_with("W1AW:2:0:CQ:2")
        );
    }
}
