//! First-stage searches for three proposed levels (none is built). Bars were fixed before the first run.
//!
//! `cargo run --release --example search_cmb45_47 -- <45|46|47> <seed> <seconds>`
//!
//! * 45 Survey + Predict + Experiment: 3 hidden sources x 3 refused dial settings -> exit gate.
//! * 46 Predict + Tempo: pulsing field, 3 test launches, forecast 3 refused launch phases.
//! * 47 Survey + Shape + Synchronize: 3 hidden sources; choose a counter spot (3) and B's delay (4).
//!
//! These are screens with the real simulation. The repository's reader models are NOT run here.
use std::collections::HashSet;
use std::f64::consts::TAU;
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::sim::{simulate, Outcome, Rect, Region, SimConfig};

const BOUNDS: Rect = Rect::new(-6.0, -4.0, 6.0, 4.0);
const EXIT_X: f64 = 4.5;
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
    fn kind(&mut self) -> SourceKind {
        SourceKind::ALL[(self.next() * 4.0) as usize % 4]
    }
}

fn cfg() -> SimConfig {
    SimConfig::new(BOUNDS, 20.0)
}

/// Height at which a free flight crosses the exit line, if it does.
fn cross(f: &Field, start: V2, t0: f64) -> Option<f64> {
    let t = simulate(f, start, t0, &[], &cfg());
    t.points.iter().find(|p| p.x >= EXIT_X).map(|p| p.y)
}

/// Five gates that touch, numbered from the top.
#[derive(Clone, Copy, Debug)]
struct Gates {
    mid: f64,
    step: f64,
}
impl Gates {
    fn all() -> Vec<Gates> {
        let mut v = vec![];
        for step in [0.6, 0.8, 1.0, 1.2] {
            for i in -8..=8 {
                let mid = i as f64 * 0.2;
                if (mid.abs() + 2.0 * step) <= 3.8 {
                    v.push(Gates { mid, step });
                }
            }
        }
        v
    }
    fn centre(&self, i: usize) -> f64 {
        self.mid + self.step * (2.0 - i as f64)
    }
    /// The gate a height belongs to, only if it is well inside it (70% of the radius).
    fn clear(&self, y: f64) -> Option<usize> {
        let i = (2.0 - (y - self.mid) / self.step).round();
        if !(0.0..5.0).contains(&i) {
            return None;
        }
        let i = i as usize;
        ((y - self.centre(i)).abs() <= 0.35 * self.step).then_some(i)
    }
    /// The gate the engine reports, with the whole row moved by `dy`.
    fn flown(&self, f: &Field, start: V2, t0: f64, dy: f64) -> Option<usize> {
        let r: Vec<Region> = (0..5)
            .map(|i| Region::exit(EXIT_X, self.centre(i) + dy, self.step / 2.0, 'A'))
            .collect();
        match simulate(f, start, t0, &r, &cfg()).outcome {
            Outcome::Reached(i) => Some(i),
            _ => None,
        }
    }
    /// Same gate with the start nudged by 0.15 and the gates by 0.15.
    fn stable(&self, f: &Field, start: V2, t0: f64, want: usize) -> bool {
        self.flown(f, start, t0, 0.0) == Some(want)
            && DIRS
                .iter()
                .all(|d| self.flown(f, start + v2(d.0, d.1) * 0.15, t0, 0.0) == Some(want))
            && [0.15, -0.15]
                .iter()
                .all(|&dy| self.flown(f, start, t0, dy) == Some(want))
    }
}

