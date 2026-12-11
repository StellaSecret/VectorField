//! Automated evidence for *scout, then call* levels (`Rules::Scout`, docs/07-combinations.md). Two decisions, from
//! Survey (where to scout and what the push says) and Predict (which exit to call), must both be necessary, and
//! every number comes from the real simulation.
//!
//! For each hidden source in the pool this measures:
//! - the *true exit* of the main probe, and whether the visible arrows alone (no hidden source) would have named it;
//! - whether a **reader** who launches three scouts, triangulates the hidden source from the push they felt and
//!   simulates the main probe with that estimate calls the exit right;
//! - how **tolerant** that call is: the share of position errors of `TOLERANCE_ERR` (in eight directions) that still
//!   give the right exit, because a person cannot locate the source exactly;
//! - whether the three scouts felt the source at all.
//!
//! And across the pool: the true exits must be reached and pairwise different, so that **no fixed call** (including
//! the visible-only call) is right for more than one hidden source, and a streak of correct calls cannot be had
//! without reading the evidence.
use crate::field::{SourceKind, V2};
use crate::level::{Level, Rules};
use crate::modes::scout::ScoutSpec;
use crate::validate_shape::shifted;

/// The reader's three scouts start here (clamped into the scouting strip): across the lane, level with the probe.
pub const READER_STARTS: [(f64, f64); 3] = [(-5.0, -1.5), (-5.0, 0.0), (-5.0, 1.5)];
/// The position error (world units) the tolerance check applies to the reader's estimate, in eight directions.
pub const TOLERANCE_ERR: f64 = 0.3;
/// The share of those errors that must still give the right exit.
pub const TOLERANCE_MIN: f64 = 0.8;
/// How far the target gates are moved in the robustness check.
pub const MOVE: f64 = 0.3;

#[derive(Clone, Debug, Default)]
pub struct ScoutReport {
    pub entries: usize,
    /// The true exit of each hidden source (`None`: the main probe leaves through no exit).
    pub exits: Vec<Option<usize>>,
    pub visible_exit: Option<usize>,
    /// Every true exit is reached and they are pairwise different.
    pub distinct: bool,
    /// Entries where the visible arrows alone name the true exit.
    pub visible_right: usize,
    /// Entries where the three-scout reader calls the true exit.
    pub reader_right: usize,
    /// Entries where the reader's scouts felt the source (at least two push samples).
    pub seen: usize,
    /// The share of position errors that still give the right exit, over every entry.
    pub tolerance: f64,
    /// The most entries any single fixed call is right for.
    pub best_fixed: usize,
    /// Correct calls in a row needed (the level's rule).
    pub streak: usize,
    /// For each component of the final choice that has a neutral option (default slot, phase or dial; no source; no
    /// gust): the number of hidden sources that some winning option wins with that neutral choice. A level needs
    /// every one of its controls when all of these are 0 (`controls_needed`).
    pub neutral_wins: Vec<Option<usize>>,
}

impl ScoutReport {
    /// Every control of the final choice is needed: no hidden source is beaten with a neutral choice in any component.
    pub fn controls_needed(&self) -> bool {
        self.neutral_wins.iter().flatten().all(|&n| n == 0)
    }
    /// The level needs both decisions: no fixed or visible-only call can pass, the evidence is enough to pass, and
    /// that holds under a person's imprecision.
    pub fn ablation_holds(&self) -> bool {
        self.distinct
            && self.best_fixed < self.streak
            && self.visible_right < self.streak
            && self.reader_right == self.entries
            && self.seen == self.entries
            && self.tolerance >= TOLERANCE_MIN
    }
}

/// Triangulate a hidden source from push samples (position, push). Each push lies along the line through its position
/// and the source, so the source is the point closest to all of those lines (weighted by push strength); the kind
/// follows from whether the pushes point away from it (repeller) or toward it (attractor).
pub fn estimate(samples: &[(V2, V2)]) -> Option<(SourceKind, V2)> {
    if samples.len() < 2 {
        return None;
    }
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, f) in samples {
        let w = f.len();
        let d = V2 {
            x: f.x / w,
            y: f.y / w,
        };
        let (m11, m12, m22) = (1.0 - d.x * d.x, -d.x * d.y, 1.0 - d.y * d.y);
        a11 += w * m11;
        a12 += w * m12;
        a22 += w * m22;
        b1 += w * (m11 * p.x + m12 * p.y);
        b2 += w * (m12 * p.x + m22 * p.y);
    }
    let det = a11 * a22 - a12 * a12;
    if det.abs() < 1e-6 {
        return None;
    }
    let h = V2 {
        x: (a22 * b1 - a12 * b2) / det,
        y: (a11 * b2 - a12 * b1) / det,
    };
    let s: f64 = samples
        .iter()
        .map(|(p, f)| (f.x * (p.x - h.x) + f.y * (p.y - h.y)) / f.len())
        .sum();
    Some((
        if s > 0.0 {
            SourceKind::Repeller
        } else {
            SourceKind::Attractor
        },
        h,
    ))
}

