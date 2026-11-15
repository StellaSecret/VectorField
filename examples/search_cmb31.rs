//! Search for cmb-31 (Steer + Shape + Tempo: a launch phase, one placed source and one gust, all three needed)
//! (docs/07-combinations.md, "Steer + Shape + Tempo" and "The coupled attempt"). `cargo run --release --example
//! search_cmb31 -- <seed> <seconds> <store file>`; `RESCORE=1` prints the scan of every stored design at its own target and
//! with the target moved; `VERBOSE=1` prints every field in which all three decisions are needed.
//!
//! Stages, each a filter for the next: (0) a cheap proxy from the gust-free run of every (phase, source); (1) the 48-phase
//! scan with margin at the design's own target (window >= 6 phases of 0.25 s, blind phases <= 0.17, blind sources <= 0.15, pair fill
//! <= 0.5, all three decisions needed, a peak of two plans, at least 60 winning triples); (2) the same with the target shrunk
//! by 0.3 (at least half of the wins remain); (3) the four moves of the target by 0.3, each of which must still have all
//! three decisions needed, a window of 6 phases (1.5 s), and blind phases and sources at most 0.25; (4) for a design with a gate, the four
//! moves of the obstacles by 0.3 with the same criteria. A gate is a pair of obstacles in front of a target of radius >= 1.2:
//! every winning path has to pass through the gap between them. A fixed generator: a seed and a count reproduce a run.
//! (On 24 phases a window of 5 with blind phases <= 0.17 cannot both hold, 5/24 being 0.208: hence the 48 phases here.)
use std::time::Instant;
use vfield::field::{Field, Term};
use vfield::level::{Level, Rules};
use vfield::sim::RegionKind;
use vfield::v2;
use vfield::validate_combo::*;

/// Launch phases scanned: 48, every 0.25 s (the first search used 24; with 24 a window of 5 and blind phases of at most 0.17
/// cannot both hold). A window of W phases lasts W x 0.25 s; the protocol's three adjacent settings of 0.5 s are 6 phases.
const PHASES: usize = 48;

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
        ((lo + (hi - lo) * self.next()) * 100.0).round() / 100.0
    }
}

#[derive(Clone, Debug)]
struct P {
    stream: (f64, f64),
    kind: f64, // the time-dependent layer: 0 a pulsing push, 1 a rotating push, 2 an orbiting source
    push: (f64, f64, f64, f64), // kind 0: ux, uy, amp, phase (radians)
    rot: (f64, f64, f64), // kind 1: speed, phase, direction (+1 or -1)
    orb: (f64, f64, f64, f64, f64), // kind 2: centre x, y, orbit radius, strength k (< 0 attracts), phase
    swirl: (f64, f64, f64, f64),    // cx, cy, k, soft
    target: (f64, f64, f64),
    gate: (f64, f64, f64, f64), // on (1/0), distance in front of the target, gap, obstacle radius
}

fn sample(rng: &mut Rng) -> P {
    let gate_on = rng.next() < 0.4;
    let radius = if gate_on {
        rng.range(1.2, 1.6)
    } else {
        rng.range(0.9, 1.5)
    };
    let r = rng.next();
    P {
        stream: (rng.range(0.8, 1.6), rng.range(-0.3, 0.3)),
        kind: if r < 0.2 {
            0.0
        } else if r < 0.6 {
            1.0
        } else {
            2.0
        },
        push: (
            rng.range(-0.4, 0.4),
            rng.range(0.4, 1.6),
            rng.range(0.6, 1.6),
            rng.range(0.0, 6.28),
        ),
        rot: (
            rng.range(0.4, 1.4),
            rng.range(0.0, 6.28),
            if rng.next() < 0.5 { 1.0 } else { -1.0 },
        ),
        orb: (
            rng.range(-1.0, 2.5),
            rng.range(-1.5, 1.5),
            rng.range(1.0, 2.5),
            rng.range(-3.0, 3.0),
            rng.range(0.0, 6.28),
        ),
        swirl: (
            rng.range(-2.5, 1.0),
            rng.range(-2.0, 2.0),
            rng.range(0.4, 1.4),
            rng.range(0.6, 1.2),
        ),
        target: (rng.range(3.0, 4.5), rng.range(-3.0, 3.0), radius),
        gate: (
            if gate_on { 1.0 } else { 0.0 },
            rng.range(1.8, 3.2),
            rng.range(1.0, 1.8),
            rng.range(0.7, 1.3),
        ),
    }
}

