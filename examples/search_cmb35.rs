//! cmb-35 "Which Way Round" (Survey + Synchronize): design search.
//!
//! Probe A flies a clear lane; probe B meets an obstacle. A hidden source (one of three) decides which way round B goes
//! (tight over, wide over, under), so B's travel time differs by whole seconds between sources. The player chooses
//! B's release delay relative to A from five widely spaced options. A win is both probes at the target with entry
//! times within `BAND` of each other.
//!
//! `cargo run --release --example search_cmb35 -- search <seed> <seconds> <store>`   evolve designs (resumes from the store)
//! `cargo run --release --example search_cmb35 -- show <store> [line]`               full measures of the stored designs
use std::time::Instant;
use vfield::field::{Field, SourceKind, Term};
use vfield::level::{Rules, ScoutAct};
use vfield::modes::scout::ScoutSpec;
use vfield::sim::{Outcome, Region};
use vfield::validate_scout::{estimate, READER_STARTS};
use vfield::{v2, V2};

pub const BAND: f64 = 0.6;
pub const MOVE: f64 = 0.3;
const TAU: f64 = std::f64::consts::TAU;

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

const NP: usize = 35;
const NAMES: [&str; NP] = [
    "ux",
    "v1x",
    "v1y",
    "v1k",
    "v1soft",
    "v2x",
    "v2y",
    "v2k",
    "v2soft",
    "pvx",
    "pvy",
    "pamp",
    "pphase",
    "ox",
    "oy",
    "ro",
    "tx",
    "ty",
    "rt",
    "sink_k",
    "by",
    "ay",
    "src_k",
    "src_sigma",
    "s1x",
    "s1y",
    "s2x",
    "s2y",
    "s3x",
    "s3y",
    "kinds",
    "o1",
    "o2",
    "o3",
    "o4",
];
// lo, hi, mutation scale
const RANGE: [(f64, f64, f64); NP] = [
    (0.6, 2.2, 0.06),
    (-3.0, 5.0, 0.3),
    (-4.5, 4.5, 0.3),
    (-3.5, 3.5, 0.2),
    (0.5, 2.5, 0.1),
    (-3.0, 5.0, 0.3),
    (-4.5, 4.5, 0.3),
    (-3.5, 3.5, 0.2),
    (0.5, 2.5, 0.1),
    (-0.8, 0.8, 0.08),
    (-0.8, 0.8, 0.08),
    (0.0, 1.5, 0.1),
    (0.0, std::f64::consts::TAU, 0.3),
    (-3.0, 2.0, 0.2),
    (-1.5, 1.5, 0.15),
    (0.6, 1.4, 0.06),
    (3.0, 5.0, 0.15),
    (-2.5, 2.5, 0.15),
    (0.8, 1.1, 0.04),
    (-6.0, 6.0, 0.3),
    (-2.0, 2.0, 0.12),
    (-3.5, 3.5, 0.2),
    (1.65, 6.0, 0.25),
    (0.6, 1.6, 0.06),
    (-4.0, 2.5, 0.25),
    (-3.0, 3.0, 0.25),
    (-4.0, 2.5, 0.25),
    (-3.0, 3.0, 0.25),
    (-4.0, 2.5, 0.25),
    (-3.0, 3.0, 0.25),
    (0.0, 7.99, 0.0),
    (-10.0, 10.0, 0.5),
    (0.5, 3.0, 0.15),
    (-10.0, 10.0, 0.5),
    (-10.0, 10.0, 0.5),
];
type X = [f64; NP];

fn sample(rng: &mut Rng) -> X {
    let mut x = [0.0; NP];
    for i in 0..NP {
        x[i] = rng.range(RANGE[i].0, RANGE[i].1);
    }
    x[30] = (rng.next() * 8.0).floor();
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
        if i == 30 {
            if rng.next() < 0.2 {
                y[30] = (rng.next() * 8.0).floor();
            }
        } else {
            y[i] += rng.gauss() * RANGE[i].2 * sigma;
        }
    }
    clamp(&mut y);
    for v in y.iter_mut() {
        *v = (*v * 1000.0).round() / 1000.0;
    }
    y
}

