//! Search for a replacement of cmb-23 (Synchronize + dial) with the protocol as the filter (docs/07-combinations.md,
//! step 5). `cargo run --release --example search_cmb23 -- <seed> <seconds>`.
//!
//! cmb-23 fails one measure, the wrong-reader control: the anchor reader's score is finite only at the winning settings (at
//! the others one probe never arrives), so the reader run backwards does as well as the forward one. A design that passes
//! needs settings where both probes can arrive and the arrivals still miss each other. Same method as search_cmb10: stage 1
//! samples designs (two decimals, thirteen dial settings, the dial scaling two pulsing pushes and a sideways drift) and keeps
//! those that pass the ablation and have an interior band; stage 2 refines locally against the failures of the protocol and
//! of the second group of measures plus the distance of the number of winning settings from three; stage 3 requires the
//! ablation to hold with the target moved alone in four directions. A seed and a number of samples reproduce a run.
use std::time::Instant;
use vfield::field::{Field, Term};
use vfield::level::{Level, Rules, SyncCond};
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

#[derive(Clone, Debug)]
struct P {
    stream: (f64, f64),
    g: [(f64, f64, f64); 2], // x, y, phase of two pulsing local pushes (tunable)
    drift: (f64, f64),       // a tunable sideways drift
    target: (f64, f64, f64),
    a_y: f64,
    b_y: f64,
}

fn sample(rng: &mut Rng) -> P {
    P {
        stream: (rng.range(1.0, 1.6), rng.range(-0.3, 0.3)),
        g: [
            (
                rng.range(1.0, 3.0),
                rng.range(-1.5, 1.5),
                rng.range(0.0, 6.28),
            ),
            (
                rng.range(-3.5, -1.5),
                rng.range(-2.0, 2.0),
                rng.range(0.0, 6.28),
            ),
        ],
        drift: (rng.range(-0.6, 0.0), rng.range(0.0, 0.6)),
        target: (4.5, rng.range(-1.5, 1.5), rng.range(0.8, 1.0)),
        a_y: rng.range(-1.5, 0.0),
        b_y: rng.range(0.0, 1.5),
    }
}

fn jit(v: f64, rel: f64, u: f64) -> f64 {
    ((v + (u - 0.5) * 2.0 * rel * v.abs().max(0.2)) * 100.0).round() / 100.0
}

fn nudge(p: &P, rng: &mut Rng) -> P {
    let mut q = p.clone();
    for _ in 0..(2 + (rng.next() * 2.0) as usize) {
        let (which, u) = ((rng.next() * 12.0) as usize, rng.next());
        match which {
            0 => q.stream.0 = jit(q.stream.0, 0.08, u),
            1 => q.g[0].0 = jit(q.g[0].0, 0.1, u),
            2 => q.g[0].1 = jit(q.g[0].1, 0.15, u),
            3 => q.g[0].2 = jit(q.g[0].2, 0.1, u),
            4 => q.g[1].0 = jit(q.g[1].0, 0.1, u),
            5 => q.g[1].1 = jit(q.g[1].1, 0.15, u),
            6 => q.g[1].2 = jit(q.g[1].2, 0.1, u),
            7 => q.drift.0 = jit(q.drift.0, 0.2, u),
            8 => q.drift.1 = jit(q.drift.1, 0.2, u),
            9 => q.target.1 = jit(q.target.1, 0.1, u),
            10 => q.a_y = jit(q.a_y, 0.15, u),
            _ => q.b_y = jit(q.b_y, 0.15, u),
        }
    }
    q
}

fn build(base: &Level, p: &P) -> Level {
    let w = std::f64::consts::TAU / 12.0;
    let mg = |x: f64, y: f64, ph: f64| Term::Modulated {
        inner: Box::new(Term::Gauss {
            c: v2(x, y),
            k: 1.65,
            sigma: 0.8,
        }),
        offset: 0.0,
        amp: 1.0,
        omega: w,
        phase: ph + 4.0,
    };
    let dial13: Vec<f64> = vec![
        1.0, 0.0, 0.2, 0.4, 0.6, 0.8, 1.2, 1.4, 1.6, 1.8, 2.0, 2.2, 2.4,
    ];
    let mut l = base.clone();
    l.field = Field::new()
        .fixed(Term::Uniform(v2(p.stream.0, p.stream.1)))
        .tunable(mg(p.g[0].0, p.g[0].1, p.g[0].2))
        .tunable(mg(p.g[1].0, p.g[1].1, p.g[1].2))
        .tunable(Term::Uniform(v2(p.drift.0, p.drift.1)));
    l.regions[0].center = v2(p.target.0, p.target.1);
    l.regions[0].radius = p.target.2;
    l.rules = Rules::Synchronize {
        starts: vec![v2(-5.0, p.a_y), v2(-5.0, p.b_y)],
        goals: vec![0, 0],
        period: 12.0,
        max_delay: 12.0,
        conds: vec![SyncCond::meet(0, 1, 0, -0.6, 0.6)],
        sources: None,
        start_slots: None,
        dial: Some(dial13),
    };
    l
}

