//! cmb-36 "Intercept" (Predict + Synchronize): design search.
//!
//! A visible, pulsing field. A drone is released at clock 0 from one of three starts and flies to one of four exit gates;
//! only its first `STUB` seconds are drawn. The player picks one of four pads (a forecast of the drone's gate: pad `i`
//! feeds gate `i`) and one of 13 launch delays; a win is both probes in the same gate within `BAND` seconds.
//!
//! `cargo run --release --example search_cmb36 -- search <seed> <seconds> <store>`   evolve designs (resumes from the store)
//! `cargo run --release --example search_cmb36 -- show <store> [line]`               every measure of the stored designs
use std::time::Instant;
use vfield::field::{Field, Term};
use vfield::sim::{Outcome, Region, RegionKind};
use vfield::{v2, V2};

pub const BAND: f64 = 0.6;
pub const STUB: f64 = 2.0;
pub const MOVE: f64 = 0.3;
const TAU: f64 = std::f64::consts::TAU;
const NDELAY: usize = 13;
const NPAD: usize = 4;
const NSTART: usize = 3;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / ((1u64 << 31) as f64)
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
    fn gauss(&mut self) -> f64 {
        let (a, b) = (self.next().max(1e-12), self.next());
        (-2.0 * a.ln()).sqrt() * (TAU * b).cos()
    }
}

const NP: usize = 44;
const NAMES: [&str; NP] = [
    "ux", "uy", "v1x", "v1y", "v1k", "v1soft", "v2x", "v2y", "v2k", "v2soft", "pcx", "pcy", "pk",
    "psoft", "poff", "pamp", "pphase", "sx", "sy", "sk", "ssoft", "rg", "g0x", "g0y", "g1x", "g1y",
    "g2x", "g2y", "g3x", "g3y", "p0x", "p0y", "p1x", "p1y", "p2x", "p2y", "p3x", "p3y", "d0x",
    "d0y", "d1x", "d1y", "d2x", "d2y",
];
// lo, hi, mutation scale
const RANGE: [(f64, f64, f64); NP] = [
    (0.3, 1.6, 0.06),
    (-0.4, 0.4, 0.05),
    (-4.0, 4.0, 0.3),
    (-4.5, 4.5, 0.3),
    (-3.0, 3.0, 0.2),
    (0.5, 2.5, 0.1),
    (-4.0, 4.0, 0.3),
    (-4.5, 4.5, 0.3),
    (-3.0, 3.0, 0.2),
    (0.5, 2.5, 0.1),
    (-3.0, 3.0, 0.3),
    (-3.0, 3.0, 0.3),
    (-4.0, 4.0, 0.25),
    (0.5, 2.5, 0.1),
    (-0.5, 0.5, 0.08),
    (0.0, 1.5, 0.1),
    (0.0, TAU, 0.3),
    (-3.0, 5.0, 0.3),
    (-3.0, 3.0, 0.3),
    (-3.0, 3.0, 0.2),
    (0.5, 2.5, 0.1),
    (0.6, 0.9, 0.04),
    (3.6, 5.1, 0.15),
    (-3.3, 3.3, 0.15),
    (3.6, 5.1, 0.15),
    (-3.3, 3.3, 0.15),
    (3.6, 5.1, 0.15),
    (-3.3, 3.3, 0.15),
    (3.6, 5.1, 0.15),
    (-3.3, 3.3, 0.15),
    (0.5, 5.0, 0.2),
    (-3.5, 3.5, 0.2),
    (0.5, 5.0, 0.2),
    (-3.5, 3.5, 0.2),
    (0.5, 5.0, 0.2),
    (-3.5, 3.5, 0.2),
    (0.5, 5.0, 0.2),
    (-3.5, 3.5, 0.2),
    (-5.4, -3.0, 0.2),
    (-3.0, 3.0, 0.2),
    (-5.4, -3.0, 0.2),
    (-3.0, 3.0, 0.2),
    (-5.4, -3.0, 0.2),
    (-3.0, 3.0, 0.2),
];
type X = [f64; NP];

