//! Search for a replacement of cmb-24 (Tempo + dial) with the protocol as the filter (docs/07-combinations.md, step 5).
//! `cargo run --release --example search_cmb24 -- <seed> <seconds>`.
//!
//! Selection in two stages. Stage 1 samples designs (parameters at two decimals) with the thirteen-setting dial and keeps
//! the ones that pass the ablation and have an interior winning band (every earlier search died on the band touching an
//! end of the dial). Stage 2 refines each of them locally: it perturbs the parameters by a few percent, keeps a change
//! that does not increase the number of protocol failures, and stops at a design that passes `ProtocolReport::failures()`
//! and the second group of measures and keeps the ablation with the target and then the obstacle moved alone by 0.3 in four
//! directions each. A design printed as PASS has passed all of it.
//! The generator is a fixed linear congruential one: a seed and the number of samples reproduce a run.
use std::time::Instant;
use vfield::field::{Field, Term};
use vfield::level::{Level, Rules};
use vfield::v2;
use vfield::validate_combo::*;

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

/// Every number of a design, at two decimals. `layer` selects the second tunable layer.
#[derive(Clone, Debug)]
struct P {
    stream: (f64, f64),
    push1: (f64, f64, f64, f64), // ux, uy, amp, phase
    layer: u8,                   // 0: second pulse, 1: vortex, 2: radial kick beside the start
    push2: (f64, f64, f64, f64), // ux, uy, amp, phase  (or: cx, cy, k, soft for layers 1 and 2)
    target: (f64, f64, f64),
    hazard: Option<(f64, f64, f64)>,
}

fn sample(rng: &mut Rng) -> P {
    // every interior band found so far came from the radial kick beside the start (layer 2), so it gets most samples
    let layer = if rng.next() < 0.2 {
        0
    } else if rng.next() < 0.3 {
        1
    } else {
        2
    };
    let push2 = match layer {
        0 => (
            rng.range(-0.8, 0.8),
            rng.range(-1.0, 1.0),
            rng.range(0.4, 1.2),
            rng.range(0.0, 6.28),
        ),
        1 => (
            rng.range(-1.0, 3.0),
            rng.range(-3.0, 3.0),
            rng.range(-3.0, 3.0),
            rng.range(0.5, 1.5),
        ),
        _ => (
            -4.5 + rng.range(-1.0, 1.5),
            rng.range(-2.5, 2.5),
            rng.range(-2.0, 2.0),
            rng.range(0.4, 1.0),
        ),
    };
    let target = (
        rng.range(3.5, 5.0),
        rng.range(-3.0, 3.0),
        rng.range(0.6, 1.0),
    );
    let hazard = if rng.next() < 0.5 {
        Some((
            target.0 + rng.range(-1.5, 1.5),
            target.1 + rng.range(-2.5, 2.5),
            rng.range(0.4, 0.9),
        ))
    } else {
        None
    };
    P {
        stream: (rng.range(1.5, 3.0), rng.range(-0.2, 0.2)),
        push1: (
            rng.range(-0.3, 0.3),
            rng.range(0.3, 1.0),
            rng.range(0.4, 1.2),
            rng.range(0.0, 6.28),
        ),
        layer,
        push2,
        target,
        hazard,
    }
}

fn jit(v: f64, rel: f64, u: f64) -> f64 {
    ((v + (u - 0.5) * 2.0 * rel * v.abs().max(0.2)) * 100.0).round() / 100.0
}

