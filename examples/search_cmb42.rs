//! Search for `cmb-42` "Blind Intercept" (Survey + Predict + Synchronize): scout the hidden source, then choose the pad
//! (which gate the drone will reach) and the launch delay. Gates, pads and delays are `cmb-36`'s; the visible field
//! varies on a fixed grid round it; hidden-source places and drone starts are fixed grids. Nothing is random.
//! `cargo run --release --example search_cmb42 -- <seconds> [part parts]`
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::TAU;
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::sim::{seg_point, simulate, Rect, SimConfig};

const GATE_R: f64 = 0.714;
const GATES: [(f64, f64); 4] = [
    (4.662, 2.722),
    (4.785, 0.767),
    (4.79, -0.733),
    (4.823, -2.281),
];
const PADS: [(f64, f64); 4] = [
    (1.748, 2.676),
    (1.884, 0.458),
    (1.763, -0.94),
    (1.66, -2.422),
];
const ND: usize = 13;
const BAND: f64 = 0.6;
const REVEAL: f64 = 2.0;
const STUB: f64 = 0.15;
/// Gates moved together (4), then the drone start moved (4); layout 0 is the level itself.
const MOVES: [(f64, f64); 4] = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)];

struct Path {
    pts: Vec<V2>,
    t0: f64,
}

/// The first gate the flight enters, with its arrival time, when the gates are moved by `off`.
fn arrive(p: &Path, off: V2, dt: f64) -> Option<(usize, f64)> {
    for (i, w) in p.pts.windows(2).enumerate() {
        if w[0].x < 3.4 && w[1].x < 3.4 {
            continue;
        }
        let mut best: Option<(usize, f64)> = None;
        for (g, &(x, y)) in GATES.iter().enumerate() {
            let (d, s) = seg_point(w[0], w[1], v2(x, y) + off);
            if d <= GATE_R && best.is_none_or(|(_, b)| s < b) {
                best = Some((g, s));
            }
        }
        if let Some((g, s)) = best {
            return Some((g, p.t0 + (i as f64 + s) * dt));
        }
    }
    None
}

