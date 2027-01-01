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
use crate::level::{Level, Rules, ScoutAct};
use crate::modes::scout::ScoutGame;
use crate::modes::scout::ScoutSpec;
use crate::sim::{Outcome, RegionKind};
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
        // a delay is aimed the same way: the button that makes the two probes meet in the estimated field
        let nearest = spec.is_two_probe();
        let right = |kind: SourceKind, h: V2| {
            let pick = if careful {
                spec.pick_robust(kind, h, TOLERANCE_ERR)
            } else if nearest {
                spec.pick_nearest(&spec.field_with(kind, h))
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

// ------------------------------------------------------------------ two-choice sequences (`cmb-48`, `cmb-49`)
/// The small move of the target, and of the hidden sources, that a two-choice sequence must survive (besides `MOVE`).
pub const PAIR_NUDGE: f64 = 0.15;
/// The number of checks in `pair_score`.
pub const PAIR_CHECKS: usize = 13;

/// How a two-choice scout sequence does against its bars. One function, so that searches, refiners and tests cannot
/// drift apart.
#[derive(Clone, Debug, Default)]
pub struct PairScore {
    /// The level as built passes (without this nothing else counts).
    pub built: bool,
    /// Checks passed, of `PAIR_CHECKS`.
    pub passed: usize,
    /// How close the checks are to passing; only a guide for a refiner, never a bar.
    pub closeness: f64,
    pub failed: Vec<String>,
}

/// The bars: as built, each hidden source has exactly one winning pair; then, as built and with the target or the hidden
/// sources moved `PAIR_NUDGE` in four directions: the winners differ, the located-source reader is right every time,
/// the visible arrows never, no fixed choice more than once, tolerance at least 90%, and neither control's neutral
/// choice ever wins. Last, the report's own measure holds with the target moved `MOVE` in four directions.
pub fn pair_score(level: &Level) -> PairScore {
    let mut out = PairScore::default();
    let check = |out: &mut PairScore, l: &Level, what: String, extra: bool| {
        let m = report(l);
        let neutral = m.neutral_wins == [Some(0), Some(0)];
        let ok = extra
            && neutral
            && m.distinct
            && m.reader_right == m.entries
            && m.visible_right == 0
            && m.best_fixed == 1
            && m.tolerance >= 0.9;
        out.closeness += m.tolerance
            + m.reader_right as f64 / m.entries.max(1) as f64
            + 0.25 * f64::from(u8::from(neutral))
            + 0.25 * f64::from(u8::from(m.visible_right == 0))
            + 0.25 * f64::from(u8::from(m.best_fixed == 1));
        if ok {
            out.passed += 1;
        } else {
            out.failed.push(what);
        }
        ok
    };
    let spec = ScoutSpec::from_level(level);
    let single = (0..spec.rules.pool.len()).all(|e| spec.winners(e).len() == 1);
    out.built = check(&mut out, level, "as built".into(), single);
    if !out.built {
        return out;
    }
    let d = PAIR_NUDGE;
    for (x, y) in [(d, 0.0), (-d, 0.0), (0.0, d), (0.0, -d)] {
        let mv = crate::field::v2(x, y);
        let mut target = level.clone();
        for g in &mut target.regions {
            g.center = g.center + mv;
        }
        check(&mut out, &target, format!("target moved ({x}, {y})"), true);
        let mut sources = level.clone();
        if let Rules::Scout(r) = &mut sources.rules {
            for s in &mut r.pool {
                s.1 = s.1 + mv;
            }
        }
        check(
            &mut out,
            &sources,
            format!("sources moved ({x}, {y})"),
            true,
        );
    }
    for ((x, y), ok) in robustness(level) {
        if ok {
            out.passed += 1;
        } else {
            out.failed.push(format!("target moved ({x}, {y})"));
        }
        out.closeness += f64::from(u8::from(ok));
    }
    out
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
/// Measures for an `ScoutAct::ExitAt` level. Counts are out of `answers` (sources x asked settings).
#[derive(Clone, Debug, Default)]
pub struct AskReport {
    pub answers: usize,
    /// The true exit per asked setting, then per source.
    pub table: Vec<Vec<Option<usize>>>,
    /// At every asked setting the sources leave through different exits, and every source's exit depends on the setting.
    pub distinct: bool,
    /// Right answers from copying the nearest setting a scout can fly, below and above the asked one.
    pub copy_below: usize,
    pub copy_above: usize,
    /// Right answers from the visible arrows alone, and from the best single exit called every time.
    pub visible: usize,
    pub best_fixed: usize,
    /// Right answers for the reader: three scouts, triangulate, take the nearest marked place, simulate the asked setting.
    pub reader: usize,
    /// Share of the reader's answers that survive a position error of `TOLERANCE_ERR` in its estimate.
    pub tolerance: f64,
    /// Every source's exit moves by the same number of places from one asked setting to the next, so one learned
    /// pattern answers for all of them.
    pub same_pattern: bool,
}

impl AskReport {
    pub fn failures(&self) -> Vec<&'static str> {
        let third = self.answers / 3;
        let mut f = vec![];
        if !self.distinct {
            f.push("the source or the setting does not matter somewhere");
        }
        if self.copy_below > third || self.copy_above > third {
            f.push("copying a neighbouring setting works too often");
        }
        if self.visible > third {
            f.push("the visible arrows alone work too often");
        }
        if self.best_fixed > third + 1 {
            f.push("one fixed call works too often");
        }
        if self.same_pattern {
            f.push("every source follows the same pattern across the settings");
        }
        if self.reader < self.answers {
            f.push("the reader misses");
        }
        if self.tolerance < TOLERANCE_MIN {
            f.push("the answer is too sensitive to the estimated position");
        }
        f
    }
    pub fn holds(&self) -> bool {
        self.failures().is_empty()
    }
}

pub fn is_ask_scout(level: &Level) -> bool {
    matches!(&level.rules, Rules::Scout(r) if matches!(r.act, ScoutAct::ExitAt { .. }))
}

pub fn ask_report(level: &Level) -> AskReport {
    let spec = ScoutSpec::from_level(level);
    let ru = &spec.rules;
    let ScoutAct::ExitAt { asks } = &ru.act else {
        panic!("not an ExitAt level")
    };
    let n = ru.pool.len();
    let mut r = AskReport {
        answers: spec.entries(),
        ..Default::default()
    };
    let exit_at = |kind: SourceKind, pos: V2, dial: f64| {
        let mut f = spec.field_with(kind, pos);
        f.intensity = dial;
        spec.exit_in(&f).0
    };
    // the reader's estimate of each source, from three scouts at the default setting
    let found: Vec<Option<(usize, V2)>> = (0..n)
        .map(|e| {
            let mut samples = vec![];
            for (x, y) in READER_STARTS {
                let p = V2 {
                    x: x.clamp(ru.zone.min.x, ru.zone.max.x),
                    y: y.clamp(ru.zone.min.y, ru.zone.max.y),
                };
                samples.extend(spec.scout(e, p).pushes);
            }
            let (_, h) = estimate(&samples)?;
            let near = (0..n).min_by(|&a, &b| {
                (ru.pool[a].1 - h)
                    .len()
                    .total_cmp(&(ru.pool[b].1 - h).len())
            })?;
            Some((near, h))
        })
        .collect();
    let (mut tol_ok, mut tol_n) = (0, 0);
    for entry in 0..r.answers {
        let (kind, pos) = spec.hidden(entry);
        let ask = asks[entry / n];
        let truth = spec.true_exit(entry).0;
        if entry % n == 0 {
            r.table.push(vec![]);
        }
        r.table.last_mut().unwrap().push(truth);
        let right = |e: Option<usize>| truth.is_some() && e == truth;
        let below = ru
            .dials
            .iter()
            .copied()
            .filter(|&d| d < ask)
            .fold(None, |b: Option<f64>, d| Some(b.map_or(d, |b| b.max(d))));
        let above = ru
            .dials
            .iter()
            .copied()
            .filter(|&d| d > ask)
            .fold(None, |b: Option<f64>, d| Some(b.map_or(d, |b| b.min(d))));
        r.copy_below += below.is_some_and(|d| right(exit_at(kind, pos, d))) as usize;
        r.copy_above += above.is_some_and(|d| right(exit_at(kind, pos, d))) as usize;
        r.visible += right(spec.exit_in(&spec.level.field.with_intensity(ask)).0) as usize;
        if let Some((place, h)) = found[entry % n] {
            let (k, p) = ru.pool[place];
            r.reader += right(exit_at(k, p, ask)) as usize;
            for i in 0..8 {
                let a = i as f64 * std::f64::consts::TAU / 8.0;
                let off = V2 {
                    x: h.x + TOLERANCE_ERR * a.cos(),
                    y: h.y + TOLERANCE_ERR * a.sin(),
                };
                tol_ok += right(exit_at(k, off, ask)) as usize;
                tol_n += 1;
            }
        } else {
            tol_n += 8;
        }
    }
    r.tolerance = tol_ok as f64 / tol_n.max(1) as f64;
    r.distinct = r.table.iter().flatten().all(|e| e.is_some())
        && r.table
            .iter()
            .all(|row| (0..row.len()).all(|a| (0..a).all(|b| row[a] != row[b])))
        && (0..n).all(|s| r.table.iter().any(|row| row[s] != r.table[0][s]));
    let steps = |s: usize| -> Vec<Option<i64>> {
        r.table
            .windows(2)
            .map(|w| Some(w[1][s]? as i64 - w[0][s]? as i64))
            .collect()
    };
    r.same_pattern = (1..n).all(|s| steps(s) == steps(0));
    r.best_fixed = (0..ru.exits.len())
        .map(|x| r.table.iter().flatten().filter(|&&e| e == Some(x)).count())
        .max()
        .unwrap_or(0);
    r
}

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
    matches!(&level.rules, Rules::Scout(r) if !r.dials.is_empty()) && !is_ask_scout(level)
}

/// How many of the four moves of the exit gates, and of the marked places, keep every `ask_report` measure.
pub fn ask_moves(level: &Level) -> (usize, usize) {
    let moves = [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)];
    let count = |f: &dyn Fn(f64, f64) -> Level| {
        moves
            .iter()
            .filter(|&&(x, y)| ask_report(&f(x, y)).holds())
            .count()
    };
    (
        count(&|x, y| shifted(level, x, y)),
        count(&|x, y| places_moved(level, x, y)),
    )
}