// ------------------------------------------------------------------ cmb-45
fn search45(seed: u64, secs: u64) {
    const REFUSED: [f64; 3] = [1.0, 3.0, 5.0];
    const ALLOWED: [f64; 3] = [0.0, 2.0, 4.0];
    let mut r = Rng(seed * 0x9E37_79B9 + 1);
    let began = Instant::now();
    let gates = Gates::all();
    let (mut fields, mut table_ok, mut stable_ok, mut found) = (0, 0, 0, 0);
    let mut seen: HashSet<String> = HashSet::new();
    while began.elapsed().as_secs() < secs && found < 5 {
        fields += 1;
        let stream = v2(r.range(0.8, 1.3), r.range(-0.15, 0.15));
        let dial_c = v2(r.range(-2.5, 2.5), r.range(-3.0, 3.0));
        let dial_k = r.range(-0.5, 0.5);
        let soft = r.range(0.8, 1.6);
        let start = v2(-5.0, r.range(-1.5, 1.5));
        let (k, sigma) = (r.range(1.2, 2.4), r.range(0.7, 0.9));
        let base = Field::new()
            .fixed(Term::Uniform(stream))
            .tunable(Term::Vortex {
                c: dial_c,
                k: dial_k,
                soft,
            });
        let with = |s: Option<(SourceKind, V2)>, dial: f64| {
            let mut f = base.with_intensity(dial);
            if let Some((kind, c)) = s {
                f = f.fixed(kind.term(c, k, sigma));
            }
            f
        };
        let Some(none): Option<Vec<f64>> = REFUSED
            .iter()
            .map(|&d| cross(&with(None, d), start, 0.0))
            .collect()
        else {
            continue;
        };
        let mut pool = vec![];
        for _ in 0..30 {
            let s = (r.kind(), v2(r.range(-3.0, 3.0), r.range(-2.5, 2.5)));
            let ys: Option<Vec<f64>> = REFUSED
                .iter()
                .map(|&d| cross(&with(Some(s), d), start, 0.0))
                .collect();
            if let Some(ys) = ys {
                pool.push((s, ys));
            }
        }
        'gates: for g in &gates {
            let rows: Vec<(usize, [usize; 3])> = pool
                .iter()
                .enumerate()
                .filter_map(|(i, (_, ys))| {
                    let a = [g.clear(ys[0])?, g.clear(ys[1])?, g.clear(ys[2])?];
                    let two = a[0] != a[1] || a[1] != a[2];
                    let like_none = (0..3).filter(|&j| g.clear(none[j]) == Some(a[j])).count();
                    (two && like_none <= 1).then_some((i, a))
                })
                .collect();
            for x in 0..rows.len() {
                for y in x + 1..rows.len() {
                    for z in y + 1..rows.len() {
                        let t = [rows[x], rows[y], rows[z]];
                        let distinct = (0..3).all(|j| {
                            t[0].1[j] != t[1].1[j]
                                && t[1].1[j] != t[2].1[j]
                                && t[0].1[j] != t[2].1[j]
                        });
                        let apart = (0..3).all(|a| {
                            (a + 1..3).all(|b| pool[t[a].0].0 .1.dist(pool[t[b].0].0 .1) >= 1.5)
                        });
                        if !distinct || !apart {
                            continue;
                        }
                        table_ok += 1;
                        // answers must survive the start, the gates and the source being nudged
                        let robust = t.iter().all(|&(i, a)| {
                            let s = pool[i].0;
                            (0..3).all(|j| {
                                g.stable(&with(Some(s), REFUSED[j]), start, 0.0, a[j])
                                    && DIRS.iter().all(|d| {
                                        let m = (s.0, s.1 + v2(d.0, d.1) * 0.3);
                                        g.flown(&with(Some(m), REFUSED[j]), start, 0.0, 0.0)
                                            == Some(a[j])
                                    })
                            })
                        });
                        if !robust {
                            continue 'gates;
                        }
                        stable_ok += 1;
                        // scouts from the strip, at an allowed setting, must tell the three sources apart
                        let tells = ALLOWED.iter().any(|&d| {
                            (-6..=6).any(|h| {
                                let from = v2(-5.0, h as f64 * 0.5);
                                let trail: Vec<_> = t
                                    .iter()
                                    .map(|&(i, _)| {
                                        simulate(
                                            &with(Some(pool[i].0), d),
                                            from,
                                            0.0,
                                            &[],
                                            &SimConfig::new(BOUNDS, 6.0),
                                        )
                                    })
                                    .collect();
                                (0..3).all(|a| {
                                    (a + 1..3).all(|b| {
                                        trail[a]
                                            .points
                                            .iter()
                                            .zip(&trail[b].points)
                                            .any(|(p, q)| p.dist(*q) >= 0.5)
                                    })
                                })
                            })
                        });
                        if tells && seen.insert(format!("{fields}")) {
                            found += 1;
                            println!("FOUND45 field {fields}: stream {stream:?} dial vortex c {dial_c:?} k {dial_k} soft {soft} start {start:?} src k {k} sigma {sigma} gates {g:?}");
                            for &(i, a) in &t {
                                println!("   source {:?} exits at dial 1,3,5: {a:?}", pool[i].0);
                            }
                        }
                        break 'gates;
                    }
                }
            }
        }
    }
    println!("45 seed {seed}: fields {fields}, answer tables meeting the kill test {table_ok}, of those checked stable {stable_ok}, designs (scoutable too) {found}");
}

