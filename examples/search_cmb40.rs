//! Search for `cmb-40` "Trim and Nudge" (Survey + Steer + Experiment): scout the hidden source, then choose one timed
//! gust and the dial, which scales part of the charted stream (hidden sources ignore it). Nothing is random: fields,
//! hidden-source places, obstacles, targets, gusts and dial settings are fixed grids, enumerated in full. The
//! moved-target and moved-obstacle checks are applied from the start.
//! `cargo run --release --example search_cmb40 -- <seconds> [part parts]`
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{GustDirs, Level};
use vfield::levels;
use vfield::modes::steer::{Action, SteerSpec};
use vfield::sim::{seg_point, Region, RegionKind};
use vfield::Rules;

const K: f64 = 2.0;
const SIGMA: f64 = 0.8;
const DIALS: [f64; 7] = [1.0, 0.4, 0.6, 1.4, 1.8, 2.3, 3.0];
/// gust 0 is "none"; then every (beat, direction)
const BEATS: usize = 6;
const NS: usize = 1 + BEATS * 8;
const ND: usize = DIALS.len();
const OBST_R: f64 = 0.6;
const TARGET_R: f64 = 0.7;

fn gust_name(g: usize) -> String {
    if g == 0 {
        "none".into()
    } else {
        format!("beat {} dir {}", (g - 1) / 8, (g - 1) % 8)
    }
}

/// The engine's own gust flight with nothing in the way (the only region is a target far off the map).
fn gust_path(proto: &Level, f: Field, g: usize, strength: f64) -> Vec<V2> {
    let mut l = proto.clone();
    l.field = f;
    l.regions = vec![Region::new(RegionKind::Target, 0.0, 100.0, 0.1, 'T')];
    l.max_time = 30.0;
    l.rules = Rules::Steer {
        start: v2(-5.0, 0.0),
        beats: BEATS,
        gust_budget: BEATS,
        gust_strength: strength,
        dirs: GustDirs::Eight,
        beat_time: 1.0,
        goal: 0,
        period: None,
        start_zone: None,
        sources: None,
        dial: None,
        companion: None,
    };
    let acts: Vec<Action> = (0..BEATS)
        .map(|b| {
            if g > 0 && (g - 1) / 8 == b {
                Action::Gust((g - 1) % 8)
            } else {
                Action::Wait
            }
        })
        .collect();
    // beat by beat, stopping when the run ends (here: the probe leaves the map), as the scout engine does
    let spec = SteerSpec::from_level(&l);
    let mut state = spec.initial();
    let mut path = vec![v2(-5.0, 0.0)];
    for a in acts {
        let Ok(beat) = spec.advance(&state, a) else {
            break;
        };
        path.extend_from_slice(&beat.points);
        state = beat.next;
    }
    path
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

    let mut fields = vec![];
    for &strength in &[1.0, 1.5] {
        for &tuned in &[0.4, 0.65] {
            for swirl in [
                None,
                Some((0.0, -2.0, 1.5)),
                Some((0.0, 2.0, 1.5)),
                Some((0.0, 2.0, -1.5)),
                Some((0.0, -2.0, -1.5)),
                Some((2.0, 0.0, 1.5)),
                Some((2.0, 0.0, -1.5)),
                Some((-2.0, 0.0, 1.5)),
                Some((-2.0, 0.0, -1.5)),
                Some((2.0, -2.0, 2.0)),
            ] {
                fields.push((strength, tuned, swirl));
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
    let proto = levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-21")
        .unwrap();
    let (mut done, mut geometries, mut with_cells, mut exact, mut found) =
        (0, 0usize, 0usize, 0usize, 0usize);

    for (fi, &(strength, tuned, swirl)) in fields.iter().enumerate().skip(part).step_by(parts) {
        if begin.elapsed().as_secs_f64() > secs {
            break;
        }
        done += 1;
        let mut base = Field::new()
            .fixed(Term::Uniform(v2(0.4, 0.0)))
            .tunable(Term::Uniform(v2(tuned, 0.0)));
        if let Some((x, y, k)) = swirl {
            base = base.fixed(Term::Vortex {
                c: v2(x, y),
                k,
                soft: 1.0,
            });
        }
        let fly = |h: usize, at: V2, s: usize, d: usize| {
            let f = base
                .clone()
                .fixed(hidden[h].0.term(at, K, SIGMA))
                .with_intensity(DIALS[d]);
            gust_path(&proto, f, s, strength)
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
                        for s in 1..NS {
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
                                if score >= 7 {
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
                                && s != t
                                && d != e
                                && !w(h, s, e)
                                && !w(h, t, d)
                                && !w(h, t, e)
                                && !w(g, t, d)
                                && !w(g, s, e)
                                && !w(g, s, d)
                        };
                    let list: Vec<(usize, (usize, usize, usize))> = (0..hidden.len())
                        .flat_map(|h| cells[h].iter().map(move |&c| (h, c)))
                        .filter(|&(h, (s, _, _))| !w(h, s, 0) && !w(h, 0, 0))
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
                                let ss = [0, t[0].1 .0, t[1].1 .0, t[2].1 .0];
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
                                            >= 20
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
                                    "{:?} ({}, {}) -> h{h} -> gust {} dial {} shift {n}/8",
                                    hidden[h].0,
                                    hidden[h].1.x,
                                    hidden[h].1.y,
                                    gust_name(s),
                                    DIALS[d]
                                )
                            })
                            .collect();
                        println!("FOUND score {score}/24 field {fi} (gust {strength}, tuned {tuned}, swirl {swirl:?}) obstacle ({ox}, {oy}) target y {ty}: {picks:?}");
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
