//! Second search for `cmb-40` (Survey + Steer + Experiment) and `cmb-41` (Survey + Position + Experiment), by selection:
//! `cargo run --release --example search_cmb40_41 -- <40|41> <seed> <seconds>`
//!
//! The first searches (`search_cmb40.rs`, `search_cmb41.rs`) fixed the hidden-source places and the listed choices in
//! advance. Here each sampled field is flown once for every candidate hidden source (both kinds, many places), every
//! value of the first control (a single gust, or a start) and every dial setting; the three hidden sources and the listed
//! values are then enumerated from the results. The bar is the one those searches set: the neutral choices never win,
//! each source has its own value of both controls, and all of it holds with the target or the obstacles moved by 0.3 in
//! four directions. Survivors are judged by `validate_scout::report` on all nine layouts (reader 3 of 3, tolerance 90%).
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{GustDirs, Level, Rules, ScoutAct, ScoutRules};
use vfield::modes::scout::ScoutSpec;
use vfield::modes::steer::{Action, SteerSpec};
use vfield::sim::{seg_point, simulate, Rect, Region};
use vfield::validate_scout::{felt_radius, report};
use vfield::*;

const DIALS: [f64; 7] = [1.0, 0.25, 0.5, 1.5, 2.0, 2.5, 3.0]; // the first is the default
const BEATS: usize = 14;
const GUST_BEATS: usize = 6;
const TOL: f64 = 0.9;
const V: usize = 9; // the design, then target moved four ways, then obstacles moved four ways
const MOVES: [(f64, f64); 4] = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)];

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

/// Start heights of `cmb-41`; index 0 is the default.
const STARTS: [f64; 11] = [0.0, -2.5, -2.0, -1.5, -1.0, -0.5, 0.5, 1.0, 1.5, 2.0, 2.5];

/// Gust `p` of `cmb-40`: 0 is none, otherwise direction `(p - 1) % 8` at beat `(p - 1) / 8`.
fn plan(p: usize) -> Vec<Option<usize>> {
    let mut v = vec![None; BEATS];
    if p > 0 {
        v[(p - 1) / 8] = Some((p - 1) % 8);
    }
    v
}

struct Design {
    field: Field,
    target: V2,
    radius: f64,
    obstacles: Vec<(V2, f64)>,
    k: f64,
    sigma: f64,
    strength: f64,
}

impl Design {
    /// Layout `v`: the target and the obstacles, one of them moved for `v > 0`.
    fn layout(&self, v: usize) -> (V2, Vec<(V2, f64)>) {
        let shift = |m: usize| v2(MOVES[m].0, MOVES[m].1);
        let t = if (1..5).contains(&v) {
            self.target + shift(v - 1)
        } else {
            self.target
        };
        let o = self
            .obstacles
            .iter()
            .map(|&(c, r)| (if v >= 5 { c + shift(v - 5) } else { c }, r))
            .collect();
        (t, o)
    }
    /// The level with the listed values: `xs` are gusts (`cmb-40`) or starts (`cmb-41`), `ds` the dial settings.
    fn level(
        &self,
        which: u32,
        v: usize,
        pool: &[(SourceKind, V2)],
        xs: &[usize],
        ds: &[usize],
    ) -> Level {
        let mut l = levels::combo_levels()
            .into_iter()
            .find(|l| l.id == "cmb-29")
            .unwrap();
        let (t, obs) = self.layout(v);
        l.field = self.field.clone();
        l.regions = vec![Region::target(t.x, t.y, self.radius)];
        l.regions
            .extend(obs.iter().map(|&(c, r)| Region::hazard(c.x, c.y, r)));
        let dial = ScoutAct::Dial {
            levels: std::iter::once(0)
                .chain(ds.iter().copied())
                .map(|d| DIALS[d])
                .collect(),
            goal: 0,
        };
        let first = if which == 40 {
            ScoutAct::Plan {
                plans: xs.iter().map(|&p| plan(p)).collect(),
                goal: 0,
                dirs: GustDirs::Eight,
                strength: self.strength,
                beat_time: 1.0,
            }
        } else {
            ScoutAct::Release {
                starts: std::iter::once(0)
                    .chain(xs.iter().copied())
                    .map(|s| v2(-5.0, STARTS[s]))
                    .collect(),
                goal: 0,
            }
        };
        if let Rules::Scout(r) = &mut l.rules {
            *r = ScoutRules {
                act: ScoutAct::Seq(vec![first, dial]),
                start: v2(-5.0, 0.0),
                pool: pool.to_vec(),
                k: self.k,
                sigma: self.sigma,
                ..r.clone()
            };
        }
        l
    }
}

