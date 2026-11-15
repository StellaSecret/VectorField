//! Search for `cmb-45` "Dead Reckoning" (Survey + Predict + Experiment).
//!
//! `cargo run --release --example search_cmb45 -- <seed> <seconds> [best-file]`
//!
//! A first screen (`search_cmb45_47`) passed a design whose answers at settings 1 and 5 equalled those at 0 and 4,
//! so copying worked. This search brackets every asked setting with two a scout can fly, and scores candidates with
//! `validate_scout::ask_report` on the level as is, with the gates moved and with the marked places moved.
//! Random designs almost never pass, so it climbs: mutate the best design and keep what misses fewer measures.
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{Level, Rules, ScoutAct};
use vfield::sim::{simulate, Rect, Region, SimConfig};
use vfield::validate_scout::{ask_report, AskReport, MOVE, TOLERANCE_MIN};

const ASKS: [usize; 3] = [1, 3, 5];
const DIRS: [(f64, f64); 4] = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];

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

#[derive(Clone, Copy, Debug)]
struct Gates {
    mid: f64,
    step: f64,
}
impl Gates {
    fn centre(&self, i: usize) -> f64 {
        ((self.mid + self.step * (1.5 - i as f64)) * 100.0).round() / 100.0
    }
}

/// The candidate as a level.
fn level(
    proto: &Level,
    field: &Field,
    start: V2,
    pool: &[(SourceKind, V2)],
    k: f64,
    sigma: f64,
    g: Gates,
    gate_shift: V2,
    place_shift: V2,
) -> Level {
    let mut l = proto.clone();
    l.field = field.clone();
    l.regions = (0..4)
        .map(|i| {
            Region::exit(
                4.5 + gate_shift.x,
                g.centre(i) + gate_shift.y,
                g.step / 2.0,
                ['A', 'B', 'C', 'D'][i],
            )
        })
        .collect();
    let Rules::Scout(r) = &mut l.rules else {
        unreachable!()
    };
    r.act = ScoutAct::ExitAt {
        asks: ASKS.iter().map(|&a| a as f64).collect(),
    };
    r.start = start;
    r.exits = (0..4).collect();
    r.scouts = 3;
    r.zone = Rect::new(-5.6, -3.4, -4.4, 3.4);
    r.scout_time = 6.0;
    r.pool = pool.iter().map(|&(s, p)| (s, p + place_shift)).collect();
    r.k = k;
    r.sigma = sigma;
    r.streak = 3;
    r.dials = vec![0.0, 2.0, 4.0, 6.0];
    l
}

/// Everything a mutation may change.
#[derive(Clone)]
struct Design {
    stream: V2,
    centre: V2,
    swirl: f64,
    soft: f64,
    start: V2,
    k: f64,
    sigma: f64,
    pool: [(SourceKind, V2); 3],
    gates: Gates,
}

fn kind(r: &mut Rng) -> SourceKind {
    SourceKind::ALL[(r.next() * 4.0) as usize % 4]
}
fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn random(r: &mut Rng) -> Design {
    let mut place = || (kind(r), v2(r.range(-3.0, 3.0), r.range(-2.5, 2.5)));
    let pool = [place(), place(), place()];
    Design {
        stream: v2(r.range(0.8, 1.3), r.range(-0.15, 0.15)),
        centre: v2(r.range(-2.5, 3.0), r.range(-4.0, 4.0)),
        swirl: r.range(-0.7, 0.7),
        soft: r.range(0.8, 1.8),
        start: v2(-5.0, r.range(-1.5, 1.5)),
        k: r.range(1.2, 2.4),
        sigma: r.range(0.7, 0.9),
        pool,
        gates: Gates {
            mid: r.range(-0.8, 0.8),
            step: r.range(1.1, 1.6),
        },
    }
}