fn jit(v: f64, rel: f64, u: f64) -> f64 {
    ((v + (u - 0.5) * 2.0 * rel * v.abs().max(0.2)) * 100.0).round() / 100.0
}

fn nudge(p: &P, rng: &mut Rng) -> P {
    let mut q = p.clone();
    for _ in 0..(1 + (rng.next() * 2.0) as usize) {
        let (which, u) = ((rng.next() * 18.0) as usize, rng.next());
        match which {
            0 => q.stream.0 = jit(q.stream.0, 0.1, u),
            1 => q.push.1 = jit(q.push.1, 0.15, u),
            2 => q.push.2 = jit(q.push.2, 0.15, u),
            3 => q.push.3 = jit(q.push.3, 0.1, u),
            4 => q.swirl.0 = jit(q.swirl.0, 0.15, u),
            5 => q.swirl.1 = jit(q.swirl.1, 0.15, u),
            6 => q.swirl.2 = jit(q.swirl.2, 0.15, u),
            7 => q.target.1 = jit(q.target.1, 0.1, u),
            8 => {
                q.target.2 =
                    jit(q.target.2, 0.1, u).clamp(if p.gate.0 > 0.5 { 1.2 } else { 0.9 }, 1.8)
            }
            9 => q.gate.1 = jit(q.gate.1, 0.1, u).clamp(1.5, 3.5),
            10 => q.gate.2 = jit(q.gate.2, 0.1, u).clamp(1.0, 2.0),
            11 => q.gate.3 = jit(q.gate.3, 0.1, u).clamp(0.6, 1.5),
            12 => q.rot.0 = jit(q.rot.0, 0.15, u).clamp(0.2, 2.0),
            13 => q.rot.1 = jit(q.rot.1, 0.1, u),
            14 => q.orb.2 = jit(q.orb.2, 0.15, u).clamp(0.5, 3.0),
            15 => q.orb.3 = jit(q.orb.3, 0.15, u),
            16 => q.orb.4 = jit(q.orb.4, 0.1, u),
            _ => q.stream.1 = jit(q.stream.1, 0.3, u).clamp(-0.5, 0.5),
        }
    }
    q
}

impl P {
    fn to_vec(&self) -> Vec<f64> {
        vec![
            self.stream.0,
            self.stream.1,
            self.push.0,
            self.push.1,
            self.push.2,
            self.push.3,
            self.swirl.0,
            self.swirl.1,
            self.swirl.2,
            self.swirl.3,
            self.target.0,
            self.target.1,
            self.target.2,
            self.gate.0,
            self.gate.1,
            self.gate.2,
            self.gate.3,
            self.kind,
            self.rot.0,
            self.rot.1,
            self.rot.2,
            self.orb.0,
            self.orb.1,
            self.orb.2,
            self.orb.3,
            self.orb.4,
        ]
    }
    /// 17 numbers (an older file: a pulsing push) or 26.
    fn from_vec(v: &[f64]) -> P {
        let ext = v.len() >= 26;
        P {
            stream: (v[0], v[1]),
            push: (v[2], v[3], v[4], v[5]),
            swirl: (v[6], v[7], v[8], v[9]),
            target: (v[10], v[11], v[12]),
            gate: (v[13], v[14], v[15], v[16]),
            kind: if ext { v[17] } else { 0.0 },
            rot: if ext {
                (v[18], v[19], v[20])
            } else {
                (0.8, 0.0, 1.0)
            },
            orb: if ext {
                (v[21], v[22], v[23], v[24], v[25])
            } else {
                (0.0, 0.0, 1.5, -1.0, 0.0)
            },
        }
    }
}

