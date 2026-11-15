//! Search for `cmb-32` "Under the Divider" (Position + Shape; designed as "Choose the Channel"). See docs/07-combinations.md.
//!
//! `cargo run --release --example search_cmb32 -- <seed> <seconds> [plain|wedge] [nose_max] [genes]`
//!
//! Each sampled *field* (stream, one swirl, divider size, source strength) is flown once for every start height on a
//! 0.15 lattice with no source and with every source on the validator's 0.3 lattice of the source area, with no regions at all.
//! Hazard and target contact are exact segment tests in the engine (`sim::seg_point`), so the divider (also moved, or
//! removed), the target and the slot line are then applied to the stored paths, and every combination of them is
//! enumerated. Nothing about a design is sampled apart from the field itself.
//!
//! `wedge` adds a fixed local repeller at the tail of the divider. It is **outside the brief** (which asks for a weak
//! swirl only) and is here to measure whether pushing the two channels apart would remove the conflict found.
use std::time::Instant;
use vfield::field::{v2, Field, SourceKind, Term, V2};
use vfield::level::{Rules, Zone};
use vfield::levels;
use vfield::modes::shape::{ShapeSpec, Source};
use vfield::sim::Region;
use vfield::sim::{seg_point, simulate, Rect, SimConfig};
use vfield::validate_combo::SITE_STEP;
use vfield::validate_shape::reader_sites;

const YSTEP: f64 = 0.15;
const NY: usize = 45; // -3.3 .. 3.3
const BOUNDS: Rect = Rect::new(-6.0, -4.0, 6.0, 4.0);
const MOVES: [(f64, f64); 4] = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        ((a + (b - a) * self.next()) * 100.0).round() / 100.0
    }
}

/// One field: stream (x, y), swirl centre (x, y), strength, softness, gaussian or not, divider radius, source strength.
type Genes = [f64; 9];

fn yof(i: usize) -> f64 {
    -3.3 + YSTEP * i as f64
}

fn divider(r: f64) -> Vec<V2> {
    let (a, b) = (-1.5 + r, 0.5 - r);
    let n = ((b - a) / (1.5 * r)).ceil() as usize + 1;
    (0..n)
        .map(|i| v2(a + (b - a) * i as f64 / (n - 1) as f64, 0.0))
        .collect()
}

/// First segment of `p` that touches any disc.
fn first_hit(p: &[V2], discs: &[V2], r: f64) -> usize {
    for (i, w) in p.windows(2).enumerate() {
        for &c in discs {
            if (w[0].x - c.x).abs() < r + 0.2 && seg_point(w[0], w[1], c).0 <= r {
                return i;
            }
        }
    }
    usize::MAX
}

struct Path {
    pts: Vec<V2>,
    /// First segment touching the divider: as designed, then moved by each of `MOVES`.
    hz: [usize; 5],
    exits_right: bool,
}
impl Path {
    fn hit(&self, t: V2, r: f64) -> usize {
        for (i, w) in self.pts.windows(2).enumerate() {
            if (w[0].x - t.x).abs() < r + 0.2 && seg_point(w[0], w[1], t).0 <= r {
                return i;
            }
        }
        usize::MAX
    }
    fn wins(&self, t: V2, r: f64, variant: usize) -> bool {
        let h = self.hit(t, r);
        h != usize::MAX && h < self.hz[variant]
    }
    fn closest(&self, t: V2) -> f64 {
        let end = self.hz[0].min(self.pts.len() - 1);
        self.pts[..=end]
            .iter()
            .map(|p| p.dist(t))
            .fold(f64::INFINITY, f64::min)
    }
    /// Which side of the divider the probe passes on: +1 above, -1 below, 0 if it never gets past.
    fn channel(&self) -> i32 {
        match self.pts.iter().position(|p| p.x >= 0.5) {
            Some(i) if i <= self.hz[0] => {
                if self.pts[i].y > 0.0 {
                    1
                } else {
                    -1
                }
            }
            _ => 0,
        }
    }
    fn y_at(&self, x: f64) -> f64 {
        self.pts
            .iter()
            .find(|p| p.x >= x)
            .map_or(self.pts[self.pts.len() - 1].y, |p| p.y)
    }
}