fn main() {
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().unwrap())
        .collect();
    let secs = args.first().copied().unwrap_or(280) as f64;
    let (part, parts) = (
        args.get(1).copied().unwrap_or(0),
        args.get(2).copied().unwrap_or(1),
    );
    let begin = Instant::now();
    let cfg = SimConfig::new(Rect::new(-6.0, -4.0, 6.0, 4.0), 30.0);

    let mut fields = vec![];
    for &k in &[1.5, 2.0, 3.0, 4.0] {
        for &ux in &[0.886, 0.75, 1.05] {
            for &phase in &[3.923, 0.0, 1.3, 2.6, 4.0, 5.2] {
                for &vy in &[-0.776, 0.8, 0.0] {
                    fields.push((k, ux, phase, vy));
                }
            }
        }
    }
    let mut hidden = vec![];
    for kind in [SourceKind::Repeller, SourceKind::Attractor] {
        for i in 0..8 {
            for j in 0..9 {
                hidden.push((kind, v2(-2.5 + 0.7 * i as f64, -2.5 + 0.625 * j as f64)));
            }
        }
    }
    let drones: Vec<V2> = [-5.25, -4.6, -3.9]
        .iter()
        .flat_map(|&x| [-1.7, -0.5, 0.6, 1.7].map(|y| v2(x, y)))
        .collect();
    let shifts: Vec<V2> = (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4;
            v2(0.3 * a.cos(), 0.3 * a.sin())
        })
        .collect();

    // funnel: fields, drone layouts, with 3 usable gates, distinct pick sets, tolerance (base), all moves
    let mut fun = [0usize; 6];
    let mut most_gates = 0;
    let (mut best_base, mut best_worst) = (0usize, 0usize);
    for &(k, ux, phase, vy) in fields.iter().skip(part).step_by(parts) {
        if begin.elapsed().as_secs_f64() > secs {
            break;
        }
        fun[0] += 1;
        let base = Field::new()
            .fixed(Term::Uniform(v2(ux, -0.046)))
            .fixed(Term::Modulated {
                inner: Box::new(Term::Vortex {
                    c: v2(-2.418, vy),
                    k: -1.944,
                    soft: 0.808,
                }),
                offset: -0.343,
                amp: 0.338,
                omega: TAU / 12.0,
                phase,
            })
            .fixed(Term::Radial {
                c: v2(1.063, -0.21),
                k: 0.055,
                soft: 0.997,
            });
        let fly = |at: V2, h: usize, hp: V2, t0: f64| {
            let f = base.clone().fixed(hidden[h].0.term(hp, k, 0.8));
            Path {
                pts: simulate(&f, at, t0, &[], &cfg).points,
                t0,
            }
        };
        // probe[h][pad][delay]
        let probes: Vec<Vec<Vec<Path>>> = (0..hidden.len())
            .map(|h| {
                PADS.iter()
                    .map(|&(x, y)| {
                        (0..ND)
                            .map(|d| fly(v2(x, y), h, hidden[h].1, d as f64))
                            .collect()
                    })
                    .collect()
            })
            .collect();
        // where the probe arrives, per gate layout (0: as built, 1..=4: moved)
        let probe_at: Vec<Vec<[Option<(usize, f64)>; 5]>> = probes
            .iter()
            .map(|ph| {
                ph.iter()
                    .flatten()
                    .map(|p| {
                        std::array::from_fn(|m| {
                            let off = if m == 0 {
                                v2(0.0, 0.0)
                            } else {
                                v2(MOVES[m - 1].0, MOVES[m - 1].1)
                            };
                            arrive(p, off, cfg.dt)
                        })
                    })
                    .collect()
            })
            .collect();
        let mut sh_probes: HashMap<usize, Vec<Vec<Path>>> = HashMap::new();

        for &ds in &drones {
            if begin.elapsed().as_secs_f64() > secs {
                break;
            }
            fun[1] += 1;
            // nine layouts: as built, gates moved, drone start moved
            let lay: [(usize, V2); 9] = std::array::from_fn(|l| match l {
                0 => (0, ds),
                1..=4 => (l, ds),
                _ => (0, ds + v2(MOVES[l - 5].0, MOVES[l - 5].1)),
            });
            let dpaths: Vec<[Path; 5]> = (0..hidden.len())
                .map(|h| {
                    std::array::from_fn(|i| {
                        let at = if i == 0 {
                            ds
                        } else {
                            ds + v2(MOVES[i - 1].0, MOVES[i - 1].1)
                        };
                        fly(at, h, hidden[h].1, 0.0)
                    })
                })
                .collect();
            let drone_at = |h: usize, l: usize| {
                let start = if l >= 5 { l - 4 } else { 0 };
                let (gm, _) = lay[l];
                let off = if gm == 0 {
                    v2(0.0, 0.0)
                } else {
                    v2(MOVES[gm - 1].0, MOVES[gm - 1].1)
                };
                arrive(&dpaths[h][start], off, cfg.dt)
            };
            // winners[h][layout]: options (pad * ND + delay)
            let winners: Vec<Vec<Vec<usize>>> = (0..hidden.len())
                .map(|h| {
                    (0..9)
                        .map(|l| match drone_at(h, l) {
                            None => vec![],
                            Some((g, t)) => (0..4 * ND)
                                .filter(|&o| {
                                    probe_at[h][o][lay[l].0]
                                        .is_some_and(|(pg, pt)| pg == g && (pt - t).abs() <= BAND)
                                })
                                .collect(),
                        })
                        .collect()
                })
                .collect();
            let gate: Vec<Option<usize>> = (0..hidden.len())
                .map(|h| drone_at(h, 0).map(|x| x.0))
                .collect();
            // usable: wins in every layout, not by (pad A, delay 0), source not on the drone's first seconds
            let usable: Vec<usize> = (0..hidden.len())
                .filter(|&h| {
                    hidden[h].1.dist(ds) >= 1.6
                        && winners[h].iter().all(|w| !w.is_empty() && !w.contains(&0))
                })
                .collect();
            let gates: BTreeSet<usize> = usable.iter().filter_map(|&h| gate[h]).collect();
            most_gates = most_gates.max(gates.len());
            if gates.len() < 3 {
                continue;
            }
            fun[2] += 1;
            let stub_n = (REVEAL / cfg.dt) as usize;
            let stub_gap = |a: usize, b: usize| {
                dpaths[a][0]
                    .pts
                    .iter()
                    .zip(&dpaths[b][0].pts)
                    .take(stub_n)
                    .map(|(p, q)| p.dist(*q))
                    .fold(0.0, f64::max)
            };
            let delays = |h: usize| -> BTreeSet<usize> {
                winners[h].iter().flatten().map(|o| o % ND).collect()
            };
            let pads = |h: usize| -> BTreeSet<usize> {
                winners[h].iter().flatten().map(|o| o / ND).collect()
            };
            // each source its own pads and its own delays, in every layout at once
            let apart = |a: usize, b: usize| {
                gate[a] != gate[b]
                    && hidden[a].1.dist(hidden[b].1) >= 1.2
                    && pads(a).is_disjoint(&pads(b))
                    && delays(a).is_disjoint(&delays(b))
                    && stub_gap(a, b) <= STUB
            };
            // the reader's score under a shifted source, per layout
            let mut score: HashMap<usize, [usize; 9]> = HashMap::new();
            let mut triples = 0;
            let mut tried_base = false;
            'search: for i in 0..usable.len() {
                for j in i + 1..usable.len() {
                    if !apart(usable[i], usable[j]) {
                        continue;
                    }
                    for m in j + 1..usable.len() {
                        let t = [usable[i], usable[j], usable[m]];
                        if !apart(t[0], t[2]) || !apart(t[1], t[2]) {
                            continue;
                        }
                        if !tried_base {
                            fun[3] += 1;
                            tried_base = true;
                        }
                        triples += 1;
                        for &h in &t {
                            if score.contains_key(&h) {
                                continue;
                            }
                            let sp = sh_probes.entry(h).or_insert_with(|| {
                                shifts
                                    .iter()
                                    .map(|&s| {
                                        (0..4 * ND)
                                            .map(|o| {
                                                let (x, y) = PADS[o / ND];
                                                fly(v2(x, y), h, hidden[h].1 + s, (o % ND) as f64)
                                            })
                                            .collect()
                                    })
                                    .collect()
                            });
                            let mut got = [0usize; 9];
                            for (n, &s) in shifts.iter().enumerate() {
                                let dp: [Path; 5] = std::array::from_fn(|i| {
                                    let at = if i == 0 {
                                        ds
                                    } else {
                                        ds + v2(MOVES[i - 1].0, MOVES[i - 1].1)
                                    };
                                    fly(at, h, hidden[h].1 + s, 0.0)
                                });
                                for l in 0..9 {
                                    let gm = lay[l].0;
                                    let off = if gm == 0 {
                                        v2(0.0, 0.0)
                                    } else {
                                        v2(MOVES[gm - 1].0, MOVES[gm - 1].1)
                                    };
                                    let Some((g, dt)) =
                                        arrive(&dp[if l >= 5 { l - 4 } else { 0 }], off, cfg.dt)
                                    else {
                                        continue;
                                    };
                                    // the option whose probe meets the drone best in the estimated field
                                    let pick = (0..4 * ND)
                                        .filter_map(|o| {
                                            arrive(&sp[n][o], off, cfg.dt)
                                                .filter(|a| a.0 == g)
                                                .map(|a| (o, (a.1 - dt).abs()))
                                        })
                                        .min_by(|a, b| a.1.total_cmp(&b.1));
                                    got[l] += usize::from(
                                        pick.is_some_and(|(o, _)| winners[h][l].contains(&o)),
                                    );
                                }
                            }
                            score.insert(h, got);
                        }
                        let tol = |l: usize| t.iter().map(|h| score[h][l]).sum::<usize>();
                        best_base = best_base.max(tol(0));
                        if tol(0) >= 22 {
                            best_worst = best_worst.max((0..9).map(tol).min().unwrap());
                        }
                        let low = (0..9).map(tol).min().unwrap();
                        if tol(0) >= 22 && low >= 20 {
                            let w: Vec<Vec<usize>> =
                                t.iter().map(|&h| winners[h][0].clone()).collect();
                            println!("NEAR low {low} by layout {:?} k {k} ux {ux} phase {phase} vy {vy} drone {} {} hidden {:?} winners {w:?}", (0..9).map(tol).collect::<Vec<_>>(), ds.x, ds.y, t.map(|h| (hidden[h].0 == SourceKind::Attractor, hidden[h].1.x, hidden[h].1.y)));
                        }
                        if tol(0) < 22 {
                            continue;
                        }
                        fun[4] += 1;
                        let worst = (0..9).map(tol).min().unwrap();
                        if worst < 22 {
                            continue;
                        }
                        fun[5] += 1;
                        let picks: Vec<String> = t
                            .iter()
                            .map(|&h| {
                                format!(
                                    "{:?} ({}, {}) gate {} delays {:?}",
                                    hidden[h].0,
                                    hidden[h].1.x,
                                    hidden[h].1.y,
                                    gate[h].unwrap(),
                                    delays(h)
                                )
                            })
                            .collect();
                        println!("FOUND worst {worst}/24 k {k} ux {ux} phase {phase} vy {vy} drone ({}, {}): {picks:?}", ds.x, ds.y);
                        break 'search;
                    }
                }
                if triples > 400 {
                    break;
                }
            }
        }
    }
    println!(
        "{} fields, {} drone layouts; most gates any layout reaches with usable sources: {most_gates}; layouts with 3 gates {}; with 3 separate sources {}; designs passing tolerance as built {}; passing all layouts {}; best tolerance as built {best_base}/24, best worst-layout {best_worst}/24; {:.0} s",
        fun[0], fun[1], fun[2], fun[3], fun[4], fun[5], begin.elapsed().as_secs_f64()
    );
}
