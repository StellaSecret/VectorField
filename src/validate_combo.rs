//! Automated evidence for *two-decision* combination levels (docs/07-combinations.md). A level qualifies only if
//! two decisions from different mechanics are each necessary, and every number here comes from the real simulation.
//!
//! The levels covered are a Shape level with a launch phase or a background dial (`Rules::Shape { period | intensity }`)
//! and a Steer level with a launch phase (`Rules::Steer { period }`). Each has a *control* decision with a numeric
//! setting (a phase in seconds or a dial value) and a *plan* decision (which source to place, or which gusts to play).
//!
//! What is measured, and the bar it is held to (see `ablation_holds`):
//! - *ablation of the plan*: no control setting wins with an empty plan (no source, no gusts);
//! - *ablation of the control*: at the default setting no plan wins, and none wins at any setting within the *dead
//!   band* of the default (1.5 s of phase, or 15% of the dial range), so a player who never touches the control
//!   and a player who nudges it a little both fail;
//! - *both must be possible*: some setting admits a win;
//! - *complementarity*: the plans that win at one setting differ from those at another (`coupling` is the mean
//!   Jaccard distance between those sets; 0 would mean the two decisions are independent of each other);
//! - *informed against blind*: a player who scans the control with free empty launches and takes the setting that
//!   gets closest to the target finds a win more often than a random setting does;
//! - *robustness*: the ablations still hold when the target and obstacle are moved by 0.3 either way.
use crate::field::{v2, SourceKind, V2};
use crate::level::CLOCK_STEP;
use crate::level::{Level, Rules, Zone};
use crate::modes::shape::{ShapeSpec, Source};
use crate::modes::steer::{Action, SteerSpec};
use crate::modes::synchronize::{entry_time, SyncSpec};
use crate::sim::Outcome;
use crate::sim::Rect;
use crate::validate_shape::{reader_sites, shifted};
use crate::validate_steer::enumerate;
use std::collections::BTreeSet;

/// Settings tried per axis (a phase grid of 0.5 s for a 12 s period; a dial grid of range/24).
pub const PHASE_SETTINGS: usize = 24;
pub const DIAL_SETTINGS: usize = 25;
/// The dead band around the default control setting: seconds of phase, or the fraction of the dial range.
pub const PHASE_DEAD_S: f64 = 1.5;
pub const DIAL_DEAD_FRAC: f64 = 0.15;
/// For a start-point control: how far (world units) from the default start counts as "near it", and the lattice spacing.
pub const START_DEAD: f64 = 1.0;
pub const START_STEP: f64 = 0.25;
/// Lattice spacing of the source search (coarser than the Shape chapter's 0.25, because every setting repeats it).
pub const SITE_STEP: f64 = 0.3;
/// How far the target and obstacle are moved in the robustness check.
pub const MOVE: f64 = 0.3;

/// The control a combination level adds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    /// Launch phase in `0..period`.
    Phase(f64),
    /// Background intensity in `lo..=hi`.
    Dial(f64, f64),
    /// Start point inside a zone; the second field is the default start. A setting is an index into `start_points`.
    Start(Rect, V2),
    /// Sources placed before a Steer run. A setting is an index into the candidate list built by `steer_report`:
    /// 0 is no source (the default), then every kind at every legal site of a lattice.
    Source,
    /// One probe of a Synchronize level starts from one of this many numbered slots; setting 0 is the default slot.
    Slots(usize, &'static str),
}

/// The start points tried: the default first, then a lattice over the zone (every `START_STEP` in y, and in x when the
/// zone has width), skipping the default's own lattice site.
pub fn start_points(zone: Rect, default: V2) -> Vec<V2> {
    let mut v = vec![default];
    let nx = ((zone.max.x - zone.min.x) / START_STEP).round() as usize;
    let ny = ((zone.max.y - zone.min.y) / START_STEP).round() as usize;
    for i in 0..=nx {
        for j in 0..=ny {
            let p = V2 {
                x: zone.min.x + i as f64 * START_STEP,
                y: zone.min.y + j as f64 * START_STEP,
            };
            if p.dist(default) > 1e-9 {
                v.push(p);
            }
        }
    }
    v
}
impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Axis::Phase(_) => "launch phase",
            Axis::Dial(..) => "dial",
            Axis::Start(..) => "start point",
            Axis::Source => "source",
            Axis::Slots(_, name) => name,
        }
    }
    /// The start point of setting `i` (only for `Axis::Start`).
    pub fn point(self, i: usize) -> Option<V2> {
        match self {
            Axis::Start(z, d) => start_points(z, d).get(i).copied(),
            _ => None,
        }
    }
    pub fn settings(self) -> Vec<f64> {
        match self {
            Axis::Phase(p) => (0..PHASE_SETTINGS)
                .map(|i| p * i as f64 / PHASE_SETTINGS as f64)
                .collect(),
            Axis::Dial(a, b) => (0..DIAL_SETTINGS)
                .map(|i| a + (b - a) * i as f64 / (DIAL_SETTINGS - 1) as f64)
                .collect(),
            Axis::Start(z, d) => (0..start_points(z, d).len()).map(|i| i as f64).collect(),
            // the candidate list depends on the level's placement area, so `steer_report` builds the indices itself
            Axis::Source => vec![],
            Axis::Slots(n, _) => (0..n).map(|i| i as f64).collect(),
        }
    }
    /// Where the control starts when the level opens (phase 0, or the middle of the dial).
    pub fn default_setting(self) -> f64 {
        match self {
            Axis::Phase(_) => 0.0,
            Axis::Dial(a, b) => (a + b) * 0.5,
            Axis::Start(..) | Axis::Source | Axis::Slots(..) => 0.0,
        }
    }
    /// Is `s` within the dead band of the default?
    pub fn in_dead_band(self, s: f64) -> bool {
        match self {
            Axis::Phase(p) => {
                let d = s.rem_euclid(p);
                d.min(p - d) <= PHASE_DEAD_S + 1e-9
            }
            Axis::Dial(a, b) => {
                (s - self.default_setting()).abs() <= DIAL_DEAD_FRAC * (b - a) + 1e-9
            }
            Axis::Start(_, d) => self
                .point(s as usize)
                .is_some_and(|p| p.dist(d) <= START_DEAD + 1e-9),
            // no distance is meaningful for a source: only "no source at all" is the default
            Axis::Source | Axis::Slots(..) => s == 0.0,
        }
    }
}

/// The axis a level adds, or `None` for a level with no extra control. A level with two is not a combination of
/// this kind and is rejected.
pub fn axis_of(level: &Level) -> Option<Axis> {
    match &level.rules {
        Rules::Shape {
            period,
            intensity,
            start_slots,
            ..
        } => match (period, intensity, start_slots) {
            (Some(p), None, None) => Some(Axis::Phase(*p)),
            (None, Some((a, b)), None) => Some(Axis::Dial(*a, *b)),
            (None, None, Some(v)) => Some(Axis::Slots(v.len(), "start slot")),
            _ => None,
        },
        // a launch phase with a source to place as well (`cmb-31`) has no single axis: see `is_three_way_steer`
        Rules::Steer {
            period: Some(p),
            start_zone: None,
            sources: None,
            ..
        } => Some(Axis::Phase(*p)),
        Rules::Steer {
            period: None,
            start_zone: Some(z),
            start,
            sources: None,
            ..
        } => Some(Axis::Start(*z, *start)),
        Rules::Steer {
            period: None,
            start_zone: None,
            sources: Some(_),
            ..
        } => Some(Axis::Source),
        Rules::Steer {
            period: None,
            start_zone: None,
            sources: None,
            dial: Some(v),
            ..
        } => Some(Axis::Slots(v.len(), "dial setting")),
        Rules::Steer {
            period: None,
            start_zone: None,
            sources: None,
            dial: None,
            companion: Some(c),
            ..
        } => Some(Axis::Slots(c.delays.len(), "drone release")),
        Rules::Tempo { dial: Some(v), .. } => Some(Axis::Slots(v.len(), "dial setting")),
        Rules::Synchronize {
            sources: Some(_), ..
        } => Some(Axis::Source),
        Rules::Synchronize {
            start_slots: Some((_, v)),
            sources: None,
            ..
        } => Some(Axis::Slots(v.len(), "start slot")),
        Rules::Synchronize {
            dial: Some(v),
            start_slots: None,
            sources: None,
            ..
        } => Some(Axis::Slots(v.len(), "dial setting")),
        _ => None,
    }
}

/// Everything measured about one two-decision level.
#[derive(Clone, Debug, Default)]
pub struct ComboReport {
    /// For each setting, the winning plans (an encoded gust plan, delay pair or launch phase); empty for Shape reports.
    pub win_sets: Vec<BTreeSet<Vec<u8>>>,
    /// The ordinal value of each setting (a dial value, a phase), in the order of `win_sets`.
    pub setting_values: Vec<f64>,
    pub axis: &'static str,
    pub settings: usize,
    pub default_setting: f64,
    /// Settings at which the empty plan (no source, no gusts) wins. Must be 0.
    pub none_wins: usize,
    /// Winning plans at the default setting. Must be 0.
    pub default_wins: usize,
    /// Winning plans summed over every setting in the dead band of the default. Must be 0.
    pub dead_wins: usize,
    /// Settings that admit at least one winning plan, and the width of the dead band in settings.
    pub settings_with_wins: usize,
    pub dead_settings: usize,
    /// Winning (setting, plan) pairs as a fraction of all pairs.
    pub win_fraction: f64,
    /// Mean Jaccard distance between the win sets of different settings (0: independent decisions).
    pub coupling: f64,
    /// The setting an informed player picks by scanning with empty launches, and whether it admits a win.
    pub informed_setting: f64,
    pub informed_admits_win: bool,
    /// The share of plans at that setting that win, against the share of settings that admit any win (a random pick).
    pub informed_plan_fraction: f64,
    pub blind_setting_fraction: f64,
    /// The most plans that win at any one setting.
    pub peak_wins: usize,
    /// Was the informed-versus-blind comparison measured for this kind of level? (Not yet for Synchronize.)
    pub informed_measured: bool,
    /// Which reader produced the informed figures (`""` when none was measured): `"anchor"` for Synchronize,
    /// `"nearest approach"` for Tempo, the gust-free scan for Steer.
    pub informed_reader: &'static str,
    /// The share of the reader's best-scoring settings that admit a win. `None`: the reader's pick is one setting
    /// and `informed_admits_win` says whether it wins (the Steer scan).
    pub informed_rate: Option<f64>,
    /// The informed reader's score of each setting, in the order of `win_sets` (lower is better, infinity when the
    /// reader sees no way to win there). Empty when no reader was measured. The wrong-reader control uses it.
    pub reader_scores: Vec<f64>,
    /// How many plans the level offers at each setting (gust plans, delay pairs, launch phases); 0 when unknown.
    pub plan_space: usize,
    /// Synchronize only: the smallest `max(delay)` over every winning (source, delays) pair, in seconds, i.e. how close
    /// to releasing everything at once any solution comes (`None` for other levels, or when nothing wins).
    pub nearest_win_s: Option<f64>,
}

impl ComboReport {
    /// Both decisions are necessary: the three ablations hold and a win exists.
    pub fn ablation_holds(&self) -> bool {
        self.none_wins == 0
            && self.default_wins == 0
            && self.dead_wins == 0
            && self.settings_with_wins > 0
    }
}

