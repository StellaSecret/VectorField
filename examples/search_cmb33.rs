//! Chooses the forecast sets of cmb-33: `cargo run --release --example search_cmb33 -- <seed> <seconds> [guard]`. Draws three
//! sources (two or three repellers, heights on a 0.05 grid) and prints a set only if, on its own, its exits
//! hold with the source moved 0.05 in height and to either end of the area, and `shape_forecast_report` has no failure.
use std::time::Instant;
use vfield::field::SourceKind;
use vfield::level::Rules;
use vfield::modes::shape::{ShapeSpec, Source};
use vfield::v2;
use vfield::validate_combo::shape_forecast_report;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    let mut rnd = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let base = vfield::levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-33")
        .unwrap();
    let spec = ShapeSpec::from_level(&base);
    let t = Instant::now();
    let (mut drawn, mut stable, mut kept) = (0, 0, 0);
    while t.elapsed().as_secs() < secs {
        drawn += 1;
        let set: Vec<(SourceKind, vfield::V2)> = (0..3)
            .map(|i| {
                let kind = if i == 0 || (i == 1 && rnd() < 0.5) {
                    SourceKind::Repeller
                } else if i == 2 && rnd() < 0.5 {
                    SourceKind::Repeller
                } else {
                    SourceKind::Attractor
                };
                let d = (4.0 + (rnd() * 33.0).floor()) * 0.05;
                let x = (rnd() * 8.0).floor() * 0.5 - 2.0;
                (
                    kind,
                    v2(
                        (x * 100.0).round() / 100.0,
                        ((if rnd() < 0.5 { -d } else { d }) * 100.0).round() / 100.0,
                    ),
                )
            })
            .collect();
        let reps = set.iter().filter(|s| s.0 == SourceKind::Repeller).count();
        let close = (0..3).any(|a| {
            (0..a)
                .any(|b| set[a].0 == set[b].0 && (set[a].1.y.abs() - set[b].1.y.abs()).abs() < 0.3)
        });
        if reps < 2 || close {
            continue;
        }
        let holds = set.iter().all(|&(kind, p)| {
            let at = |x: f64, y: f64| {
                spec.exit_of(Source {
                    kind,
                    pos: v2(x, y),
                })
            };
            let truth = at(p.x, p.y);
            truth.is_some()
                && [
                    (p.x, p.y - 0.05),
                    (p.x, p.y + 0.05),
                    (-3.0, p.y),
                    (2.0, p.y),
                ]
                .iter()
                .all(|&(x, y)| at(x, y) == truth)
        });
        if !holds {
            continue;
        }
        stable += 1;
        let mut l = base.clone();
        if let Rules::Shape {
            forecast: Some(f), ..
        } = &mut l.rules
        {
            f.pool = vec![set.clone()];
            if let Some(g) = args.get(3).and_then(|s| s.parse().ok()) {
                f.guard = g;
            }
        }
        let r = shape_forecast_report(&l);
        if r.failures().is_empty() {
            kept += 1;
            let exits: Vec<char> = set
                .iter()
                .map(|&(kind, pos)| {
                    (b'A' + spec.exit_of(Source { kind, pos }).unwrap() as u8) as char
                })
                .collect();
            let s: Vec<String> = set
                .iter()
                .map(|(k, p)| {
                    format!(
                        "{}({:.2},{:.2})",
                        if *k == SourceKind::Repeller { 'R' } else { 'A' },
                        p.x,
                        p.y
                    )
                })
                .collect();
            println!(
                "{} exits {:?} rule {:.2} near {:.2} bunched {:.2}",
                s.join(" "),
                exits,
                r.rule_worst,
                r.nearest,
                r.bunched
            );
        }
    }
    println!("drawn {drawn}, stable {stable}, kept {kept}");
}