fn sample(rng: &mut Rng) -> X {
    let mut x = [0.0; NP];
    for i in 0..NP {
        x[i] = rng.range(RANGE[i].0, RANGE[i].1);
    }
    // gates spread along the right edge, in order; pads near their gates
    let mut ys = [
        rng.range(-3.3, 3.3),
        rng.range(-3.3, 3.3),
        rng.range(-3.3, 3.3),
        rng.range(-3.3, 3.3),
    ];
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for g in 0..4 {
        x[23 + 2 * g] = ys[g];
        x[31 + 2 * g] = (ys[g] + rng.range(-0.8, 0.8)).clamp(-3.5, 3.5);
    }
    x
}
fn clamp(x: &mut X) {
    for i in 0..NP {
        x[i] = x[i].clamp(RANGE[i].0, RANGE[i].1);
    }
}
fn mutate(x: &X, rng: &mut Rng, sigma: f64) -> X {
    let mut y = *x;
    let n = 1 + (rng.next() * 4.0) as usize;
    for _ in 0..n {
        let i = (rng.next() * NP as f64) as usize;
        y[i] += rng.gauss() * RANGE[i].2 * sigma;
    }
    clamp(&mut y);
    for v in y.iter_mut() {
        *v = (*v * 1000.0).round() / 1000.0;
    }
    y
}

pub fn gate(x: &X, g: usize) -> V2 {
    v2(x[22 + 2 * g], x[23 + 2 * g])
}
pub fn pad(x: &X, p: usize) -> V2 {
    v2(x[30 + 2 * p], x[31 + 2 * p])
}
pub fn start(x: &X, s: usize) -> V2 {
    v2(x[38 + 2 * s], x[39 + 2 * s])
}

/// The field, with the pulsing vortex either live (`None`) or frozen at clock `c`.
pub fn field_of(x: &X, frozen: Option<f64>) -> Field {
    let mut f = Field::new().fixed(Term::Uniform(v2(x[0], x[1])));
    if x[4].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[2], x[3]),
            k: x[4],
            soft: x[5],
        });
    }
    if x[8].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[6], x[7]),
            k: x[8],
            soft: x[9],
        });
    }
    if x[12].abs() > 0.02 {
        match frozen {
            None => {
                f = f.fixed(Term::Modulated {
                    inner: Box::new(Term::Vortex {
                        c: v2(x[10], x[11]),
                        k: x[12],
                        soft: x[13],
                    }),
                    offset: x[14],
                    amp: x[15],
                    omega: TAU / 12.0,
                    phase: x[16],
                });
            }
            Some(c) => {
                let fac = x[14] + x[15] * (TAU / 12.0 * c + x[16]).sin();
                f = f.fixed(Term::Vortex {
                    c: v2(x[10], x[11]),
                    k: x[12] * fac,
                    soft: x[13],
                });
            }
        }
    }
    if x[19].abs() > 0.02 {
        f = f.fixed(Term::Radial {
            c: v2(x[17], x[18]),
            k: x[19],
            soft: x[20],
        });
    }
    f
}

pub fn level_of(x: &X) -> vfield::Level {
    let mut l = vfield::levels::predict_levels().into_iter().next().unwrap();
    l.field = field_of(x, None);
    l.regions = (0..4)
        .map(|g| Region::exit(gate(x, g).x, gate(x, g).y, x[21], (b'A' + g as u8) as char))
        .collect();
    l
}

#[derive(Clone, Copy, Debug)]
pub struct Fl {
    /// The exit the flight ended in.
    pub gate: Option<usize>,
    /// Field-clock time at which it ended (its arrival if `gate` is set).
    pub arr: f64,
}
pub fn fly(l: &vfield::Level, f: &Field, from: V2, t0: f64) -> Fl {
    let t = l.run(f, from, t0);
    let gate = match t.outcome {
        Outcome::Reached(e) if l.regions[e].kind == RegionKind::Exit => Some(e),
        _ => None,
    };
    Fl {
        gate,
        arr: t.t0 + t.duration(),
    }
}