fn ask_markdown(levels: &[&Level]) -> String {
    if levels.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n### Scout, then call at another setting (Survey + Predict + Experiment)\n\nEach attempt draws a hidden source and a setting no scout can fly at (`validate_scout::ask_report`). *Copying* counts the answers that the nearest setting below, or above, the asked one would give. The reader launches three scouts, takes the nearest marked place and simulates the asked setting. The last two columns count the moves (of four) after which every measure still holds.\n\n| level | answers | copying below / above | visible-only | best fixed call | reader right | tolerance | moved gates | moved places |\n|---|---|---|---|---|---|---|---|---|\n");
    for l in levels {
        let r = ask_report(l);
        let m = ask_moves(l);
        s.push_str(&format!(
            "| {} {} | {} | {}/{n} / {}/{n} | {}/{n} | {}/{n} | {}/{n} | {:.0}% | {}/4 | {}/4 |\n",
            l.id,
            l.title,
            r.answers,
            r.copy_below,
            r.copy_above,
            r.visible,
            r.best_fixed,
            r.reader,
            100.0 * r.tolerance,
            m.0,
            m.1,
            n = r.answers
        ));
    }
    s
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
    if is_intercept(level) {
        let r = intercept_report(level);
        return r.entries > 0 && r.winners.iter().all(|w| !w.is_empty()) && r.reader == r.entries;
    }
    if is_ask_scout(level) {
        return ask_report(level).holds();
    }
    if is_dial_scout(level) {
        let r = dial_report(level);
        return r.distinct && r.reader > 1.0 - 1e-9;
    }
    let r = report(level);
    r.entries > 0 && r.reader_right == r.entries
}

