//! cmb-37 "Divert" (Predict + Steer): design search.
//!
//! A runner leaves one of three starts in a visible field; only its first `STUB` seconds are shown. The player commits one
//! gust (a beat from `STUB` on and one of eight directions) before the flight; right if the runner then reaches the goal
//! gate. Unsteered, every start ends in a wrong gate.
//!
//! `cargo run --release --example search_cmb37 -- search <seed> <seconds> <store>`   evolve designs (resumes from the store)
//! `cargo run --release --example search_cmb37 -- show <store> [line]`               every measure of the stored designs
use std::time::Instant;
use vfield::field::{Field, Term};
use vfield::level::{GustDirs, Level, Rules};
use vfield::modes::steer::{Action, End, SteerSpec};
use vfield::sim::{Region, RegionKind};
use vfield::{v2, V2};

pub const STUB: usize = 2;
pub const BEATS: usize = 8;
pub const GOAL: usize = 1;
pub const MOVE: f64 = 0.3;
const TAU: f64 = std::f64::consts::TAU;
const NSTART: usize = 3;
const NDIR: usize = 8;
const NPLAN: usize = (BEATS - STUB) * NDIR;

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

const NP: usize = 37;
const NAMES: [&str; NP] = [
    "ux", "uy", "v1x", "v1y", "v1k", "v1soft", "rx", "ry", "rk", "rsoft", "pcx", "pcy", "pk",
    "psoft", "poff", "pamp", "pphase", "rg", "g0x", "g0y", "g1x", "g1y", "g2x", "g2y", "g3x",
    "g3y", "s0x", "s0y", "s1x", "s1y", "s2x", "s2y", "v2x", "v2y", "v2k", "v2soft", "gust",
];
// lo, hi, mutation scale
const RANGE: [(f64, f64, f64); NP] = [
    (0.4, 1.6, 0.06),
    (-0.4, 0.4, 0.05),
    (-4.0, 4.0, 0.3),
    (-4.5, 4.5, 0.3),
    (-3.0, 3.0, 0.2),
    (0.5, 2.5, 0.1),
    (-3.0, 2.0, 0.25),
    (-2.0, 2.0, 0.2),
    (-3.0, 3.0, 0.2),
    (0.5, 2.5, 0.1),
    (-3.0, 3.0, 0.3),
    (-3.0, 3.0, 0.3),
    (-4.0, 4.0, 0.25),
    (0.5, 2.5, 0.1),
    (-0.5, 0.5, 0.08),
    (0.0, 1.5, 0.1),
    (0.0, TAU, 0.3),
    (0.6, 0.7, 0.02),
    (4.4, 5.0, 0.1),
    (2.45, 2.75, 0.05),
    (4.4, 5.0, 0.1),
    (0.75, 1.05, 0.05),
    (4.4, 5.0, 0.1),
    (-0.95, -0.65, 0.05),
    (4.4, 5.0, 0.1),
    (-2.65, -2.35, 0.05),
    (-5.4, -3.0, 0.2),
    (-3.0, 3.0, 0.2),
    (-5.4, -3.0, 0.2),
    (-3.0, 3.0, 0.2),
    (-5.4, -3.0, 0.2),
    (-3.0, 3.0, 0.2),
    (-4.0, 4.0, 0.3),
    (-4.5, 4.5, 0.3),
    (-3.0, 3.0, 0.2),
    (0.5, 2.5, 0.1),
    (1.0, 1.6, 0.05),
];
type X = [f64; NP];

fn sample(rng: &mut Rng) -> X {
    let mut x = [0.0; NP];
    for i in 0..NP {
        x[i] = rng.range(RANGE[i].0, RANGE[i].1);
    }
    x[36] = 1.0;
    let ys = [2.6, 0.9, -0.8, -2.5];
    for g in 0..4 {
        x[19 + 2 * g] = ys[g];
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
    v2(x[18 + 2 * g], x[19 + 2 * g])
}
pub fn start(x: &X, s: usize) -> V2 {
    v2(x[26 + 2 * s], x[27 + 2 * s])
}

pub fn field_of(x: &X) -> Field {
    let mut f = Field::new().fixed(Term::Uniform(v2(x[0], x[1])));
    if x[4].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[2], x[3]),
            k: x[4],
            soft: x[5],
        });
    }
    if x[34].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[32], x[33]),
            k: x[34],
            soft: x[35],
        });
    }
    if x[8].abs() > 0.02 {
        f = f.fixed(Term::Radial {
            c: v2(x[6], x[7]),
            k: x[8],
            soft: x[9],
        });
    }
    if x[12].abs() > 0.02 && x[15] > 0.02 {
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
    f
}

