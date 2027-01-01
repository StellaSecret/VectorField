//! Hill climb for `cmb-48` (Survey + Shape + Tempo) from the closest design of `search_cmb48_49 -- 48 7`: small changes,
//! kept when `validate_scout::pair_score` is no worse. Run: `cargo run --release --example refine_cmb48 -- <seed> <secs>`.
use std::f64::consts::TAU;
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{Level, Rules, ScoutAct};
use vfield::sim::{Rect, Region};
use vfield::validate_scout::{pair_score, PairScore, PAIR_CHECKS};

#[derive(Clone, Debug)]
struct D {
    uni: V2,
    vc: V2,
    vk: f64,
    vs: f64,
    rc: V2,
    rk: f64,
    rs: f64,
    wave: V2,
    phase: f64,
    target: V2,
    start: V2,
    k: f64,
    sigma: f64,
    pool: Vec<(SourceKind, V2)>,
    sites: Vec<(SourceKind, V2)>,
    phases: Vec<f64>,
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
        })
        .fixed(Term::Modulated {
            inner: Box::new(Term::Uniform(d.wave)),
            offset: 0.0,
            amp: 1.0,
            omega: TAU / 12.0,
            phase: d.phase,
        });
    l.regions = vec![Region::target(d.target.x, d.target.y, 0.75)];
    let Rules::Scout(r) = &mut l.rules else {
        unreachable!()
    };
    r.act = ScoutAct::Seq(vec![
        ScoutAct::Cancel {
            sites: d.sites.clone(),
            goal: 0,
        },
        ScoutAct::Phase {
            phases: d.phases.clone(),
            goal: 0,
        },
    ]);
    r.start = d.start;
    r.zone = Rect::new(-5.6, -3.0, -4.4, 3.0);
    r.pool = d.pool.clone();
    r.k = d.k;
    r.sigma = d.sigma;
    l
}

/// SplitMix64.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn range(&mut self, a: f64) -> f64 {
        (((self.next() % 2001) as f64 / 1000.0 - 1.0) * a * 100.0).round() / 100.0
    }
}

fn change(d: &D, r: &mut Rng) -> D {
    let mut n = d.clone();
    let shift = |p: &mut V2, r: &mut Rng| *p = *p + v2(r.range(0.25), r.range(0.25));
    for _ in 0..1 + r.below(3) {
        match r.below(12) {
            0 => shift(&mut n.target, r),
            1 => {
                let i = r.below(n.pool.len());
                shift(&mut n.pool[i].1, r)
            }
            2 => {
                let i = r.below(n.sites.len());
                shift(&mut n.sites[i].1, r)
            }
            3 => {
                let i = r.below(n.phases.len());
                n.phases[i] = (n.phases[i] + r.range(1.5)).rem_euclid(12.0)
            }
            4 => n.start.y += r.range(0.3),
            5 => shift(&mut n.vc, r),
            6 => shift(&mut n.rc, r),
            7 => n.k = (n.k + r.range(0.25)).clamp(1.2, 2.8),
            8 => n.sigma = (n.sigma + r.range(0.1)).clamp(0.65, 1.1),
            9 => n.rk += r.range(0.25),
            10 => shift(&mut n.wave, r),
            _ => n.phase += r.range(0.4),
        }
    }
    n
}

fn better(a: &PairScore, b: &PairScore) -> bool {
    (a.built, a.passed, a.closeness) >= (b.built, b.passed, b.closeness)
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
    let mut best = D {
        uni: v2(1.0800, 0.0900),
        vc: v2(0.4200, -2.1600),
        vk: -0.74,
        vs: 0.84,
        rc: v2(3.3500, 1.3700),
        rk: -1.0,
        rs: 0.98,
        wave: v2(-0.0400, 0.4100),
        phase: 0.75,
        target: v2(4.4200, -0.6000),
        start: v2(-5.0000, -0.3300),
        k: 2.1,
        sigma: 0.8,
        pool: vec![
            (SourceKind::Attractor, v2(0.8000, 0.7400)),
            (SourceKind::Attractor, v2(-1.9000, 1.3900)),
            (SourceKind::Repeller, v2(-0.8500, -1.0000)),
        ],
        sites: vec![
            (SourceKind::Repeller, v2(2.0700, 1.4900)),
            (SourceKind::Repeller, v2(-1.7700, 1.0600)),
            (SourceKind::Repeller, v2(-2.7700, -0.4400)),
        ],
        phases: vec![7.5, 11.83, 4.5, 6.0],
    };
    let mut top = pair_score(&build(&template, &best));
    println!(
        "start {} of {PAIR_CHECKS} (built {})",
        top.passed, top.built
    );
    let mut r = Rng(seed);
    let began = Instant::now();
    let (mut tried, mut since) = (0, 0);
    while began.elapsed().as_secs() < secs && top.passed < PAIR_CHECKS {
        // when stuck, take bigger steps
        let mut d = change(&best, &mut r);
        for _ in 0..since / 60 {
            d = change(&d, &mut r);
        }
        tried += 1;
        since += 1;
        let s = pair_score(&build(&template, &d));
        if better(&s, &top) {
            if s.passed > top.passed {
                println!("{} of {PAIR_CHECKS} after {tried}: {d:?}", s.passed);
                since = 0;
            }
            (top, best) = (s, d);
        }
    }
    println!(
        "end {} of {PAIR_CHECKS}, {tried} tried, failing {:?}: {best:?}",
        top.passed, top.failed
    );
}