// ------------------------------------------------------------------ cmb-46
fn search46(seed: u64, secs: u64) {
    const N: usize = 48; // phases, 0.25 s apart, period 12 s
    const EDGE: usize = 3; // refused: within 0.5 s; first allowed test is 0.75 s away
    let ph = |i: usize| (i % N) as f64 * 0.25;
    let gap = |a: usize, b: usize| {
        let d = (a as i64 - b as i64).unsigned_abs() as usize % N;
        d.min(N - d)
    };
    let mut r = Rng(seed * 0x9E37_79B9 + 2);
    let began = Instant::now();
    let gates = Gates::all();
    let (mut fields, mut steady, mut kill, mut reader, mut found) = (0, 0, 0, 0, 0);
    while began.elapsed().as_secs() < secs && found < 5 {
        fields += 1;
        let stream = v2(r.range(0.8, 1.3), r.range(-0.15, 0.15));
        let omega = TAU / 12.0;
        let pulse = |r: &mut Rng| Term::Modulated {
            inner: Box::new(if r.next() < 0.5 {
                Term::Uniform(v2(r.range(-0.2, 0.2), r.range(-0.6, 0.6)))
            } else {
                Term::Vortex {
                    c: v2(r.range(-2.5, 2.5), r.range(-3.0, 3.0)),
                    k: r.range(-1.5, 1.5),
                    soft: r.range(0.8, 1.6),
                }
            }),
            offset: 0.0,
            amp: 1.0,
            omega,
            phase: r.range(0.0, 6.28),
        };
        let mut f = Field::new()
            .fixed(Term::Uniform(stream))
            .fixed(pulse(&mut r));
        if r.next() < 0.7 {
            f = f.fixed(Term::Vortex {
                c: v2(r.range(-2.5, 2.5), r.range(-3.0, 3.0)),
                k: r.range(-1.2, 1.2),
                soft: r.range(0.8, 1.4),
            });
        }
        let start = v2(-5.0, r.range(-1.5, 1.5));
        let mut ys = vec![];
        for i in 0..N {
            match cross(&f, start, ph(i)) {
                Some(y) => ys.push(y),
                None => break,
            }
        }
        if ys.len() < N {
            continue;
        }
        let jump = (0..N)
            .map(|i| (ys[i] - ys[(i + 1) % N]).abs())
            .fold(0.0, f64::max);
        let (lo, hi) = ys
            .iter()
            .fold((f64::MAX, f64::MIN), |a, &y| (a.0.min(y), a.1.max(y)));
        if jump > 0.35 || hi - lo < 1.8 {
            continue;
        }
        steady += 1;
        // the reader: fit a + b sin + c cos through three tests, then read the gate at any phase
        let fit = |t: [usize; 3], at: usize| -> f64 {
            let row = |i: usize| [1.0, (omega * ph(i)).sin(), (omega * ph(i)).cos()];
            let det = |m: [[f64; 3]; 3]| {
                m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                    - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                    + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
            };
            let m = [row(t[0]), row(t[1]), row(t[2])];
            let d = det(m);
            let q = row(at);
            (0..3)
                .map(|c| {
                    let mut mc = m;
                    for k in 0..3 {
                        mc[k][c] = ys[t[k]];
                    }
                    det(mc) / d * q[c]
                })
                .sum()
        };
        'gates: for g in &gates {
            // phases whose answer is clear and differs from both nearest testable launches
            let hard: Vec<(usize, usize)> = (0..N)
                .filter_map(|i| {
                    let a = g.clear(ys[i])?;
                    let differs = |j: usize| g.clear(ys[j % N]) != Some(a);
                    (differs(i + EDGE) && differs(i + N - EDGE)).then_some((i, a))
                })
                .collect();
            for x in 0..hard.len() {
                for y in x + 1..hard.len() {
                    for z in y + 1..hard.len() {
                        let q = [hard[x], hard[y], hard[z]];
                        if q[0].1 == q[1].1
                            || q[1].1 == q[2].1
                            || q[0].1 == q[2].1
                            || (0..3).any(|a| (a + 1..3).any(|b| gap(q[a].0, q[b].0) < 8))
                        {
                            continue;
                        }
                        kill += 1;
                        let allowed: Vec<usize> = (0..N)
                            .filter(|&i| q.iter().all(|&(j, _)| gap(i, j) >= EDGE))
                            .collect();
                        let ok = |t: [usize; 3]| {
                            q.iter().all(|&(j, a)| {
                                let v = fit(t, j);
                                (((2.0 - (v - g.mid) / g.step).round()) as i64) == a as i64
                            })
                        };
                        let rate = |spread: bool| {
                            let (mut n, mut w) = (0, 0);
                            for &a in &allowed {
                                let t = if spread {
                                    [a, (a + 16) % N, (a + 32) % N]
                                } else {
                                    [a, (a + 2) % N, (a + 4) % N]
                                };
                                if t.iter().all(|i| allowed.contains(i)) {
                                    n += 1;
                                    w += ok(t) as usize;
                                }
                            }
                            (n, w as f64 / n.max(1) as f64)
                        };
                        let (n, good) = rate(true);
                        let (_, bunched) = rate(false);
                        if n < 4 || good < 0.7 || bunched > 0.3 {
                            continue;
                        }
                        reader += 1;
                        let robust = q.iter().all(|&(i, a)| {
                            g.stable(&f, start, ph(i), a)
                                && [-0.15, 0.15].iter().all(|d| {
                                    g.flown(&f, start, (ph(i) + d + 12.0) % 12.0, 0.0) == Some(a)
                                })
                        });
                        if !robust {
                            continue 'gates;
                        }
                        found += 1;
                        println!("FOUND46 field {fields}: {:?} start {start:?} gates {g:?}\n   forecast (phase s, gate) {:?}; fit reader spread {good:.2} bunched {bunched:.2}; max jump {jump:.2}",
                            f.layers.iter().map(|l| &l.term).collect::<Vec<_>>(),
                            q.map(|(i, a)| (ph(i), a)));
                        break 'gates;
                    }
                }
            }
            if found >= 5 {
                break;
            }
        }
    }
    println!("46 seed {seed}: fields {fields}, steady {steady}, forecast triples passing the copy test {kill}, also passing the fit reader {reader}, designs (stable too) {found}");
}