pub fn summarize(level: &Level) -> String {
    if is_intercept(level) {
        let r = intercept_report(level);
        return format!(
            "{} drone starts; drone exits {:?}; winning (pad, delay) per start {:?}; pads reach their own exit {}/{}; coarse reader right {}/{}, a reader that ignores the clock {}/{}; blind chance per attempt {:.3}",
            r.entries,
            r.gates,
            r.winners,
            r.pads_ok,
            r.pads_total,
            r.reader,
            r.entries,
            r.static_reader,
            r.entries,
            r.blind
        );
    }
    if is_ask_scout(level) {
        let r = ask_report(level);
        return format!(
            "{} answers; reader right {}/{}; copying a neighbouring setting right {} and {}",
            r.answers, r.reader, r.answers, r.copy_below, r.copy_above
        );
    }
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
    for l in levels
        .iter()
        .filter(|l| !is_dial_scout(l) && !is_ask_scout(l))
    {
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
    let asked: Vec<&Level> = levels.iter().filter(|l| is_ask_scout(l)).collect();
    s.push_str(&ask_markdown(&asked));
    s
}

/// Is this a Scout level?
pub fn is_scout(level: &Level) -> bool {
    matches!(level.rules, Rules::Scout(_)) && !is_intercept(level)
}

// ------------------------------------------------------------------ Survey + Synchronize (`ScoutAct::Delay`)
/// How far a hidden source is moved in the fork check: B must still go round the obstacle the same way.
pub const FORK_SHIFT: f64 = 0.5;
/// The smallest difference between two hidden sources' B travel times that the level must have (seconds).
pub const DELAY_MIN_GAP: f64 = 2.0;

/// Which way round the obstacle probe B goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelayRoute {
    TightOver,
    WideOver,
    Under,
}