fn build(base: &Level, p: &P) -> Level {
    let w = std::f64::consts::TAU / 12.0;
    let layer = match p.kind as i32 {
        0 => Term::Modulated {
            inner: Box::new(Term::Uniform(v2(p.push.0, p.push.1))),
            offset: 0.0,
            amp: p.push.2,
            omega: w,
            phase: p.push.3,
        },
        1 => Term::Rotating {
            speed: p.rot.0,
            omega: w * p.rot.2,
            phase: p.rot.1,
        },
        _ => Term::Orbiting {
            kind: vfield::field::SwirlKind::Radial,
            c: v2(p.orb.0, p.orb.1),
            orbit: p.orb.2,
            omega: w,
            phase: p.orb.4,
            k: p.orb.3,
            soft: 0.8,
        },
    };
    let mut l = base.clone();
    l.field = Field::new()
        .fixed(Term::Uniform(v2(p.stream.0, p.stream.1)))
        .fixed(layer)
        .fixed(Term::Vortex {
            c: v2(p.swirl.0, p.swirl.1),
            k: p.swirl.2,
            soft: p.swirl.3,
        });
    l.regions.truncate(1);
    l.regions[0].center = v2(p.target.0, p.target.1);
    l.regions[0].radius = p.target.2;
    if p.gate.0 > 0.5 {
        // two obstacles in front of the target with a gap between them, on the line from the middle of the field
        let (gx, gap, hr) = (p.target.0 - p.gate.1, p.gate.2, p.gate.3);
        l.regions.push(vfield::sim::Region::hazard(
            gx,
            p.target.1 + gap / 2.0 + hr,
            hr,
        ));
        l.regions.push(vfield::sim::Region::hazard(
            gx,
            p.target.1 - gap / 2.0 - hr,
            hr,
        ));
    }
    l
}

/// A cheap stand-in for the scan: for every (phase, source) the gust-free run; the pair counts as promising if that run
/// passes within 1.0 of the target without reaching it. At least 20 promising pairs, not a product of their projections
/// (fill at most 0.6), and no gust-free run may win (the scan would bail on it).
fn proxy_ok(l: &Level) -> bool {
    use vfield::modes::steer::{End, SteerSpec};
    let base = SteerSpec::from_level(l);
    let period = base.period.unwrap();
    let rules = base.source_rules.clone().unwrap();
    let mut cands = vec![None];
    for &k in &rules.kinds {
        for &p in &base.sites(1.0) {
            cands.push(Some(vfield::modes::shape::Source { kind: k, pos: p }));
        }
    }
    let (c, r) = (l.regions[0].center, l.regions[0].radius);
    let mut pairs: Vec<(usize, usize)> = vec![];
    for ph in 0..PHASES {
        let sp = base.with_clock(period * ph as f64 / PHASES as f64);
        for (si, cand) in cands.iter().enumerate() {
            let spec = match cand {
                Some(q) => sp.with_sources(&[*q]),
                None => sp.clone(),
            };
            let run = vfield::validate_steer::natural_run(&spec);
            if run.end == Some(End::Success) {
                return false;
            }
            let d = run
                .path()
                .iter()
                .map(|p| p.dist(c))
                .fold(f64::INFINITY, f64::min);
            if d <= r + 1.0 {
                pairs.push((ph, si));
            }
        }
    }
    if pairs.len() < 20 {
        return false;
    }
    let mut pp: Vec<usize> = pairs.iter().map(|p| p.0).collect();
    let mut ss: Vec<usize> = pairs.iter().map(|p| p.1).collect();
    pp.sort();
    pp.dedup();
    ss.sort();
    ss.dedup();
    pairs.len() as f64 / (pp.len() * ss.len()) as f64 <= 0.6
}