/// Mean Jaccard distance between the sets (a deterministic sample of at most ~60 sets).
fn mean_jaccard<T: Ord>(sets: &[BTreeSet<T>]) -> f64 {
    let sets: Vec<&BTreeSet<T>> = sets.iter().filter(|s| !s.is_empty()).collect();
    let stride = (sets.len() / 60).max(1);
    let (mut sum, mut n) = (0.0, 0usize);
    for a in (0..sets.len()).step_by(stride) {
        for b in ((a + 1)..sets.len()).step_by(stride) {
            let inter = sets[a].intersection(sets[b]).count();
            let union = sets[a].len() + sets[b].len() - inter;
            sum += 1.0 - inter as f64 / union.max(1) as f64;
            n += 1;
        }
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}

// ------------------------------------------------------------------ Shape levels
fn shape_fly(
    spec: &ShapeSpec,
    axis: Axis,
    setting: f64,
    plan: &[Source],
) -> crate::sim::Trajectory {
    match axis {
        Axis::Phase(_) => spec.fly_at(plan, setting, spec.default_intensity()),
        Axis::Dial(..) => spec.fly_at(plan, 0.0, setting),
        Axis::Slots(..) => spec.with_slot(setting as usize).fly(plan),
        Axis::Start(..) | Axis::Source => {
            unreachable!("a Shape level has no start-point or source control")
        }
    }
}

/// Closest the path comes to the target (the reader's "how near did it get" read-out of a free launch).
fn closest_approach(spec: &ShapeSpec, t: &crate::sim::Trajectory) -> f64 {
    let c = spec.level.regions[spec.goal].center;
    t.points
        .iter()
        .map(|p| p.dist(c))
        .fold(f64::INFINITY, f64::min)
}

pub fn shape_report(level: &Level, step: f64) -> ComboReport {
    let spec = ShapeSpec::from_level(level);
    let axis = axis_of(level).expect("a Shape combination level has exactly one extra control");
    let settings = axis.settings();
    let plans: Vec<Source> = {
        let sites = spec.sites(step);
        spec.kinds
            .iter()
            .flat_map(|&k| sites.iter().map(move |&p| Source { kind: k, pos: p }))
            .collect()
    };
    let mut r = ComboReport {
        axis: axis.name(),
        settings: settings.len(),
        default_setting: axis.default_setting(),
        ..Default::default()
    };
    let mut win_sets: Vec<BTreeSet<usize>> = vec![];
    let mut total_wins = 0usize;
    let mut per_setting = vec![0usize; settings.len()];
    for (si, &s) in settings.iter().enumerate() {
        if spec.reached(&shape_fly(&spec, axis, s, &[])) {
            r.none_wins += 1;
        }
        let set: BTreeSet<usize> = (0..plans.len())
            .filter(|&i| spec.reached(&shape_fly(&spec, axis, s, &[plans[i]])))
            .collect();
        per_setting[si] = set.len();
        total_wins += set.len();
        if axis.in_dead_band(s) {
            r.dead_settings += 1;
            r.dead_wins += set.len();
        }
        win_sets.push(set);
    }
    // The default setting is on the grid for both axes (phase 0; the dial's middle is the 13th of 25).
    let di = settings
        .iter()
        .position(|s| (s - axis.default_setting()).abs() < 1e-9)
        .expect("default is a grid point");
    r.default_wins = per_setting[di];
    r.settings_with_wins = per_setting.iter().filter(|n| **n > 0).count();
    r.win_fraction = total_wins as f64 / (settings.len() * plans.len()).max(1) as f64;
    r.coupling = mean_jaccard(&win_sets);
    r.peak_wins = per_setting.iter().copied().max().unwrap_or(0);
    // informed: the setting whose empty launch gets closest to the target; then a reader chooses the source
    let (ii, _) = settings
        .iter()
        .enumerate()
        .map(|(i, &s)| (i, closest_approach(&spec, &shape_fly(&spec, axis, s, &[]))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    r.informed_setting = settings[ii];
    r.informed_admits_win = per_setting[ii] > 0;
    let path = shape_fly(&spec, axis, settings[ii], &[]);
    // a slot level's reader works from the chosen start
    let at = match axis {
        Axis::Slots(..) => spec.with_slot(settings[ii] as usize),
        _ => spec.clone(),
    };
    let cands = reader_sites(&at, &path, step);
    let w = cands
        .iter()
        .filter(|(k, p)| {
            spec.reached(&shape_fly(
                &spec,
                axis,
                settings[ii],
                &[Source { kind: *k, pos: *p }],
            ))
        })
        .count();
    r.informed_plan_fraction = w as f64 / cands.len().max(1) as f64;
    r.blind_setting_fraction = r.settings_with_wins as f64 / settings.len() as f64;
    r.informed_measured = true;
    r.informed_reader = "visible-field scan then reader";
    // Start-slot levels are also held to the protocol measures, which need the win sets.
    if let Axis::Slots(..) = axis {
        r.reader_scores = settings
            .iter()
            .map(|&s| closest_approach(&spec, &shape_fly(&spec, axis, s, &[])))
            .collect();
        r.plan_space = plans.len();
        r.setting_values = settings.clone();
        r.win_sets = win_sets
            .iter()
            .map(|w| {
                w.iter()
                    .map(|&i| (i as u16).to_be_bytes().to_vec())
                    .collect()
            })
            .collect();
    }
    r
}

// ------------------------------------------------------------------ Steer levels
fn encode(a: &[Action]) -> Vec<u8> {
    a.iter()
        .map(|x| match x {
            Action::Wait => 0,
            Action::Gust(i) => *i as u8 + 1,
        })
        .collect()
}

pub fn steer_report(level: &Level) -> ComboReport {
    let base = SteerSpec::from_level(level);
    let axis =
        axis_of(level).expect("a Steer combination level has a launch phase or a start zone");
    // The spec for one setting; a start point that is not legal (outside the zone or inside a region) is skipped.
    // for a source control: no source, then every kind at every legal site
    let candidates: Vec<Source> = match (&axis, &base.source_rules) {
        (Axis::Source, Some(r)) => {
            let sites = base.sites(SITE_STEP);
            r.kinds
                .iter()
                .flat_map(|&k| sites.iter().map(move |&p| Source { kind: k, pos: p }))
                .collect()
        }
        _ => vec![],
    };
    let spec_at = |s: f64| -> Option<SteerSpec> {
        match axis {
            Axis::Phase(_) => Some(base.with_clock(s)),
            Axis::Start(..) => axis
                .point(s as usize)
                .filter(|p| base.start_legal(*p))
                .map(|p| base.with_start(p)),
            Axis::Source => {
                if s == 0.0 {
                    Some(base.clone())
                } else {
                    candidates
                        .get(s as usize - 1)
                        .map(|c| base.with_sources(&[*c]))
                }
            }
            Axis::Slots(..) if base.companion.is_some() => Some(base.with_drone(s as usize)),
            Axis::Slots(..) => Some(base.with_dial(s as usize)),
            Axis::Dial(..) => None,
        }
    };
    let all_settings: Vec<f64> = match axis {
        Axis::Source => (0..=candidates.len()).map(|i| i as f64).collect(),
        _ => axis.settings(),
    };
    let settings: Vec<f64> = all_settings
        .into_iter()
        .filter(|&s| spec_at(s).is_some())
        .collect();
    let mut r = ComboReport {
        axis: axis.name(),
        settings: settings.len(),
        default_setting: axis.default_setting(),
        ..Default::default()
    };
    let mut win_sets: Vec<BTreeSet<Vec<u8>>> = vec![];
    let mut per_setting = vec![0usize; settings.len()];
    let mut total = 0usize;
    let mut runs = 0usize;
    for (si, &s) in settings.iter().enumerate() {
        let e = enumerate(&spec_at(s).unwrap());
        if e.no_gust_success {
            r.none_wins += 1;
        }
        per_setting[si] = e.successes;
        total += e.successes;
        runs += e.runs;
        if axis.in_dead_band(s) {
            r.dead_settings += 1;
            r.dead_wins += e.successes;
        }
        win_sets.push(e.solutions.iter().map(|a| encode(a)).collect());
    }
    r.default_wins = per_setting[0];
    r.settings_with_wins = per_setting.iter().filter(|n| **n > 0).count();
    r.win_fraction = total as f64 / runs.max(1) as f64;
    r.coupling = mean_jaccard(&win_sets);
    r.win_sets = win_sets.clone();
    r.setting_values = match &level.rules {
        Rules::Steer { dial: Some(v), .. } => v.clone(),
        Rules::Steer {
            companion: Some(c), ..
        } => c.delays.clone(),
        _ => settings.clone(),
    };
    r.peak_wins = per_setting.iter().copied().max().unwrap_or(0);
    // informed: scan with free natural (no-gust) runs and take the setting where the probe ends nearest the target
    let c = base.regions[base.goal].center;
    let nearest = |s: f64| {
        crate::validate_steer::natural_run(&spec_at(s).unwrap())
            .path()
            .iter()
            .map(|p| p.dist(c))
            .fold(f64::INFINITY, f64::min)
    };
    // With a drone the scan is the anchor reader: read the drone's arrival time at each release and the time at which a
    // gust-free run of the steered probe is nearest the goal, and take the release at which the two are closest (a
    // person compares the two times, not the distance the probe ends at).
    let anchor = |s: f64| {
        let sp = spec_at(s).unwrap();
        let Some(a) = sp.drone_arrival else {
            return f64::INFINITY;
        };
        let path = crate::validate_steer::natural_run(&sp).path();
        let k = path
            .iter()
            .enumerate()
            .min_by(|x, y| x.1.dist(c).total_cmp(&y.1.dist(c)))
            .map(|(k, _)| k)
            .unwrap_or(0);
        (a - k as f64 * sp.cfg.dt).abs()
    };
    let scores: Vec<f64> = settings
        .iter()
        .map(|&s| {
            if base.companion.is_some() {
                anchor(s)
            } else {
                nearest(s)
            }
        })
        .collect();
    let (ii, _) = scores
        .iter()
        .copied()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    r.reader_scores = scores;
    r.plan_space = runs / settings.len().max(1);
    r.informed_setting = settings[ii];
    r.informed_admits_win = per_setting[ii] > 0;
    r.informed_plan_fraction = per_setting[ii] as f64 / runs.max(1) as f64 * settings.len() as f64;
    r.blind_setting_fraction = r.settings_with_wins as f64 / settings.len() as f64;
    r.informed_measured = true;
    r.informed_reader = if base.companion.is_some() {
        "anchor (drone)"
    } else {
        "gust-free scan"
    };
    r
}

// ------------------------------------------------------------------ Synchronize levels
/// Delay grid of the Synchronize combination validation: coarser than the interface's 0.1 s, because every source
/// repeats the whole search.
pub const COMBO_DELAY_STEP: f64 = 0.2;
/// A pair of release delays is "near the defaults" when both are within this many seconds of 0.
pub const DELAY_DEAD_S: f64 = 1.5;
/// The anchor reader releases each probe at every `ANCHOR_STEP`-th delay of the grid (1 s), and treats settings whose
/// best common arrival time is within `ANCHOR_TIE_S` of the best as tied (its pick is then the share of them that win,
/// not an arbitrary one of them).
pub const ANCHOR_STEP: usize = 5;
pub const ANCHOR_TIE_S: f64 = 0.1;

/// Two probes, a placed source: the control is the source (setting 0 is no source), the plan is the pair of release
/// delays. Probes do not interact, so each is flown once per delay and every pair is judged on the recorded entry
/// times, which is exact.
pub fn sync_report(level: &Level, step: f64) -> ComboReport {
    let base = SyncSpec::from_level(level);
    assert_eq!(
        base.probes(),
        2,
        "the combination validation handles two probes"
    );
    // The control: a source placed first (setting 0 is no source) or the start slot of one probe (setting 0 is its
    // default slot). Either way a setting is one `SyncSpec`, and the plan is the pair of delays.
    let specs: Vec<SyncSpec> = if base.slots.is_some() {
        (0..base.slots.as_ref().map_or(0, |(_, v)| v.len()))
            .map(|i| base.with_slot(i))
            .collect()
    } else if let Some(v) = &base.dial_levels {
        (0..v.len()).map(|i| base.with_dial(i)).collect()
    } else {
        let kinds = base
            .source_rules
            .as_ref()
            .expect("a Synchronize combination level offers sources, start slots or a dial")
            .kinds
            .clone();
        let sites = base.sites(step);
        let candidates: Vec<Source> = kinds
            .iter()
            .flat_map(|&k| sites.iter().map(move |&p| Source { kind: k, pos: p }))
            .collect();
        std::iter::once(base.clone())
            .chain(candidates.iter().map(|c| base.with_sources(&[*c])))
            .collect()
    };
    let nd = (base.max_delay / COMBO_DELAY_STEP).round() as usize + 1;
    let nreg = level.regions.len();
    let near = |i: usize| i as f64 * COMBO_DELAY_STEP <= DELAY_DEAD_S + 1e-9;
    // per probe, per delay: did it reach its goal, and when did it enter each region?
    type Data = Vec<Vec<(bool, Vec<Option<f64>>)>>;
    let data_of = |spec: &SyncSpec| -> Data {
        (0..2)
            .map(|p| {
                (0..nd)
                    .map(|d| {
                        let t = spec.fly_one(p, d as f64 * COMBO_DELAY_STEP);
                        (
                            t.outcome == Outcome::Reached(spec.goals[p]),
                            (0..nreg).map(|r| entry_time(&spec.level, &t, r)).collect(),
                        )
                    })
                    .collect()
            })
            .collect()
    };
    let wins_from = |spec: &SyncSpec, data: &Data| -> BTreeSet<(u8, u8)> {
        let mut set = BTreeSet::new();
        for a in 0..nd {
            if !data[0][a].0 {
                continue;
            }
            for b in 0..nd {
                if !data[1][b].0 {
                    continue;
                }
                let idx = [a, b];
                let ok = spec.conds.iter().all(|c| {
                    match (data[c.a][idx[c.a]].1[c.ra], data[c.b][idx[c.b]].1[c.rb]) {
                        (Some(ta), Some(tb)) => tb - ta >= c.lo - 1e-9 && tb - ta <= c.hi + 1e-9,
                        _ => false,
                    }
                });
                if ok {
                    set.insert((a as u8, b as u8));
                }
            }
        }
        set
    };
    // The anchor reader (docs/07-combinations.md, "The anchor reader for Synchronize"): at a setting, release each
    // probe alone at a few delays (every `ANCHOR_STEP` grid steps, i.e. 1 s), read when it arrives, pick the common
    // arrival time (the first condition's offset between the two probes) that the two can come closest to, then solve
    // each probe alone for that time. The score of a setting is the miss of that best common time, in seconds: a
    // setting with no arrival for one of the probes scores infinity.
    let anchor_gap = |spec: &SyncSpec, data: &Data| -> f64 {
        let Some(c) = spec.conds.first() else {
            return f64::INFINITY;
        };
        let times = |p: usize, r: usize| -> Vec<f64> {
            (0..nd)
                .step_by(ANCHOR_STEP)
                .filter(|&d| data[p][d].0)
                .filter_map(|d| data[p][d].1[r])
                .collect()
        };
        let (ta, tb) = (times(c.a, c.ra), times(c.b, c.rb));
        let mid = 0.5 * (c.lo + c.hi);
        let mut best = f64::INFINITY;
        for x in &ta {
            for y in &tb {
                best = best.min(((y - x) - mid).abs());
            }
        }
        best
    };
    let axis = axis_of(level).expect("a Synchronize combination level has one extra control");
    let mut r = ComboReport {
        axis: axis.name(),
        settings: specs.len(),
        default_setting: 0.0,
        dead_settings: 1,
        ..Default::default()
    };
    let mut sets: Vec<BTreeSet<(u8, u8)>> = vec![];
    let mut gaps: Vec<f64> = vec![];
    let mut total = 0usize;
    for (s, spec) in specs.iter().enumerate() {
        let data = data_of(spec);
        gaps.push(anchor_gap(spec, &data));
        let set = wins_from(spec, &data);
        if set.contains(&(0, 0)) {
            r.none_wins += 1;
        }
        r.dead_wins += set
            .iter()
            .filter(|(a, b)| near(*a as usize) && near(*b as usize))
            .count();
        if let Some(m) = set
            .iter()
            .map(|(a, b)| (*a).max(*b) as f64 * COMBO_DELAY_STEP)
            .reduce(f64::min)
        {
            r.nearest_win_s = Some(r.nearest_win_s.map_or(m, |c| c.min(m)));
        }
        if s == 0 {
            r.default_wins = set.len();
        }
        if !set.is_empty() {
            r.settings_with_wins += 1;
        }
        r.peak_wins = r.peak_wins.max(set.len());
        total += set.len();
        sets.push(set);
    }
    r.win_fraction = total as f64 / (r.settings * nd * nd) as f64;
    r.coupling = mean_jaccard(&sets);
    r.win_sets = sets
        .iter()
        .map(|st| st.iter().map(|(a, b)| vec![*a, *b]).collect())
        .collect();
    r.setting_values = match &level.rules {
        Rules::Synchronize { dial: Some(v), .. } => v.clone(),
        _ => (0..specs.len()).map(|i| i as f64).collect(),
    };
    r.blind_setting_fraction = r.settings_with_wins as f64 / r.settings as f64;
    // the anchor reader's pick: the settings whose best common arrival time is within `ANCHOR_TIE_S` of the best
    let best = gaps.iter().copied().fold(f64::INFINITY, f64::min);
    if best.is_finite() {
        let tied: Vec<usize> = (0..gaps.len())
            .filter(|&i| gaps[i] <= best + ANCHOR_TIE_S)
            .collect();
        let rate = tied.iter().filter(|&&i| !sets[i].is_empty()).count() as f64 / tied.len() as f64;
        r.informed_rate = Some(rate);
        r.informed_setting = tied[0] as f64;
        r.informed_admits_win = rate >= 0.5;
        r.informed_plan_fraction = 0.0;
    }
    r.informed_measured = true;
    r.informed_reader = "anchor";
    r.reader_scores = gaps.clone();
    r.plan_space = nd * nd;
    r
}

// ------------------------------------------------------------------ entry points
/// Phases scanned for a Tempo level with a dial: this many evenly spaced launch phases per period.
pub const TEMPO_PHASES: usize = 240;

/// A Tempo level with a dial: the control is the dial setting (setting 0 is the default) and the plan is the launch
/// phase. `none_wins` counts settings at which launching at phase 0 wins (the "plan" nobody chose), `default_wins`
/// the winning phases at the default setting, `dead_wins` the winning phases within 1.5 s of phase 0 at any setting.
pub fn tempo_report(level: &Level) -> ComboReport {
    let Rules::Tempo {
        start,
        period,
        goal,
        dial: Some(levels),
        probe: None,
    } = &level.rules
    else {
        panic!("not a Tempo level with a dial")
    };
    let n = TEMPO_PHASES;
    let mut r = ComboReport {
        axis: "dial setting",
        settings: levels.len(),
        default_setting: 0.0,
        dead_settings: 1,
        ..Default::default()
    };
    let near = |i: usize| {
        let ph = *period * i as f64 / n as f64;
        ph.min(*period - ph) <= 1.5
    };
    let mut win_sets: Vec<BTreeSet<Vec<u8>>> = vec![];
    let mut per_setting = vec![0usize; levels.len()];
    for (si, &lv) in levels.iter().enumerate() {
        let f = level.field.with_intensity(lv);
        let wins: Vec<usize> = (0..n)
            .filter(|&i| {
                level.reached_goal(&level.run(&f, *start, *period * i as f64 / n as f64), *goal)
            })
            .collect();
        if wins.contains(&0) {
            r.none_wins += 1;
        }
        r.dead_wins += wins.iter().filter(|&&i| near(i)).count();
        per_setting[si] = wins.len();
        win_sets.push(
            wins.iter()
                .map(|&i| vec![(i % 256) as u8, (i / 256) as u8])
                .collect(),
        );
    }
    r.default_wins = per_setting[0];
    r.settings_with_wins = per_setting.iter().filter(|&&c| c > 0).count();
    r.win_fraction = per_setting.iter().sum::<usize>() as f64 / (n * levels.len()) as f64;
    r.coupling = mean_jaccard(&win_sets);
    r.win_sets = win_sets.clone();
    r.setting_values = levels.clone();
    r.peak_wins = per_setting.iter().copied().max().unwrap_or(0);
    r.blind_setting_fraction = r.settings_with_wins as f64 / levels.len() as f64;
    // The reader of a Tempo level with a dial (there is one probe, so there is no common arrival time to anchor on):
    // at each dial setting launch at twelve phases a second apart, as a player scrubbing the clock would, and take the
    // setting where one of those runs comes nearest to the target. Settings tied within 0.1 are counted by the share
    // of them that admit a win.
    let c = level.regions[*goal].center;
    let near_scores: Vec<f64> = levels
        .iter()
        .map(|&lv| {
            let f = level.field.with_intensity(lv);
            (0..*period as usize)
                .map(|k| {
                    level
                        .run(&f, *start, k as f64)
                        .points
                        .iter()
                        .map(|p| p.dist(c))
                        .fold(f64::INFINITY, f64::min)
                })
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    let best = near_scores.iter().copied().fold(f64::INFINITY, f64::min);
    let tied: Vec<usize> = (0..levels.len())
        .filter(|&i| near_scores[i] <= best + 0.1)
        .collect();
    let rate = tied.iter().filter(|&&i| per_setting[i] > 0).count() as f64 / tied.len() as f64;
    r.informed_rate = Some(rate);
    r.informed_setting = levels[tied[0]];
    r.informed_admits_win = rate >= 0.5;
    r.informed_measured = true;
    r.informed_reader = "nearest approach";
    r.reader_scores = near_scores.clone();
    r.plan_space = n;
    r
}

pub fn report_for(level: &Level, step: f64) -> ComboReport {
    match &level.rules {
        Rules::Shape { .. } => shape_report(level, step),
        Rules::Steer { .. } => steer_report(level),
        Rules::Synchronize { .. } => sync_report(level, step),
        Rules::Tempo { .. } => tempo_report(level),
        _ => panic!("not a two-decision combination level"),
    }
}

/// For each of the four moves of the target and obstacle by `MOVE`: does the ablation still hold?
pub fn robustness(level: &Level, step: f64) -> Vec<((f64, f64), bool)> {
    [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)]
        .iter()
        .map(|&(dx, dy)| {
            (
                (dx, dy),
                report_for(&shifted(level, dx, dy), step).ablation_holds(),
            )
        })
        .collect()
}

/// A Steer level in which the player chooses the launch phase *and* places a source before spending the gust (`cmb-31`).
/// The one-control report (`steer_report`) scans one setting at a time and would scan the phases with no source placed,
/// so these levels are measured by `three_way` instead.
pub fn is_three_way_steer(level: &Level) -> bool {
    matches!(
        &level.rules,
        Rules::Steer {
            period: Some(_),
            sources: Some(_),
            start_zone: None,
            dial: None,
            companion: None,
            ..
        }
    )
}

/// Launch phases of the coarse scan used by `solvable` for a three-decision Steer level (every 0.5 s of a 12 s period).
const THREE_WAY_SOLVABLE_PHASES: usize = 24;

pub fn solvable(level: &Level) -> bool {
    if is_three_way_steer(level) {
        return three_way(level, THREE_WAY_SOLVABLE_PHASES, 1.0, false).wins > 0;
    }
    report_for(level, SITE_STEP).settings_with_wins > 0
}

pub fn summarize(level: &Level) -> String {
    if is_three_way_steer(level) {
        let r = three_way(level, THREE_WAY_SOLVABLE_PHASES, 1.0, false);
        return format!(
            "{} winning plans over {} launch phases; all three decisions needed: {}; phase window {}, blind phases {:.2}, blind sources {:.2}, pair fill {:.2}, peak {} plans",
            r.wins,
            THREE_WAY_SOLVABLE_PHASES,
            r.all_needed(),
            r.phase_window(),
            r.blind_phase_fraction(),
            r.blind_source_fraction(),
            r.pair_fill(),
            r.peak_plans
        );
    }
    let r = report_for(level, SITE_STEP);
    format!(
        "{} settings admit a win out of {}; empty-plan wins {}, wins at default {}, wins within the dead band {}; win fraction {:.2}%, coupling {:.2}; informed setting {:.2} admits a win: {}",
        r.settings_with_wins, r.settings, r.none_wins, r.default_wins, r.dead_wins, 100.0 * r.win_fraction, r.coupling, r.informed_setting, r.informed_admits_win
    )
}

/// Markdown report for `cargo run --release --bin report -- --combo`.
pub fn report(levels: &[Level]) -> String {
    let mut s = String::from("# Combination validation report\n\nGenerated by `cargo run --release --bin report -- --combo > docs/COMBO_VALIDATION.md`. See `docs/07-combinations.md` for the bar each level is held to.\n\nEvery number comes from the real simulation. Source searches use a 0.3 lattice of legal sites; phase levels try 24 launch phases (every 0.5 s) and dial levels 13 settings.\n\n");
    s.push_str("| level | control | settings with a win | empty-plan wins | wins at default | wins in dead band | win % of (setting, plan) | coupling | informed setting admits a win | robust to moved geometry |\n|---|---|---|---|---|---|---|---|---|---|\n");
    let mut protocol_rows = String::new();
    let mut reader_rows = String::new();
    let mut extra_rows = String::new();
    for l in levels {
        let r = report_for(l, SITE_STEP);
        let rob = robustness(l, SITE_STEP);
        {
            let e = extra_measures(l, &r, true);
            let f = e.failures();
            let opt =
                |x: Option<f64>, p: usize| x.map_or("n/a".to_string(), |v| format!("{v:.p$}"));
            extra_rows.push_str(&format!(
                "| {} {} | {} | {} | {:.0}% | {} | {} | {}/4 | {} | {} |\n",
                l.id,
                l.title,
                opt(e.prune, 3),
                opt(e.wrong_reader_over_blind, 1),
                100.0 * e.ten_launch_blind,
                e.tolerance
                    .map_or("n/a".to_string(), |v| format!("{:.0}%", 100.0 * v)),
                e.one_step_survival
                    .map_or("n/a".to_string(), |v| format!("{:.0}%", 100.0 * v)),
                e.moved_target,
                e.moved_obstacle
                    .map_or("no obstacle".to_string(), |v| format!("{v}/4")),
                if f.is_empty() {
                    "none".to_string()
                } else {
                    f.join("; ")
                }
            ));
        }
        if !r.win_sets.is_empty() && r.informed_measured {
            reader_rows.push_str(&format!(
                "| {} {} | {} | {} | {:.2} |\n",
                l.id,
                l.title,
                r.informed_reader,
                match r.informed_rate {
                    Some(x) => format!("{:.0}% of the best-scoring settings win", 100.0 * x),
                    None => format!(
                        "the pick wins: {}",
                        if r.informed_admits_win { "yes" } else { "no" }
                    ),
                },
                r.blind_setting_fraction
            ));
        }
        if !r.win_sets.is_empty() {
            let p = protocol_of(l, &r);
            let f = p.failures();
            protocol_rows.push_str(&format!(
                "| {} {} | {:.2} | {} | {} | {:.2} | {} | {} | {:.2} | {} |\n",
                l.id,
                l.title,
                p.fill_ratio,
                p.longest_window,
                if p.interior { "yes" } else { "no" },
                p.blind_fraction,
                p.informed_over_blind
                    .map_or("not measured".to_string(), |x| format!("{x:.1}")),
                p.spearman.map_or("n/a".to_string(), |x| format!("{x:.2}")),
                p.coupling,
                if f.is_empty() {
                    "none".to_string()
                } else {
                    f.join("; ")
                }
            ));
        }
        s.push_str(&format!(
            "| {} {} | {} | {}/{} | {} | {} | {} | {:.2} | {:.2} | {} | {}/4 |\n",
            l.id,
            l.title,
            r.axis,
            r.settings_with_wins,
            r.settings,
            r.none_wins,
            r.default_wins,
            r.dead_wins,
            100.0 * r.win_fraction,
            r.coupling,
            if !r.informed_measured {
                "not measured"
            } else if r.informed_admits_win {
                "yes"
            } else {
                "no"
            },
            rob.iter().filter(|(_, ok)| *ok).count()
        ));
    }
    s.push_str("\n## Protocol measures\n\nThe measures of the protocol that follow from a level's win sets (`validate_combo::protocol`; docs/07-combinations.md, \"The protocol, as far as it is implemented\"). Thresholds: fill ratio at most 0.5, a window of at least 3 adjacent settings, an interior band, |Spearman| at most 0.8 (Tempo only), a random setting admitting a win at most half the time, informed at least 4 times blind where it is measured, coupling at least 0.5. `cmb-24`, which has not been redesigned, is expected to fail some of them; a test pins exactly which (`cmb-10` and `cmb-11` were redesigned and now pass).\n\n| level | fill | window | interior | blind | informed / blind | spearman | coupling | measures that fail |\n|---|---|---|---|---|---|---|---|---|\n");
    s.push_str(&protocol_rows);
    s.push_str("\n### Informed readers\n\nThe reader behind each *informed / blind* figure: its rate of finding a setting that admits a win, over the share of settings that admit one (`blind`). *Anchor* (Synchronize): release each probe alone at every 1 s of delay, read when it arrives, pick the common arrival time the two come closest to, and solve each probe alone for it; the settings whose best common time is within 0.1 s of the best are tied and the rate is the share of them that admit a win. *Nearest approach* (Tempo with a dial, one probe, so no common time): launch at twelve phases a second apart at each setting and take the setting where a run comes nearest to the target. *Gust-free scan* (Steer): the setting at which a gust-free run ends nearest the goal (with a drone, the setting at which the drone's arrival is nearest the time a gust-free run is nearest the goal).\n\n| level | reader | rate | blind |\n|---|---|---|---|\n");
    s.push_str(&reader_rows);
    s.push_str("\n### The second group of measures\n\nDefinitions in `validate_combo::ExtraMeasures` and docs/07-combinations.md (\"The second group of measures\"). *Prune*: winning pairs over the smaller single-condition set (at most 0.6). *Wrong reader / blind*: the informed reader run backwards finds a winning setting this many times as often as a random one (at most 2). *Ten blind launches*: the chance that ten random (setting, plan) launches include a win (below 50%). *Tolerance*: the share of settings within the estimate error (0.5 s of phase or drone release, 0.3 of start position) of the reader's winning picks that still admit a win (at least 80%; n/a for a categorical control, which includes a dial because its settings are a row of numbered buttons, and for a level without win sets). *One-step survival* (dials only, reported without a threshold): the share of the one-step neighbours of the winning settings that also win; for a window of w adjacent settings it is (w - 1) / w, so 67% at w = 3. *Target moved*, *obstacle moved*: of the four moves by 0.3 of the target alone and of the obstacles alone, how many keep the ablation.\n\n| level | prune | wrong reader / blind | ten blind launches | tolerance | one-step survival (dial) | target moved | obstacle moved | measures that fail |\n|---|---|---|---|---|---|---|---|---|\n");
    s.push_str(&extra_rows);
    s
}

/// The measures of the combination protocol that follow from a level's win sets (docs/07-combinations.md, "The
/// protocol"): how far the winning (setting, plan) pairs are from a product, how wide and where the winning band of
/// settings is, whether the two controls trade off along a diagonal, and how often a random setting admits a win.
#[derive(Clone, Debug, Default)]
pub struct ProtocolReport {
    /// |W| / (|settings with a win| x |plans that win anywhere|): 1 means W is a product of two independent choices.
    pub fill_ratio: f64,
    /// The longest run of adjacent winning settings, in the order of their values.
    pub longest_window: usize,
    /// No winning setting is the lowest or the highest setting.
    pub interior: bool,
    /// Spearman correlation of the winning (setting value, phase) pairs; only for Tempo levels, where both are ordinal.
    pub spearman: Option<f64>,
    /// Share of settings that admit a win (what a random setting achieves).
    pub blind_fraction: f64,
    /// How many times better an informed scan is than a random setting, when the informed scan was measured.
    pub informed_over_blind: Option<f64>,
    pub coupling: f64,
}

impl ProtocolReport {
    /// The names of the protocol measures that fail, with their thresholds.
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if self.fill_ratio > 0.5 {
            f.push("fill ratio above 0.5 (winning pairs look like a product)");
        }
        if self.longest_window < 3 {
            f.push("winning window narrower than 3 adjacent settings");
        }
        if !self.interior {
            f.push("winning band touches an end of the dial");
        }
        if self.spearman.is_some_and(|s| s.abs() > 0.8) {
            f.push("winning pairs lie on a thin diagonal (|Spearman| above 0.8)");
        }
        if self.blind_fraction > 0.5 {
            f.push("a random setting admits a win more than half the time");
        }
        if self.informed_over_blind.is_some_and(|x| x < 4.0) {
            f.push("informed scan less than 4x a random setting");
        }
        if self.coupling < 0.5 {
            f.push("coupling below 0.5");
        }
        f
    }
}

fn ranks(v: &[f64]) -> Vec<f64> {
    let mut idx: Vec<usize> = (0..v.len()).collect();
    idx.sort_by(|&a, &b| v[a].partial_cmp(&v[b]).unwrap());
    let mut r = vec![0.0; v.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && v[idx[j + 1]] == v[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0;
        for k in i..=j {
            r[idx[k]] = avg;
        }
        i = j + 1;
    }
    r
}

fn spearman(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() < 3 {
        return None;
    }
    let (rx, ry) = (ranks(x), ranks(y));
    let n = x.len() as f64;
    let (mx, my) = (rx.iter().sum::<f64>() / n, ry.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for i in 0..x.len() {
        sxy += (rx[i] - mx) * (ry[i] - my);
        sxx += (rx[i] - mx).powi(2);
        syy += (ry[i] - my).powi(2);
    }
    if sxx == 0.0 || syy == 0.0 {
        return None;
    }
    Some(sxy / (sxx * syy).sqrt())
}

/// The protocol measures for a level that has a pre-run control and a plan (a dial, start slots or a launch phase with a
/// plan). Panics for levels whose report has no win sets (Shape levels).
pub fn protocol(level: &Level) -> ProtocolReport {
    let r = report_for(level, SITE_STEP);
    assert!(
        !r.win_sets.is_empty(),
        "this level's report has no win sets"
    );
    protocol_of(level, &r)
}

/// The protocol measures from a report already computed for `level`. The report must have win sets (the Shape levels'
/// reports have none).
pub fn protocol_of(level: &Level, r: &ComboReport) -> ProtocolReport {
    let n = r.win_sets.len();
    let values: Vec<f64> = if r.setting_values.len() == n {
        r.setting_values.clone()
    } else {
        (0..n).map(|i| i as f64).collect()
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| values[a].partial_cmp(&values[b]).unwrap());
    let wins: Vec<bool> = order.iter().map(|&i| !r.win_sets[i].is_empty()).collect();
    let (mut run, mut longest) = (0usize, 0usize);
    for &w in &wins {
        run = if w { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let total: usize = r.win_sets.iter().map(|s| s.len()).sum();
    let proj_a = r.win_sets.iter().filter(|s| !s.is_empty()).count();
    let mut plans: BTreeSet<&Vec<u8>> = BTreeSet::new();
    for s in &r.win_sets {
        plans.extend(s.iter());
    }
    let fill = if proj_a * plans.len() == 0 {
        0.0
    } else {
        total as f64 / (proj_a * plans.len()) as f64
    };
    let spearman_v = if matches!(level.rules, Rules::Tempo { .. }) {
        let (mut xs, mut ys) = (vec![], vec![]);
        for (si, s) in r.win_sets.iter().enumerate() {
            for p in s {
                xs.push(values[si]);
                ys.push(p[0] as f64 + 256.0 * p[1] as f64);
            }
        }
        spearman(&xs, &ys)
    } else {
        None
    };
    let blind = r.settings_with_wins as f64 / n as f64;
    ProtocolReport {
        fill_ratio: fill,
        longest_window: longest,
        interior: !wins.first().copied().unwrap_or(false) && !wins.last().copied().unwrap_or(false),
        spearman: spearman_v,
        blind_fraction: blind,
        informed_over_blind: if r.informed_measured && blind > 0.0 {
            // the reader's rate of finding a winning setting over the rate of a random one; for the Steer scan (one
            // pick) the rate is 1 when the pick wins and 0 when it does not
            Some(
                r.informed_rate
                    .unwrap_or(if r.informed_admits_win { 1.0 } else { 0.0 })
                    / blind,
            )
        } else {
            None
        },
        coupling: r.coupling,
    }
}

// ------------------------------------------------------------------ the second group of protocol measures
/// The prune measure: |W| over the smaller single-condition set, at most this.
pub const PRUNE_MAX: f64 = 0.6;
/// The wrong reader finds a winning setting at most this many times as often as a random setting.
pub const WRONG_READER_MAX: f64 = 2.0;
/// Launches of the blind sweep, and the success rate that is too high for it.
pub const BLIND_LAUNCHES: i32 = 10;
pub const BLIND_SWEEP_MAX: f64 = 0.5;
/// The reader's estimate of the control may be off by this much and must still find a win, for at least `TOLERANCE_MIN`
/// of the cases: seconds of phase (or of drone release), world units of start position (not a dial: a row of numbered
/// buttons is categorical, see `ExtraMeasures::one_step_survival`).
pub const TOL_PHASE_S: f64 = 0.5;
pub const TOL_POSITION: f64 = 0.3;
pub const TOLERANCE_MIN: f64 = 0.8;

/// The measures of the protocol that the first group (`ProtocolReport`) does not have, for a level with a pre-run
/// control and a plan. Definitions (docs/07-combinations.md, "The second group of measures"):
/// - `prune`: the pairs (setting, plan) that win, over the smaller of two single-condition sets: the pairs whose setting
///   admits some win (any plan) and the pairs whose plan wins at some setting (any setting). Each condition alone leaves
///   a large set; the two together must prune it: at most 0.6.
/// - `wrong_reader_over_blind`: the informed reader run backwards (it takes the finite-scoring setting it ranks worst,
///   ties counted as for the informed reader) finds a winning setting at most 2 times as often as a random setting.
/// - `ten_launch_blind`: the chance that ten blind launches (a random setting and a random plan each) include a win,
///   `1 - (1 - win fraction)^10`; below 0.5.
/// - `tolerance`: the settings the informed reader picks and is right about, moved by the estimation error of the
///   control (0.5 s of phase or drone release, 0.3 of start position): the share of the moved settings that still admit
///   a win; at least 0.8. `None` for a categorical control: a source, a slot, and a dial, which is a row of numbered
///   buttons (for a dial `one_step_survival` is reported instead; see the field).
/// - `moved_target`, `moved_obstacle`: of the four moves by 0.3 (right, left, up, down) of the target alone, and of the
///   obstacles (hazards) alone, how many keep the ablation; `None` when the level has no obstacle.
#[derive(Clone, Debug, Default)]
pub struct ExtraMeasures {
    pub prune: Option<f64>,
    pub wrong_reader_over_blind: Option<f64>,
    pub ten_launch_blind: f64,
    pub tolerance: Option<f64>,
    /// For a dial (a row of numbered buttons, so a categorical control for `tolerance`): the share of the one-step
    /// neighbours of the winning settings that also win, over all winning settings in the order of the dial's values. For
    /// a window of w adjacent settings it is (w - 1) / w (67% at w = 3, 80% at w = 5). Reported, with no threshold: the
    /// bar on the window (at least 3 adjacent settings) is the protocol's own.
    pub one_step_survival: Option<f64>,
    pub moved_target: usize,
    pub moved_obstacle: Option<usize>,
}

impl ExtraMeasures {
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if self.prune.is_some_and(|x| x > PRUNE_MAX) {
            f.push("prune ratio above 0.6");
        }
        if self
            .wrong_reader_over_blind
            .is_some_and(|x| x > WRONG_READER_MAX)
        {
            f.push("wrong reader above 2x a random setting");
        }
        if self.ten_launch_blind >= BLIND_SWEEP_MAX {
            f.push("ten blind launches find a win at least half the time");
        }
        if self.tolerance.is_some_and(|x| x < TOLERANCE_MIN) {
            f.push("reader tolerance to an off estimate below 80%");
        }
        if self.moved_target < 4 {
            f.push("ablation fails with the target moved");
        }
        if self.moved_obstacle.is_some_and(|x| x < 4) {
            f.push("ablation fails with an obstacle moved");
        }
        f
    }
}

/// The level with only the regions of `kind` moved by `(dx, dy)`.
pub fn shifted_kind(level: &Level, dx: f64, dy: f64, kind: crate::sim::RegionKind) -> Level {
    let mut l = level.clone();
    for r in &mut l.regions {
        if r.kind == kind {
            r.center = r.center + V2 { x: dx, y: dy };
        }
    }
    l
}

/// The four moves by `MOVE` of the regions of `kind` alone that keep the ablation, and `None` if there is no such region.
pub fn moved_kind(level: &Level, step: f64, kind: crate::sim::RegionKind) -> Option<usize> {
    if !level.regions.iter().any(|r| r.kind == kind) {
        return None;
    }
    Some(
        [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)]
            .iter()
            .filter(|&&(dx, dy)| {
                report_for(&shifted_kind(level, dx, dy, kind), step).ablation_holds()
            })
            .count(),
    )
}

/// Distance between two settings in the control's own unit, or `None` for a categorical control.
fn setting_distance(level: &Level, r: &ComboReport) -> Option<Box<dyn Fn(usize, usize) -> f64>> {
    let v = r.setting_values.clone();
    match axis_of(level)? {
        Axis::Phase(p) => Some(Box::new(move |a, b| {
            let d = (v[a] - v[b]).abs().rem_euclid(p);
            d.min(p - d) / TOL_PHASE_S
        })),
        Axis::Slots(_, "drone release") => {
            Some(Box::new(move |a, b| (v[a] - v[b]).abs() / TOL_PHASE_S))
        }
        Axis::Start(z, d) => {
            let pts: Vec<V2> = v.iter().map(|&i| start_points(z, d)[i as usize]).collect();
            Some(Box::new(move |a, b| pts[a].dist(pts[b]) / TOL_POSITION))
        }
        _ => None,
    }
}

/// The second group of measures for a level whose report has win sets. Runs the eight moved-geometry reports, so it
/// takes as long as eight reports; `with_moved = false` skips them (the moved counts are then 4 and `None`).
pub fn extra_measures(level: &Level, r: &ComboReport, with_moved: bool) -> ExtraMeasures {
    let n = r.win_sets.len();
    let mut m = ExtraMeasures::default();
    let blind = r.settings_with_wins as f64 / r.settings.max(1) as f64;
    m.ten_launch_blind = 1.0 - (1.0 - r.win_fraction).powi(BLIND_LAUNCHES);
    if n > 0 && r.plan_space > 0 {
        let total: usize = r.win_sets.iter().map(|s| s.len()).sum();
        let mut plans: BTreeSet<&Vec<u8>> = BTreeSet::new();
        for s in &r.win_sets {
            plans.extend(s.iter());
        }
        let a = r.settings_with_wins * r.plan_space;
        let b = n * plans.len();
        if a.min(b) > 0 {
            m.prune = Some(total as f64 / a.min(b) as f64);
        }
    }
    if r.reader_scores.len() == n && n > 0 && blind > 0.0 {
        let tie = if r.informed_reader == "anchor" {
            ANCHOR_TIE_S
        } else {
            0.1
        };
        // wrong reader: the worst finite score
        if let Some(worst) = r
            .reader_scores
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .reduce(f64::max)
        {
            let tied: Vec<usize> = (0..n)
                .filter(|&i| r.reader_scores[i].is_finite() && r.reader_scores[i] >= worst - tie)
                .collect();
            let rate = tied.iter().filter(|&&i| !r.win_sets[i].is_empty()).count() as f64
                / tied.len() as f64;
            m.wrong_reader_over_blind = Some(rate / blind);
        }
        // tolerance of the informed reader's winning picks to an off estimate of the control
        if let (Some(dist), Some(best)) = (
            setting_distance(level, r),
            r.reader_scores
                .iter()
                .copied()
                .filter(|x| x.is_finite())
                .reduce(f64::min),
        ) {
            let picks: Vec<usize> = (0..n)
                .filter(|&i| r.reader_scores[i] <= best + tie && !r.win_sets[i].is_empty())
                .collect();
            let (mut ok, mut cases) = (0usize, 0usize);
            for &i in &picks {
                for j in 0..n {
                    if j != i && dist(i, j) <= 1.0 + 1e-9 {
                        cases += 1;
                        if !r.win_sets[j].is_empty() {
                            ok += 1;
                        }
                    }
                }
            }
            if cases > 0 {
                m.tolerance = Some(ok as f64 / cases as f64);
            }
        }
    }
    if matches!(axis_of(level), Some(Axis::Slots(_, "dial setting"))) && n > 0 {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| r.setting_values[a].total_cmp(&r.setting_values[b]));
        let (mut wins, mut neighbours) = (0usize, 0usize);
        for (k, &i) in order.iter().enumerate() {
            if r.win_sets[i].is_empty() {
                continue;
            }
            for j in [k.wrapping_sub(1), k + 1] {
                if let Some(&nb) = order.get(j) {
                    neighbours += 1;
                    wins += usize::from(!r.win_sets[nb].is_empty());
                }
            }
        }
        if neighbours > 0 {
            m.one_step_survival = Some(wins as f64 / neighbours as f64);
        }
    }
    m.moved_target = 4;
    if with_moved {
        m.moved_target = moved_kind(level, SITE_STEP, crate::sim::RegionKind::Target).unwrap_or(4);
        m.moved_obstacle = moved_kind(level, SITE_STEP, crate::sim::RegionKind::Hazard);
    }
    m
}

// ------------------------------------------------------------------ Shape + Predict (`ShapeForecast`, cmb-33)
/// Measures of a Shape forecast level. A "share" is of the level's sets, each needing every forecast right. The readers
/// see only what a player sees: where each test source was and the height at which its probe left.
/// - `blind`: a random gate at each forecast.
/// - `side`: no tests; Shape's `reader_sites`, with the top and bottom gate as the target, says which side the source
///   sends the probe, and the player picks one of the gates on that side.
/// - `nearest`: sensible tests (three repeller, two attractor, one per equal part of the useful heights), each forecast
///   copied from the test of its kind nearest in height, mirrored if on the other side. Worst set.
/// - `rule_mean` / `rule_worst`: the same tests; a straight line through repeller shift against height, and "an
///   attractor leaves the probe at its own height" once a test has shown it.
/// - `beside`: sets passed by testing just outside each refused band and copying (favourable: no budget).
/// - `bunched`: three repeller tests inside one 0.4 stretch of height, plus one attractor test: share that passes,
///   averaged over all such stretches and sets.
/// - `decisive`: forecasts that some simple strategy gets wrong while getting the others right, the fewest over the sets.
/// - `moved_ok`: of the gates moved by 0.3 in four directions, how many keep `rule_worst`, `nearest` and `beside` in bounds.
#[derive(Clone, Debug, Default)]
pub struct ShapeForecastReport {
    pub sets: usize,
    pub blind: f64,
    pub side: f64,
    pub nearest: f64,
    pub rule_mean: f64,
    pub rule_worst: f64,
    pub beside: f64,
    pub bunched: f64,
    pub decisive: usize,
    pub moved_ok: usize,
}

pub const SF_RULE_MIN: f64 = 0.8;
pub const SF_NEAREST_MAX: f64 = 0.2;
pub const SF_BUNCHED_MAX: f64 = 0.25;
const SF_TRIALS: usize = 100;

impl ShapeForecastReport {
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if self.rule_worst < SF_RULE_MIN {
            f.push("the rule reader is below 80% on some set");
        }
        if self.nearest > SF_NEAREST_MAX {
            f.push("copying the nearest test passes some set");
        }
        if self.beside > 0.0 {
            f.push("testing beside the refused band passes some set");
        }
        if self.side < 2.0 * self.blind {
            f.push("the Shape reader is under twice blind");
        }
        if self.bunched > SF_BUNCHED_MAX {
            f.push("bunched tests pass too often");
        }
        if self.decisive < 2 {
            f.push("fewer than two forecasts ever decide alone");
        }
        if self.moved_ok < 4 {
            f.push("does not survive moved gates");
        }
        f
    }
}

/// A test as the player sees it: kind, source height, height at which the probe left.
type SfTest = (SourceKind, f64, f64);

struct Sf<'a> {
    spec: &'a ShapeSpec,
    exits: Vec<(f64, f64)>,
}

impl Sf<'_> {
    fn gate(&self, h: f64) -> Option<usize> {
        self.exits.iter().position(|&(y, r)| (h - y).abs() <= r)
    }
    fn test(&self, kind: SourceKind, x: f64, y: f64) -> SfTest {
        let t = self.spec.fly(&[Source {
            kind,
            pos: v2(x, y),
        }]);
        (kind, y, t.end().y)
    }
    fn nearest(&self, tests: &[SfTest], t: Source) -> Option<usize> {
        tests
            .iter()
            .filter(|s| s.0 == t.kind)
            .min_by(|a, b| {
                let d = |s: &SfTest| (s.1.abs() - t.pos.y.abs()).abs();
                d(a).total_cmp(&d(b))
            })
            .and_then(|s| self.gate(s.2 * s.1.signum() * t.pos.y.signum()))
    }
    fn rule(&self, tests: &[SfTest], t: Source) -> Option<usize> {
        if t.kind == SourceKind::Attractor {
            let seen = tests
                .iter()
                .any(|s| s.0 == t.kind && (s.2 - s.1).abs() < 0.15);
            return seen.then(|| self.gate(t.pos.y)).flatten();
        }
        // repeller: the shift away from the source, against its height
        let pts: Vec<(f64, f64)> = tests
            .iter()
            .filter(|s| s.0 == t.kind)
            .map(|s| (s.1.abs(), -s.1.signum() * s.2))
            .collect();
        if pts.len() < 2 {
            return None;
        }
        let m = pts.len() as f64;
        let mx = pts.iter().map(|p| p.0).sum::<f64>() / m;
        let my = pts.iter().map(|p| p.1).sum::<f64>() / m;
        let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
        let b = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / sxx.max(1e-9);
        let shift = (my + b * (t.pos.y.abs() - mx)).max(0.0);
        self.gate(-t.pos.y.signum() * shift)
    }
}

/// `(rule share, nearest share, beside passes, bunched share, every forecast decides alone)` for one set.
fn sf_set(
    sf: &Sf,
    targets: &[Source],
    truth: &[usize],
    guard: f64,
) -> (f64, f64, bool, f64, usize) {
    let refused = |k: SourceKind, d: f64| {
        targets
            .iter()
            .any(|t| t.kind == k && (d - t.pos.y.abs()).abs() < guard - 1e-9)
    };
    let mut seed = 11u64;
    let mut rnd = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    // which forecasts a strategy got right
    let marks = |f: &dyn Fn(Source) -> Option<usize>| -> Vec<bool> {
        targets
            .iter()
            .zip(truth)
            .map(|(&t, &g)| f(t) == Some(g))
            .collect()
    };
    let mut alone = vec![false; targets.len()];
    let mut note = |m: &[bool]| {
        if m.iter().filter(|r| !**r).count() == 1 {
            alone[m.iter().position(|r| !*r).unwrap()] = true;
        }
    };
    let (mut rule, mut near) = (0, 0);
    for _ in 0..SF_TRIALS {
        let mut tests = vec![];
        for (kind, lo, hi, parts) in [
            (SourceKind::Repeller, 0.2, 2.2, 3),
            (SourceKind::Attractor, 0.2, 1.8, 2),
        ] {
            let w = (hi - lo) / parts as f64;
            for part in 0..parts {
                for _ in 0..30 {
                    let d = ((lo + w * (part as f64 + rnd())) * 100.0_f64).round() / 100.0;
                    if !refused(kind, d) {
                        let side = if rnd() < 0.5 { -1.0 } else { 1.0 };
                        tests.push(sf.test(kind, -3.0 + 5.0 * rnd(), side * d));
                        break;
                    }
                }
            }
        }
        let r = marks(&|t| sf.rule(&tests, t));
        let n = marks(&|t| sf.nearest(&tests, t));
        note(&n);
        rule += r.iter().all(|x| *x) as usize;
        near += n.iter().all(|x| *x) as usize;
    }
    let mut beside = false;
    for side in [-1.0, 1.0] {
        let m = marks(&|t| {
            let d = (t.pos.y.abs() + side * guard).max(0.05);
            let s = sf.test(t.kind, 0.0, d * t.pos.y.signum());
            sf.gate(s.2)
        });
        note(&m);
        beside |= m.iter().all(|x| *x);
    }
    let attractor: Vec<SfTest> = (4..=32)
        .map(|i| i as f64 * 0.05)
        .find(|&d| !refused(SourceKind::Attractor, d))
        .map(|d| sf.test(SourceKind::Attractor, 0.0, d))
        .into_iter()
        .collect();
    let (mut passed, mut stretches) = (0, 0);
    for i in 2..=18 {
        let lo = i as f64 * 0.1;
        let free: Vec<f64> = (0..=40)
            .map(|j| lo + j as f64 * 0.01)
            .filter(|&d| !refused(SourceKind::Repeller, d))
            .collect();
        if free.len() < 11 {
            continue;
        }
        let mut tests = attractor.clone();
        for d in [free[0], free[free.len() / 2], free[free.len() - 1]] {
            tests.push(sf.test(SourceKind::Repeller, 0.0, d));
        }
        let m = marks(&|t| sf.rule(&tests, t));
        note(&m);
        stretches += 1;
        passed += m.iter().all(|x| *x) as usize;
    }
    (
        rule as f64 / SF_TRIALS as f64,
        near as f64 / SF_TRIALS as f64,
        beside,
        passed as f64 / stretches.max(1) as f64,
        alone.iter().filter(|a| **a).count(),
    )
}

/// The measures with the gates where `spec.level` puts them; the moved-gate check is left at 0.
fn sf_measure(spec: &ShapeSpec) -> ShapeForecastReport {
    let f = spec.forecast.as_ref().expect("a forecast level");
    let exits = spec.level.exits();
    let sf = Sf {
        spec,
        exits: exits
            .iter()
            .map(|&e| (spec.level.regions[e].center.y, spec.level.regions[e].radius))
            .collect(),
    };
    let mut r = ShapeForecastReport {
        sets: f.pool.len(),
        rule_worst: 1.0,
        decisive: usize::MAX,
        ..Default::default()
    };
    let n = f.pool.len() as f64;
    let path = spec.fly(&[]);
    for set in &f.pool {
        let targets: Vec<Source> = set
            .iter()
            .map(|&(kind, pos)| Source { kind, pos })
            .collect();
        let Some(truth) = targets
            .iter()
            .map(|&t| spec.exit_of(t))
            .collect::<Option<Vec<_>>>()
        else {
            r.rule_worst = 0.0;
            continue;
        };
        let mut side = 1.0;
        for (&t, &g) in targets.iter().zip(&truth) {
            let mut one = spec.clone();
            one.zones = vec![Zone::Rect(Rect {
                min: t.pos,
                max: t.pos,
            })];
            // Seen from upstream every middle gate is "straight ahead" to the Shape reader, so it is asked about the two
            // outermost gates only: which side does this source send the probe? Then one of the gates on that side.
            let mut towards = |i: usize| {
                one.goal = exits[i];
                reader_sites(&one, &path, 0.05)
                    .iter()
                    .any(|c| c.0 == t.kind)
            };
            let (up, down) = (towards(0), towards(exits.len() - 1));
            let (half, mid) = (exits.len() / 2, exits.len() / 2);
            let meant = match (up, down) {
                (true, false) => 0..half,
                (false, true) => mid + 1..exits.len(),
                _ => 0..exits.len(),
            };
            side *= if meant.contains(&g) {
                1.0 / meant.len() as f64
            } else {
                0.0
            };
        }
        let (rule, near, beside, bunched, alone) = sf_set(&sf, &targets, &truth, f.guard);
        r.blind += (1.0 / exits.len() as f64).powi(targets.len() as i32) / n;
        r.side += side / n;
        r.rule_mean += rule / n;
        r.rule_worst = r.rule_worst.min(rule);
        r.nearest = r.nearest.max(near);
        r.beside += beside as usize as f64 / n;
        r.bunched += bunched / n;
        r.decisive = r.decisive.min(alone);
    }
    r
}

pub fn shape_forecast_report(level: &Level) -> ShapeForecastReport {
    let spec = ShapeSpec::from_level(level);
    let mut r = sf_measure(&spec);
    r.moved_ok = [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)]
        .iter()
        .filter(|&&(dx, dy)| {
            let moved =
                ShapeSpec::from_level(&shifted_kind(level, dx, dy, crate::sim::RegionKind::Exit));
            let m = sf_measure(&moved);
            m.rule_worst >= SF_RULE_MIN && m.nearest <= SF_NEAREST_MAX && m.beside == 0.0
        })
        .count();
    r
}