/// A Steer level whose runner starts at `from`; all four gates are exits and only gate `GOAL` is the goal.
pub fn level_at(x: &X, from: V2) -> Level {
    let mut l = vfield::levels::steer_levels().into_iter().next().unwrap();
    l.field = field_of(x);
    l.regions = (0..4)
        .map(|g| Region::exit(gate(x, g).x, gate(x, g).y, x[17], (b'A' + g as u8) as char))
        .collect();
    l.rules = Rules::Steer {
        start: from,
        beats: BEATS,
        gust_budget: 1,
        gust_strength: x[36],
        dirs: GustDirs::Eight,
        beat_time: 1.0,
        goal: GOAL,
        period: None,
        start_zone: None,
        sources: None,
        dial: None,
        companion: None,
    };
    l
}

pub struct Geo {
    pub specs: Vec<SteerSpec>,
    pub gates: Vec<V2>,
    pub radius: f64,
}
pub fn geo(x: &X) -> Geo {
    Geo {
        specs: (0..NSTART)
            .map(|s| SteerSpec::from_level(&level_at(x, start(x, s))))
            .collect(),
        gates: (0..4).map(|g| gate(x, g)).collect(),
        radius: x[17],
    }
}

/// The exit a run ended in (the gate whose disc contains the last point), if any.
pub fn exit_of(g: &Geo, pos: V2) -> Option<usize> {
    (0..4).find(|&i| pos.dist(g.gates[i]) <= g.radius + 1e-6)
}

#[derive(Clone, Debug)]
pub struct Natural {
    pub exit: Option<usize>,
    pub path: Vec<V2>,
    pub success: bool,
}

pub struct Plans {
    pub natural: Vec<Natural>,
    /// wins[s]: plan indices (beat - STUB) * NDIR + dir that put start `s`'s runner into the goal.
    pub wins: Vec<Vec<usize>>,
    /// The closest any plan comes to the goal centre (outside its edge) for each start.
    pub best_miss: Vec<f64>,
}

pub fn plans(g: &Geo) -> Plans {
    let mut natural = vec![];
    let mut wins = vec![vec![]; NSTART];
    let mut best_miss = vec![f64::INFINITY; NSTART];
    for (s, spec) in g.specs.iter().enumerate() {
        // the all-wait run, keeping the state at each beat
        let mut states = vec![spec.initial()];
        let mut path = vec![spec.initial().pos];
        let mut ended = false;
        for _ in 0..BEATS {
            let st = states.last().unwrap().clone();
            if st.end.is_some() {
                ended = true;
                break;
            }
            match spec.advance(&st, Action::Wait) {
                Ok(b) => {
                    path.extend_from_slice(&b.points);
                    states.push(b.next);
                }
                Err(_) => break,
            }
        }
        let last = states.last().unwrap();
        let _ = ended;
        natural.push(Natural {
            exit: exit_of(g, last.pos),
            path,
            success: matches!(last.end, Some(End::Success)),
        });
        for b in STUB..BEATS {
            let Some(st0) = states.get(b) else { continue };
            if st0.end.is_some() {
                continue;
            }
            for k in 0..NDIR {
                let Ok(first) = spec.advance(st0, Action::Gust(k)) else {
                    continue;
                };
                let mut st = first.next;
                let mut closest = first
                    .points
                    .iter()
                    .map(|p| p.dist(g.gates[GOAL]) - g.radius)
                    .fold(f64::INFINITY, f64::min);
                let mut guard = 0;
                while st.end.is_none() && guard < BEATS {
                    guard += 1;
                    match spec.advance(&st, Action::Wait) {
                        Ok(bt) => {
                            closest = closest.min(
                                bt.points
                                    .iter()
                                    .map(|p| p.dist(g.gates[GOAL]) - g.radius)
                                    .fold(f64::INFINITY, f64::min),
                            );
                            st = bt.next;
                        }
                        Err(_) => break,
                    }
                }
                best_miss[s] = best_miss[s].min(closest.max(0.0));
                if matches!(st.end, Some(End::Success)) {
                    wins[s].push((b - STUB) * NDIR + k);
                }
            }
        }
    }
    Plans {
        natural,
        wins,
        best_miss,
    }
}

