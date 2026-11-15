//! Search for `cmb-39` (Survey + Steer + Tempo): scout the hidden source, then choose a launch phase and one gust.
//!
//! `cargo run --release --example search_cmb39 -- <seed> <seconds>`
//!
//! Selection rather than sampling, as for `cmb-29`: for each sampled field and every candidate hidden source, the
//! winning (phase, single gust) pairs are computed once, for the target and for the target moved four ways. Pools of
//! three sources with their gust plans are then enumerated, and only those that pass the set tests get the full report
//! (`validate_scout::report`, the reader included) and the robustness check.
use std::f64::consts::TAU;
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{GustDirs, Level, Rules, ScoutAct, ScoutRules};
use vfield::modes::steer::{Action, SteerSpec};
use vfield::sim::{seg_point, Rect, Region};
use vfield::validate_scout::{report, robustness};
use vfield::*;

const PHASES: usize = 12; // 0, 1, ... 11 s
const BEATS: usize = 14; // long enough to cross the field
const GUST_BEATS: usize = 6;
const DIRS: usize = 8;
const MOVES: [(f64, f64); 5] = [(0.0, 0.0), (0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        ((a + (b - a) * self.next()) * 100.0).round() / 100.0
    }
}

/// Plan `p`: 0 is no gust; otherwise one gust, direction `(p - 1) % 8` at beat `(p - 1) / 8`.
fn plan(p: usize) -> Vec<Option<usize>> {
    let mut v = vec![None; BEATS];
    if p > 0 {
        v[(p - 1) / DIRS] = Some((p - 1) % DIRS);
    }
    v
}
const PLANS: usize = 1 + GUST_BEATS * DIRS;

/// Winning phases as bits, per target variant.
type Masks = [u16; 5];

fn run3(m: u16) -> bool {
    // three adjacent phases, round the cycle
    (0..PHASES).any(|i| (0..3).all(|j| m >> ((i + j) % PHASES) & 1 == 1))
}