/// The way round of a flight that reached the goal (`None` if it missed or grazed the obstacle, or sits between the
/// tight and wide bands): passes below the centre -> `Under`; above it at a clearance of at most 0.9 -> `TightOver`,
/// at least 1.2 -> `WideOver`.
pub fn delay_route(path: &[V2], obstacle: (V2, f64), reached: bool) -> Option<DelayRoute> {
    if !reached {
        return None;
    }
    let mut best = (f64::INFINITY, 0.0);
    for p in path {
        let d = p.dist(obstacle.0) - obstacle.1;
        if d < best.0 {
            best = (d, p.y - obstacle.0.y);
        }
    }
    let (c, side) = best;
    if side < 0.0 && c >= 0.2 {
        Some(DelayRoute::Under)
    } else if side >= 0.0 && (0.2..=0.9).contains(&c) {
        Some(DelayRoute::TightOver)
    } else if side >= 0.0 && c >= 1.2 {
        Some(DelayRoute::WideOver)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct DelayReport {
    /// B's travel time (seconds) at the winning delay of each hidden source (`None`: no winning delay).
    pub b_times: Vec<Option<f64>>,
    /// The way round the obstacle B goes at that winning delay.
    pub routes: Vec<Option<DelayRoute>>,
    /// The smallest difference between two sources' B travel times.
    pub min_gap: f64,
    /// Every source's winning flight has both probes at the goal.
    pub all_reach: bool,
    /// Pairs (hidden source, delay) that win; that the arrival band alone would admit (a probe that misses the goal is
    /// judged where it came closest to it); that reaching the goal alone would admit. Each condition must remove some.
    pub wins: usize,
    pub band_only: usize,
    pub reach_only: usize,
    /// Fork: of the hidden sources moved by `FORK_SHIFT` in eight directions, those for which B still goes the same
    /// way round (and reaches the goal) at the winning delay.
    pub fork_ok: usize,
    pub fork_total: usize,
    /// The share of (source, delay) pairs that win: what a random delay achieves per attempt.
    pub blind_pair: f64,
}

impl DelayReport {
    /// The three routes (tight over, wide over, under) each occur once among the hidden sources.
    pub fn routes_distinct(&self) -> bool {
        let mut seen: Vec<DelayRoute> = self.routes.iter().flatten().copied().collect();
        seen.sort_by_key(|r| *r as usize);
        seen.dedup();
        seen.len() == self.routes.len() && self.routes.iter().all(|r| r.is_some())
    }
    /// Each of the two conditions of the arrival test removes some pairs the other would admit.
    pub fn each_condition_prunes(&self) -> bool {
        self.wins < self.band_only && self.wins < self.reach_only
    }
}

pub fn is_delay_scout(level: &Level) -> bool {
    use crate::level::ScoutAct::{Delay, Meet};
    matches!(&level.rules, Rules::Scout(r) if match &r.act {
        Delay { .. } => true,
        // the two-probe tables need an obstacle, which the counter-source form (`cmb-47`) does not have
        Meet { sites, .. } => sites.is_empty(),
        _ => false,
    })
}

pub fn delay_report(level: &Level) -> DelayReport {
    let spec = ScoutSpec::from_level(level);
    let (crate::level::ScoutAct::Delay { band, .. } | crate::level::ScoutAct::Meet { band, .. }) =
        &spec.rules.act
    else {
        panic!("not a two-probe level")
    };
    let band = *band;
    let obstacle = level
        .regions
        .iter()
        .find(|r| r.kind == RegionKind::Hazard)
        .map(|r| (r.center, r.radius))
        .expect("a Delay level needs an obstacle (a hazard region)");
    let n = spec.rules.pool.len();
    let opts = spec.options();
    let mut r = DelayReport {
        all_reach: true,
        min_gap: f64::INFINITY,
        ..Default::default()
    };
    for a in 0..n {
        let field = spec.truth_field(a);
        let wins = spec.winners(a);
        let first = wins.first().copied();
        match first {
            Some(o) => {
                let d = spec.delay_detail(&field, o);
                r.b_times.push(Some(d.b_time));
                r.routes.push(delay_route(&d.b_path, obstacle, d.b_reached));
                r.all_reach &= d.a_reached && d.b_reached;
            }
            None => {
                r.b_times.push(None);
                r.routes.push(None);
                r.all_reach = false;
            }
        }
        for o in 0..opts {
            let d = spec.delay_detail(&field, o);
            r.wins += d.ok as usize;
            r.reach_only += (d.a_reached && d.b_reached) as usize;
            r.band_only += ((d.b_band_time - d.a_band_time).abs() <= band + 1e-9) as usize;
        }
        // fork: shift this hidden source and look at which way round B goes at the winning delay
        if let Some(o) = first {
            let (kind, pos) = spec.hidden(a);
            let base = r.routes[a];
            for i in 0..8 {
                let ang = i as f64 * std::f64::consts::TAU / 8.0;
                let q = V2 {
                    x: pos.x + FORK_SHIFT * ang.cos(),
                    y: pos.y + FORK_SHIFT * ang.sin(),
                };
                let d = spec.delay_detail(&spec.field_with(kind, q), o);
                r.fork_total += 1;
                if base.is_some() && delay_route(&d.b_path, obstacle, d.b_reached) == base {
                    r.fork_ok += 1;
                }
            }
        }
    }
    let times: Vec<f64> = r.b_times.iter().flatten().copied().collect();
    for i in 0..times.len() {
        for j in (i + 1)..times.len() {
            r.min_gap = r.min_gap.min((times[i] - times[j]).abs());
        }
    }
    if !r.min_gap.is_finite() {
        r.min_gap = 0.0;
    }
    r.blind_pair = r.wins as f64 / (n * opts).max(1) as f64;
    r
}

/// The target and the obstacle each moved by `MOVE` in four directions: does the ablation still hold, and is every
/// hidden source still located within tolerance? (The delay options stay the same buttons.)
pub fn delay_moves(level: &Level) -> Vec<(&'static str, (f64, f64), ScoutReport)> {
    let mut out = vec![];
    for (name, kind) in [
        ("target", RegionKind::Target),
        ("obstacle", RegionKind::Hazard),
    ] {
        for (dx, dy) in [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)] {
            out.push((
                name,
                (dx, dy),
                report(&crate::validate_combo::shifted_kind(level, dx, dy, kind)),
            ));
        }
    }
    out
}

// ------------------------------------------------------------------ Predict + Synchronize (`ScoutAct::Intercept`)
/// The step of the coarse reader that extends the drone's stub along the arrows (seconds).
pub const INTERCEPT_READER_STEP: f64 = 1.0;

pub fn is_intercept(level: &Level) -> bool {
    matches!(&level.rules, Rules::Scout(r) if matches!(r.act, crate::level::ScoutAct::Intercept { .. }))
}

#[derive(Clone, Debug, Default)]
pub struct InterceptReport {
    pub entries: usize,
    /// The exit the drone reaches from each start.
    pub gates: Vec<Option<usize>>,
    /// The winning options (pad x delays + delay) for each start.
    pub winners: Vec<Vec<usize>>,
    /// Pads whose probe reaches its own exit at every launch delay (of all pad x delay combinations).
    pub pads_ok: usize,
    pub pads_total: usize,
    pub distinct_gates: bool,
    /// The most starts one fixed (pad, delay) wins; the most starts one pad can win with some delay; the starts the
    /// default delay wins with some pad.
    pub best_fixed: usize,
    pub best_pad: usize,
    pub default_wins: usize,
    /// Winning delays that two starts share.
    pub overlap_delays: usize,
    /// Starts whose exit changes with the clock at which the drone is released (two phases of the pulse give two exits).
    pub clock_starts: usize,
    /// The coarse reader (the stub extended in steps of `INTERCEPT_READER_STEP` along the arrows at the right clock, then
    /// arrival times matched); at half the step; and one that reads the arrows of the clock at the end of the stub only.
    pub reader: usize,
    pub reader_fine: usize,
    pub static_reader: usize,
    /// Starts for which a straight continuation of the stub ends at the right exit.
    pub straight: usize,
    /// The share of (start, option) pairs that win: what a random pad and delay achieves per attempt.
    pub blind: f64,
    /// Attempts a player needs who memorises one (pad, delay) per start after the first miss (mean and worst of 300
    /// seeds), the weak point of a pool of three starts.
    pub memoriser_mean: f64,
    pub memoriser_max: usize,
}

/// The coarse reader's flight: Euler steps of `step` seconds from `p0` at clock `t0` along the arrows (those of the clock
/// at each step, or of `t0` throughout if `frozen`); the first step that touches an exit gives (exit, arrival).
fn euler_flight(level: &Level, p0: V2, t0: f64, step: f64, frozen: bool) -> Option<(usize, f64)> {
    let (mut p, mut t) = (p0, t0);
    for _ in 0..60 {
        let v = level.field.eval(p, if frozen { t0 } else { t });
        let q = p + v * step;
        let mut hit: Option<(usize, f64)> = None;
        for (i, r) in level.regions.iter().enumerate() {
            if r.kind != RegionKind::Exit {
                continue;
            }
            let (d, _) = crate::sim::seg_point(p, q, r.center);
            if d <= r.radius {
                let ab = q - p;
                let len2 = ab.x * ab.x + ab.y * ab.y;
                let f = if len2 > 1e-12 {
                    (((r.center.x - p.x) * ab.x + (r.center.y - p.y) * ab.y) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if hit.is_none_or(|(_, hf)| f < hf) {
                    hit = Some((i, f));
                }
            }
        }
        if let Some((i, f)) = hit {
            return Some((i, t + step * f));
        }
        p = q;
        t += step;
        if p.x.abs() > 6.0 || p.y.abs() > 4.0 {
            return None;
        }
    }
    None
}

/// The option (pad x delays + delay) the coarse reader chooses for drone start `entry`: it extends the stub from its end
/// in Euler steps of `step` seconds along the arrows (those of the clock at each step, or of the stub's end clock only
/// if `frozen`), takes the pad of the exit it reaches, then the delay whose predicted arrival is nearest the drone's.
pub fn intercept_pick(
    level: &Level,
    spec: &ScoutSpec,
    entry: usize,
    step: f64,
    frozen: bool,
) -> Option<usize> {
    let crate::level::ScoutAct::Intercept {
        pads,
        delays,
        reveal,
        ..
    } = &spec.rules.act
    else {
        return None;
    };
    let stub = spec.stub(entry);
    let &end = stub.last()?;
    let (g, at) = euler_flight(level, end, *reveal, step, frozen)?;
    if g >= pads.len() {
        return None;
    }
    let mut best: Option<(usize, f64)> = None;
    for (d, &delay) in delays.iter().enumerate() {
        if let Some((pg, pt)) = euler_flight(level, pads[g], delay, step, frozen) {
            if pg == g && best.is_none_or(|(_, bg)| (pt - at).abs() < bg) {
                best = Some((d, (pt - at).abs()));
            }
        }
    }
    best.map(|(d, _)| g * delays.len() + d)
}

/// The reader's pick for each start of an Intercept level at the standard step (for tests that play it).
pub fn intercept_reader_pick(level: &Level, entry: usize) -> Option<usize> {
    intercept_pick(
        level,
        &ScoutSpec::from_level(level),
        entry,
        INTERCEPT_READER_STEP,
        false,
    )
}

/// Does this geometry keep the ablation: every start has a winning (pad, delay), the exits are distinct, the winning
/// delays are disjoint, the default delay wins none, and every pad reaches its own exit at every delay?
pub fn intercept_ablation_holds(level: &Level) -> bool {
    let r = intercept_report_with(level, 0);
    r.distinct_gates
        && r.winners.iter().all(|w| !w.is_empty())
        && r.overlap_delays == 0
        && r.default_wins == 0
        && r.pads_ok == r.pads_total
}

/// The report with the memoriser simulated over 300 seeds.
pub fn intercept_report(level: &Level) -> InterceptReport {
    intercept_report_with(level, 300)
}

/// The report; the memoriser is simulated over `seeds` seeds (0: skipped).
pub fn intercept_report_with(level: &Level, seeds: u64) -> InterceptReport {
    let spec = ScoutSpec::from_level(level);
    let crate::level::ScoutAct::Intercept {
        starts,
        pads,
        delays,
        ..
    } = spec.rules.act.clone()
    else {
        panic!("not an Intercept level")
    };
    let nd = delays.len();
    let n = starts.len();
    let mut r = InterceptReport {
        entries: n,
        pads_total: pads.len() * nd,
        ..Default::default()
    };
    for e in 0..n {
        r.gates.push(spec.intercept_flights(e, 0).drone_gate);
        r.winners.push(spec.winners(e));
    }
    for p in 0..pads.len() {
        for d in 0..nd {
            r.pads_ok += (spec.intercept_flights(0, p * nd + d).probe_gate == Some(p)) as usize;
        }
    }
    let gs: Vec<usize> = r.gates.iter().flatten().copied().collect();
    r.distinct_gates = gs.len() == n && (0..n).all(|i| (i + 1..n).all(|j| gs[i] != gs[j]));
    r.best_fixed = (0..spec.options())
        .map(|o| r.winners.iter().filter(|w| w.contains(&o)).count())
        .max()
        .unwrap_or(0);
    r.best_pad = (0..pads.len())
        .map(|p| {
            r.winners
                .iter()
                .filter(|w| w.iter().any(|&o| o / nd == p))
                .count()
        })
        .max()
        .unwrap_or(0);
    let default = spec.neutral(1);
    r.default_wins = r
        .winners
        .iter()
        .filter(|w| w.iter().any(|&o| Some(o % nd) == default))
        .count();
    for i in 0..n {
        for j in (i + 1)..n {
            r.overlap_delays += r.winners[i]
                .iter()
                .filter(|&&o| r.winners[j].iter().any(|&q| q % nd == o % nd))
                .count();
        }
    }
    for &start in &starts {
        let mut seen = std::collections::BTreeSet::new();
        for clock in 0..12 {
            let t = level.run(&level.field, start, clock as f64);
            if let Outcome::Reached(g) = t.outcome {
                seen.insert(g);
            }
        }
        r.clock_starts += (seen.len() >= 2) as usize;
    }
    let reader = |step: f64, frozen: bool| -> usize {
        (0..n)
            .filter(|&e| {
                intercept_pick(level, &spec, e, step, frozen)
                    .is_some_and(|o| r.winners[e].contains(&o))
            })
            .count()
    };
    r.reader = reader(INTERCEPT_READER_STEP, false);
    r.reader_fine = reader(INTERCEPT_READER_STEP / 2.0, false);
    r.static_reader = reader(INTERCEPT_READER_STEP, true);
    for e in 0..n {
        let stub = spec.stub(e);
        if stub.len() < 3 {
            continue;
        }
        let (a, b) = (stub[stub.len() - 2], stub[stub.len() - 1]);
        let dir = b - a;
        let len = (dir.x * dir.x + dir.y * dir.y).sqrt().max(1e-9);
        let dir = V2 {
            x: dir.x / len,
            y: dir.y / len,
        };
        let mut best = (f64::INFINITY, usize::MAX);
        for (i, reg) in level.regions.iter().enumerate() {
            if reg.kind != RegionKind::Exit {
                continue;
            }
            let v = reg.center - b;
            let along = v.x * dir.x + v.y * dir.y;
            let perp = (v.x * dir.y - v.y * dir.x).abs();
            if along > 0.0 && perp < best.0 {
                best = (perp, i);
            }
        }
        r.straight += (Some(best.1) == r.gates[e]) as usize;
    }
    let total: usize = r.winners.iter().map(|w| w.len()).sum();
    r.blind = total as f64 / (n * spec.options()).max(1) as f64;
    // the memoriser: tries pad A with the default delay for a start it has not met, learns the right answer from the
    // first miss (the game shows it), then repeats it
    let (mut sum, mut worst) = (0usize, 0usize);
    for seed in 0..seeds {
        let mut g = ScoutGame::with_seed(level.clone(), seed);
        let mut known: Vec<Option<usize>> = vec![None; n];
        let mut attempts = 0;
        while !g.won && attempts < 100 {
            let e = g.entry();
            attempts += 1;
            let choice = known[e].unwrap_or(0);
            if g.call(choice) != Ok(true) {
                known[e] = spec.winners(e).first().copied();
            }
            g.next_attempt();
        }
        sum += attempts;
        worst = worst.max(attempts);
    }
    r.memoriser_mean = sum as f64 / seeds.max(1) as f64;
    r.memoriser_max = worst;
    r
}

/// The drone starts and the exit gates each moved by `MOVE` in four directions (all gates together, all starts together):
/// does every start still have a winning (pad, delay), distinct exits, disjoint winning delays, no win at the default
/// delay, and does every pad still reach its own exit at every delay?
pub fn intercept_moves(level: &Level) -> Vec<(&'static str, (f64, f64), bool)> {
    let mut out = vec![];
    for (what, gates) in [("gates", true), ("starts", false)] {
        for (dx, dy) in [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)] {
            let mut l = level.clone();
            if gates {
                for reg in l.regions.iter_mut().filter(|r| r.kind == RegionKind::Exit) {
                    reg.center = reg.center + V2 { x: dx, y: dy };
                }
            } else if let Rules::Scout(sr) = &mut l.rules {
                if let crate::level::ScoutAct::Intercept { starts, .. } = &mut sr.act {
                    for s in starts.iter_mut() {
                        *s = *s + V2 { x: dx, y: dy };
                    }
                }
            }
            out.push((what, (dx, dy), intercept_ablation_holds(&l)));
        }
    }
    out
}