/// The coarse reader: from the stub's end it extends the runner in Euler steps of one beat along the arrows, with the
/// plan's gust added in its beat, and takes the plan whose path enters the goal gate nearest its centre.
pub fn reader_pick(g: &Geo, x: &X, s: usize, shift: V2) -> Option<usize> {
    let spec = &g.specs[s];
    let st = spec.initial();
    // the stub: STUB beats of the unsteered flight
    let mut state = st;
    for _ in 0..STUB {
        let b = spec.advance(&state, Action::Wait).ok()?;
        state = b.next;
    }
    let from = state.pos + shift;
    let strength = x[36];
    // every plan whose extended path enters the goal gate
    let mut works: Vec<(usize, usize)> = vec![];
    for b in STUB..BEATS {
        for k in 0..NDIR {
            let u = GustDirs::Eight.unit(k) * strength;
            let mut p = from;
            let mut result = None;
            for j in STUB..BEATS {
                let v = spec.field_velocity(p, j) + if j == b { u } else { V2::ZERO };
                let q = p + v;
                // the first gate the step touches
                let mut hit: Option<(usize, f64)> = None;
                for (i, c) in g.gates.iter().enumerate() {
                    let (d, _) = vfield::sim::seg_point(p, q, *c);
                    if d <= g.radius && hit.is_none_or(|(_, hd)| d < hd) {
                        hit = Some((i, d));
                    }
                }
                if let Some((i, _)) = hit {
                    result = Some(i);
                    break;
                }
                p = q;
                if p.x.abs() > 6.0 || p.y.abs() > 4.0 {
                    break;
                }
            }
            if result == Some(GOAL) {
                works.push((b, k));
            }
        }
    }
    if works.is_empty() {
        return None;
    }
    // aim at the middle of the working plans: the mean beat and the circular mean direction
    let n = works.len() as f64;
    let mb = works.iter().map(|&(b, _)| b as f64).sum::<f64>() / n;
    let (sx, sy) = works.iter().fold((0.0, 0.0), |(sx, sy), &(_, k)| {
        let a = k as f64 * TAU / 8.0;
        (sx + a.cos(), sy + a.sin())
    });
    let ma = sy.atan2(sx);
    works
        .iter()
        .map(|&(b, k)| {
            let a = k as f64 * TAU / 8.0;
            let mut da = (a - ma).abs() % TAU;
            if da > TAU / 2.0 {
                da = TAU - da;
            }
            let cost = (b as f64 - mb).powi(2) + (da / (TAU / 8.0)).powi(2);
            ((b - STUB) * NDIR + k, cost)
        })
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .map(|(p, _)| p)
}

#[derive(Clone, Debug)]
pub struct Measures {
    pub natural: Vec<Natural>,
    pub wins: Vec<Vec<usize>>,
    pub best_miss: Vec<f64>,
    pub distinct: bool,
    pub overlap: usize,
    pub reader_ok: usize,
    pub shift_ok: usize,
    pub shift_total: usize,
    pub straight_right: usize,
    pub moved_ok: usize,
    pub blind: f64,
    pub penalty: f64,
}
fn relu(a: f64) -> f64 {
    a.max(0.0)
}

fn ablation(p: &Plans) -> bool {
    let ex: Vec<Option<usize>> = p.natural.iter().map(|n| n.exit).collect();
    let distinct = ex.iter().all(|e| e.is_some_and(|e| e != GOAL));
    let mut overlap = 0;
    for i in 0..NSTART {
        for j in (i + 1)..NSTART {
            overlap += p.wins[i].iter().filter(|w| p.wins[j].contains(w)).count();
        }
    }
    distinct
        && p.wins.iter().all(|w| !w.is_empty())
        && overlap == 0
        && p.natural.iter().all(|n| !n.success)
}

fn moved(x: &X, dx: f64, dy: f64, gates: bool) -> X {
    let mut y = *x;
    if gates {
        // the goal gate alone: the wrong gates stay where they are
        y[18 + 2 * GOAL] += dx;
        y[19 + 2 * GOAL] += dy;
    } else {
        for s in 0..NSTART {
            y[26 + 2 * s] += dx;
            y[27 + 2 * s] += dy;
        }
    }
    y
}