pub fn shape_forecast_solvable(level: &Level) -> bool {
    let spec = ShapeSpec::from_level(level);
    spec.forecast.as_ref().is_some_and(|f| {
        !f.pool.is_empty()
            && f.pool.iter().all(|s| {
                s.iter()
                    .all(|&(kind, pos)| spec.exit_of(Source { kind, pos }).is_some())
            })
    })
}

pub fn shape_forecast_summary(level: &Level) -> String {
    let r = shape_forecast_report(level);
    format!(
        "sets={} blind={:.2}% shape reader={:.1}% nearest(worst)={:.0}% rule mean/worst={:.0}%/{:.0}% moved ok={}/4",
        r.sets,
        100.0 * r.blind,
        100.0 * r.side,
        100.0 * r.nearest,
        100.0 * r.rule_mean,
        100.0 * r.rule_worst,
        r.moved_ok
    )
}

/// The Markdown section of the report for the Shape forecast levels.
pub fn shape_forecast_section(levels: &[Level]) -> String {
    if levels.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n### Forecast levels (Shape + Predict)\n\nEach figure is a share of the level's forecast sets with every forecast right (`validate_combo::shape_forecast_report`, which defines the readers). *Blind*: random gates. *Shape reader*: no tests, `reader_sites` for the side only. *Nearest* and *rule*: five tests spread over the useful heights. *Bunched*: repeller tests within 0.4 of height. *Decisive*: forecasts that some simple strategy fails alone. The sets were selected to pass these measures, so they are not evidence about players.\n\n| level | sets | blind | Shape reader | nearest (worst set) | rule (mean / worst set) | beside the refused | bunched | decisive (min) | moved gates |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for l in levels {
        let r = shape_forecast_report(l);
        s.push_str(&format!(
            "| {} {} | {} | {:.2}% | {:.1}% | {:.0}% | {:.0}% / {:.0}% | {:.0}% | {:.0}% | {}/3 | {}/4 |\n",
            l.id,
            l.title,
            r.sets,
            100.0 * r.blind,
            100.0 * r.side,
            100.0 * r.nearest,
            100.0 * r.rule_mean,
            100.0 * r.rule_worst,
            100.0 * r.beside,
            100.0 * r.bunched,
            r.decisive,
            r.moved_ok
        ));
    }
    s
}

