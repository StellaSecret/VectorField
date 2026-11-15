//! Choose the forecast sets of cmb-26 (Experiment + Predict) by selection (docs/07-combinations.md, step 5).
//! `cargo run --release --example search_cmb26 -- <seed> <seconds> <guard>` (the guard is the half-width of the refused zone around each forecast intensity): draw triples of forecast intensities (two decimals)
//! whose runs end in a clear exit or at the edge and stay so within 0.1; keep a triple only if, on its own, a player who
//! reads each forecast off the nearest test fails, a player who fits the leaving angle against intensity passes with
//! tests spread evenly and with them shifted by 0.15, and the same player fails with all tests in the lowest fifth of the
//! range. A fixed generator: a seed and the number of draws reproduce a run.
use std::time::Instant;
use vfield::level::{Challenge, Level, Rules};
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

fn with_pool(base: &Level, pool: Vec<Vec<f64>>, guard: f64) -> Level {
    let mut l = base.clone();
    if let Rules::Experiment { challenge, .. } = &mut l.rules {
        *challenge = Challenge::Forecast {
            clock: None,
            budget: 4,
            guard,
            pool,
        };
    }
    l
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    let base = vfield::levels::experiment_levels()
        .into_iter()
        .find(|l| l.id == "exp-4")
        .unwrap();
    let guard: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0.6);
    let mut rng = Rng(seed);
    let t0 = Instant::now();
    let (mut n, mut stable, mut kept) = (0usize, 0usize, 0usize);
    while t0.elapsed().as_secs() < secs {
        n += 1;
        let mut set = vec![
            rng.range(0.3, 7.7),
            rng.range(0.3, 7.7),
            rng.range(0.3, 7.7),
        ];
        set.sort_by(|a, b| a.total_cmp(b));
        if set.windows(2).any(|w| w[1] - w[0] < 2.0 * guard + 0.2) {
            continue;
        }
        let l = with_pool(&base, vec![set.clone()], guard);
        // stable: the exit does not change within 0.1 of any forecast intensity, and no run times out
        let ok = set.iter().all(|&t| {
            [-0.1, 0.0, 0.1].iter().all(|d| {
                let o = vfield::modes::experiment::probe(&l, t + d).outcome;
                matches!(
                    o,
                    vfield::sim::Outcome::Reached(_) | vfield::sim::Outcome::Boundary
                )
            })
        });
        if !ok {
            continue;
        }
        stable += 1;
        let r = forecast_report(&l);
        if r.nearest == 0.0
            && r.rule_spread == 1.0
            && r.rule_shifted == 1.0
            && r.rule_clustered == 0.0
            && r.adjacent == 0.0
            && r.rule_jitter >= 0.8
        {
            kept += 1;
            println!(
                "KEEP {set:?}  jittered-tests rule share {:.2}",
                r.rule_jitter
            );
        }
    }
    println!("seed {seed}: {n} draws, {stable} stable, {kept} kept");
}
