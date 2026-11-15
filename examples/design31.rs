//! cmb-31 (Steer + Shape + Tempo) design search with a continuous objective.
//!
//! `cargo run --release --example design31 -- search <seed> <seconds> <store>`   evolve designs (resumes from the store)
//! `cargo run --release --example design31 -- eval <store> [line]`               fast scan of the stored designs
//! `cargo run --release --example design31 -- verify <store> [line]`             official `three_way` of the own target and the five variants
//!
//! One enumeration of all gust plans serves six variants of the target (own, radius -0.3, moved +-0.3 in x and y):
//! the target only decides whether a path counts as a win, so the paths are computed once.
use std::time::Instant;
use vfield::field::{Field, SourceKind, Term};
use vfield::level::{GustDirs, Level, Rules};
use vfield::modes::steer::SteerSpec;
use vfield::sim::{rk4_step_u, seg_point, Rect, Region, RegionKind};
use vfield::validate_combo::{shifted_kind, three_way};
use vfield::{v2, V2};

const NV: usize = 6;
const BEATS: usize = 8;
const PH: usize = 48;
const BOUNDS: Rect = Rect::new(-6.0, -4.0, 6.0, 4.0);
const MOVES: [(f64, f64); 4] = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)];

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
        (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }
}

// parameter vector layout
const NP: usize = 30;
const NAMES: [&str; NP] = [
    "stream_x",
    "stream_y",
    "kind",
    "rot_speed",
    "rot_phase",
    "rot_dir",
    "push_ux",
    "push_uy",
    "push_amp",
    "push_phase",
    "swirl_x",
    "swirl_y",
    "swirl_k",
    "swirl_soft",
    "tx",
    "ty",
    "R",
    "src_k",
    "src_sigma",
    "gust",
    "wdir_angle",
    "wave_k",
    "wave_angle",
    "wave_amp",
    "orb_cx",
    "orb_cy",
    "orb_radius",
    "orb_k",
    "orb_soft",
    "orb_phase",
];
// lo, hi, mutation scale
const RANGE: [(f64, f64, f64); NP] = [
    (0.5, 1.8, 0.06),
    (-1.0, 1.0, 0.06),
    (0.0, 3.0, 0.0),
    (0.3, 3.5, 0.10),
    (0.0, 6.2832, 0.25),
    (-1.0, 1.0, 0.0),
    (-0.6, 0.6, 0.08),
    (0.2, 2.0, 0.10),
    (0.4, 3.0, 0.10),
    (0.0, 6.2832, 0.25),
    (-3.5, 3.0, 0.25),
    (-3.0, 3.0, 0.25),
    (-3.0, 3.0, 0.20),
    (0.5, 1.3, 0.08),
    (2.0, 4.8, 0.15),
    (-3.6, 3.6, 0.15),
    (0.9, 1.1, 0.04),
    (1.65, 6.0, 0.25),
    (0.6, 1.6, 0.06),
    (1.0, 1.6, 0.06),
    (0.0, 6.2832, 0.30),
    (0.1, 1.6, 0.05),
    (0.0, 6.2832, 0.30),
    (0.3, 3.0, 0.15),
    (-2.0, 2.0, 0.25),
    (-2.0, 2.0, 0.25),
    (0.3, 3.0, 0.15),
    (-3.0, 3.0, 0.25),
    (0.5, 1.3, 0.08),
    (0.0, 6.2832, 0.30),
];

type X = [f64; NP];
const PAD: X = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    1.0, 0.0, 0.47, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.8, 0.0,
];