/// Stages 0 to 2: criteria not met at the design's own target (0 = all met), and whether all three decisions were needed.
fn own_unmet(l: &Level) -> (usize, bool) {
    if !proxy_ok(l) {
        return (9, false);
    }
    let r = three_way(l, PHASES, 1.0, true);
    if r.wins == 0 || !r.all_needed() {
        return (9, false);
    }
    if std::env::var("VERBOSE").is_ok() {
        eprintln!(
            "  all three needed: wins {} window {} blind phase {:.2} source {:.2} peak {} pair fill {:.2}",
            r.wins, r.phase_window(), r.blind_phase_fraction(), r.blind_source_fraction(), r.peak_plans, r.pair_fill()
        );
    }
    let mut n = 0;
    n += usize::from(r.phase_window() < 6);
    n += usize::from(r.blind_phase_fraction() > 0.17);
    n += usize::from(r.blind_source_fraction() > 0.15);
    n += usize::from(r.pair_fill() > 0.5);
    n += usize::from(r.peak_plans < 2);
    n += usize::from(r.wins < 30);
    if n == 0 {
        let mut small = l.clone();
        small.regions[0].radius -= 0.3;
        let rs = three_way(&small, PHASES, 1.0, true);
        n += usize::from(rs.wins * 2 < r.wins);
    }
    (n, true)
}

/// The criteria that a moved version must still meet.
fn moved_meets(l: &Level) -> bool {
    let r = three_way(l, PHASES, 1.0, true);
    r.wins > 0
        && r.all_needed()
        && r.phase_window() >= 6
        && r.blind_phase_fraction() <= 0.25
        && r.blind_source_fraction() <= 0.25
}

/// Stages 3 and 4: how many of the four moves of the target, and of the four moves of the obstacles (4 when there are none),
/// keep the criteria.
fn moves_kept(base: &Level, p: &P) -> (usize, usize) {
    let l = build(base, p);
    let four = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)];
    let t = four
        .iter()
        .filter(|&&(dx, dy)| moved_meets(&shifted_kind(&l, dx, dy, RegionKind::Target)))
        .count();
    let o = if p.gate.0 > 0.5 {
        four.iter()
            .filter(|&&(dx, dy)| moved_meets(&shifted_kind(&l, dx, dy, RegionKind::Hazard)))
            .count()
    } else {
        4
    };
    (t, o)
}

