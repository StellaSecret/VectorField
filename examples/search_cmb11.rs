//! Search for a replacement of cmb-11 (Steer + Tempo) with the protocol as the filter (docs/07-combinations.md, step 5).
//! `cargo run --release --example search_cmb11 -- <seed> <seconds>`: samples a stream, a pulsing sideways push, a target
//! and the gust strength at two decimals; keeps a design only if the ablation holds, `ProtocolReport::failures()` is
//! empty and the ablation holds with the target moved by 0.3 in four directions. The old cmb-11 fails only
//! "informed scan less than 4x a random setting" (42% of the phases admit a win), so the filter mostly asks for a
//! smaller share of winning phases.
use std::time::Instant;
use vfield::field::{Field, Term};
use vfield::level::Rules;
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    let base = vfield::levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-11")
        .unwrap();
    let w = std::f64::consts::TAU / 12.0;
    let mut rng = Rng(seed);
    let t0 = Instant::now();
    let (mut n, mut abl, mut proto, mut full) = (0usize, 0usize, 0usize, 0usize);
    let mut tally: std::collections::BTreeMap<&'static str, usize> = Default::default();
    while t0.elapsed().as_secs() < secs {
        n += 1;
        let (sx, sy) = (rng.range(0.8, 2.0), rng.range(-0.3, 0.3));
        let (ux, uy) = (rng.range(-0.4, 0.4), rng.range(0.6, 1.6));
        let (amp, ph) = (rng.range(0.3, 1.0), rng.range(0.0, 12.0));
        let (tx, ty, tr) = (
            rng.range(3.5, 5.0),
            rng.range(-3.5, 3.5),
            rng.range(0.4, 0.8),
        );
        let gs = if rng.next() < 0.5 { 1.0 } else { 1.5 };
        let mut l = base.clone();
        l.field = Field::new()
            .fixed(Term::Uniform(v2(sx, sy)))
            .fixed(Term::Modulated {
                inner: Box::new(Term::Uniform(v2(ux, uy))),
                offset: 0.0,
                amp,
                omega: w,
                phase: w * ph,
            });
        l.regions[0].center = v2(tx, ty);
        l.regions[0].radius = tr;
        if let Rules::Steer { gust_strength, .. } = &mut l.rules {
            *gust_strength = gs;
        }
        let r = report_for(&l, SITE_STEP);
        if !r.ablation_holds() {
            continue;
        }
        abl += 1;
        let p = protocol_of(&l, &r);
        for f in p.failures() {
            *tally.entry(f).or_default() += 1;
        }
        if !p.failures().is_empty() {
            continue;
        }
        proto += 1;
        if robustness(&l, SITE_STEP).iter().all(|(_, ok)| *ok) {
            full += 1;
            println!("PASS seed {seed} sample {n}: stream ({sx},{sy}) push u({ux},{uy}) amp {amp} phase {ph} (x w) target ({tx},{ty}) r {tr} gust {gs}; blind {:.2} window {} fill {:.2} coupling {:.2}", p.blind_fraction, p.longest_window, p.fill_ratio, p.coupling);
        }
    }
    for (k, v) in &tally {
        println!("  failed {v:>4} times: {k}");
    }
    println!("seed {seed}: {n} samples, {abl} passed the ablation, {proto} also the protocol, {full} also the moved target (4/4)");
}