fn mutate(r: &mut Rng, d: &Design) -> Design {
    let mut n = d.clone();
    // mostly small steps: the last misses are answers just across a gate's edge
    let fine = [0.08, 0.3, 1.0][(r.next() * 3.0) as usize % 3];
    for _ in 0..1 + (r.next() * 3.0) as usize {
        // the draws that pick what to change use `by` >= 1.5 and keep their full width
        let mut j = |x: f64, by: f64, lo: f64, hi: f64| {
            let by = if by >= 1.5 { by } else { by * fine };
            round((x + r.next() * 2.0 * by - by).clamp(lo, hi))
        };
        match (j(0.0, 6.0, -6.0, 5.99) + 6.0) as usize {
            0 => {
                n.stream = v2(
                    j(n.stream.x, 0.1, 0.8, 1.3),
                    j(n.stream.y, 0.05, -0.15, 0.15),
                )
            }
            1 => n.centre = v2(j(n.centre.x, 0.5, -2.5, 3.0), j(n.centre.y, 0.5, -4.0, 4.0)),
            2 => n.swirl = j(n.swirl, 0.1, -0.8, 0.8),
            3 => n.soft = j(n.soft, 0.2, 0.8, 1.8),
            4 => n.start.y = j(n.start.y, 0.3, -1.5, 1.5),
            5 => n.k = j(n.k, 0.2, 1.2, 2.4),
            6 => n.sigma = j(n.sigma, 0.05, 0.7, 0.9),
            7 => n.gates.mid = j(n.gates.mid, 0.2, -0.8, 0.8),
            8 => n.gates.step = j(n.gates.step, 0.1, 1.1, 1.7),
            9 => {
                let i = (j(0.0, 1.5, -1.5, 1.49) + 1.5) as usize;
                n.pool[i].0 = kind(r);
            }
            _ => {
                let i = (j(0.0, 1.5, -1.5, 1.49) + 1.5) as usize;
                let p = n.pool[i].1;
                n.pool[i].1 = v2(j(p.x, 0.4, -3.0, 3.0), j(p.y, 0.4, -2.5, 2.5));
            }
        }
    }
    n
}