fn nudge(p: &P, rng: &mut Rng) -> P {
    let mut q = p.clone();
    // change two or three numbers at a time
    for _ in 0..(2 + (rng.next() * 2.0) as usize) {
        let (which, u) = ((rng.next() * 12.0) as usize, rng.next());
        match which {
            0 => q.stream.0 = jit(q.stream.0, 0.08, u),
            1 => q.push1.0 = jit(q.push1.0, 0.15, u),
            2 => q.push1.1 = jit(q.push1.1, 0.15, u),
            3 => q.push1.2 = jit(q.push1.2, 0.15, u),
            4 => q.push1.3 = jit(q.push1.3, 0.1, u),
            5 => q.push2.0 = jit(q.push2.0, 0.15, u),
            6 => q.push2.1 = jit(q.push2.1, 0.15, u),
            7 => q.push2.2 = jit(q.push2.2, 0.15, u),
            8 => q.push2.3 = jit(q.push2.3, 0.1, u),
            9 => q.target.1 = jit(q.target.1, 0.1, u),
            10 => q.target.2 = jit(q.target.2, 0.1, u).clamp(0.5, 1.1),
            _ => {
                if let Some(h) = &mut q.hazard {
                    h.0 = jit(h.0, 0.1, u);
                    h.1 = jit(h.1, 0.1, rng.next());
                }
            }
        }
    }
    q
}

fn build(base: &Level, p: &P) -> Level {
    let w = std::f64::consts::TAU / 12.0;
    let dial13: Vec<f64> = std::iter::once(1.0)
        .chain(
            (0..13)
                .map(|i| i as f64 * 0.2)
                .filter(|v| (v - 1.0).abs() > 1e-9),
        )
        .collect();
    let pulse = |u: (f64, f64, f64, f64)| Term::Modulated {
        inner: Box::new(Term::Uniform(v2(u.0, u.1))),
        offset: 0.0,
        amp: u.2,
        omega: w,
        phase: u.3,
    };
    let second = match p.layer {
        0 => pulse(p.push2),
        1 => Term::Vortex {
            c: v2(p.push2.0, p.push2.1),
            k: p.push2.2,
            soft: p.push2.3,
        },
        _ => Term::Radial {
            c: v2(p.push2.0, p.push2.1),
            k: p.push2.2,
            soft: p.push2.3,
        },
    };
    let mut l = base.clone();
    l.field = Field::new()
        .fixed(Term::Uniform(v2(p.stream.0, p.stream.1)))
        .tunable(pulse(p.push1))
        .tunable(second);
    l.regions[0].center = v2(p.target.0, p.target.1);
    l.regions[0].radius = p.target.2;
    l.regions.truncate(1);
    if let Some(h) = p.hazard {
        l.regions.push(vfield::sim::Region::hazard(h.0, h.1, h.2));
    }
    if let Rules::Tempo { dial, .. } = &mut l.rules {
        *dial = Some(dial13);
    }
    l
}

/// The protocol failures and the failures of the second group of measures that need no re-simulation (tolerance,
/// wrong reader, ten blind launches), or `None` if the ablation fails.
fn score(l: &Level) -> Option<(Vec<&'static str>, f64)> {
    let r = report_for(l, SITE_STEP);
    if !r.ablation_holds() {
        return None;
    }
    let mut f = protocol_of(l, &r).failures();
    let e = extra_measures(l, &r, false);
    f.extend(e.failures());
    // the objective of the refinement: the failures, plus how far the tolerance and the number of winning settings
    // (ideally 3 of 13: a window of three and informed at least four times blind) are from what they should be
    // with a window of three, tolerance can only reach 80% if the reader's best setting is the middle one of the window and
    // clearly (0.1) better than the other two: reward that margin
    let mut win_idx: Vec<usize> = (0..r.win_sets.len())
        .filter(|&i| !r.win_sets[i].is_empty())
        .collect();
    win_idx.sort_by(|&a, &b| r.setting_values[a].total_cmp(&r.setting_values[b]));
    let mut centre = 0.0;
    if win_idx.len() == 3 && r.reader_scores.len() == r.win_sets.len() {
        let m = r.reader_scores[win_idx[1]];
        let other = r.reader_scores[win_idx[0]].min(r.reader_scores[win_idx[2]]);
        centre = (0.12 - (other - m)).max(0.0) * 4.0;
    }
    let obj = centre
        + f.len() as f64
        + (1.0 - e.tolerance.unwrap_or(1.0))
        + 0.3 * (r.settings_with_wins as f64 - 3.0).abs();
    Some((f, obj))
}

