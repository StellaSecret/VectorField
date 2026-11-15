//! Validation of the test-then-report Tempo levels (Experiment + Tempo): the winning launch phases must form one
//! interval of a width a test budget can find, an informed player (scan, then bisect each edge) must report it right for
//! every hidden shift, and a player who tests at random must almost never be right.
use crate::level::{Level, Rules};
use crate::modes::tempo::{tempo_window, TempoGame};
use crate::modes::Lcg;
use crate::validate_shape::shifted;

/// The widths of window (seconds) the informed player is assumed to know it may meet: the scan spacing is the narrowest,
/// and the right edge may lie as far as the widest beyond the first hit.
pub const WINDOW_MIN: f64 = 2.4;
pub const WINDOW_MAX: f64 = 3.8;
/// Random test-and-guess trials per shift, and how many random tests the blind player makes (the protocol's "5 random
/// phases").
pub const BLIND_TRIALS: usize = 2000;
pub const BLIND_TESTS: usize = 5;

#[derive(Clone, Debug, Default)]
pub struct ProbeReport {
    /// The winning phases form exactly one interval.
    pub contiguous: bool,
    /// Its width in seconds.
    pub width: f64,
    /// Hidden shifts for which the informed strategy reports right, and the number of shifts.
    pub informed_right: usize,
    pub shifts: usize,
    /// The share of random test-and-guess trials that report right.
    pub blind_rate: f64,
    /// The most tests the informed strategy used.
    pub informed_tests: usize,
    /// For the target moved by 0.3 in four directions: still one interval of a width in range.
    pub robust: Vec<bool>,
}

impl ProbeReport {
    /// The measures that fail, with their thresholds.
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if !self.contiguous {
            f.push("the winning phases are not one interval");
        }
        if self.width < WINDOW_MIN || self.width > WINDOW_MAX {
            f.push("window width outside the range the informed strategy is built for");
        }
        if self.informed_right < self.shifts {
            f.push("the informed strategy is wrong for some hidden shift");
        }
        if self.blind_rate > 0.05 {
            f.push("random testing reports right more than 5% of the time");
        }
        if self.robust.iter().any(|ok| !ok) {
            f.push("not one interval of a width in range with the target moved");
        }
        f
    }
}

/// The informed strategy against a game at hidden shift `shift_index`: scan every `WINDOW_MIN` seconds until the first hit,
/// then bisect each edge in the bracket that remains, then report the midpoints. Returns (report right, tests used).
fn informed(game: &mut TempoGame) -> (bool, usize) {
    let period = game.period();
    let tests = game.probe_rules().unwrap().tests;
    let tol = game.probe_rules().unwrap().tol;
    let n_scan = (period / WINDOW_MIN).ceil() as usize;
    let mut hit_at = None;
    let mut prev_miss = None;
    for k in 0..n_scan {
        let ph = k as f64 * WINDOW_MIN;
        match game.test(ph) {
            Some(true) => {
                hit_at = Some((k, ph));
                break;
            }
            Some(false) => prev_miss = Some(ph),
            None => return (false, tests),
        }
    }
    let Some((k, h)) = hit_at else {
        return (false, tests - game.probe.as_ref().unwrap().tests_left);
    };
    // brackets for the left and the right edge
    let left_lo = if k > 0 {
        prev_miss.unwrap()
    } else {
        h - WINDOW_MAX
    };
    let (mut ll, mut lh) = (left_lo, h); // the left edge is in (ll, lh]: ll is a miss (or the bound), lh a hit
    let (mut rl, mut rh) = (h, h + WINDOW_MAX); // the right edge is in [rl, rh): rl is a hit, rh a miss (or the bound)
    let left_steps = ((lh - ll) / (2.0 * tol)).log2().ceil().max(0.0) as usize;
    let right_steps = ((rh - rl) / (2.0 * tol)).log2().ceil().max(0.0) as usize;
    for _ in 0..left_steps {
        let m = (ll + lh) / 2.0;
        match game.test(m) {
            Some(true) => lh = m,
            Some(false) => ll = m,
            None => break,
        }
    }
    for _ in 0..right_steps {
        let m = (rl + rh) / 2.0;
        match game.test(m) {
            Some(true) => rl = m,
            Some(false) => rh = m,
            None => break,
        }
    }
    let used = tests - game.probe.as_ref().unwrap().tests_left;
    let right = game
        .conclude((ll + lh) / 2.0, (rl + rh) / 2.0)
        .unwrap_or(false);
    (right, used)
}