pub fn report(level: &Level) -> ScoutReport {
    let spec = ScoutSpec::from_level(level);
    let n = spec.rules.pool.len();
    let opts = spec.options();
    let visible_pick = spec.pick_in(&spec.level.field);
    let mut r = ScoutReport {
        entries: n,
        streak: spec.rules.streak,
        visible_exit: visible_pick,
        ..Default::default()
    };
    let (mut tol_ok, mut tol_n) = (0usize, 0usize);
    let mut winner_sets: Vec<Vec<usize>> = vec![];
    for a in 0..n {
        let truth_field = spec.truth_field(a);
        let wins = spec.winners(a);
        r.exits.push(wins.first().copied());
        if visible_pick.is_some_and(|o| spec.try_option(&truth_field, o).0) {
            r.visible_right += 1;
        }
        // the reader: three scouts, triangulate, choose the option that works in the estimated field
        let mut samples = vec![];
        for (x, y) in READER_STARTS {
            let p = V2 {
                x: x.clamp(spec.rules.zone.min.x, spec.rules.zone.max.x),
                y: y.clamp(spec.rules.zone.min.y, spec.rules.zone.max.y),
            };
            samples.extend(spec.scout(a, p).pushes);
        }
        if samples.len() >= 2 {
            r.seen += 1;
        }
        // levels with several choices use the careful reader (the choice that survives the most nearby estimates)
        let careful = matches!(spec.rules.act, crate::level::ScoutAct::Seq(_));
        // an ordered control (the launch phase) is read by aiming at the middle of a window of working options
        let centered = matches!(spec.rules.act, crate::level::ScoutAct::Phase { .. });
        let right = |kind: SourceKind, h: V2| {
            let pick = if careful {
                spec.pick_robust(kind, h, TOLERANCE_ERR)
            } else if centered {
                spec.pick_center(&spec.field_with(kind, h))
            } else {
                spec.pick_in(&spec.field_with(kind, h))
            };
            pick.is_some_and(|o| spec.try_option(&truth_field, o).0)
        };
        if let Some((kind, h)) = estimate(&samples) {
            if right(kind, h) {
                r.reader_right += 1;
            }
            for i in 0..8 {
                let ang = i as f64 * std::f64::consts::TAU / 8.0;
                tol_n += 1;
                if right(
                    kind,
                    V2 {
                        x: h.x + TOLERANCE_ERR * ang.cos(),
                        y: h.y + TOLERANCE_ERR * ang.sin(),
                    },
                ) {
                    tol_ok += 1;
                }
            }
        } else {
            tol_n += 8;
        }
        winner_sets.push(wins);
    }
    r.tolerance = if tol_n == 0 {
        0.0
    } else {
        tol_ok as f64 / tol_n as f64
    };
    // every hidden source has a winning option and no option wins for two of them
    r.distinct = winner_sets.iter().all(|w| !w.is_empty())
        && (0..opts).all(|o| winner_sets.iter().filter(|w| w.contains(&o)).count() <= 1);
    let spec_n = spec.components().len();
    r.neutral_wins = (0..spec_n)
        .map(|i| {
            spec.neutral(i).map(|nz| {
                winner_sets
                    .iter()
                    .filter(|w| w.iter().any(|&o| spec.decode(o)[i] == nz))
                    .count()
            })
        })
        .collect();
    r.best_fixed = (0..opts)
        .map(|o| winner_sets.iter().filter(|w| w.contains(&o)).count())
        .max()
        .unwrap_or(0);
    r
}

/// For each of the four moves of the exit gates by `MOVE`: does the ablation still hold?
pub fn robustness(level: &Level) -> Vec<((f64, f64), bool)> {
    [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)]
        .iter()
        .map(|&(dx, dy)| ((dx, dy), report(&shifted(level, dx, dy)).ablation_holds()))
        .collect()
}