// ------------------------------------------------------------------ Experiment + Predict (`Challenge::Forecast`)
/// The measures for a forecast level (`cmb-26`). Every number is a share of the level's forecast sets (`pool`) that a
/// model of a player passes, with every forecast of the set right:
/// - `blind`: a random choice of exit at each forecast intensity, `(1 / choices)^targets`.
/// - `nearest`: tests spread evenly over the range, each forecast read off the nearest test (no rule).
/// - `rule_spread`: the same tests, but the player fits a straight line through the angle at which each test leaves the
///   field, against intensity, and reads the forecast off that line (the rule: the exit turns steadily around the field).
/// - `rule_shifted`: as `rule_spread` with every test moved by 0.15 (a player who does not pick the ideal intensities).
/// - `rule_clustered`: the same reader with all tests in the lowest fifth of the range (a poor choice of tests).
/// - `rule_random`: the same reader with tests at random intensities, the mean over `RANDOM_TRIALS` placements.
/// - `adjacent`: a player who tests right beside each forecast intensity (just outside the refused zone, on whichever side
///   suits, without regard to the budget: a favourable bound) and copies the neighbouring test's exit.
#[derive(Clone, Debug, Default)]
pub struct ForecastReport {
    pub sets: usize,
    pub targets: usize,
    pub choices: usize,
    pub budget: usize,
    pub blind: f64,
    pub nearest: f64,
    pub rule_spread: f64,
    pub rule_shifted: f64,
    pub rule_clustered: f64,
    pub rule_random: f64,
    /// The share of sets for which a player who tests right beside the forecast intensities (just outside the refused
    /// zone, either side, as many tests as needed) and reads each forecast off its neighbouring test gets every forecast right.
    pub adjacent: f64,
    /// The rule reader with one test placed at random in each equal part of the range (as many parts as tests, none inside a
    /// refused zone): what a sensible player who spreads the tests without care gets. The mean over the sets, and the worst set.
    pub rule_jitter: f64,
    pub rule_jitter_min: f64,
}