/// How many of the eight moves (the target alone in four directions, the obstacle alone in four, or four when there is
/// no obstacle) keep the ablation.
fn moved_ok(l: &Level) -> usize {
    use vfield::sim::RegionKind::{Hazard, Target};
    moved_kind(l, SITE_STEP, Target).unwrap_or(4) + moved_kind(l, SITE_STEP, Hazard).unwrap_or(4)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    let base = vfield::levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-24")
        .unwrap();
    let mut rng = Rng(seed);
    let t0 = Instant::now();
    let (mut n, mut abl, mut inter, mut refined, mut steps, mut passed) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut best_left = usize::MAX;
    // `-- <seed> <seconds> known` starts from the design of seed 9 (the first that passed the protocol and the moved
    // target, but not the tolerance of the reader) and refines it first
    let mut starts: Vec<P> = vec![];
    if args.get(3).map(|s| s.as_str()) == Some("known") {
        starts.push(P {
            stream: (1.82, 0.18),
            push1: (-0.18, 0.41, 1.1, 3.7),
            layer: 2,
            push2: (-3.15, 1.5, -1.56, 0.78),
            target: (4.26, -0.47, 0.76),
            hazard: None,
        });
    }
    while t0.elapsed().as_secs() < secs {
        n += 1;
        let p = starts.pop().unwrap_or_else(|| sample(&mut rng));
        let l = build(&base, &p);
        let Some((f, tol)) = score(&l) else { continue };
        abl += 1;
        if f.iter().any(|m| m.contains("touches an end")) {
            continue;
        }
        inter += 1;
        // stage 2: local refinement
        let (mut cur, mut cur_f, mut cur_obj) = (p, f, tol);
        refined += 1;
        for _ in 0..900 {
            if t0.elapsed().as_secs() >= secs {
                break;
            }
            steps += 1;
            let q = nudge(&cur, &mut rng);
            let lq = build(&base, &q);
            let Some((fq, tq)) = score(&lq) else { continue };
            // fewer failures, or as few and a tolerance that is no worse (the tolerance is the one measure that is stuck)
            if fq.iter().any(|m| m.contains("touches an end")) || tq > cur_obj {
                continue;
            }
            cur = q;
            cur_f = fq;
            cur_obj = tq;
            if cur_f.is_empty() {
                break;
            }
        }
        if !cur_f.is_empty() {
            println!("stuck with {:?}: {cur:?}", cur_f);
        }
        best_left = best_left.min(cur_f.len());
        if !cur_f.is_empty() {
            continue;
        }
        // stage 3: the protocol passes; refine until the ablation also holds with the target, and the obstacle, moved alone in all four directions
        let ok_moves = |p: &P| moved_ok(&build(&base, p));
        let mut cur_ok = ok_moves(&cur);
        for _ in 0..80 {
            if cur_ok == 8 || t0.elapsed().as_secs() >= secs {
                break;
            }
            steps += 1;
            let q = nudge(&cur, &mut rng);
            let lq = build(&base, &q);
            match score(&lq) {
                Some((fq, _)) if fq.is_empty() => {}
                _ => continue,
            }
            let okq = ok_moves(&q);
            if okq >= cur_ok {
                cur = q;
                cur_ok = okq;
            }
        }
        if cur_ok == 8 {
            passed += 1;
            println!("PASS seed {seed} sample {n}: {cur:?}");
        } else {
            println!("protocol passed, moved geometry {cur_ok}/8 after refinement: {cur:?}");
        }
    }
    let left = if best_left == usize::MAX {
        "n/a".to_string()
    } else {
        best_left.to_string()
    };
    println!("seed {seed}: {n} samples, {abl} passed the ablation, {inter} with an interior band, {refined} refined ({steps} steps), {passed} passed everything; fewest protocol failures left after refinement: {left}");
}