fn sample(rng: &mut Rng) -> X {
    let mut x = [0.0; NP];
    for i in 0..NP {
        x[i] = rng.range(RANGE[i].0, RANGE[i].1);
    }
    x[2] = (rng.next() * 4.0).floor().min(3.0);
    if let Some(k) = std::env::var("KIND")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
    {
        x[2] = k;
    }
    x[5] = if rng.next() < 0.5 { 1.0 } else { -1.0 };
    x[19] = 1.0;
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
        match i {
            2 => {
                if rng.next() < 0.06 && std::env::var("KIND").is_err() {
                    y[2] = (rng.next() * 4.0).floor().min(3.0);
                }
            }
            5 => {
                if rng.next() < 0.05 {
                    y[5] = -y[5];
                }
            }
            19 => y[19] += rng.gauss() * RANGE[19].2 * sigma,
            _ => y[i] += rng.gauss() * RANGE[i].2 * sigma,
        }
    }
    clamp(&mut y);
    for v in y.iter_mut() {
        *v = (*v * 1000.0).round() / 1000.0;
    }
    y
}

fn field0(x: &X) -> Field {
    let w = std::f64::consts::TAU / 12.0;
    let kind = x[2].round() as i32;
    let layer = match kind {
        1 => Term::Rotating {
            speed: x[3],
            omega: w * x[5].signum(),
            phase: x[4],
        },
        2 => Term::Wave {
            dir: v2(x[20].cos(), x[20].sin()),
            amp: x[23],
            wave: v2(x[22].cos(), x[22].sin()) * x[21],
            omega: w * x[5].signum(),
        },
        3 => Term::Orbiting {
            kind: vfield::field::SwirlKind::Radial,
            c: v2(x[24], x[25]),
            orbit: x[26],
            omega: w * x[5].signum(),
            phase: x[29],
            k: x[27],
            soft: x[28],
        },
        _ => Term::Modulated {
            inner: Box::new(Term::Uniform(v2(x[6], x[7]))),
            offset: 0.0,
            amp: x[8],
            omega: w,
            phase: x[9],
        },
    };
    let mut f = Field::new()
        .fixed(Term::Uniform(v2(x[0], x[1])))
        .fixed(layer);
    if x[12].abs() > 0.02 {
        f = f.fixed(Term::Vortex {
            c: v2(x[10], x[11]),
            k: x[12],
            soft: x[13],
        });
    }
    f
}

fn base_level() -> Level {
    let mut base = vfield::levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-13")
        .unwrap();
    if let Rules::Steer { period, .. } = &mut base.rules {
        *period = Some(12.0);
    }
    base
}

fn level_of(base: &Level, x: &X) -> Level {
    let mut l = base.clone();
    l.field = field0(x);
    l.regions.truncate(1);
    l.regions[0] = Region::target(x[14], x[15], x[16]);
    if let Rules::Steer {
        sources,
        gust_strength,
        ..
    } = &mut l.rules
    {
        *gust_strength = x[19];
        if let Some(s) = sources {
            s.k = x[17];
            s.sigma = x[18];
        }
    }
    l
}

#[derive(Clone, Copy)]
struct Variants {
    cen: [V2; NV],
    rad: [f64; NV],
}

fn variants(x: &X) -> Variants {
    let c = v2(x[14], x[15]);
    let mut cen = [c; NV];
    let mut rad = [x[16]; NV];
    rad[1] = x[16] - 0.3;
    for (i, (dx, dy)) in MOVES.iter().enumerate() {
        cen[2 + i] = c + v2(*dx, *dy);
    }
    Variants { cen, rad }
}

#[allow(clippy::too_many_arguments)]
fn beat(
    field: &Field,
    p: V2,
    t0: f64,
    u: V2,
    dt: f64,
    n: usize,
    vs: &Variants,
    mins: &mut [f64; NV],
) -> (V2, bool) {
    let mut p = p;
    for i in 0..n {
        let t = t0 + i as f64 * dt;
        let v = field.eval(p, t) + u;
        if !v.is_finite() || v.len() > 50.0 {
            return (p, false);
        }
        let q = rk4_step_u(field, p, t, dt, u);
        if !q.is_finite() {
            return (p, false);
        }
        for j in 0..NV {
            let (d, _) = seg_point(p, q, vs.cen[j]);
            let s = d - vs.rad[j];
            if s < mins[j] {
                mins[j] = s;
            }
        }
        if !BOUNDS.contains(q) {
            return (q, false);
        }
        p = q;
    }
    (p, true)
}