pub fn kind_of(x: &X, i: usize) -> SourceKind {
    if (x[30] as usize >> i) & 1 == 1 {
        SourceKind::Attractor
    } else {
        SourceKind::Repeller
    }
}
pub fn pool_of(x: &X) -> [(SourceKind, V2); 3] {
    [
        (kind_of(x, 0), v2(x[24], x[25])),
        (kind_of(x, 1), v2(x[26], x[27])),
        (kind_of(x, 2), v2(x[28], x[29])),
    ]
}
/// The five options (B's release minus A's, seconds), ascending, with 0 (the default) among them.
pub fn offsets_of(x: &X) -> [f64; 5] {
    let mut o = [0.0, x[31], x[32], x[33], x[34]];
    o.sort_by(|a, b| a.partial_cmp(b).unwrap());
    o
}

pub fn base_field(x: &X) -> Field {
    let mut f = Field::new().fixed(Term::Uniform(v2(x[0], 0.0)));
    if x[3].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[1], x[2]),
            k: x[3],
            soft: x[4],
        });
    }
    if x[7].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[5], x[6]),
            k: x[7],
            soft: x[8],
        });
    }
    if x[11] > 0.02 {
        f = f.fixed(Term::Modulated {
            inner: Box::new(Term::Uniform(v2(x[9], x[10]))),
            offset: 0.0,
            amp: x[11],
            omega: TAU / 12.0,
            phase: x[12],
        });
    }
    if x[19].abs() > 0.02 {
        f = f.fixed(Term::Radial {
            c: v2(x[16], x[17]),
            k: x[19],
            soft: x[32].abs().max(0.3),
        });
    }
    f
}

/// What the repo's reader (three scouts across the lane, triangulating) makes of each hidden source: whether it felt the
/// source, how far its estimate is from the truth, and whether it named the right kind.
pub fn scout_info(x: &X, offs: [f64; 5]) -> [(bool, f64, bool); 3] {
    let pool = pool_of(x);
    let mut l = vfield::levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-35")
        .unwrap();
    l.field = base_field(x);
    l.regions = vec![
        Region::target(x[16], x[17], x[18]),
        Region::hazard(x[13], x[14], x[15]),
    ];
    if let Rules::Scout(r) = &mut l.rules {
        r.act = ScoutAct::Delay {
            a_start: v2(-5.0, x[21]),
            offsets: offs.to_vec(),
            band: BAND,
            goal: 0,
        };
        r.start = v2(-5.0, x[20]);
        r.pool = pool.to_vec();
        r.k = x[22];
        r.sigma = x[23];
        r.zone = vfield::sim::Rect::new(-5.6, -3.6, -4.4, 3.6);
    }
    let spec = ScoutSpec::from_level(&l);
    let mut out = [(false, 9.0, false); 3];
    for a in 0..3 {
        let mut samples = vec![];
        for (sx, sy) in READER_STARTS {
            let p = V2 {
                x: sx.clamp(spec.rules.zone.min.x, spec.rules.zone.max.x),
                y: sy.clamp(spec.rules.zone.min.y, spec.rules.zone.max.y),
            };
            samples.extend(spec.scout(a, p).pushes);
        }
        let seen = samples.len() >= 2;
        if let Some((kind, h)) = estimate(&samples) {
            out[a] = (seen, h.dist(pool[a].1), kind == pool[a].0);
        } else {
            out[a].0 = seen;
        }
    }
    out
}

pub fn level_of(x: &X) -> vfield::Level {
    let mut l = vfield::levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-13")
        .unwrap();
    l.field = base_field(x);
    l.regions = vec![
        Region::target(x[16], x[17], x[18]),
        Region::hazard(x[13], x[14], x[15]),
    ];
    l
}