/// A player who tests at random phases and reports the hull of the hits (a random interval of the window's width if
/// there is none): whether this trial reports right.
fn blind(level: &Level, shift_index: usize, rng: &mut Lcg) -> bool {
    let mut g = TempoGame::new(level.clone());
    force_shift(&mut g, shift_index);
    let period = g.period();
    let tests = g.probe_rules().unwrap().tests.min(BLIND_TESTS);
    let mut hits: Vec<f64> = vec![];
    for _ in 0..tests {
        let ph = (rng.next() % 10_000) as f64 / 10_000.0 * period;
        if g.test(ph) == Some(true) {
            hits.push(ph);
        }
    }
    let (from, to) = if hits.is_empty() {
        let f = (rng.next() % 10_000) as f64 / 10_000.0 * period;
        (f, f + 3.0)
    } else {
        // the hull of the hits, taken from the hit after the longest gap
        hits.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = hits.len();
        let gap = (0..n)
            .max_by(|&i, &j| {
                let gi = (hits[(i + 1) % n] - hits[i]).rem_euclid(period);
                let gj = (hits[(j + 1) % n] - hits[j]).rem_euclid(period);
                gi.partial_cmp(&gj).unwrap()
            })
            .unwrap();
        (hits[(gap + 1) % n], hits[gap])
    };
    g.conclude(from, to).unwrap_or(false)
}

fn force_shift(g: &mut TempoGame, shift_index: usize) {
    let shifts = g.probe_rules().unwrap().shifts.clone();
    let st = g.probe.as_mut().unwrap();
    st.shift_index = shift_index;
    st.shift = shifts[shift_index];
}

pub fn report(level: &Level) -> ProbeReport {
    report_with(level, BLIND_TRIALS)
}

/// `report` with `blind_trials` random test-and-guess trials per shift (a quick screen uses fewer).
pub fn report_with(level: &Level, blind_trials: usize) -> ProbeReport {
    let Rules::Tempo {
        probe: Some(pr), ..
    } = &level.rules
    else {
        panic!("not a test-then-report Tempo level")
    };
    let window = tempo_window(level);
    let mut r = ProbeReport {
        contiguous: window.is_some(),
        width: window.map_or(0.0, |w| w.1),
        shifts: pr.shifts.len(),
        ..Default::default()
    };
    if window.is_none() {
        return r;
    }
    let mut rng = Lcg(0x5EED_1234_ABCD_9876);
    let (mut ok, mut trials) = (0usize, 0usize);
    for i in 0..pr.shifts.len() {
        let mut g = TempoGame::new(level.clone());
        force_shift(&mut g, i);
        let (right, used) = informed(&mut g);
        r.informed_right += right as usize;
        r.informed_tests = r.informed_tests.max(used);
        for _ in 0..blind_trials {
            trials += 1;
            ok += blind(level, i, &mut rng) as usize;
        }
    }
    r.blind_rate = ok as f64 / trials.max(1) as f64;
    r.robust = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)]
        .iter()
        .map(|&(dx, dy)| {
            tempo_window(&shifted(level, dx, dy))
                .is_some_and(|(_, w)| (WINDOW_MIN..=WINDOW_MAX).contains(&w))
        })
        .collect();
    r
}

/// Whether `level` is a test-then-report Tempo level.
pub fn is_probe(level: &Level) -> bool {
    matches!(level.rules, Rules::Tempo { probe: Some(_), .. })
}

/// The Markdown table of the probe report for `levels` (docs/COMBO_VALIDATION.md).
pub fn markdown(levels: &[Level]) -> String {
    let mut s = String::from(
        "\n## Test-then-report levels\n\nThe winning launch phases must be one interval of a width the test budget can find, an informed player (scan every 2.4 s, then bisect each edge) must report it right for every hidden shift, and a player who makes five random tests and reports the hull of the hits must almost never be right (`validate_probe::report`; docs/07-combinations.md).\n\n| level | one interval | width | informed right | most tests used | random testing right | robust to moved target | measures that fail |\n|---|---|---|---|---|---|---|---|\n",
    );
    for l in levels {
        let r = report(l);
        let f = r.failures();
        s.push_str(&format!(
            "| {} {} | {} | {:.2} s | {}/{} | {} | {:.1}% | {}/4 | {} |\n",
            l.id,
            l.title,
            if r.contiguous { "yes" } else { "no" },
            r.width,
            r.informed_right,
            r.shifts,
            r.informed_tests,
            100.0 * r.blind_rate,
            r.robust.iter().filter(|&&b| b).count(),
            if f.is_empty() {
                "none".to_string()
            } else {
                f.join("; ")
            }
        ));
    }
    s
}
