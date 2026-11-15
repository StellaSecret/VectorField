//! Probe and search for `cmb-38` (Survey + Synchronize + Position): scout the hidden source, then choose probe B's
//! start and the release delay. It keeps `cmb-35`'s field, obstacle, target, hidden pool and probe A, and only
//! enumerates B's starts and the delays, on fixed grids, with the engine's own flights. Nothing is random.
//! `cargo run --release --example search_cmb38 [-- <entry> <dx> <dy>]`
use vfield::field::v2;
use vfield::level::ScoutAct;
use vfield::levels;
use vfield::modes::scout::ScoutSpec;

fn main() {
    let level = levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-35")
        .unwrap();
    let mut spec = ScoutSpec::from_level(&level);
    // optional change to the hidden pool: `<entry> <dx> <dy>` moves that hidden source
    let args: Vec<f64> = std::env::args()
        .skip(1)
        .map(|a| a.parse().unwrap())
        .collect();
    if let [e, dx, dy] = args[..] {
        let pool = &mut spec.rules.pool[e as usize];
        pool.1 = pool.1 + v2(dx, dy);
        println!(
            "hidden source {e} moved by ({dx}, {dy}) to ({:.3}, {:.3})",
            pool.1.x, pool.1.y
        );
    }
    let default_y = spec.rules.start.y;
    let offsets: Vec<f64> = (-64..=64).map(|i| i as f64 * 0.1).collect();
    if let ScoutAct::Delay { offsets: o, .. } = &mut spec.rules.act {
        *o = offsets.clone();
    }
    // slot 0 is cmb-35's own start of B
    let ys: Vec<f64> = std::iter::once(default_y)
        .chain((-35..=20).map(|i| i as f64 * 0.1))
        .collect();
    let zero = offsets.iter().position(|&d| d == 0.0).unwrap();
    let fields: Vec<_> = (0..3)
        .map(|e| {
            let (k, p) = spec.hidden(e);
            spec.field_with(k, p)
        })
        .collect();
    // gap[source][slot][delay]: arrival difference, infinite if a probe misses
    let mut gap = vec![vec![vec![f64::INFINITY; offsets.len()]; ys.len()]; 3];
    for (s, &y) in ys.iter().enumerate() {
        spec.rules.start = v2(-5.0, y);
        for e in 0..3 {
            for d in 0..offsets.len() {
                let f = spec.delay_detail(&fields[e], d);
                if f.a_reached && f.b_reached {
                    gap[e][s][d] = (f.b_arrival - f.a_arrival).abs();
                }
            }
        }
    }
    // start heights from which B stays in the arena with every hidden source (released at clock 0)
    let clean: Vec<bool> = ys
        .iter()
        .map(|&y| {
            spec.rules.start = v2(-5.0, y);
            (0..3).all(|e| {
                let r = spec.delay_detail(&fields[e], zero);
                r.b_path.iter().all(|p| spec.level.bounds.contains(*p))
            })
        })
        .collect();
    println!(
        "clean start heights: {:?}",
        (0..ys.len())
            .filter(|&s| clean[s])
            .map(|s| (ys[s] * 10.0).round() / 10.0)
            .collect::<Vec<_>>()
    );
    let wins = |e: usize, s: usize, d: usize| gap[e][s][d] <= 0.6 + 1e-9;
    for e in 0..3 {
        let slots: Vec<String> = (0..ys.len())
            .filter(|&s| (0..offsets.len()).any(|d| wins(e, s, d)))
            .map(|s| format!("{:.1}", ys[s]))
            .collect();
        println!("source {e}: B start heights with some winning delay: {slots:?}");
    }
    // a cell per source: centred in its window (gap <= 0.3), winning for no other source
    let cells: Vec<Vec<(usize, usize)>> = (0..3)
        .map(|e| {
            let mut v = vec![];
            for s in (0..ys.len()).filter(|&s| clean[s]) {
                for d in 0..offsets.len() {
                    if d != zero && gap[e][s][d] <= 0.3 && (0..3).all(|o| o == e || !wins(o, s, d))
                    {
                        v.push((s, d));
                    }
                }
            }
            v
        })
        .collect();
    println!(
        "own cells per source: {:?}",
        cells.iter().map(Vec::len).collect::<Vec<_>>()
    );
    // Every design with three different winning slots, exact in {default, slots} x {0, delays}, then the robustness
    // tests of the scout levels on its three winning cells.
    let mut designs = vec![];
    for &a in &cells[0] {
        for &b in &cells[1] {
            for &c in &cells[2] {
                let t = [a, b, c];
                let pairs = [(a, b), (a, c), (b, c)];
                if (a.0 == b.0 && b.0 == c.0)
                    || pairs.iter().any(|(p, q)| {
                        (p.0 != q.0 && (ys[p.0] - ys[q.0]).abs() < 0.6 - 1e-9)
                            || (offsets[p.1] - offsets[q.1]).abs() < 1.6 - 1e-9
                    })
                    || (0..3).any(|e| wins(e, 0, zero))
                {
                    continue;
                }
                let (sl, de) = ([0, a.0, b.0, c.0], [zero, a.1, b.1, c.1]);
                if (0..3).all(|e| {
                    sl.iter()
                        .all(|&s| de.iter().all(|&d| wins(e, s, d) == ((s, d) == t[e])))
                }) {
                    designs.push(t);
                }
            }
        }
    }
    let near_default = |t: &[(usize, usize); 3]| {
        t.iter()
            .filter(|p| p.0 == 0 || (ys[p.0] - default_y).abs() < 0.6)
            .count()
    };
    let short = |t: &[(usize, usize); 3]| t.iter().filter(|p| offsets[p.1].abs() < 1.6).count();
    println!(
        "exact designs {}; with no winning slot near the default {}; with no delay shorter than 1.6 s {}",
        designs.len(),
        designs.iter().filter(|t| near_default(t) == 0).count(),
        designs.iter().filter(|t| short(t) == 0).count()
    );
    // shifted hidden source (the estimate error the scout bar allows): 8 directions by 0.3
    let dirs: Vec<(f64, f64)> = (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4;
            (a.cos(), a.sin())
        })
        .collect();
    let mut shift_cache = std::collections::HashMap::new();
    let mut move_cache = std::collections::HashMap::new();
    let mut scored = vec![];
    let mut hist = [0usize; 25];
    for t in &designs {
        // the reader of `pick_nearest`: the option of the 4 x 4 grid whose arrivals are closest in the shifted field
        let (sl, de) = ([0, t[0].0, t[1].0, t[2].0], [zero, t[0].1, t[1].1, t[2].1]);
        let mut shift_ok = 0usize;
        for e in 0..3 {
            let (k, p) = spec.hidden(e);
            for (n, (x, y)) in dirs.iter().enumerate() {
                let f = spec.field_with(k, p + v2(0.3 * x, 0.3 * y));
                let mut pick: Option<((usize, usize), f64)> = None;
                for &sn in &sl {
                    for &dn in &de {
                        let g = *shift_cache.entry((e, n, sn, dn)).or_insert_with(|| {
                            spec.rules.start = v2(-5.0, ys[sn]);
                            let r = spec.delay_detail(&f, dn);
                            if r.a_reached && r.b_reached {
                                (r.b_arrival - r.a_arrival).abs()
                            } else {
                                f64::INFINITY
                            }
                        });
                        if g.is_finite() && pick.is_none_or(|(_, best)| g < best) {
                            pick = Some(((sn, dn), g));
                        }
                    }
                }
                shift_ok += usize::from(pick.map(|p| p.0) == Some(t[e]));
            }
        }
        hist[shift_ok] += 1;
        if shift_ok < 16 {
            continue;
        }
        // target, then obstacle, moved by 0.3 in four directions: each winning cell still wins
        let mut moves_ok = 0usize;
        for region in 0..2 {
            for (m, (dx, dy)) in [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)]
                .into_iter()
                .enumerate()
            {
                let all = (0..3).all(|e| {
                    let (s, d) = t[e];
                    *move_cache.entry((region, m, e, s, d)).or_insert_with(|| {
                        let mut moved = spec.level.clone();
                        moved.regions[region].center = moved.regions[region].center + v2(dx, dy);
                        let mut sp = ScoutSpec::from_level(&moved);
                        sp.rules = spec.rules.clone();
                        sp.rules.start = v2(-5.0, ys[s]);
                        sp.delay_detail(&fields[e], d).ok
                    })
                });
                moves_ok += usize::from(all);
            }
        }
        scored.push((moves_ok, shift_ok, *t));
    }
    scored.sort_by(|a, b| {
        (b.0, b.1, near_default(&a.2) + short(&a.2)).cmp(&(
            a.0,
            a.1,
            near_default(&b.2) + short(&b.2),
        ))
    });
    println!(
        "shift score histogram (0..=24): {hist:?}\nshift >= 16/24: {} designs; moves kept by the best: {:?}",
        scored.len(),
        scored.first().map(|x| x.0)
    );
    // Finalists: all 8 moves and the scout bar's 90% shift tolerance. Then: no probe leaves the arena at any option,
    // A keeps 2 sigma from the hidden source, and reaching alone and arriving together alone each admit more than the
    // three winning (source, option) pairs. Ranked by how far apart the delay buttons are, then by shift score.
    let mut finals = vec![];
    let mut why = [0usize; 5];
    for &(moves, shift, t) in &scored {
        if moves < 8 || shift < 22 {
            continue;
        }
        let (sl, de) = ([0, t[0].0, t[1].0, t[2].0], [zero, t[0].1, t[1].1, t[2].1]);
        let (mut inside, mut clear, mut reach, mut band) = (true, f64::INFINITY, 0usize, 0usize);
        for e in 0..3 {
            for &sn in &sl {
                for &dn in &de {
                    spec.rules.start = v2(-5.0, ys[sn]);
                    let r = spec.delay_detail(&fields[e], dn);
                    if std::env::var_os("EXITS").is_some() && why[0] == 0 {
                        for (n, path) in [("A", &r.a_path), ("B", &r.b_path)] {
                            if let Some(p) = path.iter().find(|p| !spec.level.bounds.contains(**p))
                            {
                                println!("EXIT source {e} start {:.1} delay {:.1}: {n} at ({:.1}, {:.1})", ys[sn], offsets[dn], p.x, p.y);
                            }
                        }
                    }
                    inside &= r
                        .a_path
                        .iter()
                        .chain(&r.b_path)
                        .all(|p| spec.level.bounds.contains(*p));
                    clear = r
                        .a_path
                        .iter()
                        .map(|p| p.dist(spec.hidden(e).1))
                        .fold(clear, f64::min);
                    reach += usize::from(r.a_reached && r.b_reached);
                    band += usize::from((r.b_band_time - r.a_band_time).abs() <= 0.6);
                }
            }
        }
        why[0] += 1;
        why[1] += usize::from(!inside);
        why[2] += usize::from(clear < 2.0 * spec.rules.sigma);
        why[3] += usize::from(reach <= 3);
        why[4] += usize::from(band <= 3);
        if !inside || clear < 2.0 * spec.rules.sigma || reach <= 3 || band <= 3 {
            continue;
        }
        let mut d: Vec<f64> = de.iter().map(|&i| offsets[i]).collect();
        d.sort_by(f64::total_cmp);
        let sep = d
            .windows(2)
            .map(|w| w[1] - w[0])
            .fold(f64::INFINITY, f64::min);
        let room = (0..3)
            .map(|e| 0.6 - gap[e][t[e].0][t[e].1])
            .fold(f64::INFINITY, f64::min);
        finals.push((sep, shift, room, reach, band, t));
    }
    // most distinct winning starts first, then fewest sources that win from the default start, then the button gap
    let key = |f: &(f64, usize, f64, usize, usize, [(usize, usize); 3])| {
        let slots: std::collections::BTreeSet<usize> = f.5.iter().map(|p| p.0).collect();
        let at_default =
            f.5.iter()
                .filter(|p| (ys[p.0] - default_y).abs() < 0.15)
                .count();
        (
            slots.len(),
            3 - at_default,
            (f.0 * 10.0).round() as i64,
            f.1,
        )
    };
    finals.sort_by(|a, b| key(b).cmp(&key(a)).then(b.2.total_cmp(&a.2)));
    let mut kinds = std::collections::BTreeMap::new();
    for f in &finals {
        *kinds.entry((key(f).0, 3 - key(f).1)).or_insert(0) += 1;
    }
    println!(
        "finalists by (distinct winning starts, sources winning from the default start): {kinds:?}"
    );
    println!(
        "finalists: {} [candidates, leave arena, A too close, reach<=3, together<=3] = {why:?}",
        finals.len()
    );
    for (sep, shift, room, reach, band, t) in finals.iter().take(5) {
        let cells: Vec<String> = t
            .iter()
            .map(|&(s, d)| format!("y {:.1} delay {:.1}", ys[s], offsets[d]))
            .collect();
        println!("  button gap {sep:.1} s, shift {shift}/24, room {room:.2}, reach {reach}/48, together {band}/48: {cells:?}");
    }
}