pub const JITTER_TRIALS: usize = 100;

pub const RANDOM_TRIALS: usize = 40;

/// The angle (radians) at which a run leaves, and the exit (or none) it leaves through.
fn leave(level: &Level, i: f64) -> (f64, Option<usize>) {
    let t = crate::modes::experiment::probe(level, i);
    let p = t.end();
    let exit = match t.outcome {
        crate::sim::Outcome::Reached(e) => Some(e),
        _ => None,
    };
    (p.y.atan2(p.x), exit)
}

/// The exit (or none) a straight ray from the centre at `angle` meets at the edge of the field.
fn exit_at_angle(level: &Level, angle: f64) -> Option<usize> {
    let (c, s) = (angle.cos(), angle.sin());
    let (b0, b1) = (level.bounds.min, level.bounds.max);
    let tx = if c.abs() < 1e-9 {
        f64::INFINITY
    } else if c > 0.0 {
        b1.x / c
    } else {
        b0.x / c
    };
    let ty = if s.abs() < 1e-9 {
        f64::INFINITY
    } else if s > 0.0 {
        b1.y / s
    } else {
        b0.y / s
    };
    let t = tx.min(ty);
    let p = V2 { x: c * t, y: s * t };
    level
        .exits()
        .into_iter()
        .find(|&e| p.dist(level.regions[e].center) <= level.regions[e].radius)
}

