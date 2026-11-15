//! Search for `cmb-44` "Which Lane, Which Moment" (Survey + Position + Tempo): scout the hidden source, then choose the
//! probe's start and launch phase in a pulsing field. Nothing is random: fields, hidden-source places, obstacles,
//! targets, starts and phases are fixed grids, enumerated in full. The bar is applied in the level's layout and in all
//! eight moved layouts (target, obstacle, by 0.3).
//! `cargo run --release --example search_cmb44 -- <seconds> [part parts]`
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::sim::{seg_point, simulate, Rect, SimConfig};

const SIGMA: f64 = 0.8;
/// launch phases; the first is the default
const PHASES: [f64; 12] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0];
const NS: usize = 13;
const ND: usize = PHASES.len();
const OBST_R: f64 = 0.6;
const TARGET_R: f64 = 0.7;

fn start_y(s: usize) -> f64 {
    -2.4 + 0.4 * s as f64
}

/// Target reached before the obstacle is touched.
fn wins(p: &[V2], target: V2, obst: V2) -> bool {
    for w in p.windows(2) {
        let t = seg_point(w[0], w[1], target);
        let h = seg_point(w[0], w[1], obst);
        match (t.0 <= TARGET_R, h.0 <= OBST_R) {
            (true, true) => return t.1 <= h.1,
            (true, false) => return true,
            (false, true) => return false,
            _ => {}
        }
    }
    false
}