#[allow(unused_assignments)]
pub fn measures(x: &X, full: bool) -> Measures {
    let g = geo(x);
    let p = plans(&g);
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
    // a. unsteered, every start ends in a wrong gate, and the three differ
    let ex: Vec<Option<usize>> = p.natural.iter().map(|n| n.exit).collect();
    for e in ex.iter() {
        match e {
            None => pen += 2.0,
            Some(e) if *e == GOAL => pen += 2.0,
            _ => {}
        }
    }
    let mut dup = 0;
    for i in 0..NSTART {
        for j in (i + 1)..NSTART {
            if ex[i].is_some() && ex[i] == ex[j] {
                dup += 1;
            }
        }
    }
    pen += dup as f64 * 0.6;
    mark!("wrong gates, all different");
    // b. every start has a few winning plans, and no plan wins two starts
    for s in 0..NSTART {
        if p.wins[s].is_empty() {
            pen += 1.0 + (relu(p.best_miss[s]) * 0.7).min(2.0);
        }
        pen += relu(p.wins[s].len() as f64 - 3.0) * 0.5;
    }
    let mut overlap = 0;
    for i in 0..NSTART {
        for j in (i + 1)..NSTART {
            overlap += p.wins[i].iter().filter(|w| p.wins[j].contains(w)).count();
        }
    }
    pen += overlap as f64 * 0.8;
    mark!("winning plans");
    // c. the stub alone does not give the gate: a straight continuation of its last step misses somewhere
    let mut straight_right = 0;
    for s in 0..NSTART {
        let n = p.natural[s].path.len();
        let per = n.saturating_sub(1) / BEATS.max(1);
        let i = (per * STUB).min(n - 1);
        if i >= 1 {
            let (a, b) = (p.natural[s].path[i - 1], p.natural[s].path[i]);
            let d = b - a;
            let d = d * (1.0 / d.len().max(1e-9));
            let mut best = (f64::INFINITY, usize::MAX);
            for (gi, c) in g.gates.iter().enumerate() {
                let v = *c - b;
                let along = v.x * d.x + v.y * d.y;
                let perp = (v.x * d.y - v.y * d.x).abs();
                if along > 0.0 && perp < best.0 {
                    best = (perp, gi);
                }
            }
            if Some(best.1) == p.natural[s].exit {
                straight_right += 1;
            }
        }
    }
    pen += if straight_right == NSTART { 0.8 } else { 0.0 };
    mark!("stub alone suffices");
    // d. the coarse reader finds a winning plan from the stub, also when its estimate is off by 0.3 in eight directions
    let mut reader_ok = 0;
    let (mut shift_ok, mut shift_total) = (0, 0);
    for s in 0..NSTART {
        if reader_pick(&g, x, s, V2::ZERO).is_some_and(|q| p.wins[s].contains(&q)) {
            reader_ok += 1;
        }
        for d in 0..8 {
            let a = TAU * d as f64 / 8.0;
            shift_total += 1;
            if reader_pick(&g, x, s, v2(a.cos(), a.sin()) * MOVE)
                .is_some_and(|q| p.wins[s].contains(&q))
            {
                shift_ok += 1;
            }
        }
    }
    pen += (NSTART - reader_ok) as f64 * 1.5;
    pen += relu(0.92 - shift_ok as f64 / shift_total as f64) * 5.0;
    mark!("coarse reader and shifts");
    // e. moved geometry: the goal gate alone, and the starts together
    let mut moved_ok = 0;
    if full || pen < 8.0 {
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
            let pm = plans(&gm);
            if ablation(&pm) {
                moved_ok += 1;
            }
            for s in 0..NSTART {
                if pm.wins[s].is_empty() {
                    pen += (relu(pm.best_miss[s]) * 0.5).min(1.0);
                }
            }
            for n in pm.natural.iter() {
                if n.success {
                    pen += 0.7;
                }
            }
        }
        pen += (8 - moved_ok) as f64 * 0.4;
    } else {
        pen += 8.0;
    }
    mark!("moved geometry");
    // f. the gates lie inside the arena, also moved
    for gi in 0..4 {
        let c = gate(x, gi);
        pen += relu(c.x + x[17] + MOVE - 5.95) * 4.0 + relu(c.y.abs() + x[17] + MOVE - 3.95) * 4.0;
    }
    // gates do not overlap: at least a gate's diameter plus 0.3 between any two centres
    for i in 0..4 {
        for j in (i + 1)..4 {
            pen += relu(2.0 * x[17] + 0.3 - gate(x, i).dist(gate(x, j))) * 3.0;
        }
    }
    mark!("gates apart");
    mark!("inside the arena");
    let total: usize = p.wins.iter().map(|w| w.len()).sum();
    let blind = total as f64 / (NSTART * NPLAN) as f64;
    Measures {
        distinct: ex.iter().all(|e| e.is_some()) && dup == 0,
        natural: p.natural,
        wins: p.wins,
        best_miss: p.best_miss,
        overlap,
        reader_ok,
        shift_ok,
        shift_total,
        straight_right,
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
        let wins: Vec<String> = m.wins[s]
            .iter()
            .map(|w| format!("beat {} dir {}", w / NDIR + STUB + 1, w % NDIR))
            .collect();
        println!(
            "  start {} ({:.1},{:.1}): unsteered exit {:?}; {} winning plans: {}",
            s + 1,
            start(x, s).x,
            start(x, s).y,
            m.natural[s].exit.map(|e| (b'A' + e as u8) as char),
            m.wins[s].len(),
            wins.join(", ")
        );
    }
    println!(
        "  distinct exits {}; overlap {}; coarse reader {}/3, shifted {}/{}; stub straight on right {}/3; blind chance {:.4} (about 1 in {:.0}); moved {}/8; penalty {:.3}",
        m.distinct,
        m.overlap,
        m.reader_ok,
        m.shift_ok,
        m.shift_total,
        m.straight_right,
        m.blind,
        1.0 / m.blind.max(1e-9),
        m.moved_ok,
        m.penalty
    );
}

