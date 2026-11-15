//! Hill climb from a near miss of `search_cmb48_49` for `cmb-49`: small changes to positions, field and strengths, kept
//! when at least as many of the fixed checks pass. Run: `cargo run --release --example refine_cmb49 -- <seed> <seconds>`.
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{GustDirs, Level, Rules, ScoutAct};
use vfield::modes::scout::ScoutSpec;
use vfield::sim::Region;
use vfield::validate_scout::report;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        let t = (self.next() % 100_000) as f64 / 100_000.0;
        ((a + (b - a) * t) * 100.0).round() / 100.0
    }
}

#[derive(Clone, Debug)]
struct D {
    uni: V2,
    vc: V2,
    vk: f64,
    vs: f64,
    rc: V2,
    rk: f64,
    rs: f64,
    target: V2,
    k: f64,
    sigma: f64,
    pool: Vec<(SourceKind, V2)>,
    starts: Vec<V2>,
    plans: Vec<Vec<Option<usize>>>,
}

fn build(t: &Level, d: &D) -> Level {
    let mut l = t.clone();
    l.field = Field::new()
        .fixed(Term::Uniform(d.uni))
        .fixed(Term::Vortex {
            c: d.vc,
            k: d.vk,
            soft: d.vs,
        })
        .fixed(Term::Radial {
            c: d.rc,
            k: d.rk,
            soft: d.rs,
        });
    l.regions = vec![Region::target(d.target.x, d.target.y, 0.75)];
    let Rules::Scout(r) = &mut l.rules else {
        unreachable!()
    };
    r.act = ScoutAct::Seq(vec![
        ScoutAct::Release {
            starts: d.starts.clone(),
            goal: 0,
        },
        ScoutAct::Plan {
            plans: d.plans.clone(),
            goal: 0,
            dirs: GustDirs::Eight,
            strength: 1.4,
            beat_time: 1.0,
        },
    ]);
    r.start = d.starts[0];
    r.pool = d.pool.clone();
    r.k = d.k;
    r.sigma = d.sigma;
    l
}

fn passes(level: &Level) -> Option<f64> {
    let m = report(level);
    (m.distinct
        && m.reader_right == 3
        && m.visible_right == 0
        && m.best_fixed == 1
        && m.tolerance >= 0.9
        && m.neutral_wins == [Some(0), Some(0)])
    .then_some(m.tolerance)
}

/// Each source has exactly one winning pair of the 16.
fn single(level: &Level) -> bool {
    let s = ScoutSpec::from_level(level);
    (0..3).all(|e| s.winners(e).len() == 1)
}

/// 0 if the level as built fails; otherwise 1 plus the number of the eight nudged copies that pass.
fn score(level: &Level) -> usize {
    if !single(level) || passes(level).is_none() {
        return 0;
    }
    let mut n = 1;
    for (x, y) in [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.15), (0.0, -0.15)] {
        let mut target = level.clone();
        target.regions[0].center = target.regions[0].center + v2(x, y);
        let mut sources = level.clone();
        if let Rules::Scout(r) = &mut sources.rules {
            for q in &mut r.pool {
                q.1 = q.1 + v2(x, y);
            }
        }
        n += usize::from(passes(&target).is_some()) + usize::from(passes(&sources).is_some());
    }
    // the repository's own measure: the target moved by `MOVE` (0.3), as in COMBO_VALIDATION.md
    n + vfield::validate_scout::robustness(level)
        .iter()
        .filter(|(_, ok)| *ok)
        .count()
}

fn change(d: &D, r: &mut Rng) -> D {
    let mut n = d.clone();
    let shift = |p: &mut V2, r: &mut Rng| *p = *p + v2(r.range(-0.15, 0.15), r.range(-0.15, 0.15));
    for _ in 0..1 + r.below(3) {
        match r.below(8) {
            0 => shift(&mut n.target, r),
            1 => {
                let i = r.below(3);
                shift(&mut n.pool[i].1, r)
            }
            2 => {
                let i = r.below(4);
                n.starts[i].y += r.range(-0.25, 0.25)
            }
            3 => shift(&mut n.vc, r),
            4 => shift(&mut n.rc, r),
            5 => n.k = (n.k + r.range(-0.2, 0.2)).clamp(1.2, 2.6),
            6 => n.sigma = (n.sigma + r.range(-0.08, 0.08)).clamp(0.65, 1.0),
            _ => n.rk += r.range(-0.2, 0.2),
        }
    }
    n
}

fn main() {
    let a: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|s| s.parse().ok())
        .collect();
    let (seed, secs) = (
        a.first().copied().unwrap_or(1),
        a.get(1).copied().unwrap_or(200),
    );
    let template = vfield::levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-47")
        .expect("cmb-47");
    // start from the level as it is in the game
    let now = vfield::levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-49")
        .expect("cmb-49");
    let Rules::Scout(rules) = &now.rules else {
        unreachable!()
    };
    let ScoutAct::Seq(acts) = &rules.act else {
        unreachable!()
    };
    let (ScoutAct::Release { starts, .. }, ScoutAct::Plan { plans, .. }) = (&acts[0], &acts[1])
    else {
        unreachable!()
    };
    let terms: Vec<&Term> = now.field.layers.iter().map(|l| &l.term).collect();
    let (
        &Term::Uniform(uni),
        &Term::Vortex {
            c: vc,
            k: vk,
            soft: vs,
        },
        &Term::Radial {
            c: rc,
            k: rk,
            soft: rs,
        },
    ) = (terms[0], terms[1], terms[2])
    else {
        unreachable!()
    };
    let mut best = D {
        uni,
        vc,
        vk,
        vs,
        rc,
        rk,
        rs,
        target: now.regions[0].center,
        k: rules.k,
        sigma: rules.sigma,
        pool: rules.pool.clone(),
        starts: starts.clone(),
        plans: plans.clone(),
    };
    let mut top = score(&build(&template, &best));
    println!("start {top} of 13");
    let mut r = Rng(seed);
    let began = Instant::now();
    let mut tried = 0;
    while began.elapsed().as_secs() < secs && top < 13 {
        let d = change(&best, &mut r);
        tried += 1;
        let s = score(&build(&template, &d));
        if s > 0 && s >= top {
            if s > top {
                println!("{s} of 13 after {tried}: {d:?}");
            }
            (top, best) = (s, d);
        }
    }
    println!("end {top} of 13, {tried} tried: {best:?}");
}