/// Thrown out through the top, bottom or left edge (a missing probe normally leaves on the right, downstream).
fn thrown(p: &[V2]) -> bool {
    p.iter().any(|q| q.y.abs() > 4.0 || q.x < -6.0)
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

    // (hidden strength, stream, amplitude of the pulsing cross-stream, its phase, a fixed swirl)
    let mut fields = vec![];
    for &k in &[2.0, 3.0] {
        for &ux in &[0.9, 1.15] {
            for &amp in &[0.35, 0.55] {
                for &phase in &[0.0, 1.87] {
                    for swirl in [
                        None,
                        Some((0.0, -2.0, 1.5)),
                        Some((0.0, 2.0, 1.5)),
                        Some((2.0, 0.0, -1.5)),
                    ] {
                        fields.push((k, ux, amp, phase, swirl));
                    }
                }
            }
        }
    }
    // hidden-source candidates
    let mut hidden = vec![];
    for kind in [SourceKind::Repeller, SourceKind::Attractor] {
        for x in [-1.5, 0.0, 1.5] {
            for y in [-2.0, -1.0, 0.0, 1.0, 2.0] {
                hidden.push((kind, v2(x, y)));
            }
        }
    }
    let shifts: Vec<V2> = (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4;
            v2(0.3 * a.cos(), 0.3 * a.sin())
        })
        .collect();
    let cfg = SimConfig::new(Rect::new(-6.0, -4.0, 6.0, 4.0), 30.0);
    let (mut done, mut geometries, mut with_cells, mut exact, mut found) =
        (0, 0usize, 0usize, 0usize, 0usize);

    for (fi, &(k, ux, amp, phase, swirl)) in fields.iter().enumerate().skip(part).step_by(parts) {
        if begin.elapsed().as_secs_f64() > secs {
            break;
        }
        done += 1;
        let mut base = Field::new()
            .fixed(Term::Uniform(v2(ux, -0.04)))
            .fixed(Term::Modulated {
                inner: Box::new(Term::Uniform(v2(0.0, 1.0))),
                offset: 0.0,
                amp,
                omega: std::f64::consts::TAU / 12.0,
                phase,
            });
        if let Some((x, y, sk)) = swirl {
            base = base.fixed(Term::Vortex {
                c: v2(x, y),
                k: sk,
                soft: 1.0,
            });
        }
        let fly = |h: usize, at: V2, s: usize, d: usize| {
            let f = base.clone().fixed(hidden[h].0.term(at, k, SIGMA));
            simulate(&f, v2(-5.0, start_y(s)), PHASES[d], &[], &cfg).points
        };
        // paths[hidden][start][dial]
        let paths: Vec<Vec<Vec<Vec<V2>>>> = (0..hidden.len())
            .map(|h| {
                (0..NS)
                    .map(|s| (0..ND).map(|d| fly(h, hidden[h].1, s, d)).collect())
                    .collect()
            })
            .collect();
        let mut shifted: std::collections::HashMap<(usize, usize, usize), Vec<Vec<V2>>> =
            Default::default();

        for ox in [-1.0, 1.0, 3.0] {
            for oy in [-1.2, 0.0, 1.2] {
                for ty in [-2.0, -1.2, -0.4, 0.4, 1.2, 2.0] {
                    if begin.elapsed().as_secs_f64() > secs {
                        break;
                    }
                    geometries += 1;
                    let (target, obst) = (v2(4.5, ty), v2(ox, oy));
                    // cells that win in the layout and in all eight moved layouts, with their shifted-source score
                    let mut cells: Vec<Vec<(usize, usize, usize)>> = vec![vec![]; hidden.len()];
                    for h in 0..hidden.len() {
                        for s in 0..NS {
                            for d in 1..ND {
                                let p = &paths[h][s][d];
                                if !wins(p, target, obst) {
                                    continue;
                                }
                                let moved =
                                    [v2(0.3, 0.0), v2(-0.3, 0.0), v2(0.0, 0.3), v2(0.0, -0.3)]
                                        .iter()
                                        .all(|&m| {
                                            wins(p, target + m, obst) && wins(p, target, obst + m)
                                        });
                                if !moved {
                                    continue;
                                }
                                let v = shifted.entry((h, s, d)).or_insert_with(|| {
                                    shifts
                                        .iter()
                                        .map(|&m| fly(h, hidden[h].1 + m, s, d))
                                        .collect()
                                });
                                let score = v.iter().filter(|p| wins(p, target, obst)).count();
                                if score >= 6 {
                                    cells[h].push((s, d, score));
                                }
                            }
                        }
                    }
                    if cells.iter().filter(|c| !c.is_empty()).count() < 3 {
                        continue;
                    }
                    with_cells += 1;
                    let w = |h: usize, s: usize, d: usize| wins(&paths[h][s][d], target, obst);
                    // j wins nothing of i's start or dial except its own cell
                    let compatible =
                        |a: (usize, (usize, usize, usize)), b: (usize, (usize, usize, usize))| {
                            let ((h, (s, d, _)), (g, (t, e, _))) = (a, b);
                            hidden[h].1.dist(hidden[g].1) >= 1.0
                                && s.abs_diff(t) >= 2
                                && d.abs_diff(e).min(ND - d.abs_diff(e)) >= 2
                                && !w(h, s, e)
                                && !w(h, t, d)
                                && !w(h, t, e)
                                && !w(g, t, d)
                                && !w(g, s, e)
                                && !w(g, s, d)
                        };
                    let list: Vec<(usize, (usize, usize, usize))> = (0..hidden.len())
                        .flat_map(|h| cells[h].iter().map(move |&c| (h, c)))
                        .filter(|&(h, (s, _, _))| !w(h, s, 0))
                        .collect();
                    let mut best: Option<(usize, [(usize, (usize, usize, usize)); 3])> = None;
                    'outer: for i in 0..list.len() {
                        for j in i + 1..list.len() {
                            if !compatible(list[i], list[j]) {
                                continue;
                            }
                            for k in j + 1..list.len() {
                                let t = [list[i], list[j], list[k]];
                                let score: usize = t.iter().map(|x| x.1 .2).sum();
                                if score < 22 || best.is_some_and(|b| b.0 >= score) {
                                    continue;
                                }
                                if !compatible(t[0], t[2]) || !compatible(t[1], t[2]) {
                                    continue;
                                }
                                // the whole grid: 3 starts x (default + 3 dials), each source wins one cell
                                let ss = [t[0].1 .0, t[1].1 .0, t[2].1 .0];
                                let dd = [0, t[0].1 .1, t[1].1 .1, t[2].1 .1];
                                let ok = t.iter().all(|&(h, (s, d, _))| {
                                    ss.iter().all(|&a| {
                                        dd.iter().all(|&b| {
                                            w(h, a, b) == (a == s && b == d)
                                                && !thrown(&paths[h][a][b])
                                        })
                                    })
                                });
                                // the scout bar in every moved layout: no option wins two sources, and the winning cells keep 22 of 24
                                // under a shifted source
                                let ok = ok && {
                                    let moves =
                                        [v2(0.3, 0.0), v2(-0.3, 0.0), v2(0.0, 0.3), v2(0.0, -0.3)];
                                    let cases = moves
                                        .iter()
                                        .map(|&m| (target + m, obst))
                                        .chain(moves.iter().map(|&m| (target, obst + m)));
                                    cases.into_iter().all(|(tg, ob)| {
                                        ss.iter().all(|&a| {
                                            dd.iter().all(|&b| {
                                                t.iter()
                                                    .filter(|x| wins(&paths[x.0][a][b], tg, ob))
                                                    .count()
                                                    <= 1
                                            })
                                        }) && t
                                            .iter()
                                            .map(|&(h, (s, d, _))| {
                                                shifted[&(h, s, d)]
                                                    .iter()
                                                    .filter(|p| wins(p, tg, ob))
                                                    .count()
                                            })
                                            .sum::<usize>()
                                            >= 22
                                    })
                                };
                                if ok {
                                    exact += 1;
                                    best = Some((score, t));
                                    if score == 24 {
                                        break 'outer;
                                    }
                                }
                            }
                        }
                    }
                    if let Some((score, t)) = best {
                        found += 1;
                        let picks: Vec<String> = t
                            .iter()
                            .map(|&(h, (s, d, n))| {
                                format!(
                                    "{:?} ({}, {}) -> start {:.1} phase {} shift {n}/8",
                                    hidden[h].0,
                                    hidden[h].1.x,
                                    hidden[h].1.y,
                                    start_y(s),
                                    PHASES[d]
                                )
                            })
                            .collect();
                        println!("FOUND score {score}/24 field {fi} (k {k}, ux {ux}, amp {amp}, phase {phase}, swirl {swirl:?}) obstacle ({ox}, {oy}) target y {ty}: {picks:?}");
                    }
                }
            }
        }
    }
    println!(
        "{done}/{} fields, {geometries} geometries, {with_cells} with robust cells for 3 sources, {found} with a full design ({exact} improvements) in {:.0} s",
        fields.len(),
        begin.elapsed().as_secs_f64()
    );
}