/// Tests placed by a strategy, none within `guard` of a forecast intensity (nudged away when one is).
fn place_tests(
    lo: f64,
    hi: f64,
    budget: usize,
    targets: &[f64],
    guard: f64,
    at: &dyn Fn(usize) -> f64,
) -> Vec<f64> {
    (0..budget)
        .map(|k| {
            let mut x = at(k).clamp(lo, hi);
            for t in targets {
                if (x - t).abs() < guard * 1.05 {
                    x = if x >= *t {
                        t + guard * 1.05
                    } else {
                        t - guard * 1.05
                    };
                }
            }
            x.clamp(lo, hi)
        })
        .collect()
}

/// The forecast of the rule reader (a straight line through the unwrapped leaving angle against intensity), or
/// `None` if it has fewer than two distinct tests.
pub fn rule_forecast(level: &Level, tests: &[f64], targets: &[f64]) -> Vec<Option<usize>> {
    let mut xs = tests.to_vec();
    xs.sort_by(|a, b| a.total_cmp(b));
    let ang: Vec<f64> = xs.iter().map(|&i| leave(level, i).0).collect();
    let mut un = vec![ang[0]];
    for k in 1..ang.len() {
        let mut d = ang[k] - ang[k - 1];
        while d > std::f64::consts::PI {
            d -= std::f64::consts::TAU;
        }
        while d < -std::f64::consts::PI {
            d += std::f64::consts::TAU;
        }
        un.push(un[k - 1] + d);
    }
    let n = xs.len() as f64;
    let (mx, my) = (xs.iter().sum::<f64>() / n, un.iter().sum::<f64>() / n);
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    let sxy: f64 = xs.iter().zip(&un).map(|(x, y)| (x - mx) * (y - my)).sum();
    let b = if sxx > 1e-12 { sxy / sxx } else { 0.0 };
    targets
        .iter()
        .map(|&t| exit_at_angle(level, my + b * (t - mx)))
        .collect()
}

pub fn truth_of(level: &Level, targets: &[f64]) -> Vec<Option<usize>> {
    targets.iter().map(|&t| leave(level, t).1).collect()
}

pub fn forecast_report(level: &Level) -> ForecastReport {
    let crate::level::Rules::Experiment {
        range,
        challenge:
            crate::level::Challenge::Forecast {
                budget,
                guard,
                pool,
                clock: None,
            },
        ..
    } = &level.rules
    else {
        panic!("not an intensity forecast level");
    };
    let (lo, hi) = *range;
    let choices = level.exits().len() + 1;
    let mut r = ForecastReport {
        sets: pool.len(),
        targets: pool.first().map_or(0, |p| p.len()),
        choices,
        budget: *budget,
        ..Default::default()
    };
    r.blind = (1.0 / choices as f64).powi(r.targets as i32);
    let spread = |k: usize| lo + (hi - lo) * (k as f64 + 0.5) / *budget as f64;
    // helpers closing over the level
    let nearest_ok = |tests: &[f64], set: &[f64], truth: &[Option<usize>]| -> bool {
        set.iter().zip(truth).all(|(t, tr)| {
            let near = tests
                .iter()
                .copied()
                .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
                .unwrap();
            leave(level, near).1 == *tr
        })
    };
    let rule_ok = |tests: &[f64], set: &[f64], truth: &[Option<usize>]| -> bool {
        rule_forecast(level, tests, set) == truth
    };
    let (mut nn, mut sp, mut sh, mut cl, mut rn, mut adj) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut jit_sum, mut jit_min) = (0.0f64, 1.0f64);
    for set in pool {
        let truth = truth_of(level, set);
        // one test at random in each equal part of the range, none inside a refused zone
        let mut js = 0x2545F4914F6CDD1Du64 ^ set[0].to_bits();
        let (mut okj, mut totj) = (0usize, 0usize);
        for _ in 0..JITTER_TRIALS {
            let mut tests = vec![];
            for q in 0..*budget {
                let (a, b) = (
                    lo + (hi - lo) * q as f64 / *budget as f64,
                    lo + (hi - lo) * (q + 1) as f64 / *budget as f64,
                );
                for _ in 0..20 {
                    js = js
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let x = a + (b - a) * ((js >> 33) as f64 / (1u64 << 31) as f64);
                    if set.iter().all(|t| (t - x).abs() >= *guard) {
                        tests.push(x);
                        break;
                    }
                }
            }
            if tests.len() >= 3 {
                totj += 1;
                okj += usize::from(rule_ok(&tests, set, &truth));
            }
        }
        let share = okj as f64 / totj.max(1) as f64;
        jit_sum += share;
        jit_min = jit_min.min(share);
        let beside = |t: f64, side: f64| leave(level, (t + side * guard * 1.05).clamp(lo, hi)).1;
        adj += usize::from(
            set.iter()
                .zip(&truth)
                .all(|(t, tr)| beside(*t, -1.0) == *tr || beside(*t, 1.0) == *tr),
        );
        let s0 = place_tests(lo, hi, *budget, set, *guard, &|k| spread(k));
        nn += usize::from(nearest_ok(&s0, set, &truth));
        sp += usize::from(rule_ok(&s0, set, &truth));
        let s1 = place_tests(lo, hi, *budget, set, *guard, &|k| spread(k) + 0.15);
        let s2 = place_tests(lo, hi, *budget, set, *guard, &|k| spread(k) - 0.15);
        sh += usize::from(rule_ok(&s1, set, &truth) && rule_ok(&s2, set, &truth));
        let c = place_tests(lo, hi, *budget, set, *guard, &|k| {
            lo + 0.2 * (hi - lo) * (k as f64 + 0.5) / *budget as f64
        });
        cl += usize::from(rule_ok(&c, set, &truth));
        // random placements from a fixed generator
        let mut state = 0x9E3779B97F4A7C15u64 ^ (set.len() as u64);
        for _ in 0..RANDOM_TRIALS {
            let draws: Vec<f64> = (0..*budget)
                .map(|_| {
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    lo + (hi - lo) * ((state >> 33) as f64 / (1u64 << 31) as f64)
                })
                .collect();
            let tests = place_tests(lo, hi, *budget, set, *guard, &|k| draws[k]);
            rn += usize::from(rule_ok(&tests, set, &truth));
        }
    }
    let n = pool.len().max(1) as f64;
    r.nearest = nn as f64 / n;
    r.rule_spread = sp as f64 / n;
    r.rule_shifted = sh as f64 / n;
    r.rule_clustered = cl as f64 / n;
    r.rule_random = rn as f64 / (n * RANDOM_TRIALS as f64);
    r.adjacent = adj as f64 / n;
    r.rule_jitter = jit_sum / n;
    r.rule_jitter_min = jit_min;
    r
}

/// The Markdown section for the forecast levels (Experiment + Predict) among `levels`, or an empty string if there are none.
pub fn forecast_section(levels: &[Level]) -> String {
    let mut s = String::new();
    let mut forecast_rows = String::new();
    for l in levels {
        if matches!(
            &l.rules,
            crate::level::Rules::Experiment {
                challenge: crate::level::Challenge::Forecast { clock: None, .. },
                ..
            }
        ) {
            let r = forecast_report(l);
            forecast_rows.push_str(&format!(
                "| {} {} | {} sets of {} | {} of {} | {:.1}% | {:.0}% | {:.0}% | {:.0}% | {:.0}% | {:.0}% | {:.0}% / {:.0}% | {:.0}% |\n",
                l.id,
                l.title,
                r.sets,
                r.targets,
                r.budget,
                r.choices,
                100.0 * r.blind,
                100.0 * r.nearest,
                100.0 * r.rule_spread,
                100.0 * r.rule_shifted,
                100.0 * r.rule_clustered,
                100.0 * r.rule_random,
                100.0 * r.rule_jitter,
                100.0 * r.rule_jitter_min,
                100.0 * r.adjacent
            ));
        }
    }
    if !forecast_rows.is_empty() {
        s.push_str("\n### Forecast levels (Experiment + Predict)\n\nEach figure is the share of the level's forecast sets for which a model of a player gets every forecast right (`validate_combo::forecast_report`). *Blind*: a random choice of exit at each forecast intensity. *Nearest*: four tests spread evenly, each forecast read off the nearest test (no rule). *Rule, spread*: the same tests, with a straight line fitted through the angle at which each run leaves the field against intensity. *Rule, shifted*: every test moved by 0.15 either way. *Rule, bunched*: all tests in the lowest fifth of the range. *Rule, random*: tests at random intensities (40 placements per set). *Rule, jittered*: one test at random in each fourth of the range (none inside a refused zone), the mean over the sets and the worst set. *Beside the refused*: a player who tests just outside each refused zone, on either side and without regard to the budget (a favourable bound), and copies the neighbouring test's exit. The sets were chosen to make nearest, bunched and beside-the-refused fail and spread, shifted and jittered pass.\n\n| level | forecast sets | tests / choices | blind | nearest | rule, spread | rule, shifted | rule, bunched | rule, random | rule, jittered (mean / worst set) | beside the refused |\n|---|---|---|---|---|---|---|---|---|---|---|\n");
        s.push_str(&forecast_rows);
    }
    s.push_str(&phase_markdown(levels));
    s
}

// ------------------------------------------------------------------ Predict + Tempo (a clocked `Forecast`, `cmb-46`)
/// The measures of one forecast set of a clocked forecast level. The bars are those of `examples/search_cmb45_47.rs`,
/// fixed before the first search run.
#[derive(Clone, Copy, Debug, Default)]
pub struct PhaseSet {
    /// The three forecasts are three different exits, each crossed within 70% of the exit's radius.
    pub distinct: bool,
    /// Every forecast differs from the exit at both of the nearest launch times that may be tested.
    pub no_copy: bool,
    /// Share of evenly spread test triples from which a sine fit of the crossing height gets all three forecasts.
    pub fit_spread: f64,
    /// The same reader with the three tests 0.5 s apart.
    pub fit_bunched: f64,
    /// Number of evenly spread triples that avoid every refused time.
    pub spread_placements: usize,
    /// Answers survive moving the start, the exits (0.15) and the launch time (0.15 s).
    pub stable: bool,
    /// Not a bar: share of spread triples from which copying the nearest test in time gets all three.
    pub nearest: f64,
}

impl PhaseSet {
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        for (ok, what) in [
            (self.distinct, "answers not three clear, different exits"),
            (self.no_copy, "a neighbouring test gives an answer away"),
            (
                self.spread_placements >= 4,
                "fewer than 4 spread test placements",
            ),
            (
                self.fit_spread >= 0.7,
                "fit reader, spread tests, under 70%",
            ),
            (
                self.fit_bunched <= 0.3,
                "fit reader, bunched tests, over 30%",
            ),
            (self.stable, "answers not stable"),
        ] {
            if !ok {
                f.push(what);
            }
        }
        f
    }
}

/// A clocked forecast level flown once at every launch time of its dial, so that many sets can be measured cheaply.
pub struct PhaseTable {
    level: Level,
    start: V2,
    period: f64,
    guard: f64,
    mid: f64,
    step: f64,
    /// Height at which the probe crosses the exit line, for launch time `i * CLOCK_STEP`.
    pub heights: Vec<f64>,
}

impl PhaseTable {
    pub fn new(level: &Level) -> Self {
        let crate::level::Rules::Experiment {
            start,
            challenge:
                crate::level::Challenge::Forecast {
                    guard,
                    clock: Some(period),
                    ..
                },
            ..
        } = &level.rules
        else {
            panic!("not a clocked forecast level");
        };
        let exits: Vec<&crate::sim::Region> =
            level.exits().iter().map(|&i| &level.regions[i]).collect();
        let x = exits[0].center.x;
        let n = (period / CLOCK_STEP).round() as usize;
        let cfg = level.sim_config();
        let heights = (0..n)
            .map(|i| {
                let t =
                    crate::sim::simulate(&level.field, *start, i as f64 * CLOCK_STEP, &[], &cfg);
                t.points.iter().find(|p| p.x >= x).map_or(f64::NAN, |p| p.y)
            })
            .collect();
        PhaseTable {
            start: *start,
            period: *period,
            guard: *guard,
            mid: exits[exits.len() / 2].center.y,
            step: 2.0 * exits[0].radius,
            heights,
            level: level.clone(),
        }
    }