fn ranks(v: &[f64]) -> Vec<f64> {
    v.iter()
        .map(|x| {
            let less = v.iter().filter(|y| *y < x).count() as f64;
            let eq = v.iter().filter(|y| *y == x).count() as f64;
            less + (eq - 1.0) / 2.0
        })
        .collect()
}
fn spearman(x: &[f64], y: &[f64]) -> f64 {
    let (a, b) = (ranks(x), ranks(y));
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut s, mut sa, mut sb) = (0.0, 0.0, 0.0);
    for i in 0..a.len() {
        s += (a[i] - ma) * (b[i] - mb);
        sa += (a[i] - ma).powi(2);
        sb += (b[i] - mb).powi(2);
    }
    if sa == 0.0 || sb == 0.0 {
        0.0
    } else {
        s / (sa * sb).sqrt()
    }
}

/// The measures, in the order they are reported.
const NAMES: [&str; 10] = [
    "A no start-only, default or near-default win; winning slots >=3 adjacent, interior",
    "B slot reader right and at least 4x blind (so at most 3 winning slots)",
    "C fill <= 0.5",
    "D coupling >= 0.5",
    "E no one (kind, side of lane) wins at every winning slot",
    "F |Spearman(slot, source lane offset)| <= 0.8",
    "G wins with divider / without <= 0.6",
    "H wins with target / any right exit <= 0.6",
    "I no source changes any slot's channel",
    "J every winning slot has at least 4 winning sources",
];