// ------------------------------------------------------------------ cmb-47
const SPOTS: usize = 8;
const OFFS: usize = 17; // -4 .. 4 s in steps of 0.5
const BAND: f64 = 0.6;

struct Meet {
    base: Field,
    a: V2,
    b: V2,
    target: V2,
    radius: f64,
    k: f64,
    sigma: f64,
    counter: SourceKind,
}
impl Meet {
    fn field(&self, hidden: (SourceKind, V2), spot: V2) -> Field {
        self.base
            .clone()
            .fixed(hidden.0.term(hidden.1, self.k, self.sigma))
            .fixed(self.counter.term(spot, self.k, self.sigma))
    }
    fn arrive(&self, f: &Field, start: V2, t0: f64, target: V2) -> Option<f64> {
        let t = simulate(
            f,
            start,
            t0,
            &[Region::target(target.x, target.y, self.radius)],
            &cfg(),
        );
        matches!(t.outcome, Outcome::Reached(0)).then(|| t0 + t.duration())
    }
    /// Winning offsets as a bit mask, among `mask`.
    fn wins(&self, f: &Field, target: V2, mask: u32) -> u32 {
        let mut a_at = [None; 9];
        let mut b_at = [None; 9];
        let mut out = 0;
        for o in 0..OFFS {
            if mask & (1 << o) == 0 {
                continue;
            }
            let off = o as i64 - 8; // in half seconds
            let (ia, ib) = ((-off).max(0) as usize, off.max(0) as usize);
            let a =
                *a_at[ia].get_or_insert_with(|| self.arrive(f, self.a, ia as f64 * 0.5, target));
            let Some(a) = a else { continue };
            let b =
                *b_at[ib].get_or_insert_with(|| self.arrive(f, self.b, ib as f64 * 0.5, target));
            if b.is_some_and(|b| (a - b).abs() <= BAND) {
                out |= 1 << o;
            }
        }
        out
    }
}