#[derive(Clone, Default, Debug)]
struct VM {
    wins: usize,
    gust_free: usize,
    ph0: usize,
    none: usize,
    window: usize,
    n_phase: usize,
    n_src: usize,
    nsrc_avail: usize,
    peak: usize,
    fill: f64,
    nat_margin: f64,
    none_margin: f64,
    ph0_margin: f64,
    best_margin: f64,
}

impl VM {
    fn all_needed(&self) -> bool {
        self.wins > 0 && self.gust_free == 0 && self.ph0 == 0 && self.none == 0
    }
    fn blind_phase(&self) -> f64 {
        self.n_phase as f64 / PH as f64
    }
    fn blind_src(&self) -> f64 {
        self.n_src as f64 / self.nsrc_avail.max(1) as f64
    }
}

struct Scan {
    geom: f64,
    vm: [VM; NV],
    stage1_only: bool,
}

/// All sites of the source zone (the lattice of the official scan), with the two kinds.
fn candidates(l: &Level) -> Vec<Option<(SourceKind, V2)>> {
    let sp = SteerSpec::from_level(l);
    let rules = sp.source_rules.clone().unwrap();
    let mut c = vec![None];
    for &k in &rules.kinds {
        for p in sp.sites(1.0) {
            c.push(Some((k, p)));
        }
    }
    c
}