#[derive(Clone, Copy, Debug)]
pub struct Fl {
    pub reached: bool,
    /// Entry time at the target if reached, else the time of closest approach to it.
    pub arr: f64,
    pub clearance: f64,
    pub side: f64,
    pub hazard: bool,
    /// How far the closest approach to the target is outside its edge (0 when reached).
    pub miss: f64,
    /// Height of the entry point relative to the target centre, in target radii (0 = through the middle).
    pub off: f64,
    /// The flight left the arena.
    pub boundary: bool,
    /// Closest the flight came to the hidden source in the field.
    pub src_dist: f64,
}

pub fn fly(
    l: &vfield::Level,
    f: &Field,
    start: V2,
    t0: f64,
    obstacle: (V2, f64),
    target: V2,
    src: V2,
) -> Fl {
    let t = l.run(f, start, t0);
    let reached = t.outcome == Outcome::Reached(0);
    let mut best = (f64::INFINITY, 0.0);
    let mut closest = (f64::INFINITY, 0.0);
    for (k, p) in t.points.iter().enumerate() {
        let d = p.dist(obstacle.0) - obstacle.1;
        if d < best.0 {
            best = (d, p.y - obstacle.0.y);
        }
        let dt = p.dist(target);
        if dt < closest.0 {
            closest = (dt, t.t0 + k as f64 * t.dt);
        }
    }
    let arr = if reached {
        t.t0 + t.duration()
    } else {
        closest.1
    };
    let miss = if reached {
        0.0
    } else {
        (closest.0 - l.regions[0].radius).max(0.0)
    };
    let off = t
        .points
        .last()
        .map(|p| (p.y - target.y).abs() / l.regions[0].radius)
        .unwrap_or(9.0);
    Fl {
        reached,
        arr,
        clearance: best.0,
        side: best.1,
        hazard: matches!(t.outcome, Outcome::Hazard(_)),
        boundary: matches!(t.outcome, Outcome::Boundary),
        src_dist: t
            .points
            .iter()
            .map(|p| p.dist(src))
            .fold(f64::INFINITY, f64::min),
        miss,
        off,
    }
}

/// One (hidden source, delay option) pair: both probes released, B `off` after A (A after B when negative).
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub a: Fl,
    pub b: Fl,
}
impl Pair {
    pub fn delta(&self) -> f64 {
        self.b.arr - self.a.arr
    }
    pub fn win(&self) -> bool {
        self.a.reached && self.b.reached && self.delta().abs() <= BAND + 1e-9
    }
}

pub struct Setup {
    pub l: vfield::Level,
    pub f0: Field,
    pub obs: (V2, f64),
    pub target: V2,
    pub bstart: V2,
    pub astart: V2,
    pub k: f64,
    pub sigma: f64,
    pub offs: [f64; 5],
}
pub fn setup_with(x: &X, offs: [f64; 5]) -> Setup {
    Setup {
        l: level_of(x),
        f0: base_field(x),
        obs: (v2(x[13], x[14]), x[15]),
        target: v2(x[16], x[17]),
        bstart: v2(-5.0, x[20]),
        astart: v2(-5.0, x[21]),
        k: x[22],
        sigma: x[23],
        offs,
    }
}
/// The delay at which each hidden source's two probes would meet exactly (B's release minus A's): `T_A - T_B`, found by
/// fixed-point iteration because the clock changes the flights a little.
pub fn derive(x: &X, pool: &[(SourceKind, V2); 3]) -> [f64; 3] {
    let s = setup_with(x, [0.0; 5]);
    let mut out = [0.0; 3];
    for (i, &src) in pool.iter().enumerate() {
        let mut o = 0.0f64;
        for start in [0.0, 3.0, -3.0, 7.0] {
            o = start;
            let p = pair(&s, src, o);
            if p.a.reached && p.b.reached {
                break;
            }
        }
        for _ in 0..5 {
            let p = pair(&s, src, o);
            let (ta, tb) = if o >= 0.0 { (0.0, o) } else { (-o, 0.0) };
            if !(p.a.reached && p.b.reached) {
                break;
            }
            let n = (p.a.arr - ta) - (p.b.arr - tb);
            if (n - o).abs() < 0.02 {
                o = n;
                break;
            }
            o = n.clamp(-12.0, 12.0);
        }
        out[i] = (o * 20.0).round() / 20.0;
    }
    out
}
/// The five options: the default 0, the three derived delays and one free decoy (`x[31]`), ascending.
pub fn options(x: &X, pool: &[(SourceKind, V2); 3]) -> [f64; 5] {
    let d = derive(x, pool);
    let mut o = [0.0, d[0], d[1], d[2], x[31]];
    o.sort_by(|a, b| a.partial_cmp(b).unwrap());
    o
}
pub fn pair(s: &Setup, src: (SourceKind, V2), off: f64) -> Pair {
    let f = s.f0.clone().fixed(src.0.term(src.1, s.k, s.sigma));
    let (ta, tb) = if off >= 0.0 { (0.0, off) } else { (-off, 0.0) };
    Pair {
        a: fly(&s.l, &f, s.astart, ta, s.obs, s.target, src.1),
        b: fly(&s.l, &f, s.bstart, tb, s.obs, s.target, src.1),
    }
}
pub fn matrix(s: &Setup, pool: &[(SourceKind, V2); 3]) -> Vec<Vec<Pair>> {
    pool.iter()
        .map(|&src| s.offs.iter().map(|&o| pair(s, src, o)).collect())
        .collect()
}

