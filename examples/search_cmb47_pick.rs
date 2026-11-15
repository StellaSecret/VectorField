//! Runs the repository's scout measures on the designs printed by `search_cmb45_47 47 1 120`, which does not run
//! them. Run: `cargo run --release --example search_cmb47_pick`.
use std::f64::consts::TAU;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{Rules, ScoutAct};
use vfield::modes::scout::ScoutSpec;
use vfield::sim::Region;

struct Cand {
    id: u32,
    field: Field,
    a: V2,
    b: V2,
    target: V2,
    radius: f64,
    counter: SourceKind,
    k: f64,
    sigma: f64,
    pool: Vec<(SourceKind, V2)>,
    spots: Vec<V2>,
    offsets: Vec<f64>,
}

fn candidates() -> Vec<Cand> {
    vec![
        Cand {
            id: 122,
            field: Field::new()
                .fixed(Term::Uniform(v2(0.77, -0.05)))
                .fixed(Term::Radial {
                    c: v2(4.05, -1.14),
                    k: -1.29,
                    soft: 1.07,
                })
                .fixed(Term::Modulated {
                    inner: Box::new(Term::Uniform(v2(0.02, -0.23))),
                    offset: 0.0,
                    amp: 1.0,
                    omega: TAU / 12.0,
                    phase: 5.15,
                })
                .fixed(Term::Vortex {
                    c: v2(-0.84, -1.57),
                    k: -0.99,
                    soft: 1.31,
                }),
            a: v2(-5.0, -0.95),
            b: v2(-5.0, 1.42),
            target: v2(4.05, -1.14),
            radius: 0.8,
            counter: SourceKind::SwirlCw,
            k: 2.12,
            sigma: 0.89,
            pool: vec![
                (SourceKind::Repeller, v2(-0.19, -1.82)),
                (SourceKind::SwirlCw, v2(-1.38, 0.49)),
                (SourceKind::Repeller, v2(0.75, 0.67)),
            ],
            spots: vec![v2(-1.01, -1.86), v2(-2.87, 1.71), v2(-1.73, 0.95)],
            offsets: vec![-4.0, -1.5, 2.5, 3.5],
        },
        Cand {
            id: 234,
            field: Field::new()
                .fixed(Term::Uniform(v2(0.83, -0.07)))
                .fixed(Term::Radial {
                    c: v2(3.47, 0.46),
                    k: -3.92,
                    soft: 1.06,
                })
                .fixed(Term::Modulated {
                    inner: Box::new(Term::Uniform(v2(-0.04, -0.11))),
                    offset: 0.0,
                    amp: 1.0,
                    omega: TAU / 12.0,
                    phase: 1.08,
                })
                .fixed(Term::Vortex {
                    c: v2(1.39, 0.81),
                    k: -1.32,
                    soft: 1.4,
                }),
            a: v2(-5.0, -1.04),
            b: v2(-5.0, 1.74),
            target: v2(3.47, 0.46),
            radius: 0.82,
            counter: SourceKind::Repeller,
            k: 2.14,
            sigma: 0.77,
            pool: vec![
                (SourceKind::Attractor, v2(-2.66, 2.25)),
                (SourceKind::Attractor, v2(-2.51, -1.21)),
                (SourceKind::SwirlCcw, v2(0.27, 0.17)),
            ],
            spots: vec![v2(-0.45, -1.35), v2(0.06, 0.33), v2(-1.44, -0.98)],
            offsets: vec![-4.0, -0.5, 1.5, 2.5],
        },
        Cand {
            id: 274,
            field: Field::new()
                .fixed(Term::Uniform(v2(0.85, -0.05)))
                .fixed(Term::Radial {
                    c: v2(4.52, 0.22),
                    k: -2.65,
                    soft: 0.82,
                })
                .fixed(Term::Modulated {
                    inner: Box::new(Term::Uniform(v2(0.18, -0.05))),
                    offset: 0.0,
                    amp: 1.0,
                    omega: TAU / 12.0,
                    phase: 5.3,
                })
                .fixed(Term::Vortex {
                    c: v2(1.77, -0.66),
                    k: 1.22,
                    soft: 1.09,
                }),
            a: v2(-5.0, -1.12),
            b: v2(-5.0, 1.65),
            target: v2(4.52, 0.22),
            radius: 0.65,
            counter: SourceKind::SwirlCw,
            k: 1.67,
            sigma: 0.89,
            pool: vec![
                (SourceKind::Attractor, v2(-0.66, 0.61)),
                (SourceKind::SwirlCw, v2(0.72, -0.94)),
                (SourceKind::Attractor, v2(-1.14, -2.18)),
            ],
            spots: vec![v2(-2.77, -1.45), v2(1.15, -0.25), v2(2.02, 1.27)],
            offsets: vec![-4.0, -2.5, -1.5, 2.0],
        },
        Cand {
            id: 319,
            field: Field::new()
                .fixed(Term::Uniform(v2(0.77, 0.01)))
                .fixed(Term::Radial {
                    c: v2(4.04, 1.16),
                    k: -3.33,
                    soft: 0.9,
                })
                .fixed(Term::Modulated {
                    inner: Box::new(Term::Uniform(v2(0.08, -0.04))),
                    offset: 0.0,
                    amp: 1.0,
                    omega: TAU / 12.0,
                    phase: 4.68,
                })
                .fixed(Term::Vortex {
                    c: v2(0.09, -0.54),
                    k: 0.94,
                    soft: 1.06,
                }),
            a: v2(-5.0, -1.09),
            b: v2(-5.0, 1.59),
            target: v2(4.04, 1.16),
            radius: 0.69,
            counter: SourceKind::SwirlCw,
            k: 1.5,
            sigma: 0.76,
            pool: vec![
                (SourceKind::SwirlCcw, v2(-2.83, -0.25)),
                (SourceKind::Repeller, v2(1.49, 0.23)),
                (SourceKind::SwirlCw, v2(-0.79, 0.9)),
            ],
            spots: vec![v2(-1.16, 2.09), v2(-0.79, -2.2), v2(-2.91, 0.16)],
            offsets: vec![-4.0, -1.5, 2.0, 3.0],
        },
    ]
}

fn main() {
    let template = vfield::levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-38")
        .expect("cmb-38");
    for c in candidates() {
        let mut level = template.clone();
        level.field = c.field;
        level.regions = vec![Region::target(c.target.x, c.target.y, c.radius)];
        let Rules::Scout(r) = &mut level.rules else {
            unreachable!()
        };
        r.act = ScoutAct::Meet {
            a_start: c.a,
            starts: vec![],
            offsets: c.offsets,
            band: 0.6,
            goal: 0,
            sites: c.spots.iter().map(|&p| (c.counter, p)).collect(),
        };
        r.start = c.b;
        r.zone = vfield::sim::Rect::new(-5.6, -3.0, -4.4, 3.0);
        r.pool = c.pool;
        r.k = c.k;
        r.sigma = c.sigma;
        let spec = ScoutSpec::from_level(&level);
        let cells: Vec<Vec<Vec<usize>>> = (0..3)
            .map(|e| spec.winners(e).iter().map(|&o| spec.decode(o)).collect())
            .collect();
        let m = vfield::validate_scout::report(&level);
        println!(
            "field {}: winners {cells:?} distinct {} reader {} visible {} best_fixed {} tolerance {:.3} solvable {}",
            c.id, m.distinct, m.reader_right, m.visible_right, m.best_fixed, m.tolerance,
            vfield::validate::solvable(&level) && vfield::validate::oracle_win(&level)
        );
    }
}