fn diagnose(x: &X) {
    let g = geo(x);
    let p = plans(&g);
    for s in 0..NSTART {
        let mut ok = 0;
        let mut picks = vec![];
        for d in 0..8 {
            let a = TAU * d as f64 / 8.0;
            let q = reader_pick(&g, x, s, v2(a.cos(), a.sin()) * MOVE);
            if q.is_some_and(|q| p.wins[s].contains(&q)) {
                ok += 1;
            }
            picks.push(q.map_or("-".to_string(), |q| {
                format!("{}/{}", q / NDIR + STUB + 1, q % NDIR)
            }));
        }
        println!(
            "  start {} shifted picks (beat/dir) {} -> right {}/8; true wins {:?}",
            s + 1,
            picks.join(" "),
            ok,
            p.wins[s]
                .iter()
                .map(|q| format!("{}/{}", q / NDIR + STUB + 1, q % NDIR))
                .collect::<Vec<_>>()
        );
    }
    for (what, gates, dx, dy) in [
        ("goal +x", true, MOVE, 0.0),
        ("goal -x", true, -MOVE, 0.0),
        ("goal +y", true, 0.0, MOVE),
        ("goal -y", true, 0.0, -MOVE),
        ("starts +x", false, MOVE, 0.0),
        ("starts -x", false, -MOVE, 0.0),
        ("starts +y", false, 0.0, MOVE),
        ("starts -y", false, 0.0, -MOVE),
    ] {
        let y = moved(x, dx, dy, gates);
        let gm = geo(&y);
        let pm = plans(&gm);
        println!(
            "  {:10} ablation {} | natural {:?} | wins {:?}",
            what,
            ablation(&pm),
            pm.natural
                .iter()
                .map(|n| n.exit.map(|e| (b'A' + e as u8) as char))
                .collect::<Vec<_>>(),
            pm.wins.iter().map(|w| w.len()).collect::<Vec<_>>()
        );
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a.get(1).map(|s| s.as_str()).unwrap_or("search");
    if mode == "diag" {
        let pop = load(&a[2]);
        diagnose(&pop[0].1);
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
    let path = a.get(4).cloned().unwrap_or("/tmp/pop37.csv".into());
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
                "[{:>4.0}s #{}] best {:.3} (reader {}/3, shifts {}/{}, moved {}/8)",
                t0.elapsed().as_secs_f64(),
                evals,
                best,
                m.reader_ok,
                m.shift_ok,
                m.shift_total,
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
    let _ = RegionKind::Exit;
}