/// How far each probe's real flight at option delay `off` strays, over a scout's six seconds, from a scout launched at the
/// probe's own start at clock 0: (A, B). Zero for a probe released at clock 0.
pub fn ruler_gap(s: &Setup, src: (SourceKind, V2), off: f64) -> (f64, f64) {
    let f = s.f0.clone().fixed(src.0.term(src.1, s.k, s.sigma));
    let (ta, tb) = if off >= 0.0 { (0.0, off) } else { (-off, 0.0) };
    let gap = |start: V2, t0: f64| -> f64 {
        let real = s.l.run(&f, start, t0);
        let scout = s.l.run(&f, start, 0.0);
        let n = ((6.0 / real.dt).round() as usize)
            .min(real.points.len().saturating_sub(1))
            .min(scout.points.len().saturating_sub(1));
        (0..=n)
            .map(|k| real.points[k].dist(scout.points[k]))
            .fold(0.0, f64::max)
    };
    (gap(s.astart, ta), gap(s.bstart, tb))
}

/// Route classes of B: 0 tight over, 1 wide over, 2 under; None if it is neither (or missed).
pub fn route_class(b: &Fl) -> Option<usize> {
    if !b.reached || b.hazard {
        return None;
    }
    if b.side < 0.0 && b.clearance >= 0.2 {
        Some(2)
    } else if b.side >= 0.0 && b.clearance >= 0.2 && b.clearance <= 0.9 {
        Some(0)
    } else if b.side >= 0.0 && b.clearance >= 1.2 {
        Some(1)
    } else {
        None
    }
}

pub struct Measures {
    pub wins: Vec<Vec<usize>>,
    pub default_idx: usize,
    pub complementary: bool,
    pub default_wins: usize,
    pub best_fixed: usize,
    /// prune: |W| over the smaller of the band-only and reach-only sets
    pub w: usize,
    pub reach_only: usize,
    pub band_only: usize,
    pub gaps: [f64; 3],
    pub min_gap: f64,
    pub routes: Vec<Option<usize>>,
    pub fork_ok: usize,
    pub fork_total: usize,
    pub shift_ok: usize,
    pub shift_total: usize,
    pub moved_ok: usize,
    pub penalty: f64,
}

fn relu(a: f64) -> f64 {
    a.max(0.0)
}