pub struct Geo {
    pub l: vfield::Level,
    pub f: Field,
    pub pads: [V2; NPAD],
    pub starts: [V2; NSTART],
}
pub fn geo(x: &X) -> Geo {
    Geo {
        l: level_of(x),
        f: field_of(x, None),
        pads: [pad(x, 0), pad(x, 1), pad(x, 2), pad(x, 3)],
        starts: [start(x, 0), start(x, 1), start(x, 2)],
    }
}
pub fn delay(d: usize) -> f64 {
    d as f64
}

/// The coarse reader's flight: from `p0` at clock `t0`, Euler steps of `step` seconds along the visible arrows; the first
/// step that touches an exit gives (gate, arrival).
pub fn euler(g: &Geo, p0: V2, t0: f64, step: f64) -> Option<(usize, f64)> {
    let (mut p, mut t) = (p0, t0);
    for _ in 0..60 {
        let v = g.f.eval(p, t);
        let q = p + v * step;
        let mut hit: Option<(usize, f64)> = None;
        for (i, r) in g.l.regions.iter().enumerate() {
            let (d, _) = vfield::sim::seg_point(p, q, r.center);
            if d <= r.radius {
                let ab = q - p;
                let s = if ab.len() > 1e-9 {
                    ((r.center - p).x * ab.x + (r.center - p).y * ab.y) / (ab.len() * ab.len())
                } else {
                    0.0
                };
                let s = s.clamp(0.0, 1.0);
                if hit.is_none_or(|(_, hs)| s < hs) {
                    hit = Some((i, s));
                }
            }
        }
        if let Some((i, s)) = hit {
            return Some((i, t + step * s));
        }
        p = q;
        t += step;
        if p.x.abs() > 6.0 || p.y.abs() > 4.0 {
            return None;
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct Measures {
    pub drone: Vec<Fl>,
    /// pads[p][d]
    pub pads: Vec<Vec<Fl>>,
    pub pad_ok: usize,
    pub wins: Vec<Vec<usize>>,
    pub best_gap: Vec<f64>,
    pub distinct: bool,
    pub default_wins: usize,
    pub overlap: usize,
    pub clock_starts: usize,
    pub frozen_right: usize,
    pub stub_straight_right: usize,
    pub reader_ok: usize,
    pub reader_fine_ok: usize,
    pub moved_ok: usize,
    pub blind: f64,
    pub penalty: f64,
}
fn relu(a: f64) -> f64 {
    a.max(0.0)
}

/// Core of the level for one geometry: drone flights, pad flights, winning delays and the ablation facts.
struct Core {
    drone: Vec<Fl>,
    pads: Vec<Vec<Fl>>,
    pad_ok: usize,
    wins: Vec<Vec<usize>>,
    best_gap: Vec<f64>,
    distinct: bool,
    default_wins: usize,
    overlap: usize,
}
fn core(g: &Geo) -> Core {
    let drone: Vec<Fl> = g.starts.iter().map(|&s| fly(&g.l, &g.f, s, 0.0)).collect();
    let pads: Vec<Vec<Fl>> = (0..NPAD)
        .map(|p| {
            (0..NDELAY)
                .map(|d| fly(&g.l, &g.f, g.pads[p], delay(d)))
                .collect()
        })
        .collect();
    let pad_ok = (0..NPAD)
        .map(|p| pads[p].iter().filter(|fl| fl.gate == Some(p)).count())
        .sum();
    let mut wins = vec![vec![]; NSTART];
    let mut best_gap = vec![f64::INFINITY; NSTART];
    for s in 0..NSTART {
        let Some(gt) = drone[s].gate else { continue };
        for (d, &fl) in pads[gt].iter().enumerate() {
            if fl.gate == Some(gt) {
                let gap = (fl.arr - drone[s].arr).abs();
                best_gap[s] = best_gap[s].min(gap);
                if gap <= BAND + 1e-9 {
                    wins[s].push(d);
                }
            }
        }
    }
    let gates: Vec<Option<usize>> = drone.iter().map(|d| d.gate).collect();
    let distinct = gates.iter().all(|g| g.is_some())
        && gates[0] != gates[1]
        && gates[0] != gates[2]
        && gates[1] != gates[2];
    let default_wins = wins.iter().filter(|w| w.contains(&0)).count();
    let mut overlap = 0;
    for i in 0..NSTART {
        for j in (i + 1)..NSTART {
            overlap += wins[i].iter().filter(|d| wins[j].contains(d)).count();
        }
    }
    Core {
        drone,
        pads,
        pad_ok,
        wins,
        best_gap,
        distinct,
        default_wins,
        overlap,
    }
}
/// Does a geometry keep the ablation: every start has a winning delay, winning delays are disjoint, distinct gates, the
/// default wins none, every pad feeds its gate at every delay.
fn ablation(c: &Core) -> bool {
    c.distinct
        && c.wins.iter().all(|w| !w.is_empty())
        && c.overlap == 0
        && c.default_wins == 0
        && c.pad_ok == NPAD * NDELAY
}

fn moved(x: &X, dx: f64, dy: f64, gates: bool) -> X {
    let mut y = *x;
    for s in 0..NSTART {
        if !gates {
            y[38 + 2 * s] += dx;
            y[39 + 2 * s] += dy;
        }
    }
    if gates {
        for gi in 0..4 {
            y[22 + 2 * gi] += dx;
            y[23 + 2 * gi] += dy;
        }
    }
    y
}

#[allow(unused_assignments)]
pub fn measures(x: &X, full: bool) -> Measures {
    let g = geo(x);
    let c = core(&g);
    let mut pen = 0.0;
    let dbg = std::env::var("DBG").is_ok();
    let mut last = 0.0;
    macro_rules! mark {
        ($n:expr) => {
            if dbg {
                eprintln!("    {:<30} {:+.3}", $n, pen - last);
                last = pen;
            }
        };
    }
    // a. every pad feeds its gate at every delay
    pen += (NPAD * NDELAY - c.pad_ok) as f64 / (NPAD * NDELAY) as f64 * 6.0;
    // a2. a pad is a real launch point: its flight to the gate lasts at least 2.5 s at every delay
    for p in 0..NPAD {
        for d in 0..NDELAY {
            let fl = c.pads[p][d];
            if fl.gate == Some(p) {
                pen += (relu(2.5 - (fl.arr - delay(d))) * 0.15).min(0.6);
            }
        }
    }
    mark!("pads feed their gates");
    // b. the drones reach three distinct gates
    for d in c.drone.iter() {
        if d.gate.is_none() {
            pen += 2.0;
        }
    }
    let gs: Vec<usize> = c.drone.iter().filter_map(|d| d.gate).collect();
    for i in 0..gs.len() {
        for j in (i + 1)..gs.len() {
            if gs[i] == gs[j] {
                pen += 1.0;
            }
        }
    }
    mark!("drones reach distinct gates");
    // c. winning delays: exist, close to the grid (margin for the 0.3 moves), few, disjoint, default none
    for s in 0..NSTART {
        if c.best_gap[s].is_finite() {
            pen += (relu(c.best_gap[s] - 0.2) * 3.0).min(2.0);
        } else {
            pen += 2.0;
        }
        pen += relu(c.wins[s].len() as f64 - 2.0) * 0.5;
    }
    pen += c.overlap as f64 * 1.0 + c.default_wins as f64 * 1.5;
    for s in 0..NSTART {
        if let Some(gt) = c.drone[s].gate {
            let p0 = c.pads[gt][0];
            if p0.gate == Some(gt) {
                pen += relu(BAND + 0.5 - (p0.arr - c.drone[s].arr).abs());
            }
        }
    }
    mark!("winning delays");
    // d. the clock is needed: a start's gate changes with the release clock, and a frozen snapshot misleads
    let mut clock_starts = 0;
    let mut frozen_right = 0;
    for s in 0..NSTART {
        let mut gates = std::collections::BTreeSet::new();
        for ck in 0..12 {
            if let Some(gt) = fly(&g.l, &g.f, g.starts[s], ck as f64).gate {
                gates.insert(gt);
            }
        }
        if gates.len() >= 2 {
            clock_starts += 1;
        }
        let ff = field_of(x, Some(0.0));
        if fly(&g.l, &ff, g.starts[s], 0.0).gate == c.drone[s].gate {
            frozen_right += 1;
        }
    }
    pen += relu(2.0 - clock_starts as f64) * 1.0;
    pen += if frozen_right == NSTART { 1.0 } else { 0.0 };
    mark!("clock needed");
    // e. the stub alone does not give the gate: a straight continuation of the stub misses for some start
    let mut stub_straight_right = 0;
    for s in 0..NSTART {
        let t = g.l.run(&g.f, g.starts[s], 0.0);
        let n = ((STUB / t.dt).round() as usize).min(t.points.len().saturating_sub(1));
        if n >= 2 {
            let (a, b) = (t.points[n - 1], t.points[n]);
            let dir = b - a;
            let dir = dir * (1.0 / dir.len().max(1e-9));
            // the gate nearest to the ray from the stub's end
            let mut best = (f64::INFINITY, 0usize);
            for gi in 0..4 {
                let v = gate(x, gi) - b;
                let along = v.x * dir.x + v.y * dir.y;
                let perp = (v.x * dir.y - v.y * dir.x).abs();
                if along > 0.0 && perp < best.0 {
                    best = (perp, gi);
                }
            }
            if Some(best.1) == c.drone[s].gate {
                stub_straight_right += 1;
            }
        }
    }
    pen += if stub_straight_right == NSTART {
        0.8
    } else {
        0.0
    };
    mark!("stub alone suffices");
    // f. informed reader: extend the stub along the arrows in 1 s Euler steps, then match arrival times
    let reader = |step: f64| -> usize {
        let mut ok = 0;
        for s in 0..NSTART {
            let t = g.l.run(&g.f, g.starts[s], 0.0);
            let n = ((STUB / t.dt).round() as usize).min(t.points.len().saturating_sub(1));
            let Some((pg, pt)) = euler(&g, t.points[n], STUB, step) else {
                continue;
            };
            if pg >= NPAD {
                continue;
            }
            // the delay whose predicted arrival is nearest
            let mut best: Option<(usize, f64)> = None;
            for d in 0..NDELAY {
                if let Some((eg, et)) = euler(&g, g.pads[pg], delay(d), step) {
                    if eg == pg {
                        let gap = (et - pt).abs();
                        if best.is_none_or(|(_, bg)| gap < bg) {
                            best = Some((d, gap));
                        }
                    }
                }
            }
            if let Some((d, _)) = best {
                if c.wins[s].contains(&d) && c.drone[s].gate == Some(pg) {
                    ok += 1;
                }
            }
        }
        ok
    };
    let reader_ok = reader(1.0);
    let reader_fine_ok = reader(0.5);
    pen += (NSTART - reader_ok) as f64 * 1.5;
    mark!("coarse reader");
    // g. moved geometry (gates together, drone starts together), only for designs that pass the basics
    let mut moved_ok = 0;
    if full || pen < 6.0 {
        for (gates, dx, dy) in [
            (true, MOVE, 0.0),
            (true, -MOVE, 0.0),
            (true, 0.0, MOVE),
            (true, 0.0, -MOVE),
            (false, MOVE, 0.0),
            (false, -MOVE, 0.0),
            (false, 0.0, MOVE),
            (false, 0.0, -MOVE),
        ] {
            let y = moved(x, dx, dy, gates);
            let gm = geo(&y);
            let cm = core(&gm);
            if ablation(&cm) {
                moved_ok += 1;
            }
            pen += (NPAD * NDELAY - cm.pad_ok) as f64 / (NPAD * NDELAY) as f64 * 3.0;
            for s in 0..NSTART {
                pen += if cm.best_gap[s].is_finite() {
                    (relu(cm.best_gap[s] - 0.4) * 1.5).min(1.0)
                } else {
                    1.0
                } * 0.5;
            }
        }
        pen += (8 - moved_ok) as f64 * 0.4;
    } else {
        pen += 8.0;
    }
    mark!("moved geometry");
    // h. everything inside the arena
    for gi in 0..4 {
        let p = gate(x, gi);
        pen += relu(p.x + x[21] + MOVE - 5.95) * 4.0 + relu(p.y.abs() + x[21] + MOVE - 3.95) * 4.0;
    }
    mark!("inside the arena");
    let w: usize = c.wins.iter().map(|v| v.len()).sum();
    let blind = w as f64 / (NSTART * NPAD * NDELAY) as f64;
    Measures {
        drone: c.drone,
        pads: c.pads,
        pad_ok: c.pad_ok,
        wins: c.wins,
        best_gap: c.best_gap,
        distinct: c.distinct,
        default_wins: c.default_wins,
        overlap: c.overlap,
        clock_starts,
        frozen_right,
        stub_straight_right,
        reader_ok,
        reader_fine_ok,
        moved_ok,
        blind,
        penalty: pen,
    }
}

fn fmt(x: &X) -> String {
    x.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}
fn load(path: &str) -> Vec<(f64, X)> {
    let mut out = vec![];
    if let Ok(t) = std::fs::read_to_string(path) {
        for l in t.lines() {
            let v: Vec<f64> = l.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            if v.len() == NP + 1 {
                let mut x = [0.0; NP];
                x.copy_from_slice(&v[1..]);
                out.push((v[0], x));
            }
        }
    }
    out
}
fn save(path: &str, pop: &[(f64, X)]) {
    let text: Vec<String> = pop
        .iter()
        .map(|(p, x)| format!("{},{}", p, fmt(x)))
        .collect();
    std::fs::write(path, text.join("\n")).ok();
}

fn describe(x: &X) {
    let m = measures(x, true);
    for s in 0..NSTART {
        println!(
            "  start {} ({:.1},{:.1}): gate {:?} arrives {:.2} s; best gap {:.2}; winning delays {:?}",
            s + 1,
            start(x, s).x,
            start(x, s).y,
            m.drone[s].gate,
            m.drone[s].arr,
            m.best_gap[s],
            m.wins[s]
        );
    }
    for p in 0..NPAD {
        let row: Vec<String> = m.pads[p]
            .iter()
            .map(|fl| match fl.gate {
                Some(gt) if gt == p => format!("{:.1}", fl.arr),
                Some(gt) => format!("!{}", (b'A' + gt as u8) as char),
                None => "x".into(),
            })
            .collect();
        println!(
            "  pad {} arrivals by delay 0..12: {}",
            (b'A' + p as u8) as char,
            row.join(" ")
        );
    }
    println!(
        "  pads feed gates {}/{}; distinct {}; default wins {}; overlap {}; blind chance per attempt {:.4} (about 1 in {:.0})",
        m.pad_ok,
        NPAD * NDELAY,
        m.distinct,
        m.default_wins,
        m.overlap,
        m.blind,
        1.0 / m.blind.max(1e-9)
    );
    println!(
        "  clock needed (starts whose gate changes with the clock) {}/3; frozen snapshot right {}/3; stub straight on right {}/3",
        m.clock_starts, m.frozen_right, m.stub_straight_right
    );
    println!(
        "  coarse reader (1 s Euler) {}/3, (0.5 s) {}/3; moved geometry {}/8; penalty {:.3}",
        m.reader_ok, m.reader_fine_ok, m.moved_ok, m.penalty
    );
}

fn moved_report(x: &X) {
    for (what, gates, dx, dy) in [
        ("gates +x", true, MOVE, 0.0),
        ("gates -x", true, -MOVE, 0.0),
        ("gates +y", true, 0.0, MOVE),
        ("gates -y", true, 0.0, -MOVE),
        ("starts +x", false, MOVE, 0.0),
        ("starts -x", false, -MOVE, 0.0),
        ("starts +y", false, 0.0, MOVE),
        ("starts -y", false, 0.0, -MOVE),
    ] {
        let y = moved(x, dx, dy, gates);
        let g = geo(&y);
        let c = core(&g);
        let gates_s: Vec<String> = c.drone.iter().map(|d| format!("{:?}", d.gate)).collect();
        println!(
            "  {:10} ablation {} | pads {}/52 distinct {} default {} overlap {} | gates {} | wins {:?} | best gaps {:?}",
            what,
            ablation(&c),
            c.pad_ok,
            c.distinct,
            c.default_wins,
            c.overlap,
            gates_s.join(" "),
            c.wins,
            c.best_gap.iter().map(|g| (g * 100.0).round() / 100.0).collect::<Vec<_>>()
        );
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a.get(1).map(|s| s.as_str()).unwrap_or("search");
    if mode == "moved" {
        let pop = load(&a[2]);
        moved_report(&pop[0].1);
        return;
    }
    if mode == "show" {
        let pop = load(&a[2]);
        let which: Option<usize> = a.get(3).and_then(|s| s.parse().ok());
        for (i, (p, x)) in pop.iter().enumerate() {
            if which.is_some() && which != Some(i) {
                continue;
            }
            println!("design {} (stored {:.3}): {}", i, p, fmt(x));
            describe(x);
        }
        return;
    }
    let seed: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(60);
    let path = a.get(4).cloned().unwrap_or("/tmp/pop36.csv".into());
    let mu = 10usize;
    let mut rng = Rng(seed.wrapping_mul(7919) + 17);
    let mut pop = load(&path);
    for e in pop.iter_mut() {
        e.0 = measures(&e.1, false).penalty;
    }
    let t0 = Instant::now();
    let mut evals = 0usize;
    while pop.len() < mu * 3 && t0.elapsed().as_secs() < secs / 3 {
        let x = sample(&mut rng);
        evals += 1;
        pop.push((measures(&x, false).penalty, x));
    }
    pop.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    pop.truncate(mu * 3);
    let mut best = pop.first().map(|p| p.0).unwrap_or(1e9);
    eprintln!(
        "init: {} designs, best {:.3}, {} evals",
        pop.len(),
        best,
        evals
    );
    let mut sigma = 1.0;
    let mut since = 0;
    while t0.elapsed().as_secs() < secs && !pop.is_empty() {
        let k = ((rng.next().powf(1.7)) * pop.len().min(mu) as f64) as usize;
        let mut parent = pop[k.min(pop.len() - 1)].1;
        if rng.next() < 0.3 && pop.len() > 1 {
            let other =
                pop[((rng.next() * pop.len().min(mu * 2) as f64) as usize).min(pop.len() - 1)].1;
            for i in 0..NP {
                if rng.next() < 0.5 {
                    parent[i] = other[i];
                }
            }
        }
        let big = if rng.next() < 0.3 { 3.0 } else { 1.0 };
        let child = mutate(&parent, &mut rng, sigma * big);
        let m = measures(&child, false);
        evals += 1;
        if (m.penalty < pop.last().map(|q| q.0).unwrap_or(1e9) || pop.len() < mu * 3)
            && !pop.iter().any(|(_, y)| y == &child)
        {
            pop.push((m.penalty, child));
            pop.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            pop.truncate(mu * 3);
        }
        if m.penalty < best - 1e-9 {
            best = m.penalty;
            since = 0;
            eprintln!(
                "[{:>4.0}s #{}] best {:.3} (pads {}/52, reader {}/3, moved {}/8)",
                t0.elapsed().as_secs_f64(),
                evals,
                best,
                m.pad_ok,
                m.reader_ok,
                m.moved_ok
            );
        } else {
            since += 1;
        }
        if since > 600 {
            sigma = if sigma > 0.3 { sigma * 0.7 } else { 1.0 };
            since = 0;
        }
        if evals.is_multiple_of(300) {
            save(&path, &pop);
        }
    }
    save(&path, &pop);
    eprintln!("done: {} evals, best {:.3}", evals, best);
    for (i, (p, x)) in pop.iter().take(2).enumerate() {
        println!("{} {:.3} {}", i, p, fmt(x));
    }
    let _ = NAMES;
}