fn search47(seed: u64, secs: u64) {
    let mut r = Rng(seed * 0x9E37_79B9 + 3);
    let began = Instant::now();
    let (mut fields, mut table, mut found) = (0, 0, 0);
    while began.elapsed().as_secs() < secs && found < 5 {
        fields += 1;
        let target = v2(r.range(3.0, 4.6), r.range(-1.2, 1.2));
        let mut base = Field::new()
            .fixed(Term::Uniform(v2(r.range(0.7, 1.1), r.range(-0.1, 0.1))))
            .fixed(Term::Radial {
                c: target,
                k: r.range(-4.0, -1.0),
                soft: r.range(0.7, 1.2),
            })
            .fixed(Term::Modulated {
                inner: Box::new(Term::Uniform(v2(r.range(-0.2, 0.2), r.range(-0.4, 0.4)))),
                offset: 0.0,
                amp: 1.0,
                omega: TAU / 12.0,
                phase: r.range(0.0, 6.28),
            });
        base = base.fixed(Term::Vortex {
            c: v2(r.range(-2.0, 2.0), r.range(-3.0, 3.0)),
            k: r.range(-1.5, 1.5),
            soft: r.range(0.8, 1.5),
        });
        let m = Meet {
            base,
            a: v2(-5.0, r.range(-2.8, -0.8)),
            b: v2(-5.0, r.range(0.8, 2.8)),
            target,
            radius: r.range(0.6, 0.85),
            k: r.range(1.2, 2.2),
            sigma: r.range(0.7, 0.9),
            counter: r.kind(),
        };
        let point = |r: &mut Rng| v2(r.range(-3.0, 2.5), r.range(-2.5, 2.5));
        let spots: Vec<V2> = (0..SPOTS).map(|_| point(&mut r)).collect();
        let hidden: Vec<(SourceKind, V2)> = (0..14).map(|_| (r.kind(), point(&mut r))).collect();
        let w: Vec<[u32; SPOTS]> = hidden
            .iter()
            .map(|&h| {
                std::array::from_fn(|p| m.wins(&m.field(h, spots[p]), target, (1 << OFFS) - 1))
            })
            .collect();
        // sources with a few, not all, winning plans
        let live: Vec<usize> = (0..hidden.len())
            .filter(|&s| w[s].iter().any(|&x| x != 0))
            .collect();
        if live.len() < 3 {
            continue;
        }
        let mut tries = 0;
        'field: for p0 in 0..SPOTS {
            for p1 in 0..SPOTS {
                for p2 in 0..SPOTS {
                    let ps = [p0, p1, p2];
                    if p0 == p1 || p1 == p2 || p0 == p2 {
                        continue;
                    }
                    // source i wins at spot ps[i]
                    for &s0 in &live {
                        for &s1 in &live {
                            for &s2 in &live {
                                let ss = [s0, s1, s2];
                                if s0 == s1
                                    || s1 == s2
                                    || s0 == s2
                                    || (0..3).any(|i| w[ss[i]][ps[i]] == 0)
                                {
                                    continue;
                                }
                                if (0..3).any(|a| {
                                    (a + 1..3).any(|b| {
                                        hidden[ss[a]].1.dist(hidden[ss[b]].1) < 1.5
                                            || spots[ps[a]].dist(spots[ps[b]]) < 1.0
                                    })
                                }) {
                                    continue;
                                }
                                let bits = |x: u32| (0..OFFS).filter(move |o| x & (1 << o) != 0);
                                for o0 in bits(w[s0][p0]) {
                                    for o1 in bits(w[s1][p1]) {
                                        for o2 in bits(w[s2][p2]) {
                                            let os = [o0, o1, o2];
                                            if o0.abs_diff(o1) < 2
                                                || o1.abs_diff(o2) < 2
                                                || o0.abs_diff(o2) < 2
                                            {
                                                continue;
                                            }
                                            let d = (1u32 << o0) | (1 << o1) | (1 << o2);
                                            let unique = (0..3).all(|i| {
                                                (0..3).all(|j| {
                                                    w[ss[i]][ps[j]] & d
                                                        == if i == j { 1 << os[i] } else { 0 }
                                                })
                                            });
                                            if !unique {
                                                continue;
                                            }
                                            // a fourth delay that never wins, apart from the others
                                            let Some(o3) = (0..OFFS).find(|&o| {
                                                os.iter().all(|&x| x.abs_diff(o) >= 2)
                                                    && (0..3).all(|i| {
                                                        (0..3).all(|j| {
                                                            w[ss[i]][ps[j]] & (1 << o) == 0
                                                        })
                                                    })
                                            }) else {
                                                continue;
                                            };
                                            table += 1;
                                            tries += 1;
                                            let d4 = d | (1 << o3);
                                            let same = |i: usize, shift: V2, tgt: V2| {
                                                let h = (hidden[ss[i]].0, hidden[ss[i]].1 + shift);
                                                (0..3).all(|j| {
                                                    m.wins(&m.field(h, spots[ps[j]]), tgt, d4)
                                                        == if i == j { 1 << os[i] } else { 0 }
                                                })
                                            };
                                            let robust = (0..3).all(|i| {
                                                DIRS.iter()
                                                    .all(|v| same(i, v2(v.0, v.1) * 0.15, m.target))
                                                    && DIRS.iter().all(|v| {
                                                        same(
                                                            i,
                                                            V2::ZERO,
                                                            m.target + v2(v.0, v.1) * 0.3,
                                                        )
                                                    })
                                            });
                                            // some scout launch from the strip must tell all three sources apart
                                            let tells = || {
                                                (-6..=6).any(|h| {
                                                    let from = v2(-5.0, h as f64 * 0.5);
                                                    let trail: Vec<_> = (0..3)
                                                        .map(|i| {
                                                            let src = hidden[ss[i]];
                                                            let f = m.base.clone().fixed(
                                                                src.0.term(src.1, m.k, m.sigma),
                                                            );
                                                            simulate(
                                                                &f,
                                                                from,
                                                                0.0,
                                                                &[],
                                                                &SimConfig::new(BOUNDS, 6.0),
                                                            )
                                                            .points
                                                        })
                                                        .collect();
                                                    (0..3).all(|a| {
                                                        (a + 1..3).all(|b| {
                                                            trail[a]
                                                                .iter()
                                                                .zip(&trail[b])
                                                                .any(|(p, q)| p.dist(*q) >= 0.5)
                                                        })
                                                    })
                                                })
                                            };
                                            if robust && tells() {
                                                found += 1;
                                                println!("FOUND47 field {fields}: {:?} A {:?} B {:?} target {:?} r {} counter {:?} k {} sigma {}",
                                                    m.base.layers.iter().map(|l| &l.term).collect::<Vec<_>>(), m.a, m.b, m.target, m.radius, m.counter, m.k, m.sigma);
                                                for i in 0..3 {
                                                    println!(
                                                        "   hidden {:?} -> spot {:?}, delay {} s",
                                                        hidden[ss[i]],
                                                        spots[ps[i]],
                                                        (os[i] as f64 - 8.0) / 2.0
                                                    );
                                                }
                                                println!(
                                                    "   fourth delay {} s",
                                                    (o3 as f64 - 8.0) / 2.0
                                                );
                                                break 'field;
                                            }
                                            if tries > 40 {
                                                break 'field;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!("47 seed {seed}: fields {fields}, tables meeting the kill test {table}, designs (stable too) {found}");
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let seed = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    match a.first().map(String::as_str) {
        Some("45") => search45(seed, secs),
        Some("46") => search46(seed, secs),
        Some("47") => search47(seed, secs),
        _ => eprintln!("usage: <45|46|47> <seed> <seconds>"),
    }
}