/// Does a matrix keep the ablation: every source has a winning option, winning sets are disjoint, the default wins none.
fn ablation(m: &[Vec<Pair>], default_idx: usize) -> (bool, Vec<Vec<usize>>) {
    let wins: Vec<Vec<usize>> = m
        .iter()
        .map(|row| (0..row.len()).filter(|&o| row[o].win()).collect())
        .collect();
    let mut ok = wins.iter().all(|w| !w.is_empty());
    for i in 0..3 {
        for j in (i + 1)..3 {
            if wins[i].iter().any(|o| wins[j].contains(o)) {
                ok = false;
            }
        }
    }
    if wins.iter().any(|w| w.contains(&default_idx)) {
        ok = false;
    }
    (ok, wins)
}

#[allow(unused_assignments)]
pub fn measures(x: &X, full: bool) -> Measures {
    let pool = pool_of(x);
    let s = setup_with(x, options(x, &pool));
    let m = matrix(&s, &pool);
    let default_idx = s.offs.iter().position(|&o| o == 0.0).unwrap_or(0);
    let (comp, wins) = ablation(&m, default_idx);
    let mut pen = 0.0;
    let dbg = std::env::var("DBG").is_ok();
    let mut last = 0.0;
    macro_rules! mark {
        ($n:expr) => {
            if dbg {
                eprintln!("    {:<28} {:+.3}", $n, pen - last);
                last = pen;
            }
        };
    }
    // 1. a winning option for every source (soft: how far the closest option is from the band)
    for row in m.iter() {
        let best = row
            .iter()
            .filter(|p| p.a.reached && p.b.reached)
            .map(|p| p.delta().abs())
            .fold(f64::INFINITY, f64::min);
        if best.is_finite() {
            pen += (relu(best - 0.3) * 1.5).min(2.0);
        } else {
            pen += 3.0;
        }
    }
    mark!("closest option to band");
    // 1b. shaping: every flight should come close to the target
    for row in m.iter() {
        let p = &row[default_idx];
        pen += 0.3 * p.a.miss.min(4.0) + 0.3 * p.b.miss.min(4.0);
    }
    mark!("miss shaping");
    // 1c. both probes should cross the target near its middle, so that a moved target shifts both entry times alike
    for si in 0..3 {
        if let Some(&o) = wins[si].first() {
            let p = &m[si][o];
            pen += relu(p.a.off - 0.6) * 1.0 + relu(p.b.off - 0.6) * 1.0;
        }
    }
    mark!("grazing entries");
    // 2. options widely spaced, 3. winning sets disjoint, default wins none
    let mut sorted = s.offs;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for w in sorted.windows(2) {
        pen += relu(2.0 - (w[1] - w[0])) * 0.8;
    }
    let mut overlap = 0.0;
    for i in 0..3 {
        for j in (i + 1)..3 {
            overlap += wins[i].iter().filter(|o| wins[j].contains(o)).count() as f64;
        }
    }
    pen += overlap * 1.0;
    let default_wins = wins.iter().filter(|w| w.contains(&default_idx)).count();
    pen += default_wins as f64 * 1.5;
    // the default option must also miss the band by a margin
    for row in m.iter() {
        let p = &row[default_idx];
        if p.a.reached && p.b.reached {
            pen += relu(BAND + 0.5 - p.delta().abs()) * 1.0;
        }
    }
    let best_fixed = (0..5)
        .map(|o| wins.iter().filter(|w| w.contains(&o)).count())
        .max()
        .unwrap_or(0);
    // 4. B's three travel times at the winning options differ by whole seconds, and the routes are the three classes
    let mut tb = [f64::NAN; 3];
    let mut routes = vec![None; 3];
    for si in 0..3 {
        if let Some(&o) = wins[si].first() {
            let p = &m[si][o];
            let t0 = if s.offs[o] >= 0.0 { s.offs[o] } else { 0.0 };
            tb[si] = p.b.arr - t0;
            routes[si] = route_class(&p.b);
        }
    }
    let mut gaps = [0.0; 3];
    let mut min_gap = f64::INFINITY;
    let mut idx = 0;
    for i in 0..3 {
        for j in (i + 1)..3 {
            gaps[idx] = (tb[i] - tb[j]).abs();
            if gaps[idx].is_finite() {
                min_gap = min_gap.min(gaps[idx]);
                pen += relu(2.5 - gaps[idx]) * 3.0;
            } else {
                pen += 2.0;
            }
            idx += 1;
        }
    }
    let mut cnt = [0usize; 3];
    for r in routes.iter().flatten() {
        cnt[*r] += 1;
    }
    for c in cnt {
        if c != 1 {
            pen += 1.0;
        }
    }
    mark!("spacing/overlap/default/gaps/routes");
    // A flies a clear lane: far from the obstacle in every flight
    for row in m.iter() {
        for p in row.iter() {
            pen += relu(1.0 - p.a.clearance) * 1.0 + if p.a.hazard { 1.0 } else { 0.0 };
        }
    }
    // 3a. the target (and its 0.3 moves) lie inside the arena, like every other level's
    pen += relu(x[16] + x[18] + MOVE - 5.95) * 6.0 + relu(x[17].abs() + x[18] + MOVE - 3.95) * 6.0;
    mark!("target inside arena");
    // 3b. nobody leaves the arena at any delay, and A stays clear of the hidden source (2 sigma)
    for (si, row) in m.iter().enumerate() {
        let _ = si;
        for p in row.iter() {
            pen += if p.a.boundary { 1.0 } else { 0.0 } + if p.b.boundary { 1.0 } else { 0.0 };
            pen += relu(2.0 * s.sigma - p.a.src_dist) * 1.5;
        }
    }
    mark!("arena exits / A near source");
    // 3c. the scouts are a ruler: the winning flights stay close to clock-0 flights from the probes' own starts
    for si in 0..3 {
        if let Some(&o) = wins[si].first() {
            let (ga, gb) = ruler_gap(&s, pool[si], s.offs[o]);
            pen += 6.0 * ((relu(ga - 0.5)).min(2.0) + (relu(gb - 0.5)).min(2.0));
        }
    }
    mark!("ruler gap");
    mark!("A clearance");
    // pool sources apart
    for i in 0..3 {
        for j in (i + 1)..3 {
            pen += relu(1.0 - pool[i].1.dist(pool[j].1));
        }
    }
    mark!("pool apart");
    // 4b. the reader must locate every hidden source from three scouts
    for (seen, err, kind_ok) in scout_info(x, s.offs) {
        if !seen {
            pen += 2.0;
        }
        pen += (relu(err - 0.15) * 4.0).min(2.0) + if kind_ok { 0.0 } else { 2.0 };
    }
    mark!("reader locates sources");
    // 5. pruning: each condition alone admits more pairs than both together
    let w: usize = wins.iter().map(|v| v.len()).sum();
    let reach_only = m
        .iter()
        .flatten()
        .filter(|p| p.a.reached && p.b.reached)
        .count();
    let band_only = m
        .iter()
        .flatten()
        .filter(|p| p.delta().abs() <= BAND)
        .count();
    if w > 0 {
        if reach_only <= w {
            pen += 1.0;
        }
        if band_only <= w {
            pen += 1.0;
        }
        let ratio = w as f64 / reach_only.min(band_only).max(1) as f64;
        pen += relu(ratio - 0.8) * 2.0;
    }
    mark!("pruning");
    let (mut fork_ok, mut fork_total, mut shift_ok, mut shift_total, mut moved_ok) =
        (0, 0, 0, 0, 0);
    let mut sens = 0.0;
    // staged: the expensive robustness tests only for designs that already pass the basics
    if full || pen < 9.0 {
        // 6. fork: shifting a source by 0.5 keeps B's route class; shifting the estimate by 0.3 keeps the pick right
        for si in 0..3 {
            let Some(&o) = wins[si].first() else { continue };
            let base_class = routes[si];
            for d in 0..8 {
                let ang = TAU * d as f64 / 8.0;
                let dir = v2(ang.cos(), ang.sin());
                // 0.5: same route class, and the arrival offset moves little
                let p5 = pair(&s, (pool[si].0, pool[si].1 + dir * 0.5), s.offs[o]);
                fork_total += 1;
                if route_class(&p5.b) == base_class && base_class.is_some() {
                    fork_ok += 1;
                }
                let d0 = m[si][o].delta();
                sens += if p5.a.reached && p5.b.reached {
                    relu((p5.delta() - d0).abs() - 1.2).min(4.0) * 0.5
                } else {
                    4.0 * 0.5
                };
                // 0.3: the same, for the estimate error
                let p3 = pair(&s, (pool[si].0, pool[si].1 + dir * MOVE), s.offs[o]);
                sens += if p3.a.reached && p3.b.reached {
                    relu((p3.delta() - d0).abs() - 0.5).min(4.0)
                } else {
                    4.0
                };
                // 0.3: the reader simulates with the shifted source and picks the option that wins (smallest |delta|)
                let est = (pool[si].0, pool[si].1 + dir * MOVE);
                let mut pick = None;
                let mut bestd = f64::INFINITY;
                for oi in 0..5 {
                    let q = pair(&s, est, s.offs[oi]);
                    if q.a.reached && q.b.reached {
                        let dd = q.delta().abs();
                        if dd < bestd {
                            bestd = dd;
                            pick = Some(oi);
                        }
                    }
                }
                shift_total += 1;
                if pick.is_some_and(|oi| wins[si].contains(&oi)) {
                    shift_ok += 1;
                }
            }
        }
        if fork_total > 0 {
            pen += relu(1.0 - fork_ok as f64 / fork_total as f64) * 3.0;
            pen += relu(0.95 - shift_ok as f64 / shift_total as f64) * 6.0;
            pen += sens / fork_total as f64 * 3.0;
            mark!("fork/shift/sensitivity");
        } else {
            pen += 3.0;
        }
        // 7. moved geometry: target and obstacle each by 0.3 in four directions keep the ablation
        for (which, (dx, dy)) in [
            (0, (MOVE, 0.0)),
            (0, (-MOVE, 0.0)),
            (0, (0.0, MOVE)),
            (0, (0.0, -MOVE)),
            (1, (MOVE, 0.0)),
            (1, (-MOVE, 0.0)),
            (1, (0.0, MOVE)),
            (1, (0.0, -MOVE)),
        ] {
            let mut y = *x;
            if which == 0 {
                y[16] += dx;
                y[17] += dy;
            } else {
                y[13] += dx;
                y[14] += dy;
            }
            let sm = setup_with(&y, s.offs);
            // the options are the same buttons; the hidden sources do not move
            let mm = matrix(&sm, &pool);
            let (ok, _) = ablation(&mm, default_idx);
            if ok {
                moved_ok += 1;
            }
            // how far each source's best arrival difference drifts from the centre of the band
            for row in mm.iter() {
                let best = row
                    .iter()
                    .filter(|p| p.a.reached && p.b.reached)
                    .map(|p| p.delta().abs())
                    .fold(f64::INFINITY, f64::min);
                pen += if best.is_finite() {
                    (relu(best - 0.4) * 1.5).min(2.0)
                } else {
                    2.0
                };
            }
        }
        pen += (8 - moved_ok) as f64 * 0.5;
        mark!("moved geometry");
    } else {
        pen += 12.0;
    }
    Measures {
        wins,
        default_idx,
        complementary: comp,
        default_wins,
        best_fixed,
        w,
        reach_only,
        band_only,
        gaps,
        min_gap: if min_gap.is_finite() { min_gap } else { 0.0 },
        routes,
        fork_ok,
        fork_total,
        shift_ok,
        shift_total,
        moved_ok,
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
    let pool = pool_of(x);
    let s = setup_with(x, options(x, &pool));
    let m = measures(x, true);
    println!(
        "  options (B minus A, s): {:?}, default index {}",
        s.offs, m.default_idx
    );
    for (si, src) in pool.iter().enumerate() {
        let row: Vec<String> = (0..5)
            .map(|o| {
                let p = pair(&s, *src, s.offs[o]);
                format!(
                    "{}{:+.2}",
                    if p.win() {
                        "*"
                    } else if p.a.reached && p.b.reached {
                        " "
                    } else {
                        "x"
                    },
                    p.delta()
                )
            })
            .collect();
        println!(
            "  source {} ({:?} at ({:.1},{:.1})): wins {:?}, route {:?}, deltas [{}]",
            si + 1,
            pool[si].0,
            pool[si].1.x,
            pool[si].1.y,
            m.wins[si],
            m.routes[si],
            row.join(" ")
        );
    }
    for (i, (seen, err, kind_ok)) in scout_info(x, s.offs).iter().enumerate() {
        println!(
            "  reader on source {}: felt {} estimate error {:.2} kind right {}",
            i + 1,
            seen,
            err,
            kind_ok
        );
    }
    println!(
        "  B travel-time gaps {:.2}/{:.2}/{:.2}s; complementary {}; default wins {}; best fixed {}; prune W {} reach-only {} band-only {}",
        m.gaps[0], m.gaps[1], m.gaps[2], m.complementary, m.default_wins, m.best_fixed, m.w, m.reach_only, m.band_only
    );
    println!(
        "  fork(0.5) {}/{}  shifted-estimate(0.3) {}/{}  moved geometry {}/8  penalty {:.3}",
        m.fork_ok, m.fork_total, m.shift_ok, m.shift_total, m.moved_ok, m.penalty
    );
}

fn moved_report(x: &X) {
    let pool = pool_of(x);
    let offs = options(x, &pool);
    for (name, which, dx, dy) in [
        ("target +x", 0, MOVE, 0.0),
        ("target -x", 0, -MOVE, 0.0),
        ("target +y", 0, 0.0, MOVE),
        ("target -y", 0, 0.0, -MOVE),
        ("obstacle +x", 1, MOVE, 0.0),
        ("obstacle -x", 1, -MOVE, 0.0),
        ("obstacle +y", 1, 0.0, MOVE),
        ("obstacle -y", 1, 0.0, -MOVE),
    ] {
        let mut y = *x;
        if which == 0 {
            y[16] += dx;
            y[17] += dy;
        } else {
            y[13] += dx;
            y[14] += dy;
        }
        let sm = setup_with(&y, offs);
        let mm = matrix(&sm, &pool);
        let di = offs.iter().position(|&o| o == 0.0).unwrap();
        let (ok, wins) = ablation(&mm, di);
        let rows: Vec<String> = mm
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| {
                        if p.a.reached && p.b.reached {
                            format!("{:+.1}", p.delta())
                        } else {
                            "x".into()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        println!(
            "  {:12} ok {} wins {:?}  [{}]",
            name,
            ok,
            wins,
            rows.join(" | ")
        );
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s.as_str()) == Some("moved") {
        let pop = load(&a[2]);
        moved_report(&pop[0].1);
        return;
    }
    let mode = a.get(1).map(|s| s.as_str()).unwrap_or("search");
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
    if mode == "stats" {
        let mut rng = Rng(5);
        let (mut n, mut a_ok, mut b_ok, mut both) = (0, 0, 0, 0);
        for _ in 0..3000 {
            let x = sample(&mut rng);
            let pool = pool_of(&x);
            let s = setup_with(&x, [0.0; 5]);
            let p = pair(&s, pool[0], 0.0);
            n += 1;
            a_ok += p.a.reached as usize;
            b_ok += p.b.reached as usize;
            both += (p.a.reached && p.b.reached) as usize;
        }
        println!(
            "random designs: {} A reached {} B reached {} both {}",
            n, a_ok, b_ok, both
        );
        return;
    }
    let seed: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(60);
    let path = a.get(4).cloned().unwrap_or("/tmp/pop35.csv".into());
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
                "[{:>4.0}s #{}] best {:.3} (min gap {:.2}s, moved {}/8)",
                t0.elapsed().as_secs_f64(),
                evals,
                best,
                m.min_gap,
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