    /// Exit number (0 = the top one) whose lane holds a height.
    fn lane(&self, y: f64) -> i64 {
        (2.0 - (y - self.mid) / self.step).round() as i64
    }
    /// The exit a height belongs to, only if it is well inside it.
    fn clear(&self, y: f64) -> Option<i64> {
        let i = self.lane(y);
        let centre = self.mid + self.step * (2 - i) as f64;
        ((0..5).contains(&i) && (y - centre).abs() <= 0.35 * self.step).then_some(i)
    }
    fn refused(&self, i: usize, targets: &[usize]) -> bool {
        let n = self.heights.len();
        targets.iter().any(|&t| {
            let d = i.abs_diff(t);
            (d.min(n - d) as f64) * CLOCK_STEP < self.guard
        })
    }
    /// What the engine reports for a launch, with the start moved by `ds` and the exits by `dy`.
    fn flown(&self, t0: f64, ds: V2, dy: f64) -> Option<usize> {
        let mut regions = self.level.regions.clone();
        for r in &mut regions {
            r.center = r.center + crate::field::v2(0.0, dy);
        }
        match crate::sim::simulate(
            &self.level.field,
            self.start + ds,
            t0.rem_euclid(self.period),
            &regions,
            &self.level.sim_config(),
        )
        .outcome
        {
            Outcome::Reached(i) => Some(i),
            _ => None,
        }
    }

    /// `targets` are launch times as step numbers. `check_stable` runs the (slow) robustness flights.
    pub fn set(&self, targets: [usize; 3], check_stable: bool) -> PhaseSet {
        use std::f64::consts::TAU;
        let n = self.heights.len();
        let want: Vec<Option<i64>> = targets
            .iter()
            .map(|&t| self.clear(self.heights[t]))
            .collect();
        let distinct = want.iter().all(|w| w.is_some())
            && want[0] != want[1]
            && want[1] != want[2]
            && want[0] != want[2];
        let edge = (self.guard / CLOCK_STEP).round() as usize;
        let no_copy = targets.iter().zip(&want).all(|(&t, w)| {
            self.clear(self.heights[(t + edge) % n]) != *w
                && self.clear(self.heights[(t + n - edge) % n]) != *w
        });
        let row = |i: usize| {
            let a = TAU * i as f64 * CLOCK_STEP / self.period;
            [1.0, a.sin(), a.cos()]
        };
        let det = |m: [[f64; 3]; 3]| {
            m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
        };
        let fits = |tests: [usize; 3]| {
            let m = [row(tests[0]), row(tests[1]), row(tests[2])];
            let d = det(m);
            targets.iter().zip(&want).all(|(&t, w)| {
                let q = row(t);
                let y: f64 = (0..3)
                    .map(|c| {
                        let mut mc = m;
                        for k in 0..3 {
                            mc[k][c] = self.heights[tests[k]];
                        }
                        det(mc) / d * q[c]
                    })
                    .sum();
                Some(self.lane(y)) == *w
            })
        };
        let copies = |tests: [usize; 3]| {
            targets.iter().zip(&want).all(|(&t, w)| {
                let near = tests.iter().min_by_key(|&&i| {
                    let d = i.abs_diff(t);
                    d.min(n - d)
                });
                near.is_some_and(|&i| Some(self.lane(self.heights[i])) == *w)
            })
        };
        // share of allowed triples (first test `a`, then at the two offsets) that a reader passes
        let share = |offsets: [usize; 2], reader: &dyn Fn([usize; 3]) -> bool| {
            let (mut count, mut won) = (0, 0);
            for a in 0..n {
                let tests = [a, (a + offsets[0]) % n, (a + offsets[1]) % n];
                if tests.iter().all(|&i| !self.refused(i, &targets)) {
                    count += 1;
                    won += reader(tests) as usize;
                }
            }
            (count, won as f64 / count.max(1) as f64)
        };
        let (spread_placements, fit_spread) = share([n / 3, 2 * n / 3], &fits);
        let (_, fit_bunched) = share([2, 4], &fits);
        let (_, nearest) = share([n / 3, 2 * n / 3], &copies);
        let exits = self.level.exits();
        let stable = check_stable
            && distinct
            && targets.iter().zip(&want).all(|(&t, w)| {
                let at = t as f64 * CLOCK_STEP;
                let exit = w.map(|w| exits[w as usize]);
                let zero = crate::field::v2(0.0, 0.0);
                [
                    (0.0, 0.0),
                    (0.15, 0.0),
                    (-0.15, 0.0),
                    (0.0, 0.15),
                    (0.0, -0.15),
                ]
                .iter()
                .all(|&(x, y)| self.flown(at, crate::field::v2(x, y), 0.0) == exit)
                    && [0.15, -0.15]
                        .iter()
                        .all(|&dy| self.flown(at, zero, dy) == exit)
                    && [0.15, -0.15]
                        .iter()
                        .all(|&dt| self.flown(at + dt, zero, 0.0) == exit)
            });
        PhaseSet {
            distinct,
            no_copy,
            fit_spread,
            fit_bunched,
            spread_placements,
            stable,
            nearest,
        }
    }
}

/// The field bars and every forecast set of a clocked forecast level.
#[derive(Clone, Debug)]
pub struct PhaseReport {
    /// Largest change of crossing height between launch times one step apart.
    pub max_jump: f64,
    /// Difference between the highest and lowest crossing over a whole period.
    pub swing: f64,
    pub sets: Vec<PhaseSet>,
}

pub fn phase_report(level: &Level) -> PhaseReport {
    let t = PhaseTable::new(level);
    let crate::level::Rules::Experiment {
        challenge: crate::level::Challenge::Forecast { pool, .. },
        ..
    } = &level.rules
    else {
        unreachable!("checked by PhaseTable::new")
    };
    let n = t.heights.len();
    let max_jump = (0..n)
        .map(|i| (t.heights[i] - t.heights[(i + 1) % n]).abs())
        .fold(0.0, f64::max);
    let (lo, hi) = t
        .heights
        .iter()
        .fold((f64::MAX, f64::MIN), |a, &y| (a.0.min(y), a.1.max(y)));
    let sets = pool
        .iter()
        .map(|p| {
            let i = |x: f64| (x / CLOCK_STEP).round() as usize;
            t.set([i(p[0]), i(p[1]), i(p[2])], true)
        })
        .collect();
    PhaseReport {
        max_jump,
        swing: hi - lo,
        sets,
    }
}

fn phase_markdown(levels: &[Level]) -> String {
    let mut rows = String::new();
    for l in levels {
        if !matches!(
            &l.rules,
            crate::level::Rules::Experiment {
                challenge: crate::level::Challenge::Forecast { clock: Some(_), .. },
                ..
            }
        ) {
            continue;
        }
        let r = phase_report(l);
        let range = |f: &dyn Fn(&PhaseSet) -> f64| {
            let v: Vec<f64> = r.sets.iter().map(f).collect();
            format!(
                "{:.0}-{:.0}%",
                100.0 * v.iter().cloned().fold(f64::MAX, f64::min),
                100.0 * v.iter().cloned().fold(f64::MIN, f64::max)
            )
        };
        let failed = r.sets.iter().filter(|s| !s.failures().is_empty()).count();
        rows.push_str(&format!(
            "| {} {} | {} | {:.2} / {:.2} | {} | {} | {} | {} |\n",
            l.id,
            l.title,
            r.sets.len(),
            r.max_jump,
            r.swing,
            range(&|s| s.fit_spread),
            range(&|s| s.fit_bunched),
            range(&|s| s.nearest),
            failed
        ));
    }
    if rows.is_empty() {
        return rows;
    }
    format!("\n### Launch-time forecast levels (Predict + Tempo)\n\nRanges are over the level's forecast sets (`validate_combo::phase_report`). *Fit, spread*: share of evenly spread test triples from which a sine fit of the crossing height gets all three forecasts (bar: 70% or more). *Fit, bunched*: tests 0.5 s apart (bar: 30% or less). *Nearest*: each forecast copied from the nearest test in time (no bar). Field bars: the largest change between neighbouring launch times is at most 0.35 and the swing at least 1.8.\n\n| level | sets | jump / swing | fit, spread | fit, bunched | nearest | sets failing a bar |\n|---|---|---|---|---|---|---|\n{rows}")
}

#[cfg(test)]
mod protocol_tests {
    use super::*;

    #[test]
    fn ranks_average_ties_and_spearman_sees_monotone_and_flat_data() {
        assert_eq!(ranks(&[3.0, 1.0, 2.0, 2.0]), vec![3.0, 0.0, 1.5, 1.5]);
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert!((spearman(&x, &[10.0, 20.0, 30.0, 40.0, 50.0]).unwrap() - 1.0).abs() < 1e-12);
        assert!((spearman(&x, &[50.0, 40.0, 30.0, 20.0, 10.0]).unwrap() + 1.0).abs() < 1e-12);
        assert!(
            spearman(&x, &[7.0; 5]).is_none(),
            "a constant has no rank correlation"
        );
        assert!(
            spearman(&x[..2], &x[..2]).is_none(),
            "two points say nothing"
        );
    }

    #[test]
    fn failures_name_each_measure_that_misses_its_threshold() {
        let good = ProtocolReport {
            fill_ratio: 0.3,
            longest_window: 4,
            interior: true,
            spearman: Some(0.2),
            blind_fraction: 0.2,
            informed_over_blind: Some(5.0),
            coupling: 0.8,
        };
        assert!(good.failures().is_empty());
        let bad = ProtocolReport {
            fill_ratio: 0.9,
            longest_window: 1,
            interior: false,
            spearman: Some(-0.95),
            blind_fraction: 0.7,
            informed_over_blind: Some(1.4),
            coupling: 0.1,
        };
        assert_eq!(bad.failures().len(), 7);
    }
}

/// The result of scanning a Steer level that has a launch phase, one added source and a gust budget all at once.
#[derive(Clone, Debug, Default)]
pub struct ThreeWayReport {
    /// Launch phases scanned (evenly spaced over the period) and candidate sources (two kinds at the grid places, plus none).
    pub phases: usize,
    pub sources: usize,
    /// Winning (phase, source, gust plan) triples.
    pub wins: usize,
    /// Wins with a gust-free run: each decision removed in turn must leave no win, so all of these must be 0.
    pub without_gust: usize,
    pub at_default_phase: usize,
    pub without_source: usize,
    /// The phases (by index) and sources (by index; 0 is "none") with at least one win.
    pub winning_phases: Vec<usize>,
    pub winning_sources: Vec<usize>,
    /// The most winning plans at one (phase, source).
    pub peak_plans: usize,
    /// The (phase, source) pairs (by index) with at least one win.
    pub pairs: Vec<(usize, usize)>,
}

impl ThreeWayReport {
    /// The fill ratio of the (phase, source) pairs: the pairs that win over the product of their two projections. A level
    /// whose winning pairs form such a product (any winning phase works with any winning source) has the three decisions
    /// as independent stages, which the complementarity test rejects; at most 0.5.
    pub fn pair_fill(&self) -> f64 {
        let n = self.winning_phases.len() * self.winning_sources.len();
        if n == 0 {
            0.0
        } else {
            self.pairs.len() as f64 / n as f64
        }
    }
    /// All three single removals leave nothing.
    pub fn all_needed(&self) -> bool {
        self.wins > 0
            && self.without_gust == 0
            && self.at_default_phase == 0
            && self.without_source == 0
    }
    /// The longest run of adjacent winning phases.
    pub fn phase_window(&self) -> usize {
        let (mut run, mut best, mut prev) = (0usize, 0usize, None::<usize>);
        for &p in &self.winning_phases {
            run = if prev.is_some_and(|q| p == q + 1) {
                run + 1
            } else {
                1
            };
            best = best.max(run);
            prev = Some(p);
        }
        best
    }
    /// Share of phases, and of sources, that admit a win (what a random choice of each achieves).
    pub fn blind_phase_fraction(&self) -> f64 {
        self.winning_phases.len() as f64 / self.phases.max(1) as f64
    }
    pub fn blind_source_fraction(&self) -> f64 {
        self.winning_sources.len() as f64 / self.sources.max(1) as f64
    }
}

/// Scan a Steer level that has both a launch phase (`period`) and one placeable source: for every phase of `phases` evenly
/// spaced ones and every candidate source (none, then each kind at each place of a grid of spacing `step`), count the
/// winning gust plans. `bail_on_gust_free` stops early (returning a report with `without_gust > 0`) as soon as a
/// gust-free run wins, which makes a search over fields cheap.
pub fn three_way(
    level: &Level,
    phases: usize,
    step: f64,
    bail_on_gust_free: bool,
) -> ThreeWayReport {
    let base = SteerSpec::from_level(level);
    let period = base.period.expect("a three-way level has a launch phase");
    let rules = base
        .source_rules
        .clone()
        .expect("a three-way level has a placeable source");
    let sites = base.sites(step);
    let mut cands: Vec<Option<Source>> = vec![None];
    for &k in &rules.kinds {
        for &p in &sites {
            cands.push(Some(Source { kind: k, pos: p }));
        }
    }
    let mut r = ThreeWayReport {
        phases,
        sources: cands.len(),
        ..Default::default()
    };
    let mut win_phase = vec![false; phases];
    let mut win_source = vec![false; cands.len()];
    for (ph, won) in win_phase.iter_mut().enumerate().take(phases) {
        let spec_p = base.with_clock(period * ph as f64 / phases as f64);
        for (si, c) in cands.iter().enumerate() {
            let spec = match c {
                Some(q) => spec_p.with_sources(&[*q]),
                None => spec_p.clone(),
            };
            let e = crate::validate_steer::enumerate(&spec);
            if e.successes == 0 {
                continue;
            }
            r.wins += e.successes;
            r.without_gust += e.success_by_gusts[0];
            if ph == 0 {
                r.at_default_phase += e.successes;
            }
            if si == 0 {
                r.without_source += e.successes;
            }
            *won = true;
            win_source[si] = true;
            r.pairs.push((ph, si));
            r.peak_plans = r.peak_plans.max(e.successes);
            if bail_on_gust_free && r.without_gust > 0 {
                return r;
            }
        }
    }
    r.winning_phases = (0..phases).filter(|&p| win_phase[p]).collect();
    r.winning_sources = (0..cands.len()).filter(|&s| win_source[s]).collect();
    r
}