// ------------------------------------------------------------------ Experiment + Survey (`ScoutRules::dials`)
/// A reader expects to feel a marked place if the visible scout trail passes within this share of the distance at which
/// a push is first recorded.
pub const DIAL_REACH_SHARE: f64 = 0.85;

/// The distance beyond which a scout records no push from a source of strength `k` and width `sigma`.
pub fn felt_radius(k: f64, sigma: f64) -> f64 {
    (0..600)
        .rev()
        .map(|i| i as f64 * 0.01)
        .find(|&d| k * d * (-d * d / (2.0 * sigma * sigma)).exp() >= crate::modes::survey::PUSH_MIN)
        .unwrap_or(0.0)
}

/// The measures of a level whose scouts fly at a chosen dial setting. A *choice* is a (start, setting) pair on a grid of
/// the strip. A scout *feels* a hidden source if it records any push. The hidden source is *known* after two scouts if
/// either of them felt it, or if they felt every other marked place (elimination); otherwise the player guesses among
/// the places not ruled out.
#[derive(Clone, Debug, Default)]
pub struct DialReport {
    pub entries: usize,
    pub choices: usize,
    /// The main probe's true exit for each hidden source, and with no hidden source.
    pub exits: Vec<Option<usize>>,
    pub visible_exit: Option<usize>,
    pub distinct: bool,
    /// Feelings at the first two settings (the default and its neighbour): must be none.
    pub felt_near_default: usize,
    /// Choices that feel two or more places, so one scout would settle everything: must be none.
    pub single_resolving: usize,
    /// The fewest choices that feel any one place.
    pub least_covered: usize,
    /// Places for which the settings that feel them differ between start points.
    pub start_dependent: usize,
    /// Chance of knowing the source from two random different choices, and the share of such pairs that always know it.
    pub blind: f64,
    pub informative_pairs: f64,
    /// Settings at which two scouts (from different starts) are enough, so the dial need only be chosen once.
    pub one_setting_enough: usize,
    /// The same chance for a reader who picks the pair from the visible trails and the marked places.
    pub reader: f64,
    /// The reader's pair, as (start, setting).
    pub reader_pair: Vec<(V2, usize)>,
}

impl DialReport {
    /// The level is still a puzzle and still solvable (what the moved-geometry checks ask for).
    pub fn holds(&self) -> bool {
        self.distinct
            && self.felt_near_default == 0
            && self.single_resolving == 0
            && self.reader > 1.0 - 1e-9
    }
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if !self.distinct {
            f.push("two hidden sources share an exit");
        }
        if self.felt_near_default > 0 {
            f.push("a scout at or next to the default setting feels a source");
        }
        if self.single_resolving > 0 {
            f.push("one scout can settle all the places");
        }
        if self.least_covered < 3 {
            f.push("a place is felt by fewer than 3 choices");
        }
        if self.start_dependent < 2 {
            f.push("the useful setting hardly depends on the start");
        }
        if self.reader < 1.0 - 1e-9 {
            f.push("the reader does not always find the source");
        }
        if self.one_setting_enough > 0 {
            f.push("two scouts at one setting are enough");
        }
        if self.informative_pairs > 0.25 {
            f.push("random pairs of scouts are too often enough");
        }
        f
    }
}

/// The scout starts the dial measures use: a 3 by 5 grid over the strip.
pub fn dial_starts(spec: &ScoutSpec) -> Vec<V2> {
    let z = spec.rules.zone;
    let mut v = vec![];
    for i in 0..3 {
        for j in 0..5 {
            v.push(V2 {
                x: z.min.x + (z.max.x - z.min.x) * i as f64 / 2.0,
                y: z.min.y + (z.max.y - z.min.y) * j as f64 / 4.0,
            });
        }
    }
    v
}