/// The repository's measures on one layout.
fn passes(l: &Level) -> Result<f64, &'static str> {
    let r = report(l);
    if r.seen < 3 {
        return Err("scouts miss a source");
    }
    if r.reader_right < 3 {
        return Err("reader below 3 of 3");
    }
    if r.visible_right >= 2 {
        return Err("visible-only call");
    }
    if !r.distinct || r.best_fixed >= 2 {
        return Err("one pick wins for two sources");
    }
    if !r.controls_needed() {
        return Err("a neutral choice wins");
    }
    if r.tolerance < TOL {
        return Err("tolerance below 90%");
    }
    if !r.ablation_holds() {
        return Err("ablation");
    }
    Ok(r.tolerance)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let which: u32 = args.get(1).map_or(41, |s| s.parse().unwrap());
    let seed: u64 = args.get(2).map_or(1, |s| s.parse().unwrap());
    let secs: f64 = args.get(3).map_or(60.0, |s| s.parse().unwrap());
    let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let t0 = Instant::now();
    let template = levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-11")
        .unwrap();
    let mut proto = SteerSpec::from_level(&template);
    proto.regions.clear();
    proto.gates.clear();
    proto.beats = BEATS;
    proto.budget = 1;
    proto.beat_time = 1.0;
    proto.dirs = GustDirs::Eight;
    proto.period = None;
    proto.clock0 = 0.0;
    proto.cfg.bounds = Rect::new(-6.0, -4.0, 6.0, 4.0);

    let places: Vec<V2> = [-2.5, -1.0, 0.5, 2.0, 3.2]
        .iter()
        .flat_map(|&x| [-2.0, -0.9, 0.2, 1.3, 2.3].iter().map(move |&y| v2(x, y)))
        .collect();
    let cands: Vec<(SourceKind, V2)> = [SourceKind::Repeller, SourceKind::Attractor]
        .iter()
        .flat_map(|&k| places.iter().map(move |&p| (k, p)))
        .collect();
    let nx = if which == 40 {
        1 + GUST_BEATS * 8
    } else {
        STARTS.len()
    };
    let nd = DIALS.len();

    let (mut fields, mut with_three, mut triples, mut reported, mut found) = (0, 0, 0u64, 0, 0);
    let mut fails = std::collections::BTreeMap::<String, usize>::new();
    while t0.elapsed().as_secs_f64() < secs && found < 6 {
        fields += 1;
        let mut field = Field::new().fixed(Term::Uniform(v2(
            rng.range(0.3, 0.9),
            rng.range(-0.25, 0.25),
        )));
        // what the dial scales: a drift, a swirl, or both
        let what = (rng.next() * 3.0) as usize;
        if what != 1 {
            field = field.tunable(Term::Uniform(v2(rng.range(0.2, 0.8), rng.range(-0.3, 0.3))));
        } else {
            field = field.fixed(Term::Uniform(v2(rng.range(0.2, 0.6), 0.0)));
        }
        if what != 0 {
            let sign = if rng.next() < 0.5 { -1.0 } else { 1.0 };
            field = field.tunable(Term::Vortex {
                c: v2(rng.range(-2.0, 3.0), rng.range(-2.5, 2.5)),
                k: sign * rng.range(0.4, 2.0),
                soft: 0.8,
            });
        }
        let mut obstacles = vec![(
            v2(rng.range(-1.0, 2.5), rng.range(-1.5, 1.5)),
            rng.range(0.4, 0.7),
        )];
        if rng.next() < 0.5 {
            obstacles.push((v2(rng.range(-1.0, 3.0), rng.range(-2.0, 2.0)), 0.5));
        }
        let d = Design {
            field,
            target: v2(4.5, rng.range(-1.5, 1.5)),
            radius: rng.range(0.85, 1.3),
            obstacles,
            k: [1.5, 2.0, 3.0][(rng.next() * 3.0) as usize % 3],
            sigma: [0.8, 1.1, 1.4][(rng.next() * 3.0) as usize % 3],
            strength: rng.range(0.8, 1.8),
        };
        let layouts: Vec<(V2, Vec<(V2, f64)>)> = (0..V).map(|v| d.layout(v)).collect();
        // win[c][x][dial]: bit v set if that pick wins in layout v. lost[c][x][dial]: left by the top, bottom or left.
        let mut win = vec![0u16; cands.len() * nx * nd];
        let mut lost = vec![false; cands.len() * nx * nd];
        let at = |c: usize, x: usize, di: usize| (c * nx + x) * nd + di;
        // one flight: the layouts it wins in, and whether it leaves by the top, bottom or left first
        let fly = |kind: SourceKind, pos: V2, x: usize, dial: f64| -> (u16, bool) {
            let mut sp = proto.clone();
            sp.field = d
                .field
                .clone()
                .fixed(kind.term(pos, d.k, d.sigma))
                .with_intensity(dial);
            sp.strength = d.strength;
            let (start, acts) = if which == 40 {
                // "no gust" flies to the level's time limit in the game, not just to the end of a plan
                let mut p = plan(x);
                if x == 0 {
                    p = vec![None; 20];
                }
                (v2(-5.0, 0.0), p)
            } else {
                (v2(-5.0, STARTS[x]), vec![None; BEATS + 4])
            };
            sp.start = start;
            sp.beats = acts.len();
            let mut s = sp.initial();
            let (mut prev, mut hit, mut alive, mut out) = (start, 0u16, (1u16 << V) - 1, false);
            for a in acts {
                let Ok(b) = sp.advance(&s, a.map_or(Action::Wait, Action::Gust)) else {
                    break;
                };
                for &q in &b.points {
                    for (v, (t, obs)) in layouts.iter().enumerate() {
                        if alive >> v & 1 == 0 {
                            continue;
                        }
                        // the engine's order: whichever disc the segment meets first
                        let near = |c: V2, r: f64| {
                            ((q.x - c.x).abs() < r + 0.4)
                                .then(|| seg_point(prev, q, c))
                                .filter(|h| h.0 <= r)
                                .map(|h| h.1)
                        };
                        let goal = near(*t, d.radius);
                        let wall = obs
                            .iter()
                            .filter_map(|&(c, r)| near(c, r))
                            .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.min(x))));
                        match (goal, wall) {
                            (Some(g), w) if w.is_none_or(|w| g <= w) => {
                                hit |= 1 << v;
                                alive &= !(1 << v);
                            }
                            (_, Some(_)) => alive &= !(1 << v),
                            _ => {}
                        }
                    }
                    if (q.y.abs() > 4.0 || q.x < -6.0) && alive != 0 {
                        out = true;
                    }
                    prev = q;
                }
                s = b.next;
                if alive == 0 {
                    break;
                }
            }
            (hit, out)
        };
        // only sources the reader's scouts (6 s from three fixed starts) come near enough to feel
        let felt: Vec<bool> = cands
            .iter()
            .map(|&(kind, pos)| {
                let f = d.field.clone().fixed(kind.term(pos, d.k, d.sigma));
                let reach = felt_radius(d.k, d.sigma);
                [-1.5, 0.0, 1.5].iter().any(|&y| {
                    let mut cfg = proto.cfg.clone();
                    cfg.max_time = 6.0;
                    simulate(&f, v2(-5.0, y), 0.0, &[], &cfg)
                        .points
                        .iter()
                        .any(|p| p.dist(pos) < 0.85 * reach)
                })
            })
            .collect();
        for (c, &(kind, pos)) in cands.iter().enumerate() {
            if !felt[c] {
                continue;
            }
            for (di, &dial) in DIALS.iter().enumerate() {
                for x in 0..nx {
                    let (hit, out) = fly(kind, pos, x, dial);
                    win[at(c, x, di)] = hit;
                    lost[at(c, x, di)] = out;
                }
            }
        }
        let all = (1u16 << V) - 1;
        // a source with its own pick: wins in every layout, never with the neutral of either control at that value
        let usable: Vec<(usize, usize, usize)> = (0..cands.len())
            .flat_map(|c| (1..nx).flat_map(move |x| (1..nd).map(move |di| (c, x, di))))
            .filter(|&(c, x, di)| {
                win[at(c, x, di)] == all
                    && win[at(c, 0, di)] == 0
                    && win[at(c, x, 0)] == 0
                    && win[at(c, 0, 0)] == 0
            })
            .collect();
        let usable: Vec<(usize, usize, usize)> = usable
            .into_iter()
            .filter(|&(c, x, di)| {
                let (kind, pos) = cands[c];
                let hits: Vec<u16> = (0..8)
                    .map(|i| {
                        let a = i as f64 * std::f64::consts::FRAC_PI_4;
                        fly(kind, pos + v2(0.3 * a.cos(), 0.3 * a.sin()), x, DIALS[di]).0
                    })
                    .collect();
                (0..V).all(|v| hits.iter().filter(|h| *h >> v & 1 == 1).count() >= 6)
            })
            .collect();
        let mut sources: Vec<usize> = usable.iter().map(|u| u.0).collect();
        sources.dedup();
        if sources.len() < 3 {
            continue;
        }
        with_three += 1;
        // may `a` and `b` share a level? Neither wins with any part of the other's pick, and neutrals stay closed.
        let apart = |a: (usize, usize, usize), b: (usize, usize, usize)| {
            cands[a.0].1 != cands[b.0].1
                && a.1 != b.1
                && a.2 != b.2
                && [(a, b), (b, a)].iter().all(|&(s, o)| {
                    win[at(s.0, o.1, o.2)] == 0
                        && win[at(s.0, s.1, o.2)] == 0
                        && win[at(s.0, o.1, s.2)] == 0
                        && win[at(s.0, 0, o.2)] == 0
                        && win[at(s.0, o.1, 0)] == 0
                })
        };
        let mut here = 0;
        'pools: for (i, &a) in usable.iter().enumerate() {
            let mates: Vec<(usize, usize, usize)> = usable[i + 1..]
                .iter()
                .copied()
                .filter(|&b| apart(a, b))
                .collect();
            for (j, &b) in mates.iter().enumerate() {
                for &c in &mates[j + 1..] {
                    if !apart(b, c) {
                        continue;
                    }
                    let three = [a, b, c];
                    // the third value of each control must also stay closed for the other two
                    let mixed = three.iter().enumerate().any(|(s, p)| {
                        three.iter().enumerate().any(|(m, q)| {
                            three
                                .iter()
                                .enumerate()
                                .any(|(n, r)| (m != s || n != s) && win[at(p.0, q.1, r.2)] != 0)
                        })
                    });
                    if mixed {
                        continue;
                    }
                    let mut xs: Vec<usize> = three.iter().map(|p| p.1).collect();
                    let mut ds: Vec<usize> = three.iter().map(|p| p.2).collect();
                    xs.sort_unstable();
                    ds.sort_by(|&p, &q| DIALS[p].total_cmp(&DIALS[q]));
                    if which == 41
                        && three.iter().any(|s| {
                            std::iter::once(0).chain(xs.iter().copied()).any(|x| {
                                std::iter::once(0)
                                    .chain(ds.iter().copied())
                                    .any(|di| lost[at(s.0, x, di)])
                            })
                        })
                    {
                        continue;
                    }
                    triples += 1;
                    let pool: Vec<(SourceKind, V2)> = three.iter().map(|p| cands[p.0]).collect();
                    here += 1;
                    reported += 1;
                    let result = (0..V).try_fold(1.0f64, |worst, v| {
                        passes(&d.level(which, v, &pool, &xs, &ds))
                            .map(|t| worst.min(t))
                            .map_err(|e| (v, e))
                    });
                    match result {
                        Ok(worst) => {
                            found += 1;
                            let l = d.level(which, 0, &pool, &xs, &ds);
                            let spec = ScoutSpec::from_level(&l);
                            let w: Vec<Vec<Vec<usize>>> = (0..3)
                                .map(|e| spec.winners(e).iter().map(|&o| spec.decode(o)).collect())
                                .collect();
                            println!(
                                "PASS worst-tol {worst:.3} sigma {} | field {:?} | target (4.5, {}) r {} | obstacles {:?} | k {} gust {} | pool {:?} | first {:?} dials {:?} | winners {w:?}",
                                d.sigma, d.field.layers, d.target.y, d.radius,
                                d.obstacles.iter().map(|(c, r)| (c.x, c.y, *r)).collect::<Vec<_>>(),
                                d.k, d.strength,
                                pool.iter().map(|(k, p)| format!("{} ({},{})", k.short(), p.x, p.y)).collect::<Vec<_>>(),
                                if which == 40 { xs.iter().map(|&p| ((p - 1) / 8 + 1, (p - 1) % 8)).map(|(b, dir)| format!("beat {b} dir {dir}")).collect::<Vec<_>>() } else { xs.iter().map(|&s| format!("y {}", STARTS[s])).collect() },
                                ds.iter().map(|&i| DIALS[i]).collect::<Vec<_>>()
                            );
                            break 'pools;
                        }
                        Err((v, e)) => {
                            let w = if v == 0 { "design" } else { "moved" };
                            *fails.entry(format!("{w}: {e}")).or_default() += 1;
                        }
                    }
                    if here >= 16 || t0.elapsed().as_secs_f64() > secs {
                        break 'pools;
                    }
                }
            }
        }
    }
    println!(
        "cmb-{which} seed {seed}: {fields} fields, {with_three} with three usable sources, {triples} pools meeting the bar in all nine layouts, {reported} given the full report, {found} designs pass"
    );
    for (w, n) in &fails {
        println!("  {n:>6} rejected by the report, {w}");
    }
}
