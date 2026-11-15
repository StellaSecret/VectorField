//! Probe for `cmb-43` "Clear, Then Wait" (Survey + Shape + Synchronize): scout the hidden source, then place one
//! counter-source (a listed site) and choose probe B's release delay. Field, probes, obstacle and target start from
//! `cmb-35`; hidden-source places, counter sites, delays and field variants are fixed grids. Nothing is random.
//! The bar is applied in the level's layout and in all eight moved layouts (target, obstacle, by 0.3).
//! `cargo run --release --example search_cmb43 -- <seconds> [part parts]`
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::sim::{seg_point, simulate, Rect, SimConfig};

const SIGMA: f64 = 1.125;
const BAND: f64 = 0.6;
const STEP: f64 = 0.4;
/// release times 0, 0.4 ... 6.4 s; a delay is (which probe waits) x (how long)
const NT: usize = 17;
const ND: usize = 2 * NT - 1;
const ZERO: usize = NT - 1;
const A: (f64, f64) = (-5.0, -3.496);
const B: (f64, f64) = (-5.0, 0.283);
const TARGET: (f64, f64) = (4.748, -1.309);
const TARGET_R: f64 = 0.848;
const OBST: (f64, f64) = (-2.655, -0.373);
const OBST_R: f64 = 0.619;

fn delay(d: usize) -> f64 {
    (d as f64 - ZERO as f64) * STEP
}

struct Path {
    pts: Vec<V2>,
    t0: f64,
}

/// Arrival time at the target (before touching the obstacle) in each of the nine layouts.
type Arrivals = [Option<f64>; 9];

fn layout(l: usize) -> (V2, V2) {
    let m = [v2(0.3, 0.0), v2(-0.3, 0.0), v2(0.0, 0.3), v2(0.0, -0.3)];
    let (t, o) = (v2(TARGET.0, TARGET.1), v2(OBST.0, OBST.1));
    match l {
        0 => (t, o),
        1..=4 => (t + m[l - 1], o),
        _ => (t, o + m[l - 5]),
    }
}

fn arrivals(p: &Path, dt: f64) -> Arrivals {
    std::array::from_fn(|l| {
        let (target, obst) = layout(l);
        for (i, w) in p.pts.windows(2).enumerate() {
            let t = seg_point(w[0], w[1], target);
            let h = seg_point(w[0], w[1], obst);
            if t.0 <= TARGET_R && (h.0 > OBST_R || t.1 <= h.1) {
                return Some(p.t0 + (i as f64 + t.1) * dt);
            }
            if h.0 <= OBST_R {
                return None;
            }
        }
        None
    })
}