pub fn dial_report(level: &Level) -> DialReport {
    let spec = ScoutSpec::from_level(level);
    let ru = &spec.rules;
    let n = ru.pool.len();
    let starts = dial_starts(&spec);
    let mut r = DialReport {
        entries: n,
        choices: starts.len() * ru.dials.len(),
        visible_exit: spec.visible_exit(),
        ..Default::default()
    };
    r.exits = (0..n).map(|e| spec.true_exit(e).0).collect();
    r.distinct = r.exits.iter().all(|e| e.is_some())
        && (0..n).all(|a| (0..a).all(|b| r.exits[a] != r.exits[b]));
    // felt and expected sets, one bit per place
    let reach = DIAL_REACH_SHARE * felt_radius(ru.k, ru.sigma);
    let mut felt = vec![];
    let mut expected = vec![];
    let mut closeness = vec![];
    for (si, &s) in starts.iter().enumerate() {
        for d in 0..ru.dials.len() {
            let mut bits = 0u32;
            for e in 0..n {
                if !spec.scout_at(e, s, d).pushes.is_empty() {
                    bits |= 1 << e;
                }
            }
            let t = level.run(&spec.scout_field(d), s, 0.0);
            let steps = ((ru.scout_time / t.dt).round() as usize).min(t.points.len() - 1);
            let near: Vec<f64> = ru
                .pool
                .iter()
                .map(|&(_, p)| {
                    t.points[..=steps]
                        .iter()
                        .map(|&q| (q - p).len())
                        .fold(f64::MAX, f64::min)
                })
                .collect();
            let want = (0..n)
                .filter(|&e| near[e] <= reach)
                .fold(0u32, |b, e| b | 1 << e);
            closeness.push(near.iter().copied().filter(|&d| d <= reach).sum::<f64>());
            felt.push((si, d, bits));
            expected.push(want);
        }
    }
    r.felt_near_default = felt
        .iter()
        .filter(|f| f.1 < 2)
        .map(|f| f.2.count_ones() as usize)
        .sum();
    r.single_resolving = felt.iter().filter(|f| f.2.count_ones() >= 2).count();
    r.least_covered = (0..n)
        .map(|e| felt.iter().filter(|f| f.2 & (1 << e) != 0).count())
        .min()
        .unwrap_or(0);
    r.start_dependent = (0..n)
        .filter(|&e| {
            let dials = |si: usize| {
                felt.iter()
                    .filter(|f| f.0 == si && f.2 & (1 << e) != 0)
                    .map(|f| f.1)
                    .collect::<Vec<_>>()
            };
            (1..starts.len()).any(|si| dials(si) != dials(0))
        })
        .count();
    // chance of knowing the hidden source after the two scouts whose feelings are `a` and `b`
    let known = |a: u32, b: u32| -> f64 {
        let seen = a | b;
        let unfelt = n as u32 - seen.count_ones();
        // felt ones are known; a single unfelt one is known by elimination; otherwise guess among the unfelt
        let hit = seen.count_ones() as f64;
        (hit + if unfelt == 0 { 0.0 } else { 1.0 }) / n as f64
    };
    let (mut sum, mut full, mut pairs) = (0.0, 0usize, 0usize);
    for i in 0..felt.len() {
        for j in 0..i {
            let k = known(felt[i].2, felt[j].2);
            sum += k;
            full += (k > 1.0 - 1e-9) as usize;
            pairs += 1;
        }
    }
    r.blind = sum / pairs as f64;
    r.informative_pairs = full as f64 / pairs as f64;
    r.one_setting_enough = (0..ru.dials.len())
        .filter(|&d| {
            let at: Vec<u32> = felt.iter().filter(|f| f.1 == d).map(|f| f.2).collect();
            at.iter()
                .any(|&a| at.iter().any(|&b| known(a, b) > 1.0 - 1e-9))
        })
        .count();
    // the reader: most places expected, then the trails that pass closest
    let mut best: Option<(u32, f64, usize, usize)> = None;
    for i in 0..felt.len() {
        for j in 0..i {
            let cover = (expected[i] | expected[j]).count_ones().min(n as u32 - 1);
            let c = closeness[i] + closeness[j];
            if best.is_none_or(|b| cover > b.0 || (cover == b.0 && c < b.1)) {
                best = Some((cover, c, i, j));
            }
        }
    }
    if let Some((_, _, i, j)) = best {
        r.reader = known(felt[i].2, felt[j].2);
        r.reader_pair = [i, j]
            .iter()
            .map(|&k| (starts[felt[k].0], felt[k].1))
            .collect();
    }
    r
}

/// The level with every marked place moved.
fn places_moved(level: &Level, dx: f64, dy: f64) -> Level {
    let mut l = level.clone();
    if let Rules::Scout(r) = &mut l.rules {
        for (_, p) in &mut r.pool {
            *p = V2 {
                x: p.x + dx,
                y: p.y + dy,
            };
        }
    }
    l
}

/// How many of the four moves keep `DialReport::holds`: `(marked places moved, exit gates moved)`.
pub fn dial_moves(level: &Level) -> (usize, usize) {
    let moves = [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)];
    (
        moves
            .iter()
            .filter(|&&(x, y)| dial_report(&places_moved(level, x, y)).holds())
            .count(),
        moves
            .iter()
            .filter(|&&(x, y)| dial_report(&shifted(level, x, y)).holds())
            .count(),
    )
}