fn scan(base: &Level, x: &X, dt: f64) -> Scan {
    let vs = variants(x);
    let l = level_of(base, x);
    let f0 = field0(x);
    let gdirs = GustDirs::Eight;
    let g = x[19];
    let nsteps = (1.0f64 / dt).round() as usize;
    let cands = candidates(&l);
    // sites are fixed by the zone (the official scan removes sites on the target, per variant)
    let sp = SteerSpec::from_level(&l);
    let zone_sites = {
        // sites ignoring the target (the zone is a rectangle and the target is outside it except for large radii)
        let mut s = vec![];
        if let Some(r) = &sp.source_rules {
            for z in &r.zones {
                let b = z.bbox();
                let (nx, ny) = (
                    (b.width() / 1.0).floor() as i64,
                    (b.height() / 1.0).floor() as i64,
                );
                for i in 0..=nx {
                    for j in 0..=ny {
                        s.push(v2(b.min.x + i as f64, b.min.y + j as f64));
                    }
                }
            }
        }
        s
    };
    let _ = zone_sites;
    let nc = cands.len();
    let (sk, ssig) = (x[17], x[18]);
    // availability per variant
    let mut avail = vec![[true; NV]; nc];
    for (ci, c) in cands.iter().enumerate() {
        if let Some((_, p)) = c {
            for v in 0..NV {
                if p.dist(vs.cen[v]) <= vs.rad[v] && v != 1 {
                    avail[ci][v] = false;
                }
                // the shrunk variant is a smaller disc around the own centre: the official check keeps the same sites
                if v == 1 && p.dist(vs.cen[0]) <= vs.rad[0] {
                    avail[ci][v] = false;
                }
            }
        }
    }
    // natural runs
    let period = 12.0;
    let pr = std::env::var("PR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2.0 * g + 0.6); // pairs whose natural path stays farther than this from every variant are not enumerated
    let mut nat = vec![[f64::INFINITY; NV]; nc * PH];
    let mut survived = vec![false; nc * PH];
    let mut best = vec![[f64::INFINITY; NV]; nc * PH];
    let mut wins = vec![[0u16; NV]; nc * PH];
    let mut fields: Vec<Field> = Vec::with_capacity(nc);
    for c in cands.iter() {
        fields.push(match c {
            None => f0.clone(),
            Some((k, p)) => f0.clone().fixed(k.term(*p, sk, ssig)),
        });
    }
    let start = v2(-5.0, 0.0);
    let mut stage1_fail = false;
    for ci in 0..nc {
        for ph in 0..PH {
            let clock0 = period * ph as f64 / PH as f64;
            let mut mins = [f64::INFINITY; NV];
            let mut p = start;
            let mut all_alive = true;
            for b in 0..BEATS {
                let (q, alive) = beat(
                    &fields[ci],
                    p,
                    clock0 + b as f64,
                    V2::ZERO,
                    dt,
                    nsteps,
                    &vs,
                    &mut mins,
                );
                p = q;
                if !alive {
                    all_alive = false;
                    break;
                }
            }
            let i = ci * PH + ph;
            survived[i] = all_alive;
            nat[i] = mins;
            best[i] = mins;
            for v in 0..NV {
                if v != 1 && avail[ci][v] && mins[v] <= 0.0 {
                    stage1_fail = true;
                }
            }
        }
    }
    let mut out = Scan {
        geom: relu(x[15].abs() + x[16] - 3.95) / 0.3 + relu(x[14] + x[16] - 5.9) / 0.3,
        vm: Default::default(),
        stage1_only: false,
    };
    let fill_margins = |out: &mut Scan, nat: &Vec<[f64; NV]>, best: &Vec<[f64; NV]>| {
        for v in 0..NV {
            let m = &mut out.vm[v];
            m.nat_margin = f64::INFINITY;
            m.none_margin = f64::INFINITY;
            m.ph0_margin = f64::INFINITY;
            m.best_margin = f64::INFINITY;
            for ci in 0..nc {
                if !avail[ci][v] {
                    continue;
                }
                for ph in 0..PH {
                    let i = ci * PH + ph;
                    m.nat_margin = m.nat_margin.min(nat[i][v]);
                    m.best_margin = m.best_margin.min(best[i][v]);
                    if ci == 0 {
                        m.none_margin = m.none_margin.min(best[i][v]);
                    }
                    if ph == 0 {
                        m.ph0_margin = m.ph0_margin.min(best[i][v]);
                    }
                }
            }
        }
    };
    if stage1_fail {
        fill_margins(&mut out, &nat, &best);
        out.stage1_only = true;
        return out;
    }
    // plan enumeration
    for ci in 0..nc {
        for ph in 0..PH {
            let i = ci * PH + ph;
            let nmin = (0..NV)
                .filter(|&v| avail[ci][v] || v == 1)
                .map(|v| nat[i][v])
                .fold(f64::INFINITY, f64::min);
            if nmin > pr && survived[i] {
                continue;
            }
            let clock0 = period * ph as f64 / PH as f64;
            let mut states: Vec<(V2, [f64; NV])> = vec![];
            let mut mins = [f64::INFINITY; NV];
            let mut p = start;
            for b in 0..BEATS {
                states.push((p, mins));
                let (q, alive) = beat(
                    &fields[ci],
                    p,
                    clock0 + b as f64,
                    V2::ZERO,
                    dt,
                    nsteps,
                    &vs,
                    &mut mins,
                );
                p = q;
                if !alive {
                    break;
                }
            }
            for (b, (pb, mb)) in states.iter().enumerate() {
                for k in 0..gdirs.count() {
                    let u = gdirs.unit(k) * g;
                    let mut m = *mb;
                    let (mut q, mut alive) = beat(
                        &fields[ci],
                        *pb,
                        clock0 + b as f64,
                        u,
                        dt,
                        nsteps,
                        &vs,
                        &mut m,
                    );
                    let mut bb = b + 1;
                    while alive && bb < BEATS {
                        let r = beat(
                            &fields[ci],
                            q,
                            clock0 + bb as f64,
                            V2::ZERO,
                            dt,
                            nsteps,
                            &vs,
                            &mut m,
                        );
                        q = r.0;
                        alive = r.1;
                        bb += 1;
                    }
                    for v in 0..NV {
                        if m[v] <= 0.0 {
                            wins[i][v] += 1;
                        }
                        if m[v] < best[i][v] {
                            best[i][v] = m[v];
                        }
                    }
                }
            }
        }
    }
    fill_margins(&mut out, &nat, &best);
    for v in 0..NV {
        let m = &mut out.vm[v];
        let mut wph = vec![false; PH];
        let mut wsrc = vec![false; nc];
        let mut npairs = 0usize;
        m.nsrc_avail = (0..nc).filter(|&ci| avail[ci][v]).count();
        for ci in 0..nc {
            if !avail[ci][v] {
                continue;
            }
            for ph in 0..PH {
                let w = wins[ci * PH + ph][v] as usize;
                if w == 0 {
                    continue;
                }
                m.wins += w;
                if ph == 0 {
                    m.ph0 += w;
                }
                if ci == 0 {
                    m.none += w;
                }
                wph[ph] = true;
                wsrc[ci] = true;
                npairs += 1;
                m.peak = m.peak.max(w);
            }
        }
        for ci in 0..nc {
            if !avail[ci][v] {
                continue;
            }
            for ph in 0..PH {
                if nat[ci * PH + ph][v] <= 0.0 {
                    m.gust_free += 1;
                }
            }
        }
        m.n_phase = wph.iter().filter(|&&b| b).count();
        m.n_src = wsrc.iter().filter(|&&b| b).count();
        let (mut run, mut bestrun) = (0, 0);
        for ph in 0..PH {
            if wph[ph] {
                run += 1;
                bestrun = bestrun.max(run);
            } else {
                run = 0;
            }
        }
        m.window = bestrun;
        let denom = m.n_phase * m.n_src;
        m.fill = if denom == 0 {
            0.0
        } else {
            npairs as f64 / denom as f64
        };
    }
    out
}

fn relu(a: f64) -> f64 {
    a.max(0.0)
}

const EPS: f64 = 0.03;
const WIN_AIM: f64 = 40.0;

/// Penalty (0 = every criterion met with the margins above) and a one-line summary.
fn penalty(s: &Scan) -> f64 {
    let mut p = 0.0;
    if s.stage1_only {
        p += 20.0;
        for &v in &[0usize, 2, 3, 4, 5] {
            p += relu(EPS - s.vm[v].nat_margin) / 0.3;
        }
        return p;
    }
    for &v in &[0usize, 2, 3, 4, 5] {
        let m = &s.vm[v];
        p += relu(EPS - m.nat_margin) / 0.3;
        p += relu(EPS - m.none_margin) / 0.3;
        p += relu(EPS - m.ph0_margin) / 0.3;
        if m.wins == 0 {
            p += 1.0 + relu(m.best_margin) / 0.5;
        }
        p += relu(6.0 - m.window as f64) / 6.0;
        if v == 0 {
            p += relu(m.blind_phase() - 8.0 / 48.0) / (8.0 / 48.0);
            p += relu(m.blind_src() - 0.15) / 0.15;
            p += relu(m.fill - 0.47) / 0.5;
            p += relu(2.0 - m.peak as f64);
            p += relu(WIN_AIM - m.wins as f64) / WIN_AIM;
        } else {
            p += relu(m.blind_phase() - 0.25) / 0.25;
            p += relu(m.blind_src() - 0.25) / 0.25;
        }
    }
    let (w0, w1) = (s.vm[0].wins as f64, s.vm[1].wins as f64);
    p += s.geom;
    p += relu(1.0 - 2.0 * w1 / w0.max(1.0));
    p
}

/// Penalty at dt 0.1, and when that is zero the penalty at the official dt 0.02 (plus a small offset if that fails).
fn score(base: &Level, x: &X) -> (f64, Scan) {
    let s = scan(base, x, 0.1);
    let p = penalty(&s);
    if p < 1e-9 {
        let s2 = scan(base, x, 0.02);
        let p2 = penalty(&s2);
        return (if p2 > 1e-9 { p2 + 0.001 } else { 0.0 }, s2);
    }
    (p, s)
}

fn summary(s: &Scan) -> String {
    let mut out = String::new();
    for v in 0..NV {
        let m = &s.vm[v];
        out += &format!(
            " [{}] wins {} gf {} ph0 {} none {} win {} bp {:.2} bs {:.2} fill {:.2} pk {} | marg nat {:.2} none {:.2} ph0 {:.2}\n",
            ["own", "shrunk", "+x", "-x", "+y", "-y"][v],
            m.wins, m.gust_free, m.ph0, m.none, m.window, m.blind_phase(), m.blind_src(), m.fill, m.peak,
            m.nat_margin, m.none_margin, m.ph0_margin
        );
    }
    out
}

fn fmt(x: &X) -> String {
    x.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse(line: &str) -> Option<X> {
    let v: Vec<f64> = line
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    if v.len() == NP {
        let mut x = [0.0; NP];
        x.copy_from_slice(&v);
        Some(x)
    } else if v.len() == NP + 1 {
        let mut x = [0.0; NP];
        x.copy_from_slice(&v[1..]);
        Some(x)
    } else {
        None
    }
}

fn load(path: &str) -> Vec<(f64, X)> {
    let mut out = vec![];
    if let Ok(t) = std::fs::read_to_string(path) {
        for l in t.lines() {
            let v: Vec<f64> = l.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            if v.len() == NP + 1 || v.len() == 21 {
                let mut x = PAD;
                for i in 0..(v.len() - 1) {
                    x[i] = v[i + 1];
                }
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

fn official(base: &Level, x: &X) {
    let l = level_of(base, x);
    let names = ["own", "shrunk", "+x", "-x", "+y", "-y"];
    let mut variants_l = vec![l.clone()];
    let mut small = l.clone();
    small.regions[0].radius -= 0.3;
    variants_l.push(small);
    for (dx, dy) in MOVES {
        variants_l.push(shifted_kind(&l, dx, dy, RegionKind::Target));
    }
    for (i, lv) in variants_l.iter().enumerate() {
        let r = three_way(lv, PH, 1.0, false);
        println!(
            " official [{}] wins {} needed {} (gf {} ph0 {} none {}) window {} blind phases {:.3} blind sources {:.3} peak {} fill {:.2}",
            names[i], r.wins, r.all_needed(), r.without_gust, r.at_default_phase, r.without_source,
            r.phase_window(), r.blind_phase_fraction(), r.blind_source_fraction(), r.peak_plans, r.pair_fill()
        );
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a.get(1).map(|s| s.as_str()).unwrap_or("search");
    let base = base_level();
    match mode {
        "eval" | "verify" => {
            let path = &a[2];
            let pop = load(path);
            let which: Option<usize> = a.get(3).and_then(|s| s.parse().ok());
            for (i, (p, x)) in pop.iter().enumerate() {
                if which.is_some() && which != Some(i) {
                    continue;
                }
                println!("design {} (stored penalty {:.3}): {}", i, p, fmt(x));
                if mode == "eval" {
                    let t = Instant::now();
                    let dt: f64 = std::env::var("DT")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0.1);
                    let s = scan(&base, x, dt);
                    println!(
                        "{}penalty {:.3}  ({:.1}s)",
                        summary(&s),
                        penalty(&s),
                        t.elapsed().as_secs_f64()
                    );
                } else {
                    official(&base, x);
                }
            }
        }
        "polish" => {
            let path = &a[2];
            let secs: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(200);
            let mut pop = load(path);
            for e in pop.iter_mut() {
                e.0 = score(&base, &e.1).0;
            }
            pop.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let (mut bp, mut bx) = pop[0];
            let t0 = Instant::now();
            eprintln!("start {:.4}", bp);
            'outer: loop {
                let mut improved = false;
                for i in 0..NP {
                    if i == 2 || i == 5 {
                        continue;
                    }
                    for mult in [1.0, -1.0, 2.5, -2.5, 6.0, -6.0] {
                        if t0.elapsed().as_secs() > secs {
                            break 'outer;
                        }
                        let mut y = bx;
                        y[i] += mult * RANGE[i].2;
                        clamp(&mut y);
                        if y == bx {
                            continue;
                        }
                        let (p, _) = score(&base, &y);
                        if p < bp - 1e-9 {
                            bp = p;
                            bx = y;
                            improved = true;
                            eprintln!(
                                "[{:>4.0}s] {} {:+} -> {:.4}",
                                t0.elapsed().as_secs_f64(),
                                NAMES[i],
                                mult,
                                bp
                            );
                            if bp < 1e-9 {
                                break 'outer;
                            }
                        }
                    }
                }
                if !improved {
                    eprintln!("no single-parameter move helps");
                    break;
                }
            }
            pop.insert(0, (bp, bx));
            save(path, &pop);
            println!("{:.4} {}", bp, fmt(&bx));
        }
        _ => {
            let seed: u64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let secs: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(60);
            let path = a.get(4).cloned().unwrap_or("/tmp/pop31.csv".into());
            let mu = 10usize;
            let mut rng = Rng(seed.wrapping_mul(7919) + 17);
            let mut pop = load(&path);
            for e in pop.iter_mut() {
                e.0 = score(&base, &e.1).0;
            }
            pop.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            pop.dedup_by(|a, b| a.1 == b.1);
            let t0 = Instant::now();
            let mut evals = 0usize;
            // initial random population
            let mut tries = 0;
            while pop.len() < mu * 3 && t0.elapsed().as_secs() < secs / 3 {
                let x = sample(&mut rng);
                let s = scan(&base, &x, 0.1);
                evals += 1;
                tries += 1;
                let p = penalty(&s);
                if p < 30.0 {
                    pop.push((p, x));
                }
                if tries > 400 {
                    break;
                }
            }
            pop.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            pop.truncate(mu * 3);
            let mut best = pop.first().map(|p| p.0).unwrap_or(1e9);
            eprintln!(
                "init: {} designs, best {:.3}, {} evals, {:.0}s",
                pop.len(),
                best,
                evals,
                t0.elapsed().as_secs_f64()
            );
            let mut sigma = 1.0;
            let mut since = 0;
            while t0.elapsed().as_secs() < secs && !pop.is_empty() {
                // parent: tournament among the best mu
                let k = ((rng.next().powf(1.7)) * pop.len().min(mu) as f64) as usize;
                let mut parent = pop[k.min(pop.len() - 1)].1;
                if rng.next() < 0.3 && pop.len() > 1 {
                    let other = pop
                        [((rng.next() * pop.len().min(mu * 2) as f64) as usize).min(pop.len() - 1)]
                    .1;
                    for i in 0..NP {
                        if rng.next() < 0.5 {
                            parent[i] = other[i];
                        }
                    }
                }
                let big = if rng.next() < 0.35 { 3.0 } else { 1.0 };
                let child = mutate(&parent, &mut rng, sigma * big);
                let s = scan(&base, &child, 0.1);
                evals += 1;
                let mut p = penalty(&s);
                let mut s = s;
                if p < 1e-9 {
                    let s2 = scan(&base, &child, 0.02);
                    let p2 = penalty(&s2);
                    if p2 > 1e-9 {
                        p = p2 + 0.001;
                    }
                    s = s2;
                }
                if p < pop.last().map(|q| q.0).unwrap_or(1e9) || pop.len() < mu * 3 {
                    if !pop.iter().any(|(_, y)| y == &child) {
                        pop.push((p, child));
                        pop.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                        pop.truncate(mu * 3);
                    }
                }
                if p < best - 1e-9 {
                    best = p;
                    since = 0;
                    eprintln!(
                        "[{:>4.0}s #{}] best {:.3}",
                        t0.elapsed().as_secs_f64(),
                        evals,
                        best
                    );
                    if best < 1e-9 {
                        eprintln!("FEASIBLE");
                        eprint!("{}", summary(&s));
                    }
                } else {
                    since += 1;
                }
                if since > 40 {
                    sigma = if sigma > 0.3 { sigma * 0.7 } else { 1.0 };
                    since = 0;
                }
                if evals % 25 == 0 {
                    save(&path, &pop);
                }
            }
            save(&path, &pop);
            eprintln!("done: {} evals, best {:.3}", evals, best);
            for (i, (p, x)) in pop.iter().take(3).enumerate() {
                println!("{} {:.3} {}", i, p, fmt(x));
            }
        }
    }
    let _ = NAMES;
}