/// (the failures, the objective), or `None` if the ablation fails.
fn score(l: &Level) -> Option<(Vec<&'static str>, f64)> {
    let r = report_for(l, SITE_STEP);
    if !r.ablation_holds() {
        return None;
    }
    let mut f = protocol_of(l, &r).failures();
    f.extend(extra_measures(l, &r, false).failures());
    // a gradient for the wrong-reader control: some setting that does not win must have a finite anchor score at least as
    // bad (large) as every winning setting's, so that the reader run backwards picks a loser
    let win_max = (0..r.win_sets.len())
        .filter(|&i| !r.win_sets[i].is_empty())
        .map(|i| r.reader_scores[i])
        .fold(f64::MIN, f64::max);
    let lose_max = (0..r.win_sets.len())
        .filter(|&i| r.win_sets[i].is_empty() && r.reader_scores[i].is_finite())
        .map(|i| r.reader_scores[i])
        .fold(f64::MIN, f64::max);
    let wrong = if lose_max == f64::MIN {
        1.5
    } else {
        (win_max - lose_max + 0.15).max(0.0).min(1.5)
    };
    let obj = f.len() as f64 + 0.3 * (r.settings_with_wins as f64 - 3.0).abs() + wrong;
    Some((f, obj))
}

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
        .find(|l| l.id == "cmb-23")
        .unwrap();
    let mut rng = Rng(seed);
    let t0 = Instant::now();
    let (mut n, mut abl, mut inter, mut steps, mut passed) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut tally: std::collections::BTreeMap<&'static str, usize> = Default::default();
    while t0.elapsed().as_secs() < secs {
        n += 1;
        let p = sample(&mut rng);
        let Some((f, obj)) = score(&build(&base, &p)) else {
            continue;
        };
        abl += 1;
        if f.iter().any(|m| m.contains("touches an end")) {
            continue;
        }
        inter += 1;
        for m in &f {
            *tally.entry(m).or_default() += 1;
        }
        let (mut cur, mut cur_f, mut cur_obj) = (p, f, obj);
        for _ in 0..400 {
            if cur_f.is_empty() || t0.elapsed().as_secs() >= secs {
                break;
            }
            steps += 1;
            let q = nudge(&cur, &mut rng);
            let Some((fq, oq)) = score(&build(&base, &q)) else {
                continue;
            };
            if fq.iter().any(|m| m.contains("touches an end")) || oq > cur_obj {
                continue;
            }
            cur = q;
            cur_f = fq;
            cur_obj = oq;
        }
        if !cur_f.is_empty() {
            println!("stuck with {cur_f:?}");
            continue;
        }
        let mut ok = moved_ok(&build(&base, &cur));
        for _ in 0..60 {
            if ok == 8 || t0.elapsed().as_secs() >= secs {
                break;
            }
            steps += 1;
            let q = nudge(&cur, &mut rng);
            match score(&build(&base, &q)) {
                Some((fq, _)) if fq.is_empty() => {}
                _ => continue,
            }
            let okq = moved_ok(&build(&base, &q));
            if okq >= ok {
                cur = q;
                ok = okq;
            }
        }
        if ok == 8 {
            passed += 1;
            println!("PASS seed {seed} sample {n}: {cur:?}");
        } else {
            println!("protocol passed, moved geometry {ok}/8: {cur:?}");
        }
    }
    println!("interior-band survivors: failures of their first draw: {tally:?}");
    println!("seed {seed}: {n} samples, {abl} passed the ablation, {inter} with an interior band, {steps} refinement steps, {passed} passed everything");
}
