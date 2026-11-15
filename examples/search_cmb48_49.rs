//! Search for `cmb-48` (Survey + Shape + Tempo) and `cmb-49` (Survey + Steer + Position), both two-choice scout
//! sequences with three hidden sources. Run: `cargo run --release --example search_cmb48_49 -- <48|49> <seed> <seconds>`.
//!
//! Bars, fixed before the first run: each hidden source has exactly one winning pair of the 16; the default or "none"
//! choice of either control never wins (`neutral_wins` all 0); the reader is right 3 times of 3, the visible arrows 0,
//! no fixed choice more than once, tolerance at least 90%; and these hold with the target or the hidden sources
//! moved by 0.15 in four directions. (The "one winning pair of the 16" rule is for the level as built; a moved copy has
//! to pass the other bars.)
use std::f64::consts::TAU;
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{GustDirs, Level, Rules, ScoutAct};
use vfield::modes::scout::ScoutSpec;
use vfield::sim::{Rect, Region};
use vfield::validate_scout::report;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        let t = (self.next() % 100_000) as f64 / 100_000.0;
        ((a + (b - a) * t) * 100.0).round() / 100.0
    }
    fn kind(&mut self) -> SourceKind {
        [
            SourceKind::Attractor,
            SourceKind::Repeller,
            SourceKind::SwirlCw,
            SourceKind::SwirlCcw,
        ][self.below(4)]
    }
    fn point(&mut self) -> V2 {
        v2(self.range(-3.0, 2.5), self.range(-2.5, 2.5))
    }
}

/// The two controls, with every candidate value.
#[derive(Clone)]
enum Acts {
    ShapeTempo(Vec<(SourceKind, V2)>, Vec<f64>),
    PositionSteer(Vec<V2>, Vec<Vec<Option<usize>>>),
}
impl Acts {
    fn act(&self) -> ScoutAct {
        ScoutAct::Seq(match self {
            Acts::ShapeTempo(sites, phases) => vec![
                ScoutAct::Cancel {
                    sites: sites.clone(),
                    goal: 0,
                },
                ScoutAct::Phase {
                    phases: phases.clone(),
                    goal: 0,
                },
            ],
            Acts::PositionSteer(starts, plans) => vec![
                ScoutAct::Release {
                    starts: starts.clone(),
                    goal: 0,
                },
                ScoutAct::Plan {
                    plans: plans.clone(),
                    goal: 0,
                    dirs: GustDirs::Eight,
                    strength: 1.4,
                    beat_time: 1.0,
                },
            ],
        })
    }
}

fn set(level: &mut Level, acts: &Acts, pool: Vec<(SourceKind, V2)>) {
    let Rules::Scout(r) = &mut level.rules else {
        unreachable!()
    };
    r.act = acts.act();
    r.pool = pool;
    if let Acts::PositionSteer(starts, _) = acts {
        r.start = starts[0];
    }
}

fn passes(level: &Level) -> Option<f64> {
    let t1 = Instant::now();
    let m = report(level);
    eprintln!("  report {:.1}s", t1.elapsed().as_secs_f64());
    eprintln!(
        "  reader {} visible {} fixed {} tol {:.2} neutral {:?}",
        m.reader_right, m.visible_right, m.best_fixed, m.tolerance, m.neutral_wins
    );
    (m.distinct
        && m.reader_right == 3
        && m.visible_right == 0
        && m.best_fixed == 1
        && m.tolerance >= 0.9
        && m.neutral_wins == [Some(0), Some(0)])
    .then_some(m.tolerance)
}