fn thrown(p: &Path) -> bool {
    p.pts.iter().any(|q| q.y.abs() > 4.0 || q.x < -6.0)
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
    for &k in &[4.0, 6.0, 3.0] {
        for &ux in &[0.6, 0.75] {
            for &phase in &[0.941, 3.0, 5.0] {
                fields.push((k, ux, phase));
            }
        }
    }
    let mut hidden = vec![];
    for x in [-2.8, -1.2, 1.0, 2.6] {
        for y in [-3.0, -1.6, 0.0, 1.3, 2.6] {
            hidden.push((SourceKind::Repeller, v2(x, y)));
        }
    }
    // site 0 is "none"
    let mut sites: Vec<Option<(SourceKind, V2)>> = vec![None];
    for kind in [SourceKind::Repeller, SourceKind::Attractor] {
        for x in [-2.5, 0.0, 2.5] {
            for y in [-2.5, 0.0, 2.0] {
                sites.push(Some((kind, v2(x, y))));
            }
        }
    }
    let shifts: Vec<V2> = (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4;
            v2(0.3 * a.cos(), 0.3 * a.sin())
        })
        .collect();
    let (mut done, mut with3, mut exact, mut found, mut best_base, mut best_worst) =
        (0, 0, 0, 0, 0, 0);

    for (fi, &(k, ux, phase)) in fields.iter().enumerate().skip(part).step_by(parts) {
        if begin.elapsed().as_secs_f64() > secs {
            break;
        }
        done += 1;
        let base = Field::new()
            .fixed(Term::Uniform(v2(ux, 0.0)))
            .fixed(Term::Vortex {
                c: v2(2.629, 2.233),
                k: 0.876,
                soft: 1.125,
            })
            .fixed(Term::Vortex {
                c: v2(0.731, 4.036),
                k: -2.68,
                soft: 1.669,
            })
            .fixed(Term::Modulated {
                inner: Box::new(Term::Uniform(v2(-0.056, 0.348))),
                offset: 0.0,
                amp: 0.301,
                omega: TAU / 12.0,
                phase,
            })
            .fixed(Term::Radial {
                c: v2(TARGET.0, TARGET.1),
                k: -5.827,
                soft: 0.762,
            });
        let field = |h: usize, c: usize, shift: V2| {
            let mut f = base
                .clone()
                .fixed(hidden[h].0.term(hidden[h].1 + shift, k, SIGMA));
            if let Some((kind, p)) = sites[c] {
                f = f.fixed(kind.term(p, k, SIGMA));
            }
            f
        };
        let fly = |f: &Field, probe: (f64, f64), t: usize| {
            let t0 = t as f64 * STEP;
            Path {
                pts: simulate(f, v2(probe.0, probe.1), t0, &[], &cfg).points,
                t0,
            }
        };
        // per (hidden, site): arrivals of A and of B at each release time, and whether any such flight is thrown
        let mut table: Vec<Vec<(Vec<Arrivals>, Vec<Arrivals>, Vec<bool>, f64)>> = vec![];
        for h in 0..hidden.len() {
            let mut row = vec![];
            for c in 0..sites.len() {
                let f = field(h, c, v2(0.0, 0.0));
                let (mut a, mut b, mut bad) = (vec![], vec![], vec![]);
                let mut near = f64::INFINITY;
                for t in 0..NT {
                    let pa = fly(&f, A, t);
                    let pb = fly(&f, B, t);
                    near = pa
                        .pts
                        .iter()
                        .map(|p| p.dist(hidden[h].1))
                        .fold(near, f64::min);
                    bad.push(thrown(&pa) || thrown(&pb));
                    a.push(arrivals(&pa, cfg.dt));
                    b.push(arrivals(&pb, cfg.dt));
                }
                row.push((a, b, bad, near));
            }
            table.push(row);
        }
        // release times of A and of B for a delay
        let times = |d: usize| {
            if d >= ZERO {
                (0, d - ZERO)
            } else {
                (ZERO - d, 0)
            }
        };
        let gap = |h: usize, c: usize, d: usize, l: usize| {
            let (ta, tb) = times(d);
            match (table[h][c].0[ta][l], table[h][c].1[tb][l]) {
                (Some(x), Some(y)) => (x - y).abs(),
                _ => f64::INFINITY,
            }
        };
        let wins = |h: usize, c: usize, d: usize, l: usize| gap(h, c, d, l) <= BAND;
        let mut list: Vec<(usize, usize, usize)> = vec![];
        for h in 0..hidden.len() {
            for c in 0..sites.len() {
                for d in 0..ND {
                    let (ta, tb) = times(d);
                    if d != ZERO
                        && gap(h, c, d, 0) <= 0.3
                        && (1..9).all(|l| wins(h, c, d, l))
                        && !wins(h, 0, ZERO, 0)
                        && !table[h][c].2[ta.max(tb)]
                        && table[h][c].3 >= 2.0 * SIGMA
                    {
                        list.push((h, c, d));
                    }
                }
            }
        }
        let distinct: std::collections::BTreeSet<usize> = list.iter().map(|x| x.0).collect();
        if distinct.len() < 3 {
            continue;
        }
        with3 += 1;
        let compatible = |x: (usize, usize, usize), y: (usize, usize, usize)| {
            let ((h, c, d), (g, e, f)) = (x, y);
            hidden[h].1.dist(hidden[g].1) >= 1.2
                && c != e
                && d.abs_diff(f) as f64 * STEP >= 1.2
                && !wins(h, c, f, 0)
                && !wins(h, e, d, 0)
                && !wins(h, e, f, 0)
                && !wins(g, e, d, 0)
                && !wins(g, c, f, 0)
                && !wins(g, c, d, 0)
        };
        let mut cache: HashMap<(usize, usize, usize, usize), (Arrivals, Arrivals)> = HashMap::new();
        let mut tried = 0;
        'search: for i in 0..list.len() {
            if begin.elapsed().as_secs_f64() > secs || tried > 150 {
                break;
            }
            for j in i + 1..list.len() {
                if !compatible(list[i], list[j]) {
                    continue;
                }
                for m in j + 1..list.len() {
                    let t = [list[i], list[j], list[m]];
                    if !compatible(t[0], t[2]) || !compatible(t[1], t[2]) {
                        continue;
                    }
                    let cs = [0, t[0].1, t[1].1, t[2].1];
                    let ds = [ZERO, t[0].2, t[1].2, t[2].2];
                    let ok = t.iter().all(|&(h, c, d)| {
                        cs.iter().all(|&a| {
                            ds.iter().all(|&b| {
                                let (ta, tb) = times(b);
                                wins(h, a, b, 0) == (a == c && b == d) && !table[h][a].2[ta.max(tb)]
                            })
                        })
                    }) && (1..9).all(|l| {
                        cs.iter().all(|&a| {
                            ds.iter()
                                .all(|&b| t.iter().filter(|x| wins(x.0, a, b, l)).count() <= 1)
                        })
                    });
                    if !ok {
                        continue;
                    }
                    exact += 1;
                    tried += 1;
                    // the reader of a two-probe level: in the field with the source shifted, the option whose
                    // arrivals are closest; per layout
                    let mut got = [0usize; 9];
                    for &(h, c, d) in &t {
                        for (n, &s) in shifts.iter().enumerate() {
                            let mut est: Vec<((usize, usize), Arrivals, Arrivals)> = vec![];
                            for &a in &cs {
                                for &b in &ds {
                                    let (ta, tb) = times(b);
                                    let pa = cache
                                        .entry((h, a, n, ta))
                                        .or_insert_with(|| {
                                            let f = field(h, a, s);
                                            (
                                                arrivals(&fly(&f, A, ta), cfg.dt),
                                                arrivals(&fly(&f, B, ta), cfg.dt),
                                            )
                                        })
                                        .0;
                                    let pb = cache
                                        .entry((h, a, n, tb))
                                        .or_insert_with(|| {
                                            let f = field(h, a, s);
                                            (
                                                arrivals(&fly(&f, A, tb), cfg.dt),
                                                arrivals(&fly(&f, B, tb), cfg.dt),
                                            )
                                        })
                                        .1;
                                    est.push(((a, b), pa, pb));
                                }
                            }
                            for l in 0..9 {
                                let pick = est
                                    .iter()
                                    .filter_map(|(o, x, y)| Some((*o, (x[l]? - y[l]?).abs())))
                                    .min_by(|x, y| x.1.total_cmp(&y.1));
                                got[l] += usize::from(pick.is_some_and(|p| p.0 == (c, d)));
                            }
                        }
                    }
                    let worst = *got.iter().min().unwrap();
                    best_base = best_base.max(got[0]);
                    if got[0] >= 22 {
                        best_worst = best_worst.max(worst);
                    }
                    if got[0] >= 22 && worst >= 22 {
                        found += 1;
                        let picks: Vec<String> = t
                            .iter()
                            .map(|&(h, c, d)| {
                                format!(
                                    "hidden ({}, {}) -> site {:?} delay {:.1}",
                                    hidden[h].1.x,
                                    hidden[h].1.y,
                                    sites[c].map(|s| (s.0, s.1.x, s.1.y)),
                                    delay(d)
                                )
                            })
                            .collect();
                        println!("FOUND worst {worst}/24 field {fi} (k {k}, ux {ux}, phase {phase}): {picks:?}");
                        break 'search;
                    }
                    if tried > 150 {
                        break 'search;
                    }
                }
            }
        }
    }
    println!(
        "{done}/{} fields; with cells for 3 sources {with3}; exact designs tried {exact}; found {found}; best tolerance as built {best_base}/24, best worst-layout {best_worst}/24; {:.0} s",
        fields.len(),
        begin.elapsed().as_secs_f64()
    );
}