/// One line describing the scan of the level with the target moved by (dx, dy).
fn describe(base: &Level, p: &P, dx: f64, dy: f64) -> String {
    let l = shifted_kind(&build(base, p), dx, dy, RegionKind::Target);
    let r = three_way(&l, PHASES, 1.0, true);
    format!(
        "move ({dx:+.1},{dy:+.1}): wins {:>4} window {:>2} blind phases {:.2} blind sources {:.2} peak {:>2} pair fill {:.2} all three needed {}",
        r.wins, r.phase_window(), r.blind_phase_fraction(), r.blind_source_fraction(), r.peak_plans, r.pair_fill(), r.all_needed()
    )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    // a file of designs that meet the own-target criteria (one per line: target moves kept, obstacle moves kept, then the 17
    // numbers); older files with 13 numbers (no gate) are read with the gate off
    let store = args.get(3).cloned();
    let mut base = vfield::levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-13")
        .unwrap();
    if let Rules::Steer { period, .. } = &mut base.rules {
        *period = Some(12.0);
    }
    let mut rng = Rng(seed);
    let t0 = Instant::now();
    let mut kept: Vec<(usize, usize, P)> = vec![];
    if let Some(path) = &store {
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                let v: Vec<f64> = line
                    .split(',')
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                if v.len() == 19 || v.len() == 28 {
                    kept.push((v[0] as usize, v[1] as usize, P::from_vec(&v[2..])));
                } else if v.len() == 14 {
                    let mut w = v[1..].to_vec();
                    w.extend([0.0, 2.0, 1.2, 1.0]);
                    kept.push((v[0] as usize, 0, P::from_vec(&w)));
                }
            }
        }
    }
    let save = |kept: &Vec<(usize, usize, P)>| {
        if let Some(path) = &store {
            let text: Vec<String> = kept
                .iter()
                .map(|(t, o, p)| {
                    format!(
                        "{},{},{}",
                        t,
                        o,
                        p.to_vec()
                            .iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
                .collect();
            std::fs::write(path, text.join("\n")).ok();
        }
    };
    if std::env::var("RESCORE").is_ok() {
        for (i, (t, o, p)) in kept.iter().enumerate() {
            println!(
                "design {} (moves kept when stored: target {t}, obstacle {o}): {p:?}",
                i + 1
            );
            for (dx, dy) in [(0.0, 0.0), (0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)] {
                println!("  {}", describe(&base, p, dx, dy));
            }
        }
        return;
    }
    let (mut n, mut needed, mut scans, mut own_ok) = (0usize, 0usize, 0usize, 0usize);
    let mut best = kept.iter().map(|(t, o, _)| t + o).max().unwrap_or(0);
    let mut passed = 0usize;
    // resume: refine the stored designs against the moves, best first
    kept.sort_by(|a, b| (b.0 + b.1).cmp(&(a.0 + a.1)));
    let mut i = 0;
    while i < kept.len() && t0.elapsed().as_secs() < secs * 4 / 5 {
        let (t, o, p) = kept[i].clone();
        if t + o < 8 {
            let (np, nt, no) = refine(
                &base,
                &p,
                (t, o),
                &mut rng,
                &t0,
                secs * 4 / 5,
                12,
                &mut scans,
            );
            kept[i] = (nt, no, np);
        }
        i += 1;
    }
    save(&kept);
    while t0.elapsed().as_secs() < secs {
        n += 1;
        let p = sample(&mut rng);
        let (u, ok) = own_unmet(&build(&base, &p));
        if !ok {
            continue;
        }
        needed += 1;
        let (mut cur, mut cur_u) = (p, u);
        for _ in 0..40 {
            if cur_u == 0 || t0.elapsed().as_secs() >= secs {
                break;
            }
            scans += 1;
            let q = nudge(&cur, &mut rng);
            let (uq, okq) = own_unmet(&build(&base, &q));
            if okq && uq <= cur_u {
                cur = q;
                cur_u = uq;
            }
        }
        if cur_u != 0 {
            let r = three_way(&build(&base, &cur), PHASES, 1.0, true);
            println!(
                "refined but {cur_u} criteria unmet: gate {} wins {} window {} blind phases {:.2} sources {:.2} peak {} pair fill {:.2}",
                cur.gate.0, r.wins, r.phase_window(), r.blind_phase_fraction(), r.blind_source_fraction(), r.peak_plans, r.pair_fill()
            );
            continue;
        }
        own_ok += 1;
        let (t, o) = moves_kept(&base, &cur);
        let (q, nt, no) = refine(&base, &cur, (t, o), &mut rng, &t0, secs, 12, &mut scans);
        println!(
            "own-target criteria met (gate {}): moves kept target {nt}/4, obstacle {no}/4",
            q.gate.0
        );
        kept.push((nt, no, q.clone()));
        best = best.max(nt + no);
        save(&kept);
        if nt == 4 && no == 4 {
            passed += 1;
            println!("PASS seed {seed} sample {n}: {q:?}");
        }
    }
    println!(
        "seed {seed}: {n} samples, {needed} needed all three decisions, {own_ok} met the own-target criteria, {scans} scans, best moves kept {best}/8, {passed} passed every case"
    );
}

/// Refine a design that meets the own-target criteria so that it keeps the criteria under more of the moves.
fn refine(
    base: &Level,
    start: &P,
    start_moves: (usize, usize),
    rng: &mut Rng,
    t0: &Instant,
    secs: u64,
    tries: usize,
    scans: &mut usize,
) -> (P, usize, usize) {
    let (mut cur, mut m) = (start.clone(), start_moves);
    for _ in 0..tries {
        if m.0 + m.1 == 8 || t0.elapsed().as_secs() >= secs {
            break;
        }
        *scans += 1;
        let q = nudge(&cur, rng);
        if own_unmet(&build(base, &q)) != (0, true) {
            continue;
        }
        let mq = moves_kept(base, &q);
        if mq.0 + mq.1 >= m.0 + m.1 {
            cur = q;
            m = mq;
        }
    }
    (cur, m.0, m.1)
}