/// The Shape level a design is flown in: `cmb-8`'s frame with this field, divider, target and source area. Slots are
/// only a choice of `ShapeSpec::start`, so no engine change is needed to measure them.
fn spec_of(field: Field, radius: f64, src_k: f64, target: V2, tr: f64) -> ShapeSpec {
    let mut l = levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-8")
        .unwrap();
    l.field = field;
    l.regions = vec![Region::target(target.x, target.y, tr)];
    l.regions.extend(
        divider(radius)
            .iter()
            .map(|c| Region::hazard(c.x, c.y, radius)),
    );
    if let Rules::Shape {
        zones,
        k,
        intensity,
        ..
    } = &mut l.rules
    {
        *zones = vec![Zone::Rect(Rect::new(1.0, -2.5, 3.0, 2.5))];
        *k = src_k;
        *intensity = None;
    }
    ShapeSpec::from_level(&l)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args.get(1).map_or(1, |s| s.parse().unwrap());
    let secs: f64 = args.get(2).map_or(60.0, |s| s.parse().unwrap());
    let wedge = args.get(3).is_some_and(|s| s == "wedge");
    let nose_max: f64 = args.get(4).map_or(0.45, |s| s.parse().unwrap());
    let mut rng = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let cfg = SimConfig::new(BOUNDS, 25.0);
    let t0 = Instant::now();

    // exactly the validator's sites
    let sites = spec_of(Field::new(), 0.3, 1.65, v2(4.5, 0.9), 0.7).sites(SITE_STEP);
    let plans: Vec<Option<(SourceKind, V2)>> = std::iter::once(None)
        .chain(
            [SourceKind::Repeller, SourceKind::Attractor]
                .iter()
                .flat_map(|&k| sites.iter().map(move |&p| Some((k, p)))),
        )
        .collect();

    let mut fields = 0usize;
    let mut designs = 0u64;
    let mut pass = [0u64; 10]; // among designs that pass A: how many pass each further measure
    let mut together = std::collections::BTreeMap::<&str, u64>::new();
    let mut best: (usize, String) = (0, String::new());
    let mut pool: Vec<(f64, Genes)> = vec![];
    // an optional starting field: nine comma-separated genes; then every later field is a small change to a good one
    let start: Option<Genes> = args.get(5).map(|s| {
        let v: Vec<f64> = s.split(',').map(|x| x.parse().unwrap()).collect();
        v.try_into().expect("nine genes")
    });
    let (mut checked, mut reader_ok, mut reader_any) = (0usize, 0usize, 0usize);
    let mut seen = std::collections::BTreeSet::new();
    let mut examples: Vec<String> = vec![];

    while t0.elapsed().as_secs_f64() < secs {
        fields += 1;
        // ---------------- the field: half fresh, half a small change to one of the best fields so far
        let genes: Genes = if let (Some(g), 1) = (start, fields) {
            g
        } else if (start.is_some() && !pool.is_empty()) || (pool.len() >= 8 && rng.next() < 0.5) {
            let mut g = pool[(rng.next() * pool.len() as f64) as usize % pool.len()].1;
            for (i, v) in g.iter_mut().enumerate().take(6) {
                if rng.next() < 0.5 {
                    let w = [0.1, 0.04, 0.4, 0.3, 0.2, 0.2][i];
                    *v = ((*v + rng.range(-w, w)) * 100.0).round() / 100.0;
                }
            }
            g
        } else {
            let gauss = rng.next() < 0.5;
            let sign = if rng.next() < 0.5 { -1.0 } else { 1.0 };
            [
                rng.range(0.7, 1.3),
                rng.range(-0.15, 0.15),
                rng.range(-3.0, 3.0),
                rng.range(-2.5, 2.5),
                sign * rng.range(0.2, if gauss { 1.2 } else { 2.0 }),
                rng.range(0.8, 2.0),
                gauss as u8 as f64,
                [0.25, 0.3, 0.4][(rng.next() * 3.0) as usize % 3],
                [1.65, 1.65, 1.65, 1.0, 2.5][(rng.next() * 5.0) as usize % 5],
            ]
        };
        let [u, v, cx, cy, k, sf, g, radius, src_k] = genes;
        let (stream, centre, gauss) = (v2(u, v), v2(cx, cy), g > 0.5);
        let soft = if gauss { sf.clamp(0.8, 2.0) } else { 0.8 };
        // "weak": a swirl's strength stays inside the sampled range
        let k = if gauss {
            k.clamp(-1.2, 1.2)
        } else {
            k.clamp(-2.0, 2.0)
        };
        let swirl = if gauss {
            Term::GaussVortex {
                c: centre,
                k,
                sigma: soft,
            }
        } else {
            Term::Vortex { c: centre, k, soft }
        };
        let mut field_score = 0.0f64;
        let mut field = Field::new().fixed(Term::Uniform(stream)).fixed(swirl);
        let mut wk = 0.0;
        if wedge {
            wk = rng.range(1.0, 5.0);
            field = field.fixed(Term::Gauss {
                c: v2(0.5, 0.0),
                k: wk,
                sigma: 0.8,
            });
        }
        let discs = divider(radius);
        let moved: Vec<Vec<V2>> = MOVES
            .iter()
            .map(|&(dx, dy)| discs.iter().map(|&c| c + v2(dx, dy)).collect())
            .collect();
        let fly = |y: f64, plan: Option<(SourceKind, V2)>| -> Path {
            let f = match plan {
                Some((kind, p)) => field.clone().fixed(kind.term(p, src_k, 0.8)),
                None => field.clone(),
            };
            let t = simulate(&f, v2(-5.0, y), 0.0, &[], &cfg);
            let mut hz = [first_hit(&t.points, &discs, radius); 5];
            for m in 0..4 {
                hz[m + 1] = first_hit(&t.points, &moved[m], radius);
            }
            let exits_right = t.end().x > BOUNDS.max.x;
            Path {
                pts: t.points,
                hz,
                exits_right,
            }
        };
        let base: Vec<Path> = (0..NY).map(|i| fly(yof(i), None)).collect();
        // slot 1 is a place on the row whose free run strikes the front of the divider
        let front = |i: usize| {
            let h = base[i].hz[0];
            h != usize::MAX && base[i].pts[h].x < -1.5 + 2.0 * radius && yof(i).abs() <= nose_max
        };
        if !(0..NY).any(front) {
            continue;
        }
        let mut cache: Vec<Option<Vec<Path>>> = (0..NY).map(|_| None).collect();

        for &tx in &[4.0, 4.5, 5.0] {
            for ty in (0..=12).map(|i| 0.15 * i as f64) {
                for &tr in &[0.4, 0.5, 0.6, 0.7] {
                    let t = v2(tx, ty);
                    let unaided: Vec<bool> = base.iter().map(|p| p.wins(t, tr, 0)).collect();
                    let mut any: Vec<Option<bool>> = vec![None; NY];
                    // 13 slots: the nose, then 12 in a row with a spacing of 0.3 or 0.45
                    for step in [2usize, 3] {
                        for (y0, gap) in (0..NY).flat_map(|y0| [(y0, true), (y0, false)]) {
                            // either thirteen even places, one of them slot 1, or twelve even places with slot 1
                            // beyond an end of the row
                            let count = if gap { 13 } else { 12 };
                            if y0 + (count - 1) * step >= NY {
                                continue;
                            }
                            let row: Vec<usize> = (0..count).map(|i| y0 + i * step).collect();
                            let far = |i: usize| row.iter().all(|&j| i.abs_diff(j) >= 2);
                            let Some(nose) = (0..NY)
                                .filter(|&i| {
                                    front(i) && if gap { row.contains(&i) } else { far(i) }
                                })
                                .min_by(|a, b| yof(*a).abs().total_cmp(&yof(*b).abs()))
                            else {
                                continue;
                            };
                            let mut slots = vec![nose];
                            slots.extend(row.iter().copied().filter(|&i| i != nose));
                            if slots.iter().any(|&i| unaided[i]) {
                                continue;
                            }
                            let mut won = [false; 13];
                            for (s, &i) in slots.iter().enumerate() {
                                won[s] = *any[i].get_or_insert_with(|| {
                                    cache[i]
                                        .get_or_insert_with(|| {
                                            plans.iter().map(|&p| fly(yof(i), p)).collect()
                                        })
                                        .iter()
                                        .any(|p| p.wins(t, tr, 0))
                                });
                            }
                            let w: Vec<usize> = (0..13).filter(|&s| won[s]).collect();
                            // A
                            let adjacent = w.len() >= 3
                                && w.windows(2).all(|p| p[1] == p[0] + 1)
                                && w[0] >= 2
                                && w[w.len() - 1] <= 11;
                            let near_default = w.iter().any(|&s| {
                                (yof(slots[s]) - yof(nose)).abs() <= 1.5 * step as f64 * YSTEP
                            });
                            // B needs at most 3 winners; designs with more are counted for A and fail B
                            if !adjacent || near_default {
                                continue;
                            }
                            designs += 1;
                            let paths = |s: usize| cache[slots[s]].as_ref().unwrap();
                            let reader = (0..13)
                                .min_by(|&a, &b| {
                                    base[slots[a]]
                                        .closest(t)
                                        .total_cmp(&base[slots[b]].closest(t))
                                })
                                .unwrap();
                            let sets: Vec<Vec<usize>> = w
                                .iter()
                                .map(|&s| {
                                    (1..plans.len())
                                        .filter(|&p| paths(s)[p].wins(t, tr, 0))
                                        .collect()
                                })
                                .collect();
                            let total: usize = sets.iter().map(|s| s.len()).sum();
                            let mut union: Vec<usize> = sets.concat();
                            union.sort_unstable();
                            union.dedup();
                            let fill = total as f64 / (w.len() * union.len()) as f64;
                            let (mut jd, mut jn) = (0.0, 0);
                            for a in 0..sets.len() {
                                for b in a + 1..sets.len() {
                                    let inter =
                                        sets[a].iter().filter(|p| sets[b].contains(p)).count();
                                    jd += 1.0
                                        - inter as f64
                                            / (sets[a].len() + sets[b].len() - inter) as f64;
                                    jn += 1;
                                }
                            }
                            let coupling = jd / jn as f64;
                            let mut common = 0b1111u8;
                            let (mut xs, mut ys) = (vec![], vec![]);
                            for (n, &s) in w.iter().enumerate() {
                                let mut mask = 0u8;
                                for &p in &sets[n] {
                                    let (kind, pos) = plans[p].unwrap();
                                    let off = pos.y - base[slots[s]].y_at(pos.x);
                                    let bit = 2 * (kind == SourceKind::Attractor) as u8
                                        + (off > 0.0) as u8;
                                    mask |= 1 << bit;
                                    xs.push(s as f64);
                                    ys.push(off);
                                }
                                common &= mask;
                            }
                            let rho = spearman(&xs, &ys);
                            // G, H over all 13 slots
                            let (mut with, mut nodiv, mut anyexit) = (0usize, 0usize, 0usize);
                            let mut changes = 0usize;
                            for &i in &slots {
                                let v = cache[i].get_or_insert_with(|| {
                                    plans.iter().map(|&p| fly(yof(i), p)).collect()
                                });
                                let ch = v[0].channel();
                                for p in &v[1..] {
                                    with += p.wins(t, tr, 0) as usize;
                                    nodiv += (p.hit(t, tr) != usize::MAX) as usize;
                                    anyexit += (p.exits_right && p.hz[0] == usize::MAX) as usize;
                                    changes += (p.channel() != ch) as usize;
                                }
                            }
                            let g = with as f64 / nodiv.max(1) as f64;
                            let h = with as f64 / anyexit.max(1) as f64;
                            let ok = [
                                true,
                                w.len() <= 3 && w.contains(&reader),
                                fill <= 0.5,
                                coupling >= 0.5,
                                common == 0,
                                rho.abs() <= 0.8,
                                g <= 0.6,
                                h <= 0.6,
                                changes == 0,
                                sets.iter().all(|s| s.len() >= 4),
                            ];
                            for m in 0..10 {
                                pass[m] += ok[m] as u64;
                            }
                            for (name, ms) in [
                                ("B+E (3 winners and a change of kind or side)", vec![1, 4]),
                                ("B+G (3 winners and the divider prunes)", vec![1, 6]),
                                ("E+G (change and the divider prunes)", vec![4, 6]),
                                ("B+E+G", vec![1, 4, 6]),
                                ("B+E+I", vec![1, 4, 8]),
                                ("E+J (change that does not rest on lone sites)", vec![4, 9]),
                                ("B+E+J", vec![1, 4, 9]),
                                ("all of A to J", (0..10).collect()),
                            ] {
                                *together.entry(name).or_default() +=
                                    ms.iter().all(|&m: &usize| ok[m]) as u64;
                            }
                            let met = ok.iter().filter(|b| **b).count();
                            // the measures hardest to meet together weigh most
                            let weight = [0.0, 2.0, 1.0, 0.5, 3.0, 0.5, 0.5, 0.5, 2.5, 3.0];
                            let score: f64 = (0..10).filter(|&m| ok[m]).map(|m| weight[m]).sum();
                            let all = met == 10;
                            // moved target and moved divider: ablation must still hold
                            let mut kept = 0;
                            if ok[..9].iter().all(|b| *b) {
                                for m in 0..8 {
                                    let (tt, var) = if m < 4 {
                                        (t + v2(MOVES[m].0, MOVES[m].1), 0)
                                    } else {
                                        (t, m - 3)
                                    };
                                    let mut bad = false;
                                    let mut some = false;
                                    for (s, &i) in slots.iter().enumerate() {
                                        let v = cache[i].as_ref().unwrap();
                                        bad |= v[0].wins(tt, tr, var);
                                        let y = v[1..].iter().any(|p| p.wins(tt, tr, var));
                                        some |= y;
                                        bad |= s == 0 && y;
                                    }
                                    kept += (some && !bad) as usize;
                                }
                            }
                            // the source reader (Shape's `reader_sites`, unchanged) at the slot the slot reader picks, for
                            // designs that meet A to I and keep every move (J reported beside it)
                            if ok[..9].iter().all(|b| *b) && kept == 8 && checked < 4000 {
                                let ys: Vec<f64> = slots.iter().map(|&i| yof(i)).collect();
                                if seen.insert(format!("{fields}:{ys:?}:{tx}:{ty:.2}:{tr}")) {
                                    checked += 1;
                                    let mut spec = spec_of(field.clone(), radius, src_k, t, tr);
                                    spec.start = v2(-5.0, ys[reader]);
                                    let path = spec.fly(&[]);
                                    let cands = reader_sites(&spec, &path, SITE_STEP);
                                    let good = cands
                                        .iter()
                                        .filter(|(kind, pos)| {
                                            spec.reached(&spec.fly(&[Source {
                                                kind: *kind,
                                                pos: *pos,
                                            }]))
                                        })
                                        .count();
                                    let n = w.iter().position(|&s| s == reader).unwrap();
                                    let blind = sets[n].len() as f64 / (plans.len() - 1) as f64;
                                    let ratio = good as f64 / cands.len().max(1) as f64 / blind;
                                    reader_ok += (ratio >= 2.0) as usize;
                                    // the looser reading: 2x blind at any one winning slot
                                    let any = w.iter().enumerate().any(|(n, &s)| {
                                        let mut spec = spec.clone();
                                        spec.start = v2(-5.0, ys[s]);
                                        let cands = reader_sites(&spec, &spec.fly(&[]), SITE_STEP);
                                        let good = cands
                                            .iter()
                                            .filter(|(kind, pos)| {
                                                spec.reached(&spec.fly(&[Source {
                                                    kind: *kind,
                                                    pos: *pos,
                                                }]))
                                            })
                                            .count();
                                        let blind = sets[n].len() as f64 / (plans.len() - 1) as f64;
                                        good as f64 / cands.len().max(1) as f64 / blind >= 2.0
                                    });
                                    reader_any += any as usize;
                                    if checked <= 3 {
                                        examples.push(format!(
                                            "field {fields}, target ({tx}, {ty:.2}) r {tr}, winners {:?}: winning sources {:?} of {}; reader {good} of {} sites win ({ratio:.1}x blind)",
                                            w.iter().map(|s| s + 1).collect::<Vec<_>>(),
                                            sets.iter().map(|s| s.len()).collect::<Vec<_>>(),
                                            plans.len() - 1,
                                            cands.len()
                                        ));
                                    }
                                }
                            }
                            let moves = if all { kept } else { 0 };
                            field_score = field_score.max(score + moves as f64 * 0.25);
                            if met + moves > best.0 {
                                let failed: Vec<&str> = (0..10)
                                    .filter(|&m| !ok[m])
                                    .map(|m| &NAMES[m][..1])
                                    .collect();
                                best = (
                                    met + moves,
                                    format!(
                                        "fails {failed:?}, moves kept {moves}/8 | field {fields}: stream ({}, {}), {} ({}, {}) k {k} soft {soft}, divider r {radius}, source k {src_k}, wedge {wk}; target ({tx}, {ty:.2}) r {tr}; nose y {:.2}, slots y0 {:.2} step {:.2}; winners {:?}; reader slot {}; fill {fill:.2} coupling {coupling:.2} rho {rho:.2} G {g:.2} H {h:.2} channel changes {changes}",
                                        stream.x, stream.y, if gauss { "gauss vortex" } else { "vortex" }, centre.x, centre.y,
                                        yof(nose), yof(y0), step as f64 * YSTEP,
                                        w.iter().map(|s| s + 1).collect::<Vec<_>>(), reader + 1
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
        if field_score > 0.0 {
            pool.push((field_score + rng.next() * 0.01, genes));
            pool.sort_by(|a, b| b.0.total_cmp(&a.0));
            pool.truncate(24);
        }
    }
    println!(
        "seed {seed} ({}): {fields} fields in {:.0} s; {designs} designs pass A",
        if wedge { "wedge" } else { "plain" },
        t0.elapsed().as_secs_f64()
    );
    for m in 0..10 {
        println!("  {:>9}  {}", pass[m], NAMES[m]);
    }
    for (name, n) in &together {
        println!("  {n:>9}  together: {name}");
    }
    println!("closest design: {}", best.1);
    println!("source reader checked on {checked} designs that meet A to I and keep all moves; {reader_ok} reach 2x blind at the slot reader's pick, {reader_any} at some winning slot");
    for e in &examples {
        println!("  {e}");
    }
}