/// Does this level's scouting use a dial?
pub fn is_dial_scout(level: &Level) -> bool {
    matches!(&level.rules, Rules::Scout(r) if !r.dials.is_empty())
}

fn dial_markdown(levels: &[&Level]) -> String {
    if levels.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n### Scout with a dial (Experiment + Survey)\n\nEach figure comes from every (start, setting) choice on a 3 by 5 grid of the strip (`validate_scout::dial_report`). *Known*: the chance that two scouts pin down which marked place holds the source, for two random choices and for a reader who picks from the visible trails. A scout *feels* a source if it records any push at all.\n\n| level | choices | felt at default or next | one scout enough | fewest choices per place | places whose setting depends on the start | known, random pair | pairs always enough | known, reader | settings enough on their own | moved places | moved gates |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for l in levels {
        let r = dial_report(l);
        let m = dial_moves(l);
        s.push_str(&format!(
            "| {} {} | {} | {} | {} | {} | {}/{} | {:.0}% | {:.0}% | {:.0}% | {} | {}/4 | {}/4 |\n",
            l.id,
            l.title,
            r.choices,
            r.felt_near_default,
            r.single_resolving,
            r.least_covered,
            r.start_dependent,
            r.entries,
            100.0 * r.blind,
            100.0 * r.informative_pairs,
            100.0 * r.reader,
            r.one_setting_enough,
            m.0,
            m.1
        ));
    }
    s
}

pub fn solvable(level: &Level) -> bool {
    if is_dial_scout(level) {
        let r = dial_report(level);
        return r.distinct && r.reader > 1.0 - 1e-9;
    }
    let r = report(level);
    r.entries > 0 && r.reader_right == r.entries
}

pub fn summarize(level: &Level) -> String {
    if is_dial_scout(level) {
        let r = dial_report(level);
        return format!(
            "{} marked places; exits {:?}; known after two scouts: random {:.0}%, reader {:.0}%",
            r.entries,
            r.exits,
            100.0 * r.blind,
            100.0 * r.reader
        );
    }
    let r = report(level);
    format!(
        "{} hidden sources; true exits {:?} (visible-only {:?}), distinct {}; reader right {}/{}, scouts felt the source {}/{}, tolerance {:.0}%, best fixed call right for {}",
        r.entries, r.exits, r.visible_exit, r.distinct, r.reader_right, r.entries, r.seen, r.entries, 100.0 * r.tolerance, r.best_fixed
    )
}

/// Markdown table for `cargo run --release --bin report -- --combo`.
pub fn markdown(levels: &[Level]) -> String {
    let mut s = String::from("\n### Scout, then call\n\nA hidden source from a pool (drawn at random each attempt, never the one just used) bends every flight. The reader launches three scouts at fixed starts, triangulates the source from the push they felt, and simulates the main probe with that estimate. *Tolerance* is the share of position errors of 0.3 in that estimate that still give the right exit.\n\n| level | hidden sources | winning option | visible-only right | best fixed call right | reader right | scouts felt it | tolerance | streak needed | robust to moved gates |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for l in levels.iter().filter(|l| !is_dial_scout(l)) {
        let r = report(l);
        let rob = robustness(l);
        let Rules::Scout(ru) = &l.rules else { continue };
        let spec = ScoutSpec::from_level(l);
        let _ = ru;
        let name = |e: &Option<usize>| e.map_or("none".to_string(), |i| spec.option_label(i));
        let exits = r.exits.iter().map(name).collect::<Vec<_>>().join(", ");
        s.push_str(&format!(
            "| {} {} | {} | {} | {}/{} | {}/{} | {}/{} | {}/{} | {:.0}% | {} | {}/4 |\n",
            l.id,
            l.title,
            r.entries,
            exits,
            r.visible_right,
            r.entries,
            r.best_fixed,
            r.entries,
            r.reader_right,
            r.entries,
            r.seen,
            r.entries,
            100.0 * r.tolerance,
            r.streak,
            rob.iter().filter(|(_, ok)| *ok).count()
        ));
    }
    let dialled: Vec<&Level> = levels.iter().filter(|l| is_dial_scout(l)).collect();
    s.push_str(&dial_markdown(&dialled));
    s
}

/// Is this a Scout level?
pub fn is_scout(level: &Level) -> bool {
    matches!(level.rules, Rules::Scout(_))
}
