//! Forecast sets for `cmb-46`. Takes each field printed by `search_cmb45_47 46 1 120`, measures every triple of launch
//! times at least 2 s apart with the bars in `validate_combo::PhaseSet`, and prints how many pass and a spread choice
//! of six (no two sets share a forecast time). Run: `cargo run --release --example search_cmb46_sets`.
use std::f64::consts::TAU;
use vfield::field::{v2, Field, SwirlKind, Term};
use vfield::sim::Region;
use vfield::validate_combo::PhaseTable;

fn uni(x: f64, y: f64) -> Term {
    Term::Uniform(v2(x, y))
}
fn vortex(x: f64, y: f64, k: f64, soft: f64) -> Term {
    Term::Vortex {
        c: v2(x, y),
        k,
        soft,
    }
}
fn pulse(inner: Term, phase: f64) -> Term {
    Term::Modulated {
        inner: Box::new(inner),
        offset: 0.0,
        amp: 1.0,
        omega: TAU / 12.0,
        phase,
    }
}

fn main() {
    let _ = SwirlKind::Vortex;
    let candidates: [(u32, Vec<Term>, f64, f64); 5] = [
        (
            19,
            vec![
                uni(0.94, -0.12),
                pulse(uni(-0.04, -0.49), 2.53),
                vortex(0.97, 2.8, 0.55, 1.39),
            ],
            0.77,
            -1.4,
        ),
        (
            20,
            vec![
                uni(1.1, 0.0),
                pulse(uni(0.16, -0.48), 0.73),
                vortex(-2.3, 2.85, -0.46, 0.83),
            ],
            -0.99,
            -1.6,
        ),
        (
            22,
            vec![
                uni(1.26, -0.09),
                pulse(vortex(0.6, 0.03, 1.32, 1.12), 2.68),
                vortex(-2.14, 0.03, 0.69, 1.24),
            ],
            1.41,
            0.2,
        ),
        (
            28,
            vec![
                uni(1.02, 0.06),
                pulse(vortex(-0.1, 0.58, -1.19, 1.5), 5.37),
                vortex(-0.78, 2.88, 0.26, 1.18),
            ],
            0.63,
            0.2,
        ),
        (
            33,
            vec![uni(1.16, 0.08), pulse(uni(-0.18, 0.56), 0.57)],
            0.61,
            -0.4,
        ),
    ];
    let template = vfield::levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-46")
        .expect("cmb-46");
    for (id, terms, start_y, mid) in candidates {
        let mut level = template.clone();
        level.field = terms.into_iter().fold(Field::new(), |f, t| f.fixed(t));
        level.regions = (0..5)
            .map(|i| {
                Region::exit(
                    4.5,
                    mid + 0.6 * (2.0 - i as f64),
                    0.3,
                    ['A', 'B', 'C', 'D', 'E'][i],
                )
            })
            .collect();
        if let vfield::level::Rules::Experiment { start, .. } = &mut level.rules {
            *start = v2(-5.0, start_y);
        }
        let t = PhaseTable::new(&level);
        let n = t.heights.len();
        let apart = |a: usize, b: usize| a.abs_diff(b).min(n - a.abs_diff(b)) >= 8;
        let mut passing = vec![];
        for a in 0..n {
            for b in a + 8..n {
                for c in b + 8..n {
                    if !apart(a, c) {
                        continue;
                    }
                    let q = [a, b, c];
                    if t.set(q, false).failures() != ["answers not stable"] {
                        continue;
                    }
                    if t.set(q, true).failures().is_empty() {
                        passing.push(q);
                    }
                }
            }
        }
        // greedy: each next set is as far as possible (in launch time) from those already chosen
        let dist = |x: usize, y: usize| x.abs_diff(y).min(n - x.abs_diff(y));
        let mut chosen: Vec<[usize; 3]> = passing.iter().take(1).copied().collect();
        while chosen.len() < 6 {
            let score = |q: &&[usize; 3]| {
                let v: Vec<usize> = q
                    .iter()
                    .map(|&x| {
                        chosen
                            .iter()
                            .flatten()
                            .map(|&y| dist(x, y))
                            .min()
                            .unwrap_or(0)
                    })
                    .collect();
                (*v.iter().min().unwrap_or(&0), v.iter().sum::<usize>())
            };
            match passing.iter().max_by_key(score) {
                Some(q) if score(&q).0 > 0 => chosen.push(*q),
                _ => break,
            }
        }
        let secs: Vec<Vec<f64>> = chosen
            .iter()
            .map(|q| q.iter().map(|&i| i as f64 * 0.25).collect())
            .collect();
        println!(
            "field {id}: {} passing sets; chosen {secs:?}",
            passing.len()
        );
    }
}