/// A design as plain numbers, to carry the best one from one run to the next.
fn save(d: &Design) -> String {
    let mut v = vec![
        d.stream.x,
        d.stream.y,
        d.centre.x,
        d.centre.y,
        d.swirl,
        d.soft,
        d.start.y,
        d.k,
        d.sigma,
        d.gates.mid,
        d.gates.step,
    ];
    for (kind, p) in d.pool {
        let i = SourceKind::ALL.iter().position(|&x| x == kind).unwrap();
        v.extend([i as f64, p.x, p.y]);
    }
    v.iter()
        .map(|x| x.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn load(text: &str) -> Option<Design> {
    let v: Vec<f64> = text
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    (v.len() == 20).then(|| Design {
        stream: v2(v[0], v[1]),
        centre: v2(v[2], v[3]),
        swirl: v[4],
        soft: v[5],
        start: v2(-5.0, v[6]),
        k: v[7],
        sigma: v[8],
        gates: Gates {
            mid: v[9],
            step: v[10],
        },
        pool: std::array::from_fn(|i| {
            (
                SourceKind::ALL[v[11 + 3 * i] as usize],
                v2(v[12 + 3 * i], v[13 + 3 * i]),
            )
        }),
    })
}

/// How far a report is from holding: 0 exactly when `AskReport::holds`.
fn penalty(a: &AskReport) -> f64 {
    let third = a.answers / 3;
    let mut p = a.same_pattern as usize as f64;
    for row in &a.table {
        for i in 0..row.len() {
            p += 3.0 * row[i].is_none() as usize as f64;
            p += (0..i).filter(|&j| row[i] == row[j]).count() as f64;
        }
    }
    p += (0..3)
        .filter(|&s| a.table.iter().all(|row| row[s] == a.table[0][s]))
        .count() as f64;
    p += a.copy_below.saturating_sub(third) as f64 + a.copy_above.saturating_sub(third) as f64;
    p += a.visible.saturating_sub(third) as f64 + a.best_fixed.saturating_sub(third + 1) as f64;
    p += (a.answers - a.reader) as f64;
    p + 10.0 * (TOLERANCE_MIN - a.tolerance).max(0.0)
}

struct Judge {
    proto: Level,
}
impl Judge {
    fn level(&self, d: &Design, gs: V2, ps: V2) -> Level {
        let field = Field::new()
            .fixed(Term::Uniform(d.stream))
            .tunable(Term::Vortex {
                c: d.centre,
                k: d.swirl,
                soft: d.soft,
            })
            .with_intensity(0.0);
        level(
            &self.proto,
            &field,
            d.start,
            &d.pool,
            d.k,
            d.sigma,
            d.gates,
            gs,
            ps,
        )
    }
    /// The measures that need only flights (no reader), from the height where each flight crosses the exit line:
    /// `(count of misses, how far the answers lie from the middle of their gates)`.
    fn cheap(&self, d: &Design, gs: V2, ps: V2) -> (f64, f64) {
        let l = self.level(d, gs, ps);
        let cfg = SimConfig::new(l.bounds, 30.0);
        let gate = |f: &Field| -> Option<(usize, f64)> {
            let y = simulate(f, d.start, 0.0, &[], &cfg)
                .points
                .iter()
                .find(|p| p.x >= 4.5 + gs.x)?
                .y
                - gs.y;
            let i = (1.5 - (y - d.gates.mid) / d.gates.step).round();
            (0.0..4.0)
                .contains(&i)
                .then(|| (i as usize, (y - d.gates.centre(i as usize)).abs()))
        };
        let (mut miss, mut off) = (0.0, 0.0);
        let mut table = [[None; 3]; 3];
        let (mut below, mut above, mut visible) = (0usize, 0usize, 0usize);
        for (j, &ask) in ASKS.iter().enumerate() {
            let none = gate(&l.field.with_intensity(ask as f64)).map(|g| g.0);
            for (i, &(kind, pos)) in d.pool.iter().enumerate() {
                let pos = pos + ps;
                let at = |dial: usize| {
                    let mut f = l.field.clone();
                    f.intensity = dial as f64;
                    gate(&f.fixed(kind.term(pos, d.k, d.sigma)))
                };
                match at(ask) {
                    Some((g, o)) => {
                        table[j][i] = Some(g);
                        // within 0.3 of the middle, a move of the gates by 0.3 cannot change the gate (radius >= 0.55)
                        off += (o - 0.3).max(0.0);
                        below += (at(ask - 1).map(|g| g.0) == Some(g)) as usize;
                        above += (at(ask + 1).map(|g| g.0) == Some(g)) as usize;
                        visible += (none == Some(g)) as usize;
                    }
                    None => miss += 3.0,
                }
            }
        }
        for row in &table {
            miss += (0..3)
                .flat_map(|a| (0..a).map(move |b| (a, b)))
                .filter(|&(a, b)| row[a] == row[b])
                .count() as f64;
        }
        miss += (0..3)
            .filter(|&s| table.iter().all(|row| row[s] == table[0][s]))
            .count() as f64;
        let steps = |s: usize| {
            [
                table[1][s]
                    .zip(table[0][s])
                    .map(|(a, b): (usize, usize)| a as i64 - b as i64),
                table[2][s]
                    .zip(table[1][s])
                    .map(|(a, b): (usize, usize)| a as i64 - b as i64),
            ]
        };
        miss += (steps(1) == steps(0) && steps(2) == steps(0)) as usize as f64;
        let fixed = (0..4)
            .map(|e| table.iter().flatten().filter(|&&g| g == Some(e)).count())
            .max()
            .unwrap();
        miss += below.saturating_sub(3) as f64 + above.saturating_sub(3) as f64;
        miss += visible.saturating_sub(3) as f64 + fixed.saturating_sub(4) as f64;
        (miss, off)
    }
    /// Lower is better; 0 means every measure holds, in place and after all eight moves.
    fn score(&self, d: &Design) -> f64 {
        let apart = (0..3)
            .flat_map(|a| (0..a).map(move |b| (a, b)))
            .filter(|&(a, b)| d.pool[a].1.dist(d.pool[b].1) < 1.8)
            .count() as f64;
        let (mut miss, off) = self.cheap(d, V2::ZERO, V2::ZERO);
        for dir in DIRS {
            let s = v2(dir.0, dir.1) * MOVE;
            miss += self.cheap(d, s, V2::ZERO).0 + self.cheap(d, V2::ZERO, s).0;
        }
        if miss + apart > 0.0 {
            return 1000.0 + 20.0 * (miss + 3.0 * apart) + off;
        }
        let base = penalty(&ask_report(&self.level(d, V2::ZERO, V2::ZERO)));
        let mut moved = 0.0;
        for dir in DIRS {
            let s = v2(dir.0, dir.1) * MOVE;
            moved += penalty(&ask_report(&self.level(d, s, V2::ZERO)));
            moved += penalty(&ask_report(&self.level(d, V2::ZERO, s)));
        }
        if base + moved < 6.0 {
            let here = ask_report(&self.level(d, V2::ZERO, V2::ZERO)).table;
            for dir in DIRS {
                let mut n = d.clone();
                n.start = d.start + v2(dir.0, dir.1) * 0.15;
                let there = ask_report(&self.level(&n, V2::ZERO, V2::ZERO)).table;
                moved += here
                    .iter()
                    .flatten()
                    .zip(there.iter().flatten())
                    .filter(|(a, b)| a != b)
                    .count() as f64;
            }
        } else {
            moved += 12.0;
        }
        // `off` leads the climb towards answers that no move can carry over a gate's edge
        base * 20.0 + moved + if moved + base > 0.0 { 8.0 * off } else { 0.0 }
    }
}

fn main() {
    let a: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|s| s.parse().ok())
        .collect();
    let (seed, secs) = (*a.first().unwrap_or(&1), *a.get(1).unwrap_or(&60));
    let judge = Judge {
        proto: vfield::levels::all()
            .into_iter()
            .find(|l| l.id == "cmb-16")
            .unwrap(),
    };
    let mut r = Rng(seed * 0x9E37_79B9 + 45);
    let began = Instant::now();
    let (mut climbs, mut evals) = (0, 0);
    // a third argument names a file holding the best design so far; every other climb starts from it
    let file = std::env::args().nth(3);
    let mut kept = file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| load(&t));
    let mut overall = kept.as_ref().map_or(f64::MAX, |d| judge.score(d));
    // with 0 seconds: describe the saved design and stop
    if secs == 0 {
        let d = kept.as_ref().expect("no saved design to describe");
        println!("score {overall:.2}: {}", save(d));
        println!(
            "  in place {:?}",
            ask_report(&judge.level(d, V2::ZERO, V2::ZERO))
        );
        for dir in DIRS {
            let s = v2(dir.0, dir.1) * MOVE;
            for (what, l) in [
                ("gates", judge.level(d, s, V2::ZERO)),
                ("places", judge.level(d, V2::ZERO, s)),
            ] {
                let a = ask_report(&l);
                println!(
                    "  {what} ({:+.1},{:+.1}) {:?} table {:?} copy {}/{} reader {} tol {:.2}",
                    s.x,
                    s.y,
                    a.failures(),
                    a.table,
                    a.copy_below,
                    a.copy_above,
                    a.reader,
                    a.tolerance
                );
            }
        }
        return;
    }
    while began.elapsed().as_secs() < secs {
        climbs += 1;
        let mut best = match &kept {
            Some(d) if climbs % 2 == 0 => mutate(&mut r, d),
            _ => random(&mut r),
        };
        let mut score = judge.score(&best);
        let mut stale = 0;
        while stale < 600 && score > 0.0 && began.elapsed().as_secs() < secs {
            let next = mutate(&mut r, &best);
            let s = judge.score(&next);
            evals += 1;
            stale += 1;
            if s <= score {
                if s < score {
                    stale = 0;
                }
                (best, score) = (next, s);
            }
        }
        if score < overall {
            overall = score;
            kept = Some(best.clone());
            if let Some(f) = &file {
                std::fs::write(f, save(&best)).expect("cannot write the best design");
            }
            let d = &best;
            println!("climb {climbs} eval {evals}: score {score:.2}");
            println!("  stream {:?} centre {:?} swirl {} soft {} start {:?} k {} sigma {} gates mid {} step {}", d.stream, d.centre, d.swirl, d.soft, d.start, d.k, d.sigma, d.gates.mid, d.gates.step);
            println!("  pool {:?}", d.pool);
            for dir in DIRS {
                let s = v2(dir.0, dir.1) * MOVE;
                println!(
                    "  moved ({:+.1},{:+.1}): gates {:?}; places {:?}",
                    s.x,
                    s.y,
                    ask_report(&judge.level(d, s, V2::ZERO)).failures(),
                    ask_report(&judge.level(d, V2::ZERO, s)).failures()
                );
            }
            println!("  {:?}", ask_report(&judge.level(d, V2::ZERO, V2::ZERO)));
            if score == 0.0 {
                break;
            }
        }
    }
    println!("seed {seed}: climbs {climbs}, evaluations {evals}, best score {overall:.2}");
}
