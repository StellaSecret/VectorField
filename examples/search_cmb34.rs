//! Searches designs for cmb-34: `cargo run --release --example search_cmb34 -- <seed> <seconds>`.
//! cmb-34 as shipped came from seed 4. Draws a swirl, dial step,
//! source width and probe height, takes marked places from where the scout trails go (quiet at the first two settings),
//! and prints a design when `dial_report` has no failure, then its moved checks.
use std::time::Instant;
use vfield::field::{Field, SourceKind, Term};
use vfield::level::Rules;
use vfield::modes::scout::ScoutSpec;
use vfield::sim::{Region, RegionKind};
use vfield::v2;
use vfield::validate_scout::{dial_moves, dial_report, dial_starts, felt_radius};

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
        .find(|l| l.id == "cmb-34")
        .unwrap();
    let t = Instant::now();
    let (mut fields, mut triples, mut kept) = (0, 0, 0);
    let mut with_triples = 0;
    let mut tally = std::collections::BTreeMap::new();
    while t.elapsed().as_secs() < secs {
        let tenth = |x: f64| (x * 10.0).round() / 10.0;
        let mut between = |a: f64, b: f64| tenth(a + (b - a) * rnd());
        let (cx, cy) = (between(-3.0, 3.0), between(-4.0, -0.5));
        let (k, soft) = (between(-3.0, 3.0), between(0.5, 2.0));
        let step = between(0.3, 1.2);
        let height = between(0.4, 2.0);
        let sigma = between(0.4, 0.7);
        let strength = between(2.0, 4.0);
        let life = between(4.0, 10.0);
        let mut l = base.clone();
        l.field = Field::new()
            .fixed(Term::Uniform(v2(1.0, 0.0)))
            .tunable(Term::Vortex {
                c: v2(cx, cy),
                k,
                soft,
            })
            .with_intensity(0.0);
        if let Rules::Scout(r) = &mut l.rules {
            r.start = v2(-5.0, height);
            r.exits = (0..5).collect();
            r.sigma = sigma;
            r.k = strength;
            r.scout_time = life;
            r.dials = (0..5).map(|i| tenth(step * i as f64)).collect();
        }
        // five gates around the height of the probe's own lane
        l.regions = (0..5)
            .map(|i| {
                Region::new(
                    RegionKind::Target,
                    4.5,
                    tenth(height + 0.8 * (2 - i) as f64),
                    0.4,
                    (b'A' + i as u8) as char,
                )
            })
            .collect();
        let spec = ScoutSpec::from_level(&l);
        let radius = felt_radius(spec.rules.k, sigma);
        let trails: Vec<(usize, Vec<vfield::V2>)> = dial_starts(&spec)
            .iter()
            .flat_map(|&s| (0..5).map(move |d| (s, d)))
            .map(|(s, d)| {
                let tr = l.run(&spec.scout_field(d), s, 0.0);
                let n = ((spec.rules.scout_time / tr.dt) as usize).min(tr.points.len() - 1);
                (d, tr.points[..=n].iter().step_by(4).copied().collect())
            })
            .collect();
        let near = |p: vfield::V2, tr: &[vfield::V2]| {
            tr.iter().map(|&q| (q - p).len()).fold(f64::MAX, f64::min)
        };
        // candidate places, with the choices that pass them
        let mut cand: Vec<(vfield::V2, Vec<f64>)> = vec![];
        for i in 0..=32 {
            for j in 0..=15 {
                let p = v2(-4.0 + 0.25 * i as f64, -0.75 + 0.25 * j as f64);
                if (p.y - height).abs() > 2.0 {
                    continue;
                }
                let d: Vec<f64> = trails.iter().map(|t| near(p, &t.1)).collect();
                let quiet = trails
                    .iter()
                    .zip(&d)
                    .all(|(t, &d)| t.0 >= 2 || d > radius + 0.1);
                if quiet && d.iter().filter(|&&d| d < 0.8 * radius).count() >= 4 {
                    cand.push((p, d));
                }
            }
        }
        if cand.len() < 3 {
            continue;
        }
        fields += 1;
        // each (kind, place) once: the choices whose trail comes within feeling distance, and the probe's exit
        let mut items: Vec<(SourceKind, vfield::V2, u128, usize)> = vec![];
        for (p, d) in &cand {
            let mask = d
                .iter()
                .enumerate()
                .filter(|(_, &d)| d < radius)
                .fold(0u128, |m, (c, _)| m | 1 << c);
            for kind in [SourceKind::Repeller, SourceKind::Attractor] {
                if let Rules::Scout(r) = &mut l.rules {
                    r.pool = vec![(kind, *p)];
                }
                if let Some(e) = ScoutSpec::from_level(&l).true_exit(0).0 {
                    items.push((kind, *p, mask, e));
                }
            }
        }
        let n = items.len();
        let fits = |a: usize, b: usize| {
            items[a].2 & items[b].2 == 0
                && items[a].3 != items[b].3
                && (items[a].1 - items[b].1).len() >= 1.5
        };
        let mut found: Vec<[usize; 3]> = vec![];
        'outer: for a in 0..n {
            for b in (a + 1)..n {
                if !fits(a, b) {
                    continue;
                }
                for c in (b + 1)..n {
                    if fits(a, c) && fits(b, c) {
                        found.push([a, b, c]);
                        if found.len() >= 2000 {
                            break 'outer;
                        }
                    }
                }
            }
        }
        if found.is_empty() {
            continue;
        }
        with_triples += 1;
        for i in 0..8.min(found.len()) {
            let ids = found[i * found.len() / 8.min(found.len())];
            let places: Vec<_> = ids.iter().map(|&i| (items[i].0, items[i].1)).collect();
            if let Rules::Scout(r) = &mut l.rules {
                r.pool = places.clone();
            }
            triples += 1;
            let r = dial_report(&l);
            for f in r.failures() {
                *tally.entry(f).or_insert(0) += 1;
            }
            if !r.failures().is_empty() {
                continue;
            }
            let m = dial_moves(&l);
            println!("moves {} {} pairs {:.2} blind {:.2} cover {} dep {} | vortex ({cx},{cy}) k {k} soft {soft} step {step} h {height} sigma {sigma} src_k {strength} life {life} places {:?}",
                m.0, m.1, r.informative_pairs, r.blind, r.least_covered, r.start_dependent,
                places.iter().map(|(k, p)| (k.short(), p.x, p.y)).collect::<Vec<_>>());
            kept += 1;
        }
    }
    println!("fields with candidates {fields}, with a compatible triple {with_triples}, designs measured {triples}, kept {kept}\n{tally:#?}");
}