#[allow(clippy::too_many_arguments)]
fn level_of(
    field: Field,
    target: V2,
    radius: f64,
    pool: Vec<(SourceKind, V2)>,
    plans: &[usize],
    k: f64,
    strength: f64,
) -> Level {
    let mut l = levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-29")
        .unwrap();
    l.field = field;
    l.regions = vec![Region::target(target.x, target.y, radius)];
    if let Rules::Scout(r) = &mut l.rules {
        *r = ScoutRules {
            act: ScoutAct::Seq(vec![
                ScoutAct::Phase {
                    phases: (0..PHASES).map(|i| i as f64).collect(),
                    goal: 0,
                },
                ScoutAct::Plan {
                    plans: plans.iter().map(|&p| plan(p)).collect(),
                    goal: 0,
                    dirs: GustDirs::Eight,
                    strength,
                    beat_time: 1.0,
                },
            ]),
            pool,
            k,
            sigma: 0.8,
            ..r.clone()
        };
    }
    l
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).map_or(1, |s| s.parse().unwrap());
    let secs: f64 = args.get(2).map_or(60.0, |s| s.parse().unwrap());
    let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let t0 = Instant::now();
    let template = levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-11")
        .unwrap();
    let mut base = SteerSpec::from_level(&template);
    base.regions.clear();
    base.gates.clear();
    base.start = v2(-5.0, 0.0);
    base.beats = BEATS;
    base.budget = 1;
    base.beat_time = 1.0;
    base.dirs = GustDirs::Eight;
    base.period = Some(12.0);
    base.cfg.bounds = Rect::new(-6.0, -4.0, 6.0, 4.0);
    let places: Vec<V2> = [-2.5, -0.8, 0.9, 2.4]
        .iter()
        .flat_map(|&x| [-1.8, -0.7, 0.7, 1.8].iter().map(move |&y| v2(x, y)))
        .collect();
    let cands: Vec<(SourceKind, V2)> = [SourceKind::Repeller, SourceKind::Attractor]
        .iter()
        .flat_map(|&k| places.iter().map(move |&p| (k, p)))
        .collect();

    let (mut fields, mut usable_total, mut set_ok, mut reported, mut passed) = (0, 0, 0u64, 0, 0);
    let (mut with_three, mut base_sets) = (0usize, 0u64);
    let mut fails = std::collections::BTreeMap::<&str, usize>::new();
    while t0.elapsed().as_secs_f64() < secs {
        fields += 1;
        let stream = v2(rng.range(0.9, 1.4), rng.range(-0.25, 0.25));
        let push = rng.range(0.4, 1.2);
        let phase = rng.range(0.0, 6.28);
        let target = v2(4.5, rng.range(-1.2, 1.2));
        let radius = rng.range(0.8, 1.0);
        let strength = rng.range(0.8, 1.6);
        let k = 3.0;
        let field = Field::new()
            .fixed(Term::Uniform(stream))
            .fixed(Term::Modulated {
                inner: Box::new(Term::Uniform(v2(0.0, 1.0))),
                offset: 0.0,
                amp: push,
                omega: TAU / 12.0,
                phase,
            });
        // wins[c][p]
        let mut wins: Vec<Vec<Masks>> = vec![vec![[0; 5]; PLANS]; cands.len()];
        for (c, &(kind, pos)) in cands.iter().enumerate() {
            let mut sp = base.clone();
            sp.field = field.clone().fixed(kind.term(pos, k, 0.8));
            sp.strength = strength;
            for ph in 0..PHASES {
                sp.clock0 = ph as f64;
                for p in 0..PLANS {
                    let acts: Vec<Action> = plan(p)
                        .iter()
                        .map(|a| a.map_or(Action::Wait, Action::Gust))
                        .collect();
                    // replay stops with an error once the run has ended; step until then
                    let mut s = sp.initial();
                    let mut prev = s.pos;
                    let mut hit = 0u8;
                    for a in acts {
                        let Ok(b) = sp.advance(&s, a) else { break };
                        for &q in &b.points {
                            for (v, m) in MOVES.iter().enumerate() {
                                let t = target + v2(m.0, m.1);
                                if (q.x - t.x).abs() < radius + 0.2
                                    && seg_point(prev, q, t).0 <= radius
                                {
                                    hit |= 1 << v;
                                }
                            }
                            prev = q;
                        }
                        s = b.next;
                    }
                    for v in 0..5 {
                        if hit >> v & 1 == 1 {
                            wins[c][p][v] |= 1 << ph;
                        }
                    }
                }
            }
        }
        // a (source, plan) is usable if no gust never wins, phase 0 never wins, and the plan's window is 3 wide
        let usable: Vec<(usize, usize)> = (0..cands.len())
            .filter(|&c| wins[c][0][0] == 0)
            .flat_map(|c| (1..PLANS).map(move |p| (c, p)))
            .filter(|&(c, p)| wins[c][p][0] & 1 == 0 && run3(wins[c][p][0]))
            .collect();
        usable_total += usable.len();
        let mut distinct_c: Vec<usize> = usable.iter().map(|u| u.0).collect();
        distinct_c.dedup();
        with_three += usize::from(distinct_c.len() >= 3);
        // does plan q keep source c's neutrals closed?
        let clean = |c: usize, q: usize| wins[c][q][0] & 1 == 0;
        let mut tried_here = 0;
        'pools: for (i, &(a, pa)) in usable.iter().enumerate() {
            for (j, &(b, pb)) in usable.iter().enumerate().skip(i + 1) {
                if cands[a].1 == cands[b].1 || a == b || pa == pb {
                    continue;
                }
                if !(clean(a, pb) && clean(b, pa)) {
                    continue;
                }
                if (0..5).any(|v| {
                    wins[a][pa][v] & wins[b][pa][v] != 0 || wins[a][pb][v] & wins[b][pb][v] != 0
                }) {
                    continue;
                }
                for &(c, pc) in usable.iter().skip(j + 1) {
                    let src = [a, b, c];
                    let pl = [pa, pb, pc];
                    if a == c
                        || b == c
                        || pc == pa
                        || pc == pb
                        || cands[c].1 == cands[a].1
                        || cands[c].1 == cands[b].1
                    {
                        continue;
                    }
                    if src.iter().all(|&s| cands[s].0 == cands[a].0) {
                        continue; // both kinds in the pool
                    }
                    if src.iter().any(|&s| pl.iter().any(|&q| !clean(s, q))) {
                        continue;
                    }
                    let disjoint = |v: usize| {
                        pl.iter().all(|&q| {
                            wins[a][q][v] & wins[b][q][v] == 0
                                && wins[a][q][v] & wins[c][q][v] == 0
                                && wins[b][q][v] & wins[c][q][v] == 0
                        }) && src.iter().all(|&s| pl.iter().any(|&q| wins[s][q][v] != 0))
                    };
                    if !disjoint(0) {
                        continue;
                    }
                    base_sets += 1;
                    // no phase and no plan works for all three
                    let phases_of = |s: usize| pl.iter().fold(0u16, |m, &q| m | wins[s][q][0]);
                    if src.iter().fold(u16::MAX, |m, &s| m & phases_of(s)) != 0
                        || pl.iter().any(|&q| src.iter().all(|&s| wins[s][q][0] != 0))
                    {
                        continue;
                    }
                    if !(1..5).all(disjoint) {
                        continue;
                    }
                    set_ok += 1;
                    if tried_here >= 4 {
                        break 'pools;
                    }
                    // the fourth plan: one that wins for no source in the pool
                    let Some(decoy) = (1..PLANS)
                        .find(|&q| !pl.contains(&q) && src.iter().all(|&s| wins[s][q][0] == 0))
                    else {
                        continue;
                    };
                    tried_here += 1;
                    reported += 1;
                    let mut plans = vec![pa, pb, pc, decoy];
                    plans.sort_unstable_by_key(|&q| (rng.0.rotate_left(q as u32) % 97, q));
                    let pool: Vec<(SourceKind, V2)> = src.iter().map(|&s| cands[s]).collect();
                    let l = level_of(
                        field.clone(),
                        target,
                        radius,
                        pool.clone(),
                        &plans,
                        k,
                        strength,
                    );
                    let r = report(&l);
                    for (bad, why) in [
                        (!r.distinct, "one option wins for two sources"),
                        (r.visible_right >= 2, "visible-only call"),
                        (r.reader_right < 3, "reader"),
                        (r.seen < 3, "scouts miss a source"),
                        (r.tolerance < 0.8, "tolerance below 0.8"),
                        (!r.controls_needed(), "a neutral choice wins"),
                    ] {
                        if bad {
                            *fails.entry(why).or_default() += 1;
                        }
                    }
                    if r.ablation_holds() && r.controls_needed() {
                        let rob = robustness(&l).iter().filter(|x| x.1).count();
                        if rob < 4 {
                            *fails.entry("moved target").or_default() += 1;
                            continue;
                        }
                        passed += 1;
                        println!(
                            "PASS stream ({}, {}) push {push} phase {phase} target (4.5, {}) r {radius} gust {strength} pool {:?} plans {:?} | tol {:.2} reader {} visible {} fixed {} windows {:?}",
                            stream.x, stream.y, target.y,
                            pool.iter().map(|(k, p)| format!("{} ({},{})", k.short(), p.x, p.y)).collect::<Vec<_>>(),
                            plans,
                            r.tolerance, r.reader_right, r.visible_right, r.best_fixed,
                            src.iter().zip(pl).map(|(&s, q)| wins[s][q][0].count_ones()).collect::<Vec<_>>()
                        );
                        break 'pools;
                    }
                }
            }
        }
    }
    println!(
        "seed {seed}: {fields} fields, {with_three} with three usable sources ({usable_total} usable source-plan pairs); {base_sets} disjoint pools at the target, {set_ok} also complementary and disjoint under all moves; {reported} reported, {passed} pass everything"
    );
    for (w, n) in &fails {
        println!("  {n:>6} reported pools fail: {w}");
    }
}