fn robust(level: &Level) -> bool {
    [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.15), (0.0, -0.15)]
        .iter()
        .all(|&(x, y)| {
            let mut target = level.clone();
            target.regions[0].center = target.regions[0].center + v2(x, y);
            let mut sources = level.clone();
            if let Rules::Scout(r) = &mut sources.rules {
                for s in &mut r.pool {
                    s.1 = s.1 + v2(x, y);
                }
            }
            passes(&target).is_some() && passes(&sources).is_some()
        })
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let which: u32 = a.first().and_then(|s| s.parse().ok()).unwrap_or(48);
    let seed: u64 = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(120);
    let template = vfield::levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-47")
        .expect("cmb-47");
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9) + u64::from(which));
    let began = Instant::now();
    let (mut fields, mut tables) = (0, 0);
    while began.elapsed().as_secs() < secs {
        fields += 1;
        let mut level = template.clone();
        // out of reach while the flights are flown; targets are tried afterwards, by geometry
        level.regions = vec![Region::target(100.0, 100.0, 0.75)];
        let mut field = Field::new()
            .fixed(Term::Uniform(v2(r.range(0.75, 1.1), r.range(-0.1, 0.1))))
            .fixed(Term::Vortex {
                c: v2(r.range(-2.0, 2.0), r.range(-3.0, 3.0)),
                k: r.range(-1.5, 1.5),
                soft: r.range(0.8, 1.5),
            })
            .fixed(Term::Radial {
                c: v2(r.range(3.0, 4.5), r.range(-1.5, 1.5)),
                k: r.range(-2.5, -0.5),
                soft: r.range(0.8, 1.2),
            });
        let start = v2(-5.0, r.range(-1.5, 1.5));
        let (k, sigma) = (r.range(1.3, 2.4), r.range(0.7, 0.95));
        let acts = if which == 48 {
            field = field.fixed(Term::Modulated {
                inner: Box::new(Term::Uniform(v2(
                    r.range(-0.15, 0.15),
                    r.range(-0.45, 0.45),
                ))),
                offset: 0.0,
                amp: 1.0,
                omega: TAU / 12.0,
                phase: r.range(0.0, 6.28),
            });
            let kind = r.kind();
            Acts::ShapeTempo(
                (0..9).map(|_| (kind, r.point())).collect(),
                (0..8).map(|i| i as f64 * 1.5).collect(),
            )
        } else {
            let starts = (0..7).map(|_| v2(-5.0, r.range(-2.6, 2.6))).collect();
            let plans = (0..10)
                .map(|_| {
                    let mut p = vec![None; 6];
                    for _ in 0..1 + r.below(2) {
                        p[r.below(6)] = Some(r.below(8));
                    }
                    p
                })
                .collect();
            Acts::PositionSteer(starts, plans)
        };
        level.field = field;
        if let Rules::Scout(s) = &mut level.rules {
            s.start = start;
            s.k = k;
            s.sigma = sigma;
            s.zone = Rect::new(-5.6, -3.0, -4.4, 3.0);
        }
        let hidden: Vec<(SourceKind, V2)> = (0..14)
            .map(|_| {
                (
                    [SourceKind::Attractor, SourceKind::Repeller][r.below(2)],
                    r.point(),
                )
            })
            .collect();
        set(&mut level, &acts, hidden.clone());
        let spec = ScoutSpec::from_level(&level);
        // `nx`, `ny` values per control; "none" is the last value of a Cancel or a Plan
        let n: Vec<usize> = spec.components().iter().map(|c| c.1).collect();
        let (nx, ny) = (n[0], n[1]);
        let t0 = Instant::now();
        let paths: Vec<Vec<Vec<V2>>> = (0..hidden.len())
            .map(|h| (0..nx * ny).map(|o| spec.try_entry(h, o).1).collect())
            .collect();
        eprintln!("  paths {:.1}s", t0.elapsed().as_secs_f64());
        let mut targets: Vec<V2> = (0..15)
            .flat_map(|i| {
                (0..15).map(move |j| v2(2.6 + 0.14 * f64::from(i), -2.1 + 0.3 * f64::from(j)))
            })
            .collect();
        for i in (1..targets.len()).rev() {
            targets.swap(i, r.below(i + 1));
        }
        let mut checks = 0;
        for &target in &targets {
            // `w` wins at the target itself (for uniqueness); `solid` also at its four nudged places, for winner cells
            let places = [
                (0.0, 0.0),
                (0.15, 0.0),
                (-0.15, 0.0),
                (0.0, 0.15),
                (0.0, -0.15),
            ]
            .map(|(x, y)| target + v2(x, y));
            let hits: Vec<Vec<(bool, bool)>> = paths
                .iter()
                .map(|per| {
                    per.iter()
                        .map(|path| {
                            let at =
                                places.map(|t| path.iter().step_by(3).any(|p| p.dist(t) <= 0.75));
                            (at[0], !at.contains(&false))
                        })
                        .collect()
                })
                .collect();
            let w: Vec<Vec<usize>> = hits
                .iter()
                .map(|per| (0..nx * ny).filter(|&o| per[o].0).collect())
                .collect();
            level.regions = vec![Region::target(target.x, target.y, 0.75)];
            let solid = |h: usize, o: usize| hits[h][o].1;
            // which value of each control is the neutral one, or may serve as it
            let (x_none, y_none) = match acts {
                Acts::ShapeTempo(..) => (Some(nx - 1), None),
                Acts::PositionSteer(..) => (None, Some(ny - 1)),
            };
            // pick (source, x, y) three times, distinct in all three, then a neutral value for the other control
            let mut found: Option<(Vec<usize>, Vec<usize>, Vec<usize>)> = None;
            let cells: Vec<(usize, usize, usize)> = (0..hidden.len())
                // a source that many pairs solve can hardly give a unique grid, and makes the search cubic
                .filter(|&h| w[h].len() <= 8)
                .flat_map(|h| w[h].iter().map(move |&o| (h, o / ny, o % ny)))
                .filter(|&(h, x, y)| Some(x) != x_none && Some(y) != y_none && solid(h, x * ny + y))
                .collect();
            let apart = |p: &(usize, usize, usize), q: &(usize, usize, usize)| {
                p.0 != q.0 && p.1 != q.1 && p.2 != q.2 && hidden[p.0].1.dist(hidden[q.0].1) >= 1.5
            };
            'pick: for (i, p) in cells.iter().enumerate() {
                for (j, q) in cells.iter().enumerate().skip(i + 1) {
                    if !apart(p, q) {
                        continue;
                    }
                    for s in cells.iter().skip(j + 1) {
                        if !apart(p, s) || !apart(q, s) {
                            continue;
                        }
                        let t = [p, q, s];
                        let xs: Vec<usize> = t.iter().map(|c| c.1).collect();
                        let ys: Vec<usize> = t.iter().map(|c| c.2).collect();
                        let neutral_is_x = x_none.is_none();
                        let candidates: Vec<usize> = if neutral_is_x {
                            (0..nx).filter(|v| !xs.contains(v)).collect()
                        } else {
                            (0..ny).filter(|v| !ys.contains(v)).collect()
                        };
                        for d in candidates {
                            let gx: Vec<usize> = if neutral_is_x {
                                [vec![d], xs.clone()].concat()
                            } else {
                                [xs.clone(), vec![nx - 1]].concat()
                            };
                            let gy: Vec<usize> = if neutral_is_x {
                                [ys.clone(), vec![ny - 1]].concat()
                            } else {
                                [vec![d], ys.clone()].concat()
                            };
                            let unique = t.iter().all(|c| {
                                gx.iter().all(|&x| {
                                    gy.iter().all(|&y| {
                                        w[c.0].contains(&(x * ny + y)) == (x == c.1 && y == c.2)
                                    })
                                })
                            });
                            if unique {
                                found = Some((t.iter().map(|c| c.0).collect(), gx, gy));
                                break 'pick;
                            }
                        }
                    }
                }
            }
            let Some((hs, gx, gy)) = found else { continue };
            // the winner must survive the hidden source being 0.3 away from where it is taken to be
            let aimed = ScoutSpec::from_level(&level);
            let firm = hs.iter().all(|&h| {
                let o = *w[h]
                    .iter()
                    .find(|&&o| gx.contains(&(o / ny)) && gy.contains(&(o % ny)))
                    .expect("a winner");
                let (kind, at) = hidden[h];
                (0..8)
                    .filter(|&i| {
                        let a = f64::from(i) * TAU / 8.0;
                        aimed
                            .try_option(
                                &aimed.field_with(kind, at + v2(0.3 * a.cos(), 0.3 * a.sin())),
                                o,
                            )
                            .0
                    })
                    .count()
                    >= 6
            });
            if !firm {
                continue;
            }
            // and the winners still win when the hidden sources move
            let same = [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.15), (0.0, -0.15)]
                .iter()
                .all(|&(x, y)| {
                    hs.iter().all(|&h| {
                        let (kind, at) = hidden[h];
                        let moved = aimed.field_with(kind, at + v2(x, y));
                        let o = *w[h]
                            .iter()
                            .find(|&&o| gx.contains(&(o / ny)) && gy.contains(&(o % ny)))
                            .expect("a winner");
                        aimed.try_option(&moved, o).0
                    })
                });
            if !same {
                continue;
            }
            if checks == 3 {
                break;
            }
            checks += 1;
            tables += 1;
            // the level as offered: the chosen values only ("none" is added by the game)
            let offered = match &acts {
                Acts::ShapeTempo(sites, phases) => Acts::ShapeTempo(
                    gx.iter().take(3).map(|&i| sites[i]).collect(),
                    gy.iter().map(|&i| phases[i]).collect(),
                ),
                Acts::PositionSteer(starts, plans) => Acts::PositionSteer(
                    gx.iter().map(|&i| starts[i]).collect(),
                    gy.iter().take(3).map(|&i| plans[i].clone()).collect(),
                ),
            };
            let mut trial = level.clone();
            set(
                &mut trial,
                &offered,
                hs.iter().map(|&h| hidden[h]).collect(),
            );
            let Some(tolerance) = passes(&trial) else {
                continue;
            };
            eprintln!(
                "screen passed: field {fields} tolerance {tolerance:.3} at {}s",
                began.elapsed().as_secs()
            );
            {
                // a near miss is worth keeping: print it, and which nudges it fails
                let Rules::Scout(rules) = &trial.rules else {
                    unreachable!()
                };
                println!("BASE{which} field {fields} tolerance {tolerance:.3}\nfield {:?}\ntarget {:?}\nstart {:?} k {k} sigma {sigma}\npool {:?}\nact {:?}", trial.field, target, rules.start, rules.pool, rules.act);
                for (x, y) in [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.15), (0.0, -0.15)] {
                    let mut moved = trial.clone();
                    moved.regions[0].center = moved.regions[0].center + v2(x, y);
                    let mut sources = trial.clone();
                    if let Rules::Scout(r) = &mut sources.rules {
                        for q in &mut r.pool {
                            q.1 = q.1 + v2(x, y);
                        }
                    }
                    println!(
                        "nudge ({x}, {y}): target {} sources {}",
                        passes(&moved).is_some(),
                        passes(&sources).is_some()
                    );
                }
            }
            if !robust(&trial) || !vfield::validate::solvable(&trial) {
                continue;
            }
            let Rules::Scout(rules) = &trial.rules else {
                unreachable!()
            };
            println!("FOUND{which} field {fields} tolerance {tolerance:.3}\nfield {:?}\ntarget {:?}\nstart {:?} k {k} sigma {sigma}\npool {:?}\nact {:?}", trial.field, target, rules.start, rules.pool, rules.act);
            println!(
                "{which} seed {seed}: fields {fields}, unique tables {tables}, {}s",
                began.elapsed().as_secs()
            );
            return;
        }
    }
    println!(
        "{which} seed {seed}: fields {fields}, unique tables {tables}, {}s",
        began.elapsed().as_secs()
    );
}