// ------------------------------------------------------------------ Position + Shape (start slots, `cmb-32`)
pub const CHANNEL_FILL_MAX: f64 = 0.5;
pub const CHANNEL_RHO_MAX: f64 = 0.8;
pub const CHANNEL_SLOT_READER_MIN: f64 = 4.0;
pub const CHANNEL_SOURCE_READER_MIN: f64 = 2.0;
/// No winning slot lies within this many slot spacings of the default's place.
pub const CHANNEL_DEAD_SLOTS: f64 = 1.5;
/// A winning slot with fewer winning (kind, site) plans than this asks for a placement a player cannot aim at.
/// `cmb-32` fails this; see docs/07-combinations.md.
pub const CHANNEL_MIN_SOURCES: usize = 4;

/// Measures of a Shape level whose start is chosen from numbered slots. Slot indices are from 0 (the default).
#[derive(Clone, Debug, Default)]
pub struct ChannelReport {
    pub slots: Vec<V2>,
    /// Which side of the obstacles the unaided run of each slot passes: +1 above, -1 below, 0 it never gets past.
    pub channel: Vec<i8>,
    /// Per slot: winning (kind, site) plans.
    pub wins: Vec<usize>,
    /// Plans offered at each slot.
    pub plans: usize,
    /// Slots whose unaided run wins (must be none).
    pub none_wins: Vec<usize>,
    pub winners: Vec<usize>,
    pub near_default_wins: usize,
    /// The slot whose unaided run comes nearest the target, and the one whose unaided run *ends* nearest it.
    pub reader_nearest: usize,
    pub reader_end: usize,
    /// Per winning slot: the share of Shape's `reader_sites` that win, over the share of all plans that win there.
    pub source_reader: Vec<f64>,
    /// |W| / (winning slots x plans that win at any of them).
    pub fill: f64,
    /// Mean Jaccard distance between the winning slots' source sets.
    pub coupling: f64,
    /// (kind, above the slot's unaided lane) pairs that win at *every* winning slot.
    pub common: Vec<(SourceKind, bool)>,
    /// Spearman correlation of the winning (slot, source height minus lane height) pairs.
    pub rho: f64,
    /// Wins with obstacles and target over wins without the obstacles.
    pub prune_divider: f64,
    /// Wins with obstacles and target over runs that pass the obstacles and leave by the right edge.
    pub prune_target: f64,
    /// (slot, source) pairs whose source changes which side the probe passes.
    pub channel_changes: usize,
}

impl ChannelReport {
    pub fn window(&self) -> usize {
        let (mut run, mut best) = (0, 0);
        for i in 0..self.slots.len() {
            run = if self.winners.contains(&i) {
                run + 1
            } else {
                0
            };
            best = best.max(run);
        }
        best
    }
    /// The informed reader's rate (0 or 1) over a random slot's.
    pub fn slot_reader_over_blind(&self, pick: usize) -> f64 {
        if self.winners.contains(&pick) {
            self.slots.len() as f64 / self.winners.len() as f64
        } else {
            0.0
        }
    }
    /// The source reader's ratio at slot `i`, if it is a winning slot.
    pub fn source_reader_at(&self, i: usize) -> Option<f64> {
        let k = self.winners.iter().position(|&w| w == i)?;
        self.source_reader.get(k).copied()
    }
    /// The measures that fail. Moved geometry is checked separately (`channel_moves`).
    pub fn failures(&self) -> Vec<&'static str> {
        let mut f = vec![];
        if !self.none_wins.is_empty() {
            f.push("a slot wins with no source");
        }
        if self.wins[0] != 0 {
            f.push("a source wins from the default slot");
        }
        if self.near_default_wins != 0 {
            f.push("a slot within 1.5 spacings of the default wins");
        }
        if self.window() < 3 {
            f.push("fewer than 3 adjacent winning slots");
        }
        if self
            .winners
            .iter()
            .any(|&i| i <= 1 || i == self.slots.len() - 1)
        {
            f.push("a winning slot is at an end of the row");
        }
        for pick in [self.reader_nearest, self.reader_end] {
            if self.slot_reader_over_blind(pick) < CHANNEL_SLOT_READER_MIN {
                f.push("slot reader less than 4x a random slot");
                break;
            }
        }
        if !self
            .source_reader
            .iter()
            .any(|&x| x >= CHANNEL_SOURCE_READER_MIN)
        {
            f.push("source reader less than 2x a random source at every winning slot");
        }
        if [self.reader_nearest, self.reader_end].iter().any(|&pick| {
            self.source_reader_at(pick)
                .is_none_or(|x| x < CHANNEL_SOURCE_READER_MIN)
        }) {
            f.push("source reader less than 2x a random source at the slot reader's pick");
        }
        if self
            .winners
            .iter()
            .any(|&i| self.wins[i] < CHANNEL_MIN_SOURCES)
        {
            f.push("a winning slot has fewer than 4 winning sources");
        }
        if self.fill > CHANNEL_FILL_MAX {
            f.push("fill ratio above 0.5");
        }
        if self.coupling < 0.5 {
            f.push("coupling below 0.5");
        }
        if !self.common.is_empty() {
            f.push("one kind and side of source wins at every winning slot");
        }
        if self.rho.abs() > CHANNEL_RHO_MAX {
            f.push("|Spearman| above 0.8");
        }
        if self.prune_divider > PRUNE_MAX {
            f.push("the obstacles remove too few wins");
        }
        if self.prune_target > PRUNE_MAX {
            f.push("the target removes too few wins");
        }
        if self.channel_changes != 0 {
            f.push("a source changes the side the probe passes");
        }
        f
    }
}

/// Which side of the obstacles a run passes: its height, relative to theirs, where it first gets beyond their far end,
/// or 0 if it ends before that.
pub fn channel_of(level: &Level, t: &crate::sim::Trajectory) -> i8 {
    let hz: Vec<_> = level
        .regions
        .iter()
        .filter(|r| r.kind == crate::sim::RegionKind::Hazard)
        .collect();
    if hz.is_empty() {
        return 0;
    }
    let far = hz
        .iter()
        .map(|r| r.center.x + r.radius)
        .fold(f64::MIN, f64::max);
    let mid = hz.iter().map(|r| r.center.y).sum::<f64>() / hz.len() as f64;
    match t.points.iter().find(|p| p.x >= far) {
        Some(p) if p.y > mid => 1,
        Some(_) => -1,
        None => 0,
    }
}

/// The height of a run where it first reaches `x` (its last point's if it never does).
fn height_at(t: &crate::sim::Trajectory, x: f64) -> f64 {
    t.points
        .iter()
        .find(|p| p.x >= x)
        .map_or(t.end().y, |p| p.y)
}

pub fn channel_report(level: &Level, step: f64) -> ChannelReport {
    let spec = ShapeSpec::from_level(level);
    let n = spec.slots.len();
    assert!(n > 1, "not a start-slot level");
    let sites = spec.sites(step);
    let plans: Vec<Source> = spec
        .kinds
        .iter()
        .flat_map(|&k| sites.iter().map(move |&p| Source { kind: k, pos: p }))
        .collect();
    let goal = level.regions[spec.goal].center;
    // the same level without the obstacles, and without the target (regions are kept in place so indices hold)
    let mut open = level.clone();
    for r in &mut open.regions {
        if r.kind == crate::sim::RegionKind::Hazard {
            r.radius = -1.0;
        }
    }
    let mut anywhere = level.clone();
    anywhere.regions[spec.goal].radius = -1.0;
    let open = ShapeSpec::from_level(&open);
    let anywhere = ShapeSpec::from_level(&anywhere);

    let mut r = ChannelReport {
        slots: spec.slots.clone(),
        plans: plans.len(),
        ..Default::default()
    };
    let mut sets: Vec<BTreeSet<usize>> = vec![];
    let mut lanes = vec![];
    let (mut nodiv, mut anyexit) = (0usize, 0usize);
    for i in 0..n {
        let at = spec.with_slot(i);
        let unaided = at.fly(&[]);
        let side = channel_of(level, &unaided);
        r.channel.push(side);
        if at.reached(&unaided) {
            r.none_wins.push(i);
        }
        let mut set = BTreeSet::new();
        for (p, &s) in plans.iter().enumerate() {
            let t = at.fly(&[s]);
            if at.reached(&t) {
                set.insert(p);
            }
            r.channel_changes += usize::from(channel_of(level, &t) != side);
            let o = open.with_slot(i).fly(&[s]);
            nodiv += usize::from(open.reached(&o));
            let a = anywhere.with_slot(i).fly(&[s]);
            anyexit += usize::from(
                !matches!(a.outcome, crate::sim::Outcome::Hazard(_))
                    && a.end().x > level.bounds.max.x,
            );
        }
        r.wins.push(set.len());
        sets.push(set);
        lanes.push(unaided);
    }
    r.winners = (0..n).filter(|&i| !sets[i].is_empty()).collect();
    let total: usize = r.wins.iter().sum();
    r.prune_divider = total as f64 / nodiv.max(1) as f64;
    r.prune_target = total as f64 / anyexit.max(1) as f64;

    let spacing = slot_spacing(&spec);
    r.near_default_wins = r
        .winners
        .iter()
        .filter(|&&i| spec.slots[i].dist(spec.slots[0]) <= CHANNEL_DEAD_SLOTS * spacing + 1e-9)
        .count();
    let nearest = |score: &dyn Fn(&crate::sim::Trajectory) -> f64| {
        (0..n)
            .min_by(|&a, &b| score(&lanes[a]).total_cmp(&score(&lanes[b])))
            .unwrap()
    };
    r.reader_nearest = nearest(&|t| closest_approach(&spec, t));
    r.reader_end = nearest(&|t| t.end().dist(goal));

    let mut union = BTreeSet::new();
    let (mut xs, mut ys) = (vec![], vec![]);
    let mut common: Option<Vec<(SourceKind, bool)>> = None;
    for &i in &r.winners {
        let at = spec.with_slot(i);
        let cands = reader_sites(&at, &lanes[i], step);
        let good = cands
            .iter()
            .filter(|(k, p)| at.reached(&at.fly(&[Source { kind: *k, pos: *p }])))
            .count();
        let rate = good as f64 / cands.len().max(1) as f64;
        r.source_reader
            .push(rate / (sets[i].len() as f64 / plans.len() as f64));
        union.extend(sets[i].iter().copied());
        let mut here = vec![];
        for &p in &sets[i] {
            let s = plans[p];
            let off = s.pos.y - height_at(&lanes[i], s.pos.x);
            let key = (s.kind, off > 0.0);
            if !here.contains(&key) {
                here.push(key);
            }
            xs.push(i as f64);
            ys.push(off);
        }
        common = Some(match common {
            None => here,
            Some(c) => c.into_iter().filter(|k| here.contains(k)).collect(),
        });
    }
    r.common = common.unwrap_or_default();
    r.fill = total as f64 / (r.winners.len() * union.len()).max(1) as f64;
    r.coupling = mean_jaccard(&sets);
    r.rho = spearman(&xs, &ys).unwrap_or(0.0);
    r
}

/// The distance between neighbouring places of the slot row.
fn slot_spacing(spec: &ShapeSpec) -> f64 {
    let n = spec.slots.len();
    (0..n)
        .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
        .map(|(a, b)| spec.slots[a].dist(spec.slots[b]))
        .fold(f64::INFINITY, f64::min)
}

/// Of the four moves by `MOVE` of the regions of `kind` alone: does the ablation still hold (no slot wins unaided, no
/// source wins from the default or near it, and some slot still wins)?
pub fn channel_moves(level: &Level, step: f64, kind: crate::sim::RegionKind) -> [bool; 4] {
    [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)].map(|(dx, dy)| {
        let l = shifted_kind(level, dx, dy, kind);
        let spec = ShapeSpec::from_level(&l);
        let sites = spec.sites(step);
        let spacing = slot_spacing(&spec);
        let mut some = false;
        for i in 0..spec.slots.len() {
            let at = spec.with_slot(i);
            if at.reached(&at.fly(&[])) {
                return false;
            }
            let near = spec.slots[i].dist(spec.slots[0]) <= CHANNEL_DEAD_SLOTS * spacing + 1e-9;
            let wins = spec.kinds.iter().any(|&kind| {
                sites
                    .iter()
                    .any(|&pos| at.reached(&at.fly(&[Source { kind, pos }])))
            });
            if wins && near {
                return false;
            }
            some |= wins;
        }
        some
    })
}

/// Markdown section of the combination report for the start-slot levels.
pub fn channel_section(levels: &[Level]) -> String {
    let mut s = String::from("\n## Position + Shape: start slots\n\nMeasures of `validate_combo::ChannelReport` (docs/07-combinations.md, `cmb-32`). Slots are numbered from 1, the default. *Slot reader*: against a random slot, the slot whose free run comes nearest the target / ends nearest it. *Source reader*: Shape's `reader_sites` at each winning slot, against a random source there. *Common*: kinds and sides of source that win at every winning slot. *Prune*: wins over wins without the obstacles / over runs that pass them and leave by the right edge. *Side changes*: (slot, source) pairs in which the source changes which side of the obstacles the probe passes.\n\n| level | winning slots | winning sources per slot | unaided | slot reader | source reader | fill | coupling | common | \\|rho\\| | prune | side changes | target moved | obstacles moved | measures that fail |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for l in levels {
        if !matches!(
            l.rules,
            Rules::Shape {
                start_slots: Some(_),
                ..
            }
        ) {
            continue;
        }
        let r = channel_report(l, SITE_STEP);
        let moved = |k| {
            channel_moves(l, SITE_STEP, k)
                .iter()
                .filter(|x| **x)
                .count()
        };
        let join = |v: Vec<String>| v.join(", ");
        let f = r.failures();
        s.push_str(&format!(
            "| {} {} | {} | {} of {} | {} | {:.1}x / {:.1}x | {} | {:.2} | {:.2} | {} | {:.2} | {:.2} / {:.2} | {} | {}/4 | {}/4 | {} |\n",
            l.id,
            l.title,
            join(r.winners.iter().map(|i| (i + 1).to_string()).collect()),
            join(r.winners.iter().map(|&i| r.wins[i].to_string()).collect()),
            r.plans,
            r.none_wins.len(),
            r.slot_reader_over_blind(r.reader_nearest),
            r.slot_reader_over_blind(r.reader_end),
            join(r.source_reader.iter().map(|x| format!("{x:.1}x")).collect()),
            r.fill,
            r.coupling,
            r.common.len(),
            r.rho.abs(),
            r.prune_divider,
            r.prune_target,
            r.channel_changes,
            moved(crate::sim::RegionKind::Target),
            moved(crate::sim::RegionKind::Hazard),
            if f.is_empty() {
                "none".to_string()
            } else {
                f.join("; ")
            }
        ));
    }
    s
}
