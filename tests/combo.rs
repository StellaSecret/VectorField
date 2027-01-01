//! Two-decision combination levels (cmb-7, cmb-8, cmb-11): each level must need *both* of its decisions. The
//! ablation numbers come from `validate_combo` (real simulation); the rest pin the rules of the added controls.
use vfield::modes::*;
use vfield::validate_combo::*;
use vfield::*;

const TWO: [&str; 11] = [
    "cmb-7", "cmb-8", "cmb-9", "cmb-10", "cmb-23", "cmb-24", "cmb-28", "cmb-11", "cmb-12",
    "cmb-13", "cmb-22",
];

/// Each report is a few seconds of simulation and many tests read the same ones, so compute them once per run.
fn rep(id: &str) -> ComboReport {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, ComboReport>>,
    > = std::sync::OnceLock::new();
    let m = CACHE.get_or_init(Default::default);
    if let Some(r) = m.lock().unwrap().get(id) {
        return r.clone();
    }
    let r = report_for(&lv(id), SITE_STEP);
    m.lock().unwrap().insert(id.to_string(), r.clone());
    r
}
fn rob(id: &str) -> Vec<((f64, f64), bool)> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Vec<((f64, f64), bool)>>>,
    > = std::sync::OnceLock::new();
    let m = CACHE.get_or_init(Default::default);
    if let Some(r) = m.lock().unwrap().get(id) {
        return r.clone();
    }
    let r = robustness(&lv(id), SITE_STEP);
    m.lock().unwrap().insert(id.to_string(), r.clone());
    r
}

fn lv(id: &str) -> Level {
    levels::combo_levels()
        .into_iter()
        .find(|l| l.id == id)
        .unwrap_or_else(|| panic!("no level {id}"))
}
fn src(kind: SourceKind, x: f64, y: f64) -> ShapeSource {
    ShapeSource {
        kind,
        pos: v2(x, y),
    }
}

// ---------------------------------------------------------------- the levels exist and are wired in
#[test]
fn the_new_levels_are_in_the_combination_chapter_after_the_old_six() {
    let ids: Vec<_> = levels::chapter(Chapter::Combo)
        .iter()
        .map(|l| l.id)
        .collect();
    assert_eq!(
        ids,
        [
            "cmb-1", "cmb-2", "cmb-3", "cmb-4", "cmb-5", "cmb-6", "cmb-7", "cmb-8", "cmb-9",
            "cmb-10", "cmb-23", "cmb-24", "cmb-28", "cmb-22", "cmb-11", "cmb-12", "cmb-13",
            "cmb-14", "cmb-15", "cmb-16", "cmb-34", "cmb-17", "cmb-18", "cmb-19", "cmb-29",
            "cmb-27", "cmb-26", "cmb-33", "cmb-20", "cmb-21", "cmb-25", "cmb-30", "cmb-31",
            "cmb-39", "cmb-40", "cmb-44", "cmb-45", "cmb-47", "cmb-48", "cmb-49", "cmb-35",
            "cmb-36", "cmb-38", "cmb-32", "cmb-46"
        ]
    );
    for id in TWO {
        let l = lv(id);
        assert!(axis_of(&l).is_some(), "{id} has exactly one added control");
        assert!(l.hints.len() >= 2, "{id}");
        assert!(vfield::validate::solvable(&l), "{id} is not solvable");
    }
}

#[test]
fn prerequisites_name_a_finished_shape_or_steer_level() {
    for id in ["cmb-7", "cmb-8"] {
        assert_eq!(levels::combo_requires(id), ["shp-1"]);
    }
    assert_eq!(
        levels::combo_requires("cmb-9"),
        ["shp-1", "syn-1"],
        "it needs both mechanics"
    );
    assert_eq!(
        levels::combo_requires("cmb-10"),
        ["pos-1", "syn-1"],
        "it needs both mechanics"
    );
    assert_eq!(levels::combo_requires("cmb-11"), ["ste-1"]);
    assert_eq!(levels::combo_requires("cmb-12"), ["ste-1"]);
    assert_eq!(
        levels::combo_requires("cmb-13"),
        ["shp-1", "ste-1"],
        "it needs both mechanics"
    );
    for id in ["cmb-1", "cmb-5", "cmb-6"] {
        assert!(levels::combo_requires(id).is_empty());
    }
    let all: Vec<_> = levels::all().iter().map(|l| l.id).collect();
    for id in TWO {
        for r in levels::combo_requires(id) {
            assert!(all.contains(r), "{id} requires unknown level {r}");
        }
    }
}

// ---------------------------------------------------------------- the bar: both decisions are necessary
#[test]
fn removing_either_decision_makes_every_level_unwinnable() {
    for id in TWO {
        let r = rep(id);
        assert_eq!(
            r.none_wins, 0,
            "{id}: some control setting wins with an empty plan, so the plan is not needed"
        );
        assert_eq!(
            r.default_wins, 0,
            "{id}: the default control setting wins, so the control is not needed"
        );
        assert_eq!(
            r.dead_wins, 0,
            "{id}: a win within the dead band of the default, so a small nudge is enough"
        );
        assert!(r.settings_with_wins > 0, "{id}: nothing wins at all");
        assert!(r.ablation_holds(), "{id}");
    }
}

#[test]
fn the_dead_band_is_wide_enough_to_mean_something() {
    for id in TWO {
        let r = rep(id);
        if let Some(Axis::Slots(n, _)) = axis_of(&lv(id)) {
            // a numbered slot has no distance from the default slot: the dead band is the default itself
            assert_eq!(r.dead_settings, 1, "{id}");
            assert_eq!(r.settings, n, "{id}");
        } else if axis_of(&lv(id)) == Some(Axis::Source) {
            // a source has no distance from "no source": the dead band is the default itself
            assert_eq!(r.dead_settings, 1, "{id}");
            assert!(r.settings > 100, "{id}: only {} sources tried", r.settings);
        } else {
            assert_eq!(r.settings, axis_of(&lv(id)).unwrap().settings().len());
            // a dead band of at least 1.5 s of phase (3 settings each way, plus the default) or 15% of the dial range
            assert!(
                r.dead_settings >= 7,
                "{id}: dead band only {} settings",
                r.dead_settings
            );
        }
    }
}

#[test]
fn the_control_must_be_found_a_random_setting_usually_loses() {
    for id in TWO {
        let r = rep(id);
        assert!(
            r.blind_setting_fraction < 0.5,
            "{id}: {:.0}% of settings admit a win, so the control hardly matters",
            100.0 * r.blind_setting_fraction
        );
        assert!(
            r.blind_setting_fraction > 0.1,
            "{id}: too few settings admit a win to be found by a player"
        );
    }
}

#[test]
fn the_two_decisions_depend_on_each_other() {
    // The plans that win at one setting are not the plans that win at another: neither decision can be made alone.
    for id in TWO {
        let r = rep(id);
        assert!(
            r.coupling > 0.4,
            "{id}: coupling {:.2} - the winning plans barely change with the control",
            r.coupling
        );
    }
}

#[test]
fn reading_the_field_beats_choosing_blind() {
    for id in TWO {
        let r = rep(id);
        if !r.informed_measured {
            continue; // not measured for Synchronize levels (the report says so)
        }
        assert!(
            r.informed_admits_win,
            "{id}: scanning with empty launches does not find a setting that admits a win"
        );
    }
    // For the Shape levels the reader then picks a source: it must beat a blind (setting, site) draw.
    for id in ["cmb-7", "cmb-8"] {
        let r = rep(id);
        assert!(
            r.informed_plan_fraction > 2.0 * r.win_fraction,
            "{id}: informed {:.1}% against blind {:.1}%",
            100.0 * r.informed_plan_fraction,
            100.0 * r.win_fraction
        );
    }
}

#[test]
fn the_ablation_survives_moving_the_target_and_obstacle() {
    for id in TWO {
        for ((dx, dy), ok) in rob(id) {
            assert!(ok, "{id}: the ablation fails when the target and obstacle move by ({dx:+.1}, {dy:+.1})");
        }
    }
}

// ---------------------------------------------------------------- Shape: the added controls
#[test]
fn shape_games_start_at_the_default_controls_and_clamp_them() {
    let g7 = ShapeGame::new(lv("cmb-7"));
    assert_eq!((g7.phase, g7.period()), (0.0, Some(12.0)));
    assert!(g7.intensity_range().is_none());
    let mut g7 = g7;
    g7.set_phase(13.5);
    assert!(
        (g7.phase - 1.5).abs() < 1e-12,
        "the phase wraps into the period"
    );
    g7.set_phase(-1.0);
    assert!((g7.phase - 11.0).abs() < 1e-12);
    g7.set_intensity(9.0);
    assert_eq!(
        g7.intensity,
        g7.spec.default_intensity(),
        "a level with no dial ignores it"
    );

    let mut g8 = ShapeGame::new(lv("cmb-8"));
    assert_eq!(
        g8.intensity, 1.5,
        "the dial starts in the middle of its range"
    );
    g8.set_intensity(9.0);
    assert_eq!(g8.intensity, 3.0);
    g8.set_intensity(-2.0);
    assert_eq!(g8.intensity, 0.0);
    g8.set_phase(5.0);
    assert_eq!(g8.phase, 0.0, "a level with no period ignores the phase");
}

#[test]
fn the_ordinary_shape_levels_are_unchanged_by_the_new_controls() {
    for l in levels::shape_levels() {
        let sp = ShapeSpec::from_level(&l);
        assert!(sp.period.is_none() && sp.intensity.is_none(), "{}", l.id);
        let s = [src(SourceKind::Repeller, 0.0, -1.0)];
        assert_eq!(
            sp.fly(&s).points.len(),
            sp.fly_at(&s, 0.0, l.field.intensity).points.len(),
            "{}",
            l.id
        );
        assert_eq!(
            sp.fly(&s).end(),
            sp.fly_at(&s, 0.0, l.field.intensity).end(),
            "{}",
            l.id
        );
        assert_eq!(ShapeGame::new(l.clone()).intensity, l.field.intensity);
    }
}

#[test]
fn a_source_is_steady_it_ignores_the_clock_and_the_dial() {
    // the difference a source makes to the field does not change with the phase (cmb-7) or the dial (cmb-8)
    let probe = v2(0.3, 0.4);
    let s = [src(SourceKind::Repeller, 0.5, 0.2)];
    let sp7 = ShapeSpec::from_level(&lv("cmb-7"));
    let d = |t: f64| sp7.field_at(&s, 1.0).eval(probe, t) - sp7.field_at(&[], 1.0).eval(probe, t);
    assert!(d(0.0).dist(d(4.7)) < 1e-12);
    assert!(d(0.0).len() > 0.1, "the source does push here");
    let sp8 = ShapeSpec::from_level(&lv("cmb-8"));
    let d8 = |i: f64| sp8.field_at(&s, i).eval(probe, 0.0) - sp8.field_at(&[], i).eval(probe, 0.0);
    assert!(d8(0.2).dist(d8(2.9)) < 1e-12);
    // while the background does move with them
    assert!(
        sp7.field_at(&[], 1.0)
            .eval(probe, 0.0)
            .dist(sp7.field_at(&[], 1.0).eval(probe, 4.7))
            > 0.1
    );
    assert!(
        sp8.field_at(&[], 0.2)
            .eval(probe, 0.0)
            .dist(sp8.field_at(&[], 2.9).eval(probe, 0.0))
            > 0.1
    );
}

#[test]
fn a_launch_records_and_uses_the_phase_and_the_dial() {
    let mut g = ShapeGame::new(lv("cmb-7"));
    g.set_phase(7.0);
    let a = g.launch().clone();
    assert_eq!(a.phase, 7.0);
    let direct = g.spec.fly_at(&[], 7.0, g.spec.default_intensity());
    assert_eq!(a.traj.end(), direct.end());
    let mut g = ShapeGame::new(lv("cmb-8"));
    g.set_intensity(0.5);
    let a = g.launch().clone();
    assert_eq!(a.intensity, 0.5);
    assert_eq!(a.traj.end(), g.spec.fly_at(&[], 0.0, 0.5).end());
    // the arrows the player sees follow the dial
    assert!((g.field().intensity - 0.5).abs() < 1e-12);
}

/// Find a winning (setting, plan) through the public game API, so the test plays the game the way a player does.
fn winning_play(id: &str) -> (f64, ShapeSource) {
    let l = lv(id);
    let axis = axis_of(&l).unwrap();
    let sp = ShapeSpec::from_level(&l);
    for s in axis.settings() {
        for (ki, &k) in sp.kinds.iter().enumerate() {
            for p in sp.sites(0.3) {
                let mut g = ShapeGame::new(l.clone());
                match axis {
                    Axis::Phase(_) => g.set_phase(s),
                    Axis::Dial(..) => g.set_intensity(s),
                    Axis::Start(..) | Axis::Source | Axis::Slots(..) => {
                        unreachable!("Shape levels have no start-point, slot or source control")
                    }
                }
                g.select(ki).unwrap();
                if g.place(p).is_ok() && g.launch().success {
                    return (s, ShapeSource { kind: k, pos: p });
                }
            }
        }
    }
    panic!("{id}: no winning play found");
}

#[test]
fn each_shape_level_is_won_by_the_pair_and_lost_by_either_half() {
    for id in ["cmb-7", "cmb-8"] {
        let l = lv(id);
        let axis = axis_of(&l).unwrap();
        let (setting, plan) = winning_play(id);
        let play = |setting: f64, sources: &[ShapeSource]| {
            let mut g = ShapeGame::new(l.clone());
            match axis {
                Axis::Phase(_) => g.set_phase(setting),
                Axis::Dial(..) => g.set_intensity(setting),
                Axis::Start(..) | Axis::Source | Axis::Slots(..) => {
                    unreachable!("Shape levels have no start-point, slot or source control")
                }
            }
            for s in sources {
                let i = g.spec.kinds.iter().position(|k| *k == s.kind).unwrap();
                g.select(i).unwrap();
                g.place(s.pos).unwrap();
            }
            g.launch().success
        };
        assert!(
            play(setting, &[plan]),
            "{id}: the winning pair does not win through the game"
        );
        assert!(!play(setting, &[]), "{id}: the control alone wins");
        assert!(
            !play(axis.default_setting(), &[plan]),
            "{id}: the source alone, at the default control, wins"
        );
    }
}

// ---------------------------------------------------------------- Steer: the added control
#[test]
fn steer_phase_is_set_before_the_first_beat_and_then_locked() {
    let mut g = SteerGame::new(lv("cmb-11"));
    assert_eq!(g.clock(), 0.0);
    assert!(g.set_clock(14.0));
    assert!((g.clock() - 2.0).abs() < 1e-12, "wraps into the period");
    g.choose(Action::Wait).unwrap();
    assert!(!g.set_clock(5.0), "no change once a beat has started");
    assert!((g.clock() - 2.0).abs() < 1e-12);
    g.finish_beat();
    assert!(!g.set_clock(5.0), "nor between beats");
    // a finished run can be retried, and the phase can be chosen again
    while !matches!(g.phase, Phase::Completed(_)) {
        g.step(Action::Wait).unwrap();
    }
    g.retry().unwrap();
    assert!(g.set_clock(9.0));
    assert!((g.clock() - 9.0).abs() < 1e-12);
}

#[test]
fn a_steer_level_without_a_period_ignores_the_phase() {
    let mut g = SteerGame::new(levels::steer_levels().remove(0));
    assert!(!g.set_clock(3.0));
    assert_eq!(g.clock(), 0.0);
}

#[test]
fn the_phase_moves_the_field_the_player_sees_each_beat() {
    let mut a = SteerGame::new(lv("cmb-11"));
    let mut b = SteerGame::new(lv("cmb-11"));
    b.set_clock(3.0);
    assert!(
        a.field_velocity().dist(b.field_velocity()) > 0.05,
        "the arrows at the start differ with the phase"
    );
    // and the natural flight really starts from that clock
    let n = |g: &SteerGame| {
        vfield::validate_steer::natural_run(&g.spec)
            .path()
            .last()
            .copied()
            .unwrap()
    };
    assert!(n(&a).dist(n(&b)) > 0.3);
    a.set_clock(3.0);
    assert!(n(&a).dist(n(&b)) < 1e-12, "same phase, same flight");
}

#[test]
fn each_steer_phase_has_its_own_solutions_and_the_default_has_none() {
    let l = lv("cmb-11");
    let base = SteerSpec::from_level(&l);
    let at = |p: f64| vfield::validate_steer::enumerate(&base.with_clock(p));
    assert_eq!(
        at(0.0).successes,
        0,
        "the default phase wins: the phase is not needed"
    );
    let best = at(6.0);
    assert!(
        best.successes > 0 && !best.no_gust_success,
        "a good phase needs the gusts too"
    );
    assert!(
        best.min_gusts.is_some_and(|g| g >= 1),
        "at least one gust is always needed"
    );
    // replay a real solution through the game: it wins at its phase and fails at the default phase
    let sol = best.solutions[0].clone();
    let play = |phase: f64| {
        let mut g = SteerGame::new(l.clone());
        g.set_clock(phase);
        let mut end = None;
        for a in &sol {
            end = g.step(*a).unwrap();
        }
        end
    };
    assert_eq!(play(6.0), Some(End::Success));
    assert_ne!(play(0.0), Some(End::Success));
}

#[test]
fn replay_in_the_original_steer_levels_is_unchanged() {
    // clock0 is 0 for a level with no period, so every old beat time is as before
    for l in levels::steer_levels() {
        let sp = SteerSpec::from_level(&l);
        assert_eq!(sp.clock0, 0.0);
        assert_eq!(
            sp.with_clock(5.0).clock0,
            0.0,
            "{}: a level with no period must ignore a phase",
            l.id
        );
        assert!(
            sp.start_zone.is_none() && sp.source_rules.is_none() && sp.sources.is_empty(),
            "{}",
            l.id
        );
        assert_eq!(
            sp.with_start(v2(0.0, 0.0)).start,
            sp.start,
            "{}: a level with no start zone must ignore a start",
            l.id
        );
    }
}

// ---------------------------------------------------------------- Steer: the start-point control (cmb-12)
#[test]
fn steer_start_is_chosen_on_the_line_before_the_first_beat_and_then_locked() {
    let mut g = SteerGame::new(lv("cmb-12"));
    assert_eq!(g.start(), v2(-5.0, 0.0), "the default start");
    assert!(g.set_start(v2(-5.0, 1.75)));
    assert_eq!(g.start(), v2(-5.0, 1.75));
    assert_eq!(g.pos(), v2(-5.0, 1.75), "the probe is where the start is");
    assert!(!g.set_start(v2(-4.0, 1.75)), "off the line");
    assert!(!g.set_start(v2(-5.0, 3.5)), "beyond the end of the line");
    assert_eq!(g.start(), v2(-5.0, 1.75), "a refused start changes nothing");
    g.choose(Action::Wait).unwrap();
    assert!(
        !g.set_start(v2(-5.0, 0.0)),
        "no change once a beat has started"
    );
    g.finish_beat();
    assert!(!g.set_start(v2(-5.0, 0.0)), "nor between beats");
    while !matches!(g.phase, Phase::Completed(_)) {
        g.step(Action::Wait).unwrap();
    }
    g.retry().unwrap();
    assert_eq!(g.start(), v2(-5.0, 1.75), "a retry keeps the chosen start");
    assert!(g.set_start(v2(-5.0, 2.0)), "and it can be chosen again");
}

#[test]
fn a_steer_level_without_a_start_zone_ignores_the_start() {
    let mut g = SteerGame::new(levels::steer_levels().remove(0));
    let s = g.start();
    assert!(!g.set_start(v2(s.x, s.y + 1.0)));
    assert_eq!(g.start(), s);
    // and a phase level has no start zone either
    assert!(!SteerGame::new(lv("cmb-11")).set_start(v2(-5.0, 1.0)));
    assert!(
        !SteerGame::new(lv("cmb-12")).set_clock(3.0),
        "a start-point level has no launch phase"
    );
}

#[test]
fn a_solution_wins_from_its_start_and_fails_from_the_default_start() {
    let l = lv("cmb-12");
    let Axis::Start(zone, dflt) = axis_of(&l).unwrap() else {
        panic!("cmb-12 has a start-point control")
    };
    let base = SteerSpec::from_level(&l);
    let mut found = None;
    for p in start_points(zone, dflt) {
        if !base.start_legal(p) {
            continue;
        }
        let e = vfield::validate_steer::enumerate(&base.with_start(p));
        assert!(!e.no_gust_success, "{p:?}: no gust needed");
        if let Some(sol) = e.solutions.first() {
            found = Some((p, sol.clone()));
            break;
        }
    }
    let (start, sol) = found.expect("some start has a solution");
    assert!(
        start.dist(dflt) > START_DEAD,
        "the first solution found is within the dead band of the default"
    );
    let play = |p: V2| {
        let mut g = SteerGame::new(l.clone());
        g.set_start(p);
        let mut end = None;
        for a in &sol {
            end = g.step(*a).unwrap();
        }
        end
    };
    assert_eq!(play(start), Some(End::Success));
    assert_ne!(
        play(dflt),
        Some(End::Success),
        "the same gusts from the default start also win"
    );
}

#[test]
fn the_start_points_tried_begin_with_the_default_and_cover_the_line() {
    let Axis::Start(zone, dflt) = axis_of(&lv("cmb-12")).unwrap() else {
        panic!()
    };
    let pts = start_points(zone, dflt);
    assert_eq!(pts[0], dflt);
    assert_eq!(
        pts.len(),
        25,
        "a line of 25 lattice points (the default is one of them)"
    );
    assert!(pts.iter().all(|p| p.x == -5.0 && p.y >= -3.0 && p.y <= 3.0));
}

// ---------------------------------------------------------------- Steer: sources placed first (cmb-13)
#[test]
fn steer_sources_follow_the_placement_rules_and_are_locked_after_the_first_beat() {
    let mut g = SteerGame::new(lv("cmb-13"));
    assert!(g.sources().is_empty());
    assert!(g.place_source(SourceKind::Repeller, v2(-3.5, 0.0)).is_ok());
    assert_eq!(g.sources().len(), 1);
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(-3.0, 1.0)),
        Err(ShapePlaceError::Full),
        "the limit is one source"
    );
    assert!(g.remove_source(0));
    assert!(g.sources().is_empty());
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(5.0, 0.0)),
        Err(ShapePlaceError::OutsideZone)
    );
    assert!(
        matches!(
            g.place_source(SourceKind::Repeller, v2(-0.94, -0.9)),
            Err(ShapePlaceError::OnRegion(_))
        ),
        "not on the obstacle"
    );
    assert!(
        matches!(
            g.place_source(SourceKind::Repeller, v2(3.76, -2.05)),
            Err(ShapePlaceError::OutsideZone | ShapePlaceError::OnRegion(_))
        ),
        "not on the target"
    );
    assert_eq!(
        g.place_source(SourceKind::SwirlCcw, v2(-3.5, 0.0)),
        Err(ShapePlaceError::KindUnavailable),
        "only repellers and attractors"
    );
    assert!(g.sources().is_empty(), "refused placements change nothing");
    g.place_source(SourceKind::Attractor, v2(-3.5, 0.0))
        .unwrap();
    g.choose(Action::Wait).unwrap();
    assert!(
        g.place_source(SourceKind::Repeller, v2(-3.0, 1.0)).is_err(),
        "no placing once a beat has started"
    );
    assert!(!g.remove_source(0) && !g.clear_sources(), "nor removing");
    assert_eq!(g.sources().len(), 1);
    g.finish_beat();
    while !matches!(g.phase, Phase::Completed(_)) {
        g.step(Action::Wait).unwrap();
    }
    g.retry().unwrap();
    assert_eq!(g.sources().len(), 1, "a retry keeps the placed source");
    assert!(g.clear_sources(), "and it can be changed again");
}

#[test]
fn a_steer_level_without_sources_offers_none() {
    let mut g = SteerGame::new(levels::steer_levels().remove(0));
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(0.0, 0.0)),
        Err(ShapePlaceError::KindUnavailable)
    );
    assert!(!g.remove_source(0) && !g.clear_sources());
    assert!(
        SteerSpec::from_level(&lv("cmb-12")).source_rules.is_none()
            && SteerSpec::from_level(&lv("cmb-11")).source_rules.is_none()
    );
}

#[test]
fn a_placed_source_changes_the_field_steadily_and_does_not_stack() {
    let base = SteerSpec::from_level(&lv("cmb-13"));
    let a = ShapeSource {
        kind: SourceKind::Repeller,
        pos: v2(-3.5, 0.0),
    };
    let with = base.with_sources(&[a]);
    let p = v2(-3.0, 0.3);
    let diff = |t: f64| with.field.eval(p, t) - base.field.eval(p, t);
    assert!(diff(0.0).len() > 0.1, "the source pushes here");
    assert!(
        diff(0.0).dist(diff(5.3)) < 1e-12,
        "and does not depend on the clock"
    );
    assert!(
        with.with_sources(&[a])
            .field
            .eval(p, 0.0)
            .dist(with.field.eval(p, 0.0))
            < 1e-12,
        "placing again does not add a second term"
    );
    assert!(
        with.with_sources(&[])
            .field
            .eval(p, 0.0)
            .dist(base.field.eval(p, 0.0))
            < 1e-12,
        "and removing it restores the level's own field"
    );
    assert_eq!(with.sources.len(), 1);
}

#[test]
fn a_solution_wins_with_its_source_and_fails_without_the_source_or_without_the_gust() {
    let l = lv("cmb-13");
    let base = SteerSpec::from_level(&l);
    let mut found = None;
    'o: for &k in &[SourceKind::Repeller, SourceKind::Attractor] {
        for p in base.sites(0.5) {
            let e = vfield::validate_steer::enumerate(
                &base.with_sources(&[ShapeSource { kind: k, pos: p }]),
            );
            assert!(!e.no_gust_success, "{k:?} at {p:?}: the source alone wins");
            if let Some(sol) = e.solutions.first() {
                found = Some((k, p, sol.clone()));
                break 'o;
            }
        }
    }
    let (kind, pos, sol) = found.expect("some source has a solution");
    let play = |with_source: bool, gusts: bool| {
        let mut g = SteerGame::new(l.clone());
        if with_source {
            g.place_source(kind, pos).unwrap();
        }
        let mut end = None;
        for a in &sol {
            match g.step(if gusts { *a } else { Action::Wait }) {
                Ok(e) => end = e,
                Err(_) => break, // the run has already ended (for example on the obstacle)
            }
        }
        end
    };
    assert_eq!(play(true, true), Some(End::Success));
    assert_ne!(
        play(false, true),
        Some(End::Success),
        "the same gusts with no source also win"
    );
    assert_ne!(
        play(true, false),
        Some(End::Success),
        "the source with no gusts also wins"
    );
}

// ---------------------------------------------------------------- Synchronize: sources placed first (cmb-9)
#[test]
fn sync_sources_follow_the_placement_rules() {
    let mut g = SyncGame::new(lv("cmb-9"));
    assert!(g.sources().is_empty());
    assert!(g.place_source(SourceKind::Attractor, v2(2.5, 1.0)).is_ok());
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(0.0, 2.0)),
        Err(ShapePlaceError::Full),
        "the limit is one source"
    );
    assert!(g.remove_source(0) && g.sources().is_empty());
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(-5.0, 2.0)),
        Err(ShapePlaceError::OutsideZone),
        "left of the area"
    );
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(0.0, -1.0)),
        Err(ShapePlaceError::OutsideZone),
        "below the area (it is the upper half)"
    );
    assert_eq!(
        g.place_source(SourceKind::SwirlCw, v2(0.0, 2.0)),
        Err(ShapePlaceError::KindUnavailable),
        "only repellers and attractors"
    );
    assert!(g.sources().is_empty(), "refused placements change nothing");
    // unlike a Steer run, a Synchronize attempt can change its source between launches
    g.place_source(SourceKind::Repeller, v2(0.0, 2.0)).unwrap();
    g.launch();
    assert!(g.clear_sources(), "a source can be changed after a launch");
}

#[test]
fn a_synchronize_level_without_sources_offers_none_and_the_old_levels_are_unchanged() {
    let mut g = SyncGame::new(levels::sync_levels().remove(0));
    assert_eq!(
        g.place_source(SourceKind::Repeller, v2(0.0, 0.0)),
        Err(ShapePlaceError::KindUnavailable)
    );
    assert!(!g.remove_source(0) && !g.clear_sources());
    for l in levels::sync_levels() {
        let sp = SyncSpec::from_level(&l);
        assert!(
            sp.source_rules.is_none() && sp.sources.is_empty(),
            "{}",
            l.id
        );
        assert_eq!(
            sp.with_sources(&[ShapeSource {
                kind: SourceKind::Repeller,
                pos: v2(0.0, 0.0)
            }])
            .sources
            .len(),
            0,
            "{}: a level with no sources ignores them",
            l.id
        );
    }
}

#[test]
fn a_placed_source_changes_the_field_every_probe_flies_steadily_and_does_not_stack() {
    let base = SyncSpec::from_level(&lv("cmb-9"));
    let a = ShapeSource {
        kind: SourceKind::Attractor,
        pos: v2(2.5, 1.0),
    };
    let with = base.with_sources(&[a]);
    let p = v2(2.0, 0.8);
    let diff = |t: f64| with.field.eval(p, t) - base.field.eval(p, t);
    assert!(diff(0.0).len() > 0.1, "the source pulls here");
    assert!(
        diff(0.0).dist(diff(5.3)) < 1e-12,
        "and does not pulse with the clock"
    );
    assert!(
        with.with_sources(&[a])
            .field
            .eval(p, 1.0)
            .dist(with.field.eval(p, 1.0))
            < 1e-12,
        "placing again does not add a second term"
    );
    assert!(
        with.with_sources(&[])
            .field
            .eval(p, 1.0)
            .dist(base.field.eval(p, 1.0))
            < 1e-12
    );
    // and both probes really fly in it
    let moved = (0..2)
        .filter(|&i| with.fly_one(i, 4.0).end().dist(base.fly_one(i, 4.0).end()) > 0.05)
        .count();
    assert!(moved >= 1, "at least one probe's flight changes");
}

#[test]
fn a_solution_wins_with_its_source_and_fails_without_it_or_at_the_default_delays() {
    let l = lv("cmb-9");
    let base = SyncSpec::from_level(&l);
    let mut found = None;
    'o: for &k in &[SourceKind::Repeller, SourceKind::Attractor] {
        for p in base.sites(0.5) {
            let spec = base.with_sources(&[ShapeSource { kind: k, pos: p }]);
            assert!(
                !spec.fly(&[0.0, 0.0]).success,
                "{k:?} at {p:?}: the source wins at the default delays"
            );
            for a in 0..61 {
                for b in 0..61 {
                    let d = [a as f64 * COMBO_DELAY_STEP, b as f64 * COMBO_DELAY_STEP];
                    if spec.fly(&d).success {
                        found = Some((k, p, d));
                        break 'o;
                    }
                }
            }
        }
    }
    let (kind, pos, d) = found.expect("some source has a winning pair of delays");
    assert!(
        d[0].max(d[1]) > DELAY_DEAD_S,
        "the first solution found is within the dead band of the default delays"
    );
    let play = |with_source: bool, delays: [f64; 2]| {
        let mut g = SyncGame::new(l.clone());
        if with_source {
            g.place_source(kind, pos).unwrap();
        }
        g.set_delay(0, delays[0]);
        g.set_delay(1, delays[1]);
        g.launch().success
    };
    assert!(
        play(true, d),
        "the winning pair does not win through the game"
    );
    assert!(!play(false, d), "the same delays win with no source");
    assert!(
        !play(true, [0.0, 0.0]),
        "the source wins at the default delays"
    );
}

#[test]
fn no_solution_comes_near_releasing_everything_at_once() {
    let r = rep("cmb-9");
    assert!(
        r.nearest_win_s.is_some_and(|m| m >= 3.0),
        "nearest solution only {:?} s from the default delays",
        r.nearest_win_s
    );
    assert!(
        rep("cmb-7").nearest_win_s.is_none(),
        "the measure is for Synchronize levels only"
    );
}

// ---------------------------------------------------------------- Synchronize: a start slot chosen first (cmb-10)
#[test]
fn start_slots_are_a_numbered_choice_and_the_probe_starts_from_the_chosen_one() {
    let mut g = SyncGame::new(lv("cmb-10"));
    let (probe, slots) = g.spec.slots.clone().expect("cmb-10 offers start slots");
    assert_eq!((probe, slots.len(), g.spec.slot), (1, 13, 0));
    assert_eq!(
        g.spec.starts[probe], slots[0],
        "slot 1 is the default start"
    );
    assert!(
        !g.set_slot(0),
        "choosing the slot already chosen changes nothing"
    );
    assert!(!g.set_slot(slots.len()), "there is no fourteenth slot");
    assert!(g.set_slot(3));
    assert_eq!(g.spec.starts[probe], slots[3]);
    assert!(
        g.spec.fly_one(probe, 2.0).points[0].dist(slots[3]) < 1e-9,
        "the flight begins at the chosen slot"
    );
    assert!(
        g.spec.fly_one(0, 2.0).points[0].dist(g.spec.starts[0]) < 1e-9,
        "the other probe is not affected"
    );
    // the other levels have no slots
    for l in levels::sync_levels() {
        let mut g = SyncGame::new(l);
        assert!(g.spec.slots.is_none() && !g.set_slot(1));
    }
}

#[test]
fn cmb_10_needs_the_slot_and_the_delays_and_a_win_exists() {
    let l = lv("cmb-10");
    let r = rep("cmb-10");
    assert_eq!(r.axis, "start slot");
    assert_eq!(r.default_wins, 0, "no delays win from the default slot");
    assert_eq!(r.none_wins, 0, "releasing both at once wins from no slot");
    assert_eq!(
        r.dead_wins, 0,
        "no pair of delays within 1.5 s of a joint release wins from any slot"
    );
    assert_eq!(r.settings, 13);
    assert!(
        r.settings_with_wins >= 1 && r.settings_with_wins <= 3,
        "{} of {} slots win",
        r.settings_with_wins,
        r.settings
    );
    assert!(
        r.peak_wins >= 8,
        "the winning delays are a set, not a knife edge ({})",
        r.peak_wins
    );
    // play it: scan the slots and the delays through the real game
    let mut won_from = vec![];
    for slot in 0..13 {
        let mut g = SyncGame::new(l.clone());
        g.set_slot(slot);
        'scan: for a in 0..=30 {
            for b in 0..=30 {
                g.set_delay(0, a as f64 * 0.4);
                g.set_delay(1, b as f64 * 0.4);
                if g.launch().success {
                    won_from.push(slot);
                    break 'scan;
                }
            }
        }
    }
    assert!(
        !won_from.is_empty() && !won_from.contains(&0),
        "won from slots {won_from:?}"
    );
    assert!(won_from.len() <= 3);
}

#[test]
fn the_catalog_lists_the_start_slots() {
    let text = vfield::catalog::render();
    assert!(text.contains("numbered start slots (slot 1 is its default)"));
    assert_eq!(
        text.matches("numbered start slots").count(),
        1,
        "only cmb-10 has them"
    );
}

// ---------------------------------------------------------------- the select screen groups the levels in families
#[test]
fn combination_levels_are_grouped_in_contiguous_families_that_fit_the_select_screen() {
    let ids: Vec<_> = levels::chapter(Chapter::Combo)
        .iter()
        .map(|l| l.id)
        .collect();
    let fams: Vec<usize> = ids.iter().map(|id| levels::combo_family(id)).collect();
    assert!(
        fams.windows(2).all(|w| w[0] <= w[1]),
        "families must be contiguous and in order: {fams:?}"
    );
    for f in 0..levels::COMBO_FAMILIES.len() {
        assert!(fams.contains(&f), "family {f} is empty");
    }
    assert_eq!(levels::combo_family("cmb-10"), 1, "the two-control levels");
    assert_eq!(levels::combo_family("cmb-13"), 2, "set up, then steer");
    assert_eq!(levels::combo_family("cmb-22"), 1, "a dial before the run");
    assert_eq!(levels::combo_family("cmb-29"), 3, "learn, then act");
    assert_eq!(levels::combo_family("cmb-27"), 3, "test, then report");
    assert_eq!(levels::combo_family("cmb-17"), 3, "learn, then act");
    assert_eq!(levels::combo_family("cmb-20"), 4, "three decisions");
    assert_eq!(levels::combo_family("cmb-30"), 4, "three decisions");
    assert_eq!(levels::combo_family("cmb-31"), 4, "three decisions");
    assert_eq!(levels::combo_family("cmb-39"), 4, "three decisions");
    assert_eq!(levels::combo_family("cmb-40"), 4, "three decisions");
    assert_eq!(levels::combo_family("cmb-44"), 4, "three decisions");
    assert_eq!(levels::combo_family("cmb-35"), 5, "time two probes");
    assert_eq!(levels::combo_family("cmb-36"), 5, "time two probes");
    assert_eq!(levels::combo_family("cmb-32"), 6, "start, then source");
    // the select screen has three columns (`levels::combo_column`). Each column's rows shrink to fit (44 px at most, 36 px
    // at least; headings 26 px, from y = 160, ending above the Back button at y = 740), so what must hold is that
    // every column fits with the smallest rows.
    for (page, col) in (0..2).flat_map(|p| (0..3).map(move |c| (p, c))) {
        let in_col = |f: usize| levels::combo_column(f) == col && levels::combo_page(f) == page;
        let rows = fams.iter().filter(|&&f| in_col(f)).count();
        let heads = (0..levels::COMBO_FAMILIES.len())
            .filter(|&f| in_col(f))
            .count();
        assert!(
            160 + rows * 36 + heads * 26 <= 735,
            "column {col} has {rows} rows: too many even at 36 px"
        );
        let pitch = ((575.0 - 26.0 * heads as f32) / rows.max(1) as f32).clamp(36.0, 44.0);
        assert!(pitch >= 36.0);
    }
}

// ---------------------------------------------------------------- Steer: a dial chosen before the first beat (cmb-22)
#[test]
fn the_steer_dial_is_chosen_before_the_first_beat_and_changes_the_field() {
    let mut g = SteerGame::new(lv("cmb-22"));
    let levels = g.spec.dial_levels.clone().expect("cmb-22 offers a dial");
    assert_eq!((levels.len(), g.spec.dial), (13, 0));
    assert_eq!(levels[0], 1.0, "the first setting is the default");
    assert!(
        !g.set_dial(0),
        "choosing the setting already chosen changes nothing"
    );
    assert!(!g.set_dial(levels.len()), "there is no fourteenth setting");
    let p = v2(0.0, 1.0);
    let before = g.spec.field.eval(p, 0.0);
    assert!(g.set_dial(1));
    let after = g.spec.field.eval(p, 0.0);
    assert!(before.dist(after) > 0.05, "the dial must change the arrows");
    // once the first beat is played the dial is locked
    g.step(Action::Wait).unwrap();
    assert!(!g.set_dial(2));
    assert_eq!(g.spec.dial, 1);
    // levels without a dial ignore it
    for l in levels::steer_levels() {
        let mut g = SteerGame::new(l);
        assert!(g.spec.dial_levels.is_none() && !g.set_dial(1));
    }
}

#[test]
fn cmb_22_needs_the_dial_and_the_gust_and_a_win_exists() {
    let l = lv("cmb-22");
    assert_eq!(levels::combo_requires("cmb-22"), ["ste-1", "exp-1"]);
    let r = rep("cmb-22");
    assert_eq!(r.axis, "dial setting");
    assert_eq!(r.none_wins, 0, "no gust-free run wins at any setting");
    assert_eq!(r.default_wins, 0, "no gust wins at the default setting");
    assert_eq!(
        r.settings_with_wins, 3,
        "three adjacent settings admit a win"
    );
    assert!(
        r.peak_wins >= 4,
        "the winning gusts are a set, not a knife edge ({})",
        r.peak_wins
    );
    assert!(
        r.informed_admits_win,
        "a player who scans the settings finds one that works"
    );
    // play it: the dial that works is found by scanning the settings, then a gust is found by trying
    let mut won_at: Vec<usize> = vec![];
    for dial in 0..13 {
        let mut g = SteerGame::new(l.clone());
        g.set_dial(dial);
        if vfield::validate_steer::enumerate(&g.spec).successes > 0 {
            won_at.push(dial);
        }
    }
    assert!(
        !won_at.is_empty() && !won_at.contains(&0),
        "won at settings {won_at:?}"
    );
}

#[test]
fn the_catalog_lists_the_steer_dial() {
    let text = vfield::catalog::render();
    assert!(text.contains("the dial is also chosen before the first beat"));
    assert_eq!(
        text.matches("the dial is also chosen before the first beat")
            .count(),
        1
    );
}

// ---------------------------------------------------------------- Synchronize: a dial chosen first (cmb-23)
#[test]
fn the_sync_dial_is_a_numbered_choice_that_changes_the_field() {
    let mut g = SyncGame::new(lv("cmb-23"));
    let levels = g.spec.dial_levels.clone().expect("cmb-23 offers a dial");
    assert_eq!((levels.len(), g.spec.dial), (13, 0));
    assert_eq!(levels[0], 1.0, "the first setting is the default");
    assert!(
        !g.set_dial(0),
        "choosing the setting already chosen changes nothing"
    );
    assert!(!g.set_dial(levels.len()), "there is no fourteenth setting");
    let p = v2(0.0, 1.0);
    let before = g.spec.field.eval(p, 2.0);
    assert!(g.set_dial(1));
    let after = g.spec.field.eval(p, 2.0);
    assert!(before.dist(after) > 0.05, "the dial must change the arrows");
    // the other levels have no dial
    for l in levels::sync_levels() {
        let mut g = SyncGame::new(l);
        assert!(g.spec.dial_levels.is_none() && !g.set_dial(1));
    }
}

#[test]
fn cmb_23_needs_the_dial_and_the_delays_and_a_win_exists() {
    let l = lv("cmb-23");
    assert_eq!(levels::combo_requires("cmb-23"), ["syn-1", "exp-1"]);
    let r = rep("cmb-23");
    assert_eq!(r.axis, "dial setting");
    assert_eq!(r.default_wins, 0, "no delays win at the default setting");
    assert_eq!(r.none_wins, 0, "releasing both at once wins at no setting");
    assert_eq!(r.dead_wins, 0);
    assert_eq!(
        r.settings_with_wins, 3,
        "three adjacent settings admit a win"
    );
    assert!(
        r.peak_wins >= 15,
        "the winning delays are a wide set ({})",
        r.peak_wins
    );
    let mut won_at: Vec<usize> = vec![];
    for dial in 0..13 {
        let mut g = SyncGame::new(l.clone());
        g.set_dial(dial);
        'scan: for a in 0..=30 {
            for b in 0..=30 {
                g.set_delay(0, a as f64 * 0.4);
                g.set_delay(1, b as f64 * 0.4);
                if g.launch().success {
                    won_at.push(dial);
                    break 'scan;
                }
            }
        }
    }
    assert!(
        !won_at.is_empty() && !won_at.contains(&0),
        "won at settings {won_at:?}"
    );
    assert!(won_at.len() <= 3);
}

#[test]
fn the_catalog_lists_the_sync_dial() {
    let text = vfield::catalog::render();
    assert_eq!(text.matches("the dial is also chosen first").count(), 1);
}

// ---------------------------------------------------------------- Tempo: a dial chosen before the launch (cmb-24)
#[test]
fn the_tempo_dial_is_a_numbered_choice_that_changes_the_field() {
    let mut g = TempoGame::new(lv("cmb-24"));
    let levels = g.dial_levels().cloned().expect("cmb-24 offers a dial");
    assert_eq!((levels.len(), g.dial), (13, 0));
    assert_eq!(levels[0], 1.0, "the first setting is the default");
    assert!(
        !g.set_dial(0),
        "choosing the setting already chosen changes nothing"
    );
    assert!(!g.set_dial(levels.len()), "there is no fourteenth setting");
    let p = v2(0.0, 1.0);
    let before = g.level.field.eval(p, 3.0);
    assert!(g.set_dial(1));
    let after = g.level.field.eval(p, 3.0);
    assert!(before.dist(after) > 0.05, "the dial must change the arrows");
    // the other Tempo levels have no dial
    for l in levels::tempo_levels() {
        let mut g = TempoGame::new(l);
        assert!(g.dial_levels().is_none() && !g.set_dial(1));
    }
}

#[test]
fn cmb_24_needs_the_dial_and_the_phase_and_a_win_exists() {
    let l = lv("cmb-24");
    assert_eq!(levels::combo_requires("cmb-24"), ["tem-1", "exp-1"]);
    let r = rep("cmb-24");
    assert_eq!(r.axis, "dial setting");
    assert_eq!(
        r.default_wins, 0,
        "no launch phase wins at the default setting"
    );
    assert_eq!(r.none_wins, 0, "launching at phase 0 wins at no setting");
    assert_eq!(
        r.dead_wins, 0,
        "no launch within 1.5 s of phase 0 wins at any setting"
    );
    assert_eq!(r.settings, 13);
    assert_eq!(r.settings_with_wins, 3);
    assert!(
        r.peak_wins >= 24,
        "at the best setting the winning phases are a window, not a knife edge ({})",
        r.peak_wins
    );
    // play it through the game: scrub every phase at every setting
    let mut won_at = vec![];
    for dial in 0..13 {
        let mut g = TempoGame::new(l.clone());
        g.set_dial(dial);
        let period = g.period();
        if (0..240).any(|i| {
            g.set_phase(period * i as f64 / 240.0);
            g.launch().success
        }) {
            won_at.push(dial);
        }
    }
    assert!(
        !won_at.is_empty() && !won_at.contains(&0),
        "won at settings {won_at:?}"
    );
    assert!(won_at.len() <= 3);
    assert!(
        vfield::validate::solvable(&l),
        "the level is solvable only at a setting other than the default"
    );
}

#[test]
fn the_catalog_lists_the_tempo_dial() {
    let text = vfield::catalog::render();
    assert_eq!(
        text.matches("the dial is also chosen before the launch")
            .count(),
        1
    );
}

// ---------------------------------------------------------------- the protocol measures (see docs/07-combinations.md)
#[test]
fn the_protocol_passes_the_levels_built_for_it_and_names_the_failures_of_older_ones() {
    // cmb-9, cmb-12 and cmb-13 and the levels redesigned for the protocol meet every measure of it
    for id in [
        "cmb-9", "cmb-10", "cmb-11", "cmb-12", "cmb-13", "cmb-22", "cmb-23", "cmb-24", "cmb-28",
    ] {
        let p = protocol(&lv(id));
        assert!(p.failures().is_empty(), "{id}: {:?}", p.failures());
        assert!(
            p.longest_window >= 3 && p.interior && p.blind_fraction <= 0.25,
            "{id}"
        );
    }
    // levels built before the protocol are pinned as failing it, so that a change to them is a decision and not an accident
    // the first cmb-10 (five slots; replaced in step 5) stays here as a fixture
    let old10 = old_cmb_10();
    let p10 = protocol_of(&old10, &report_for(&old10, SITE_STEP));
    assert!(p10.failures().iter().any(|f| f.contains("fill ratio")) && p10.longest_window < 3);
    // with the anchor reader measured, the informed-over-blind measure also failed for it (blind 0.40: at best 2.5)
    assert!(p10.failures().iter().any(|f| f.contains("informed scan")));
    // the first cmb-11 (replaced in step 5 because 42% of its launch phases admit a win) stays here as a fixture
    let old11 = old_cmb_11();
    let p11 = protocol_of(&old11, &report_for(&old11, SITE_STEP));
    assert_eq!(
        p11.failures(),
        vec!["informed scan less than 4x a random setting"]
    );
    // a dial with five settings cannot satisfy a window of three and informed at least four times blind together
    let old24 = old_cmb_24();
    let p24 = protocol_of(&old24, &report_for(&old24, SITE_STEP));
    assert!(p24.longest_window < 3, "the first cmb-24 had five settings");
    assert!(p24.failures().iter().any(|f| f.contains("informed scan")));
}

// ---------------------------------------------------------------- Steer + Synchronize: a drone released first (cmb-28)
#[test]
fn the_drone_is_released_at_a_chosen_delay_before_the_first_beat() {
    let mut g = SteerGame::new(lv("cmb-28"));
    let c = g.spec.companion.clone().expect("cmb-28 has a drone");
    assert_eq!((c.delays.len(), g.spec.drone, c.delays[0]), (25, 0, 0.0));
    assert_eq!(c.band, 0.6);
    assert!(
        !g.set_drone(0),
        "choosing the release already chosen changes nothing"
    );
    assert!(!g.set_drone(c.delays.len()), "there is no such release");
    // a release at which the drone reaches the goal has an arrival time and a path that ends at the goal
    let i = (0..c.delays.len())
        .find(|&i| g.spec.with_drone(i).drone_arrival.is_some())
        .expect("some release reaches the goal");
    assert!(g.set_drone(i));
    let a = g.spec.drone_arrival.unwrap();
    let path = g.spec.drone_path();
    let goal = &g.spec.regions[g.spec.goal];
    assert!(path.last().unwrap().dist(goal.center) <= goal.radius + 1e-9);
    assert!(a > c.delays[i], "the drone arrives after it is released");
    // locked once the first beat is played
    g.step(Action::Wait).unwrap();
    assert!(!g.set_drone(0));
    assert_eq!(g.spec.drone, i);
    // levels without a drone have none
    for l in levels::steer_levels() {
        let mut g = SteerGame::new(l);
        assert!(g.spec.companion.is_none() && !g.set_drone(1) && g.spec.drone_path().is_empty());
    }
}

#[test]
fn reaching_the_goal_outside_the_band_of_the_drone_is_a_failed_rendezvous() {
    let base = SteerSpec::from_level(&lv("cmb-28"));
    let n = base.companion.as_ref().unwrap().delays.len();
    let beats = base.beats;
    let mut seen_missed = false;
    let mut seen_success = false;
    for i in 0..n {
        let spec = base.with_drone(i);
        for b in 0..beats {
            for d in 0..spec.dirs.count() {
                let mut plan = vec![Action::Wait; beats];
                plan[b] = Action::Gust(d);
                let Ok(run) = spec.replay(&plan) else {
                    continue;
                };
                match run.end {
                    Some(End::Failed(FailReason::MissedRendezvous)) => seen_missed = true,
                    Some(End::Success) => seen_success = true,
                    _ => {}
                }
            }
        }
    }
    assert!(seen_success, "some release and gust meet the drone");
    assert!(
        seen_missed,
        "some gust reaches the goal at a release where the arrival is outside the band"
    );
}

#[test]
fn cmb_28_needs_the_release_and_the_gust_and_a_win_exists() {
    assert_eq!(levels::combo_requires("cmb-28"), ["ste-1", "syn-1"]);
    let r = rep("cmb-28");
    assert_eq!(r.axis, "drone release");
    assert_eq!(
        r.none_wins, 0,
        "no gust-free run meets the drone at any release"
    );
    assert_eq!(
        r.default_wins, 0,
        "no gust meets the drone at the default release"
    );
    assert_eq!(r.dead_wins, 0);
    assert_eq!(
        r.settings_with_wins, 3,
        "three adjacent releases admit a meeting"
    );
    assert!(
        r.informed_measured && r.informed_admits_win,
        "the anchor reader finds a winning release"
    );
}

#[test]
fn the_catalog_lists_the_drone() {
    let text = vfield::catalog::render();
    assert_eq!(text.matches("a drone starts at").count(), 1);
}

// ---------------------------------------------------------------- the three-way scan (Steer + Shape + Tempo)
fn three_way_level(field: Field, regions: Vec<Region>) -> Level {
    let mut l = lv("cmb-13");
    l.field = field;
    l.regions = regions;
    let Rules::Steer { period, .. } = &mut l.rules else {
        panic!()
    };
    *period = Some(12.0);
    l
}

#[test]
fn the_three_way_scan_counts_wins_and_notices_a_gust_free_win() {
    // a stream straight to the goal: a gust-free run wins at every phase and source, so no decision is needed
    let open = three_way_level(
        Field::new().fixed(Term::Uniform(v2(1.2, 0.0))),
        vec![Region::target(4.4, 0.0, 0.9)],
    );
    let r = three_way(&open, 6, 2.0, false);
    assert_eq!((r.phases, r.winning_phases.len()), (6, 6));
    assert!(r.without_gust > 0 && !r.all_needed());
    // with the early exit the scan stops at the first gust-free win
    let early = three_way(&open, 6, 2.0, true);
    assert!(early.without_gust > 0 && early.wins <= r.wins);
    // a target far outside the reach of one gust: nothing wins
    let closed = three_way_level(
        Field::new().fixed(Term::Uniform(v2(1.2, 0.0))),
        vec![Region::target(4.4, 40.0, 0.5)],
    );
    let r = three_way(&closed, 6, 2.0, false);
    assert_eq!(
        (r.wins, r.winning_phases.len(), r.phase_window()),
        (0, 0, 0)
    );
    assert!(!r.all_needed());
}

#[test]
fn the_phase_window_is_the_longest_run_of_adjacent_winning_phases() {
    let r = ThreeWayReport {
        phases: 12,
        sources: 5,
        winning_phases: vec![1, 2, 5, 6, 7, 11],
        winning_sources: vec![0, 3],
        ..Default::default()
    };
    assert_eq!(r.phase_window(), 3);
    assert!((r.blind_phase_fraction() - 0.5).abs() < 1e-12);
    assert!((r.blind_source_fraction() - 0.4).abs() < 1e-12);
}

// ---------------------------------------------------------------- Tempo: test launches, then report the window (cmb-27)
#[test]
fn cmb_27_meets_the_probe_bar() {
    assert_eq!(levels::combo_requires("cmb-27"), ["tem-1", "exp-1"]);
    let r = vfield::validate_probe::report(&lv("cmb-27"));
    assert!(r.failures().is_empty(), "{:?}", r.failures());
    assert!(r.contiguous && r.informed_right == r.shifts);
    assert!(
        r.informed_tests <= 10,
        "the informed strategy fits in the test budget"
    );
    assert!(
        r.blind_rate <= 0.05,
        "random testing is right {:.1}% of the time",
        100.0 * r.blind_rate
    );
    assert!(r.robust.iter().all(|&ok| ok));
}

#[test]
fn the_test_budget_is_spent_by_test_launches_and_a_report_ends_the_attempt() {
    let mut g = TempoGame::new(lv("cmb-27"));
    let rules = g
        .probe_rules()
        .cloned()
        .expect("cmb-27 has test-then-report rules");
    assert_eq!((rules.tests, rules.shifts.len(), rules.streak), (10, 5, 3));
    assert_eq!(g.probe.as_ref().unwrap().tests_left, 10);
    // a test launch shows whether the probe reached the goal, and uses one test
    let hit = g.test(1.0).expect("a test is allowed");
    assert_eq!(g.probe.as_ref().unwrap().tests_left, 9);
    assert_eq!(g.attempts.len(), 1);
    assert_eq!(g.attempts[0].success, hit);
    // the tests run out
    for i in 0..9 {
        assert!(g.test(i as f64).is_some());
    }
    assert!(g.test(3.0).is_none(), "no test is left");
    // a report ends the attempt: no more tests and no second report
    let (a, b) = g.true_window().unwrap();
    assert_eq!(g.conclude(a, b), Some(true));
    assert!(g.conclude(a, b).is_none() && g.test(1.0).is_none());
    assert!(!g.won, "one right report is not the streak of three");
    // the next attempt has all its tests back and a different hidden shift
    let before = g.probe.as_ref().unwrap().shift_index;
    assert!(g.next_attempt());
    let st = g.probe.as_ref().unwrap();
    assert_eq!((st.tests_left, st.results.len(), st.judged), (10, 0, None));
    assert_ne!(
        st.shift_index, before,
        "never the same shift twice in a row"
    );
    assert!(g.attempts.is_empty());
}

#[test]
fn a_report_is_right_within_the_tolerance_on_both_edges_and_three_in_a_row_win() {
    let mut g = TempoGame::new(lv("cmb-27"));
    let tol = g.probe_rules().unwrap().tol;
    let period = g.period();
    let mut right_in_a_row = 0;
    for round in 0..3 {
        let (a, b) = g.true_window().unwrap();
        // just inside the tolerance on both edges is right
        let ok = g.conclude(a + tol * 0.9, b - tol * 0.9);
        assert_eq!(ok, Some(true), "round {round}");
        right_in_a_row += 1;
        assert_eq!(g.probe.as_ref().unwrap().streak, right_in_a_row);
        if round < 2 {
            assert!(g.next_attempt());
        }
    }
    assert!(g.won, "three right reports in a row complete the level");
    assert!(!g.next_attempt(), "a won level has no next attempt");
    // a wrong report (just outside the tolerance on one edge) resets the streak
    let mut g = TempoGame::new(lv("cmb-27"));
    let (a, b) = g.true_window().unwrap();
    assert_eq!(g.conclude(a + tol * 0.9, b), Some(true));
    assert!(g.next_attempt());
    let (a, b) = g.true_window().unwrap();
    assert_eq!(g.conclude(a + tol * 1.2, b), Some(false));
    assert_eq!(g.probe.as_ref().unwrap().streak, 0);
    // the edges are compared round the cycle: an edge just past the end of the cycle is close to one just before it
    assert!(cyclic_distance(0.1, period - 0.1, period) < 0.21);
}

#[test]
fn the_hidden_shift_moves_the_window_by_the_shift_and_other_levels_have_no_probe() {
    let l = lv("cmb-27");
    let (a0, w) = tempo_window(&l).expect("one window");
    let mut g = TempoGame::new(l.clone());
    let p = g.period();
    for (i, shift) in g
        .probe_rules()
        .unwrap()
        .shifts
        .clone()
        .into_iter()
        .enumerate()
    {
        let st = g.probe.as_mut().unwrap();
        st.shift = shift;
        st.shift_index = i;
        let (a, b) = g.true_window().unwrap();
        assert!(cyclic_distance(a, (a0 - shift).rem_euclid(p), p) < 1e-9);
        assert!(cyclic_distance(b, (a0 + w - shift).rem_euclid(p), p) < 1e-9);
    }
    for l in levels::tempo_levels() {
        let mut g = TempoGame::new(l);
        assert!(g.probe.is_none() && g.test(1.0).is_none() && !g.next_attempt());
    }
}

#[test]
fn the_catalog_lists_the_probe_rules() {
    let text = vfield::catalog::render();
    assert_eq!(
        text.matches("the field is hidden and its clock is shifted")
            .count(),
        1
    );
}

// ---------------------------------------------------------------- the anchor reader (Synchronize) and its Tempo counterpart
#[test]
fn the_informed_reader_is_measured_for_synchronize_levels_and_the_tempo_dial() {
    for id in ["cmb-9", "cmb-10", "cmb-23"] {
        let r = rep(id);
        assert!(r.informed_measured, "{id}");
        assert_eq!(r.informed_reader, "anchor", "{id}");
        let rate = r.informed_rate.expect("the anchor reader reports a rate");
        eprintln!(
            "{id}: anchor rate {rate:.2}, blind {:.2}",
            r.blind_setting_fraction
        );
        // it finds a setting that admits a win, and that setting is not the default (which admits none)
        assert!(rate >= 0.5, "{id}: anchor rate {rate:.2}");
        assert_eq!(r.default_wins, 0, "{id}");
    }
    let r24 = rep("cmb-24");
    assert!(r24.informed_measured);
    assert_eq!(r24.informed_reader, "nearest approach");
    eprintln!(
        "cmb-24: rate {:?}, blind {:.2}",
        r24.informed_rate, r24.blind_setting_fraction
    );
    // informed at least 4 times blind: met by the redesigned levels; the first cmb-24 (blind 0.40) missed it
    for id in ["cmb-9", "cmb-10", "cmb-23", "cmb-24"] {
        let x = protocol(&lv(id)).informed_over_blind.expect("measured");
        assert!(x >= 4.0, "{id}: informed over blind {x:.1}");
    }
    let old = old_cmb_24();
    let x = protocol_of(&old, &report_for(&old, SITE_STEP))
        .informed_over_blind
        .expect("measured");
    assert!(x < 4.0, "the first cmb-24: informed over blind {x:.1}");
}

// ---------------------------------------------------------------- the second group of protocol measures (step 3)

#[test]
fn the_second_group_of_measures_is_pinned_per_level() {
    let m = |id: &str| extra_measures(&lv(id), &rep(id), false);
    // ten blind launches: only the first cmb-24 (8.8% of its pairs win) found a win half the time
    for id in [
        "cmb-9", "cmb-10", "cmb-23", "cmb-24", "cmb-28", "cmb-22", "cmb-11", "cmb-12", "cmb-13",
    ] {
        assert!(m(id).ten_launch_blind < 0.5, "{id}");
    }
    let old = old_cmb_24();
    let ro = report_for(&old, SITE_STEP);
    assert!(extra_measures(&old, &ro, false).ten_launch_blind >= 0.5);
    // the prune ratio is far below 0.6 everywhere it is defined (it is weak: win sets are sparse)
    for id in [
        "cmb-9", "cmb-10", "cmb-23", "cmb-24", "cmb-28", "cmb-22", "cmb-11", "cmb-12", "cmb-13",
    ] {
        assert!(m(id).prune.unwrap() <= 0.6, "{id}");
    }
    // the wrong reader: the anchor score of cmb-23 is decided by whether both probes can arrive at all, so the reversed
    // reader does as well as the forward one (pinned as failing; the old cmb-10 did the same)
    for id in ["cmb-23"] {
        assert!(m(id).wrong_reader_over_blind.unwrap() > 2.0, "{id}");
    }
    for id in [
        "cmb-9", "cmb-10", "cmb-24", "cmb-28", "cmb-22", "cmb-11", "cmb-12", "cmb-13",
    ] {
        assert!(m(id).wrong_reader_over_blind.unwrap() <= 2.0, "{id}");
    }
    // tolerance of the reader to an off estimate of the control (a time or a position; a dial, a slot and a source are
    // categorical)
    assert!(m("cmb-11").tolerance.unwrap() >= 0.8);
    for id in ["cmb-28", "cmb-12"] {
        assert!(m(id).tolerance.unwrap() < 0.8, "{id}: pinned as failing");
    }
    for id in ["cmb-9", "cmb-10", "cmb-13", "cmb-22", "cmb-23", "cmb-24"] {
        assert!(
            m(id).tolerance.is_none(),
            "{id}: categorical control or nothing to move"
        );
    }
    // one-step survival of a dial: a window of three adjacent settings gives (3 - 1) / 3 = 2 / 3
    for id in ["cmb-22", "cmb-23", "cmb-24"] {
        let x = m(id).one_step_survival.unwrap();
        assert!((x - 2.0 / 3.0).abs() < 1e-9, "{id}: {x}");
    }
    for id in ["cmb-9", "cmb-10", "cmb-11", "cmb-12", "cmb-13", "cmb-28"] {
        assert!(m(id).one_step_survival.is_none(), "{id}: not a dial");
    }
}

#[test]
fn moving_the_target_alone_breaks_cmb_12_and_nothing_else_checked() {
    use vfield::sim::RegionKind::{Hazard, Target};
    // cmb-12: moving target and obstacle together keeps the ablation (4/4, in the report), the target alone does not
    assert_eq!(moved_kind(&lv("cmb-12"), SITE_STEP, Target), Some(3));
    assert_eq!(moved_kind(&lv("cmb-12"), SITE_STEP, Hazard), Some(4));
    for id in ["cmb-22", "cmb-11"] {
        assert_eq!(moved_kind(&lv(id), SITE_STEP, Target), Some(4), "{id}");
        assert_eq!(
            moved_kind(&lv(id), SITE_STEP, Hazard),
            None,
            "{id}: no obstacle"
        );
    }
}

// ---------------------------------------------------------------- step 4: known negatives rebuilt as fixtures
// The prototypes of the early designs are not in the repository, so these are rebuilt from the descriptions in
// docs/07-combinations.md and reproduce the property that made each one fail, not the original numbers.
#[test]
fn early_cmb_12_without_the_upper_obstacle_wins_at_the_edge_and_the_protocol_rejects_it() {
    let mut early = lv("cmb-12");
    early
        .regions
        .retain(|r| r.kind != vfield::sim::RegionKind::Hazard);
    let r = report_for(&early, SITE_STEP);
    let p = protocol_of(&early, &r);
    // the winning starts are the top eight of 25 points: the band touches the end of the line
    let wins: Vec<usize> = (0..r.win_sets.len())
        .filter(|&i| !r.win_sets[i].is_empty())
        .collect();
    assert_eq!(wins, (17..25).collect::<Vec<_>>());
    assert!(!p.interior);
    assert!(p.failures().iter().any(|f| f.contains("touches an end")));
    // the shipped level, which has the obstacle, is accepted
    assert!(protocol(&lv("cmb-12")).failures().is_empty());
}

#[test]
fn a_dial_that_scales_a_sideways_drift_is_substituted_by_a_source_and_is_rejected() {
    use vfield::field::{Field, Term};
    // first cmb-8, rebuilt: a steady stream plus a tunable sideways drift, no obstacle. Almost every dial setting admits
    // some source that wins (the original: 19 to 25 of 25; this rebuild: 21 of 25).
    let mut l = lv("cmb-8");
    l.regions
        .retain(|r| r.kind != vfield::sim::RegionKind::Hazard);
    l.regions[0].center.y = 1.5;
    l.field = Field::new()
        .fixed(Term::Uniform(v2(1.0, 0.0)))
        .tunable(Term::Uniform(v2(0.0, 0.15)));
    let r = report_for(&l, SITE_STEP);
    assert_eq!(r.settings, 25);
    assert!(r.settings_with_wins >= 19, "{} of 25", r.settings_with_wins);
    // rejected: a random setting admits a win far more than half the time (the blind measure of the protocol), and here
    // also the ablation fails (the empty plan and the default setting win), so this fixture is rejected twice
    assert!(r.settings_with_wins as f64 / r.settings as f64 > 0.5);
    assert!(!r.ablation_holds());
    // the shipped level is accepted: 6 of 25 settings, ablation holds
    let ok = rep("cmb-8");
    assert!(ok.ablation_holds() && (ok.settings_with_wins as f64) / (ok.settings as f64) <= 0.25);
}

/// The first `cmb-11`, as it shipped before step 5 of the validation work (docs/07-combinations.md).
fn old_cmb_11() -> Level {
    use vfield::field::{Field, Term};
    let mut l = lv("cmb-11");
    let w = std::f64::consts::TAU / 12.0;
    l.field = Field::new()
        .fixed(Term::Uniform(v2(1.2, 0.0)))
        .fixed(Term::Modulated {
            inner: Box::new(Term::Uniform(v2(0.0, 1.0))),
            offset: 0.0,
            amp: 0.6,
            omega: w,
            phase: w * 5.0,
        });
    l.regions[0].center = v2(4.4, 3.1);
    l.regions[0].radius = 0.5;
    l
}

#[test]
fn the_redesigned_cmb_11_passes_every_measure_and_the_old_one_does_not() {
    let l = lv("cmb-11");
    let r = rep("cmb-11");
    assert!(r.ablation_holds());
    assert_eq!(
        r.settings_with_wins, 5,
        "5 of 24 launch phases admit a win (the old one: 10)"
    );
    assert!(protocol(&l).failures().is_empty());
    let e = extra_measures(&l, &r, true);
    assert!(e.failures().is_empty(), "{:?}", e.failures());
    assert_eq!((e.moved_target, e.moved_obstacle), (4, None));
    // the old one: 10 of 24 phases, informed over blind 2.4
    let old = old_cmb_11();
    let ro = report_for(&old, SITE_STEP);
    assert_eq!(ro.settings_with_wins, 10);
    assert!(ro.ablation_holds());
}

/// The first `cmb-10` (five slots), as it shipped before step 5 of the validation work (docs/07-combinations.md).
fn old_cmb_10() -> Level {
    use vfield::field::{Field, Term};
    use vfield::level::{Rules, SyncCond};
    let w = std::f64::consts::TAU / 12.0;
    let mg = |x: f64, y: f64, ph: f64| Term::Modulated {
        inner: Box::new(Term::Gauss {
            c: v2(x, y),
            k: 1.65,
            sigma: 0.8,
        }),
        offset: 0.0,
        amp: 1.0,
        omega: w,
        phase: ph + 4.0,
    };
    let mut l = lv("cmb-10");
    l.field = Field::new()
        .fixed(Term::Uniform(v2(1.26, -0.16)))
        .fixed(mg(-2.58, -0.68, 5.47))
        .fixed(mg(-1.06, -1.1, 0.2));
    l.regions[0].center = v2(4.5, 0.25);
    l.regions[0].radius = 0.9;
    l.rules = Rules::Synchronize {
        starts: vec![v2(-5.0, 1.05), v2(-4.58, -2.14)],
        goals: vec![0, 0],
        period: 12.0,
        max_delay: 12.0,
        conds: vec![SyncCond::meet(0, 1, 0, -0.6, 0.6)],
        sources: None,
        start_slots: Some((
            1,
            vec![
                v2(-4.58, -2.14),
                v2(-2.18, 1.09),
                v2(-3.05, 0.51),
                v2(-2.52, -1.15),
                v2(-4.83, -1.2),
            ],
        )),
        dial: None,
    };
    l
}

#[test]
fn the_redesigned_cmb_10_has_a_window_of_three_slots_and_the_old_one_does_not() {
    let r = rep("cmb-10");
    assert_eq!(r.settings, 13);
    let wins: Vec<usize> = (0..13).filter(|&i| !r.win_sets[i].is_empty()).collect();
    assert_eq!(
        wins,
        vec![8, 9, 10],
        "slots 9 to 11 (numbered from 1) admit a win"
    );
    let p = protocol(&lv("cmb-10"));
    assert!(p.failures().is_empty(), "{:?}", p.failures());
    assert_eq!((p.longest_window, p.interior), (3, true));
    let e = extra_measures(&lv("cmb-10"), &r, true);
    assert!(e.failures().is_empty(), "{:?}", e.failures());
    assert_eq!((e.moved_target, e.moved_obstacle), (4, None));
    // the old one: five slots, two admit a win
    let old = old_cmb_10();
    let ro = report_for(&old, SITE_STEP);
    assert_eq!((ro.settings, ro.settings_with_wins), (5, 2));
}

/// The first `cmb-24` (five settings), as it shipped before step 5 of the validation work (docs/07-combinations.md).
fn old_cmb_24() -> Level {
    use vfield::field::{Field, Term};
    use vfield::level::Rules;
    let w = std::f64::consts::TAU / 12.0;
    let mut l = lv("cmb-24");
    l.field = Field::new()
        .fixed(Term::Uniform(v2(2.45, 0.03)))
        .tunable(Term::Modulated {
            inner: Box::new(Term::Uniform(v2(0.0, 0.77))),
            offset: 0.0,
            amp: 0.92,
            omega: w,
            phase: 1.02,
        })
        .tunable(Term::Modulated {
            inner: Box::new(Term::Uniform(v2(-0.42, -0.77))),
            offset: 0.0,
            amp: 0.66,
            omega: w,
            phase: 0.6,
        });
    l.regions[0].center = v2(4.5, -1.93);
    l.regions[0].radius = 0.7;
    if let Rules::Tempo { dial, .. } = &mut l.rules {
        *dial = Some(vec![1.0, 0.0, 0.5, 1.5, 2.0]);
    }
    l
}

#[test]
fn the_redesigned_cmb_24_passes_every_measure_and_the_first_one_does_not() {
    let l = lv("cmb-24");
    let r = rep("cmb-24");
    assert!(r.ablation_holds());
    let wins: Vec<usize> = (0..13).filter(|&i| !r.win_sets[i].is_empty()).collect();
    assert_eq!(
        wins,
        vec![8, 9, 10],
        "dial buttons 9 to 11 (values 1.6, 1.8, 2.0) admit a win"
    );
    let p = protocol(&l);
    assert!(p.failures().is_empty(), "{:?}", p.failures());
    assert_eq!((p.longest_window, p.interior), (3, true));
    let e = extra_measures(&l, &r, true);
    assert!(e.failures().is_empty(), "{:?}", e.failures());
    assert_eq!((e.moved_target, e.moved_obstacle), (4, None));
    // the first one: five settings, two of which admit a win, and the band touched the end of the dial
    let old = old_cmb_24();
    let ro = report_for(&old, SITE_STEP);
    assert_eq!((ro.settings, ro.settings_with_wins), (5, 2));
    let po = protocol_of(&old, &ro);
    assert!(!po.interior || po.longest_window < 3);
}

// ---------------------------------------------------------------- Experiment + Predict: test, then forecast (cmb-26)
#[test]
fn cmb_26_the_forecast_level_has_the_bar_it_was_chosen_for() {
    assert_eq!(levels::combo_family("cmb-26"), 3);
    assert_eq!(levels::combo_requires("cmb-26"), ["pre-1", "exp-1"]);
    let r = forecast_report(&lv("cmb-26"));
    eprintln!("{r:?}");
    assert_eq!((r.sets, r.targets, r.choices, r.budget), (6, 3, 5, 4));
    // a random forecast of the three exits is right 1 time in 125
    assert!((r.blind - 1.0 / 125.0).abs() < 1e-12);
    // reading each forecast off the nearest test fails for every set: the rule is needed
    assert_eq!(r.nearest, 0.0);
    // fitting how the leaving point turns passes with tests spread over the range, also when they are moved by 0.15 ...
    assert_eq!((r.rule_spread, r.rule_shifted), (1.0, 1.0));
    // ... and fails when the tests are bunched at one end; random tests pass in at most one set in five
    assert_eq!(r.rule_clustered, 0.0);
    // and a sensible player who puts one test in each fourth of the range, without care, still gets it right in most tries: the
    // first sets were chosen only for exactly spread tests, and the owner's tests (1.62, 3.28, 5.16) failed them
    assert!(
        r.rule_jitter >= 0.8 && r.rule_jitter_min >= 0.8,
        "{} {}",
        r.rule_jitter,
        r.rule_jitter_min
    );
    // a player who tests right beside each refused zone (either side, any number of tests) and copies the neighbouring exit
    // is never right. The first version, with a refused zone of 0.2, let that player win: found by playing it
    assert_eq!(r.adjacent, 0.0);
}

#[test]
fn cmb_26_every_set_needs_more_than_one_answer_and_sets_differ() {
    let l = lv("cmb-26");
    let Rules::Experiment {
        challenge: vfield::level::Challenge::Forecast { pool, guard, .. },
        ..
    } = &l.rules
    else {
        panic!("not a forecast level")
    };
    for set in pool {
        let truth = vfield::modes::experiment::forecast_truth(&l, set).expect("clear outcomes");
        let distinct: std::collections::BTreeSet<_> = truth.iter().collect();
        assert!(
            distinct.len() >= 2,
            "{set:?}: one answer for all three would win"
        );
        // no forecast intensity lies within the guard of another
        assert!(set.windows(2).all(|w| w[1] - w[0] > 2.0 * guard), "{set:?}");
    }
    let sets: std::collections::BTreeSet<String> = pool.iter().map(|s| format!("{s:?}")).collect();
    assert_eq!(sets.len(), pool.len());
}

#[test]
fn cmb_26_the_rig_has_a_budget_and_refuses_the_forecast_intensities() {
    let mut g = ExperimentGame::new(lv("cmb-26"));
    let first = g.targets();
    assert_eq!(first.len(), 3);
    assert_eq!(g.budget(), Some(4));
    // a test within 0.7 of a forecast intensity is refused and does not use a run
    assert!(g.run(first[0]).is_err());
    assert!(g.run(first[1] + 0.6).is_err());
    assert!(g.run(first[1] - 0.6).is_err());
    assert!(g.runs.is_empty());
    let allowed: Vec<f64> = (0..=32)
        .map(|k| k as f64 * 0.25)
        .filter(|&i| !g.is_locked(i))
        .collect();
    assert!(allowed.len() >= 8, "some intensities can be tested");
    for k in 0..4 {
        assert!(g.run(allowed[k * (allowed.len() - 1) / 3]).is_ok(), "{k}");
    }
    assert!(
        g.run(allowed[1]).is_err(),
        "the fifth test is refused: the budget is four"
    );
    // a wrong forecast is not accepted, and a reset gives a new set and four tests again
    let v = g.conclude(vfield::modes::Conclusion::Choices(vec![4, 4, 4]));
    assert!(!v.correct && !g.solved);
    g.reset();
    assert!(g.runs.is_empty());
    assert_ne!(g.targets(), first, "a new set of forecast intensities");
}

#[test]
fn cmb_26_the_right_forecast_is_accepted_only_with_evidence() {
    let l = lv("cmb-26");
    let mut g = ExperimentGame::new(l.clone());
    let exits = l.exits();
    let right: Vec<usize> = vfield::modes::experiment::forecast_truth(&l, &g.targets())
        .unwrap()
        .iter()
        .map(|e| match e {
            Some(e) => exits.iter().position(|x| x == e).unwrap(),
            None => exits.len(),
        })
        .collect();
    assert!(!g.can_conclude(), "no tests yet");
    assert!(
        !g.conclude(vfield::modes::Conclusion::Choices(right.clone()))
            .correct
    );
    let ok: Vec<f64> = (0..=32)
        .map(|k| k as f64 * 0.25)
        .filter(|&i| !g.is_locked(i))
        .collect();
    g.run(ok[0]).ok();
    g.run(ok[ok.len() - 1]).ok();
    assert!(g.can_conclude());
    assert!(
        g.conclude(vfield::modes::Conclusion::Choices(right))
            .correct
    );
    assert!(g.solved);
}

#[test]
fn cmb_23_the_dial_is_a_gate_on_reachability_and_pinned_as_such() {
    // The wrong-reader control fails for cmb-23 (docs/07-combinations.md) because the settings where both probes can reach
    // the target at all are exactly the settings that win: no setting looks close and misses. Pinned so that a change of the
    // level that breaks (or fixes) this is noticed.
    use vfield::modes::synchronize::SyncSpec;
    use vfield::sim::Outcome;
    let l = lv("cmb-23");
    let base = SyncSpec::from_level(&l);
    let r = rep("cmb-23");
    let reach = |spec: &SyncSpec, p: usize| {
        (0..61).any(|d| spec.fly_one(p, d as f64 * 0.2).outcome == Outcome::Reached(spec.goals[p]))
    };
    let both: Vec<usize> = (0..r.win_sets.len())
        .filter(|&i| {
            let spec = base.with_dial(i);
            reach(&spec, 0) && reach(&spec, 1)
        })
        .collect();
    let wins: Vec<usize> = (0..r.win_sets.len())
        .filter(|&i| !r.win_sets[i].is_empty())
        .collect();
    assert_eq!(wins, vec![2, 3, 4]);
    assert_eq!(both, wins, "reachable at both probes == wins");
    // the redesigned cmb-10 is different: both probes reach at six slots that do not win
    let l10 = lv("cmb-10");
    let base10 = SyncSpec::from_level(&l10);
    let r10 = rep("cmb-10");
    let both10: Vec<usize> = (0..r10.win_sets.len())
        .filter(|&i| {
            let spec = base10.with_slot(i);
            reach(&spec, 0) && reach(&spec, 1)
        })
        .collect();
    let wins10: Vec<usize> = (0..r10.win_sets.len())
        .filter(|&i| !r10.win_sets[i].is_empty())
        .collect();
    assert!(both10.len() >= wins10.len() + 6, "{both10:?} vs {wins10:?}");
}

#[test]
fn the_pair_fill_of_a_three_way_scan_tells_a_product_from_a_coupled_set() {
    use vfield::validate_combo::ThreeWayReport;
    // two winning phases and three winning sources: a product has all six pairs, a coupled set only some of them
    let product = ThreeWayReport {
        winning_phases: vec![3, 4],
        winning_sources: vec![1, 2, 7],
        pairs: vec![(3, 1), (3, 2), (3, 7), (4, 1), (4, 2), (4, 7)],
        ..Default::default()
    };
    assert_eq!(product.pair_fill(), 1.0);
    let coupled = ThreeWayReport {
        winning_phases: vec![3, 4],
        winning_sources: vec![1, 2, 7],
        pairs: vec![(3, 1), (3, 2), (4, 7)],
        ..Default::default()
    };
    assert_eq!(coupled.pair_fill(), 0.5);
    assert_eq!(ThreeWayReport::default().pair_fill(), 0.0);
}

// ---------------------------------------------------------------- Shape + Predict: test, then forecast (cmb-33)
#[test]
fn shape_forecast_passes_every_measure() {
    assert_eq!(levels::combo_family("cmb-33"), 3);
    assert_eq!(levels::combo_requires("cmb-33"), ["pre-1", "shp-1"]);
    let r = vfield::validate_combo::shape_forecast_report(&lv("cmb-33"));
    assert_eq!(r.sets, 6);
    assert!(r.failures().is_empty(), "{:?} {r:?}", r.failures());
}

#[test]
fn shape_forecast_refuses_the_band_and_its_mirror_for_that_kind_only() {
    let mut g = ShapeGame::new(lv("cmb-33"));
    for (i, t) in g.targets().into_iter().enumerate() {
        g.select(g.spec.kinds.iter().position(|k| *k == t.kind).unwrap())
            .unwrap();
        for y in [t.pos.y, -t.pos.y] {
            assert!(
                g.place(vfield::v2(0.0, y)).is_err(),
                "forecast {} at {y}",
                i + 1
            );
        }
        assert!(g.sources.is_empty());
    }
    // the first set is all repellers, so an attractor may go where a repeller may not
    g.select(1).unwrap();
    assert!(g.place(g.targets()[0].pos).is_ok());
}

#[test]
fn shape_forecast_game_limits_tests_and_wins_only_by_forecasting() {
    let mut g = ShapeGame::new(lv("cmb-33"));
    let truth: Vec<usize> = g
        .targets()
        .into_iter()
        .map(|t| g.spec.exit_of(t).unwrap())
        .collect();
    assert!(g.refusal().is_some(), "nothing placed");
    assert_eq!(g.forecast(&truth), None, "no evidence yet");
    g.place(vfield::v2(0.0, 0.2)).unwrap();
    for _ in 0..5 {
        assert!(g.refusal().is_none());
        assert!(!g.launch().success);
    }
    assert!(g.refusal().is_some() && !g.won, "budget spent");
    let mut wrong = truth.clone();
    wrong[0] = (wrong[0] + 1) % 7;
    assert_eq!(g.forecast(&wrong), Some(false));
    assert_eq!(g.forecast(&truth), None, "one answer per set");
    let first = g.targets();
    g.new_forecast();
    assert!(g.targets() != first && g.attempts.is_empty() && g.sources.is_empty());
    for y in [0.2, 2.0] {
        g.select(0).unwrap();
        g.sources.clear();
        g.place(vfield::v2(-2.5, y)).unwrap();
        g.launch();
    }
    let truth: Vec<usize> = g
        .targets()
        .into_iter()
        .map(|t| g.spec.exit_of(t).unwrap())
        .collect();
    assert_eq!(g.forecast(&truth), Some(true));
    assert!(g.won);
}

// ---------------------------------------------------------------- Experiment + Survey: scouts with a dial (cmb-34)
#[test]
fn dial_scouting_passes_every_measure() {
    let l = lv("cmb-34");
    assert_eq!(levels::combo_requires("cmb-34"), ["exp-1", "sur-1"]);
    let r = vfield::validate_scout::dial_report(&l);
    assert!(r.failures().is_empty(), "{:?} {r:?}", r.failures());
    assert_eq!(vfield::validate_scout::dial_moves(&l), (4, 4));
}

#[test]
fn dial_scouts_feel_nothing_unless_the_dial_is_turned() {
    use vfield::validate_scout::dial_starts;
    let spec = ScoutSpec::from_level(&lv("cmb-34"));
    assert_eq!(spec.rules.dials[0], 0.0, "the default is no swirl");
    let mut felt_at = vec![0; spec.rules.dials.len()];
    for s in dial_starts(&spec) {
        for d in 0..spec.rules.dials.len() {
            for e in 0..spec.rules.pool.len() {
                felt_at[d] += !spec.scout_at(e, s, d).pushes.is_empty() as usize;
            }
        }
    }
    assert_eq!((felt_at[0], felt_at[1]), (0, 0), "{felt_at:?}");
    assert!(felt_at[2..].iter().any(|&n| n > 0), "{felt_at:?}");
}

#[test]
fn dial_probe_flies_at_the_default_and_the_dial_is_a_scout_control() {
    let mut g = ScoutGame::with_seed(lv("cmb-34"), 1);
    assert!(g.set_dial(4) && !g.set_dial(5));
    let spec = g.spec.clone();
    let e = g.entry();
    // the call is judged on the probe's flight without the swirl, whatever the dial was
    let exit = spec.true_exit(e).0.unwrap();
    g.place_scout(vfield::v2(-4.4, -3.0)).unwrap();
    assert_eq!(g.scouts[0].dial, 4);
    assert_eq!(g.call(exit), Ok(true));
    assert!(g.next_attempt());
    assert_eq!(g.dial, 0, "a new attempt starts at the default setting");
}

/// `cmb-31` (Steer + Shape + Tempo) meets the bar set for a three-decision level, at its own target and under the
/// owner's robustness tests: the target shrunk by 0.3 keeps at least half the wins, and the target moved by 0.3 in x
/// and in y keeps all three decisions needed, a window of 6 of 48 launch phases and blind fractions of at most 0.25.
#[test]
fn cmb_31_meets_the_three_decision_bar_and_its_robustness_tests() {
    let l = lv("cmb-31");
    assert_eq!(
        levels::combo_requires("cmb-31"),
        ["tem-1", "shp-1", "ste-1"]
    );
    let own = three_way(&l, 48, 1.0, false);
    assert!(
        own.all_needed(),
        "phase 0, no source and no gust must each fail"
    );
    assert!(own.wins >= 60, "wins {}", own.wins);
    assert!(own.phase_window() >= 6, "window {}", own.phase_window());
    assert!(
        own.blind_phase_fraction() <= 0.17,
        "blind phases {}",
        own.blind_phase_fraction()
    );
    assert!(
        own.blind_source_fraction() <= 0.15,
        "blind sources {}",
        own.blind_source_fraction()
    );
    assert!(own.pair_fill() <= 0.5, "pair fill {}", own.pair_fill());
    assert!(own.peak_plans >= 2, "peak {}", own.peak_plans);
    let mut small = l.clone();
    small.regions[0].radius -= 0.3;
    let shrunk = three_way(&small, 48, 1.0, false);
    assert!(
        2 * shrunk.wins >= own.wins,
        "shrunk {} of {}",
        shrunk.wins,
        own.wins
    );
    for (dx, dy) in [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)] {
        let m = three_way(
            &shifted_kind(&l, dx, dy, sim::RegionKind::Target),
            48,
            1.0,
            false,
        );
        assert!(m.all_needed(), "moved ({dx}, {dy}): all three needed");
        assert!(
            m.phase_window() >= 6,
            "moved ({dx}, {dy}): window {}",
            m.phase_window()
        );
        assert!(
            m.blind_phase_fraction() <= 0.25,
            "moved ({dx}, {dy}): blind phases {}",
            m.blind_phase_fraction()
        );
        assert!(
            m.blind_source_fraction() <= 0.25,
            "moved ({dx}, {dy}): blind sources {}",
            m.blind_source_fraction()
        );
    }
    // the target lies inside the arena, like every other level's
    let t = &l.regions[0];
    assert!(t.center.y.abs() + t.radius <= 4.0 && t.center.x.abs() + t.radius <= 6.0);
}

/// A Steer level with a launch phase *and* a source to place has no single control axis: the one-control scan would
/// try the phases with no source and call it unsolvable. `cmb-31` is the only such level and is measured by `three_way`.
#[test]
fn a_launch_phase_plus_a_source_is_a_three_way_steer_level_with_no_single_axis() {
    let three: Vec<&str> = levels::combo_levels()
        .iter()
        .filter(|l| validate_combo::is_three_way_steer(l))
        .map(|l| l.id)
        .collect();
    assert_eq!(three, ["cmb-31"]);
    let l = lv("cmb-31");
    assert!(validate_combo::axis_of(&l).is_none());
    assert!(validate_combo::solvable(&l));
    assert!(validate::solvable(&l) && validate::oracle_win(&l));
    assert!(validate_combo::summarize(&l).contains("all three decisions needed: true"));
    // the one-control Steer levels keep their axis
    assert!(validate_combo::axis_of(&lv("cmb-13")).is_some());
}

// ---------------------------------------------------------------- Position + Shape: a start slot, then a source (cmb-32)
fn cmb32_report() -> &'static ChannelReport {
    static R: std::sync::OnceLock<ChannelReport> = std::sync::OnceLock::new();
    R.get_or_init(|| channel_report(&lv("cmb-32"), SITE_STEP))
}

#[test]
fn cmb_32_needs_both_the_start_and_the_source() {
    let l = lv("cmb-32");
    assert_eq!(levels::combo_requires("cmb-32"), ["pos-1", "shp-1"]);
    assert!(vfield::validate::solvable(&l));
    let r = cmb32_report();
    assert_eq!(r.slots.len(), 13);
    assert_eq!(r.slots[0], ShapeSpec::from_level(&l).start);
    // ablations: no source wins from no slot; no source wins from the default slot
    assert!(r.none_wins.is_empty());
    assert_eq!(r.wins[0], 0);
    assert_eq!(r.near_default_wins, 0);
    // slots 10, 11 and 12
    assert_eq!(r.winners, [9, 10, 11]);
    assert_eq!(r.window(), 3);
}

#[test]
fn cmb_32_passes_the_protocol_and_the_complementarity_measures() {
    let l = lv("cmb-32");
    let c = report_for(&l, SITE_STEP);
    assert!(c.ablation_holds());
    assert!(protocol_of(&l, &c).failures().is_empty());
    assert!(extra_measures(&l, &c, false).failures().is_empty());
    assert!(robustness(&l, SITE_STEP).iter().all(|(_, ok)| *ok));
    let r = cmb32_report();
    assert!(r.fill <= CHANNEL_FILL_MAX, "fill {}", r.fill);
    assert!(r.coupling >= 0.5, "coupling {}", r.coupling);
    assert!(r.common.is_empty());
    assert!(r.rho.abs() <= CHANNEL_RHO_MAX, "rho {}", r.rho);
    assert!(r.prune_divider <= 0.6 && r.prune_target <= 0.6);
    for pick in [r.reader_nearest, r.reader_end] {
        assert!(r.slot_reader_over_blind(pick) >= CHANNEL_SLOT_READER_MIN);
    }
}

/// The accepted weaknesses, pinned: a change that repairs or worsens them must be noticed.
#[test]
fn cmb_32_keeps_its_two_known_failures_and_no_others() {
    let r = cmb32_report();
    assert_eq!(
        r.failures(),
        [
            "source reader less than 2x a random source at the slot reader's pick",
            "a winning slot has fewer than 4 winning sources",
        ]
    );
    assert_eq!([r.wins[9], r.wins[10], r.wins[11]], [1, 5, 17]);
    // the design's own wording, "at a winning slot", is met, but only at the slot with the single source
    assert!(r.source_reader_at(9).unwrap() >= CHANNEL_SOURCE_READER_MIN);
    // the target may move; so may the divider, except upwards, where slot 13 (beside the default) starts to win
    let l = lv("cmb-32");
    assert_eq!(
        channel_moves(&l, SITE_STEP, sim::RegionKind::Target),
        [true; 4]
    );
    assert_eq!(
        channel_moves(&l, SITE_STEP, sim::RegionKind::Hazard),
        [true, true, false, true]
    );
}

/// The substitution check, on a lattice three times finer than the validator's: no source changes which side of the
/// divider the probe passes, so the source cannot do the start's job.
#[test]
fn cmb_32_no_source_changes_the_channel_from_any_slot() {
    use vfield::modes::shape::Source;
    let l = lv("cmb-32");
    let spec = ShapeSpec::from_level(&l);
    let sites = spec.sites(SITE_STEP / 3.0);
    let mut sides = vec![];
    for i in 0..spec.slots.len() {
        let at = spec.with_slot(i);
        let side = channel_of(&l, &at.fly(&[]));
        sides.push(side);
        for &kind in &spec.kinds {
            for &pos in &sites {
                let t = at.fly(&[Source { kind, pos }]);
                assert_eq!(channel_of(&l, &t), side, "slot {} {kind:?} {pos:?}", i + 1);
            }
        }
    }
    // slots 2-12 pass below the divider (-1); slots 1 and 13 never get past it (0); no slot passes above
    assert_eq!(sides, [0, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, 0]);
}

#[test]
fn cmb_32_plays_by_choosing_a_slot_and_placing_one_source() {
    let mut g = ShapeGame::new(lv("cmb-32"));
    assert_eq!((g.spec.slot, g.spec.start), (0, g.spec.slots[0]));
    assert!(!g.set_slot(0) && !g.set_slot(13));
    let at = v2(1.6, -1.6);
    g.place(at).unwrap();
    assert!(!g.launch().success, "nothing wins from the default");
    assert!(g.set_slot(11));
    assert_eq!(g.spec.start, g.spec.slots[11]);
    assert_eq!(
        g.sources.len(),
        1,
        "a placed source stays when the start changes"
    );
    assert!(g.launch().success);
    g.clear();
    assert!(!g.launch().success, "no slot wins without a source");
}

// ---------------------------------------------------------------- Predict + Tempo: three launches, then forecast (cmb-46)
#[test]
fn cmb_46_every_forecast_set_meets_the_bars_fixed_before_the_search() {
    assert_eq!(levels::combo_family("cmb-46"), 7);
    assert_eq!(levels::combo_requires("cmb-46"), ["pre-1", "tem-1"]);
    let r = vfield::validate_combo::phase_report(&lv("cmb-46"));
    assert!(r.max_jump <= 0.35, "{}", r.max_jump);
    assert!(r.swing >= 1.8, "{}", r.swing);
    assert_eq!(r.sets.len(), 3);
    for (i, s) in r.sets.iter().enumerate() {
        assert!(s.failures().is_empty(), "set {i}: {:?} {s:?}", s.failures());
    }
}

#[test]
fn cmb_46_refuses_and_snaps_launch_times_and_gives_a_new_set_after_a_miss() {
    use vfield::modes::experiment::{forecast_truth, Conclusion, ExperimentGame};
    let l = lv("cmb-46");
    let mut g = ExperimentGame::new(l.clone());
    assert_eq!(g.targets(), [6.25, 8.5, 11.25]);
    // within 0.5 s of a forecast time is refused, also round the end of the period; 0.75 s away is allowed
    for t in [6.25, 6.75, 5.75, 11.75] {
        assert!(g.run(t).is_err(), "{t}");
    }
    assert!(!g.is_locked(0.0), "11.25 is 0.75 s before 0");
    let i = g.run(3.1).unwrap();
    assert_eq!(g.runs[i].intensity, 3.0, "snapped to a quarter second");
    // the launch time, not the intensity, is what changes between two tests
    let j = g.run(0.0).unwrap();
    assert_ne!(g.runs[i].traj.end(), g.runs[j].traj.end());
    g.run(9.5).unwrap();
    assert!(g.run(1.0).is_err(), "three launches only");

    let exits = l.exits();
    let right: Vec<usize> = forecast_truth(&l, &g.targets())
        .unwrap()
        .iter()
        .map(|e| exits.iter().position(|x| Some(*x) == *e).unwrap())
        .collect();
    let mut wrong = right.clone();
    wrong[0] = (wrong[0] + 1) % 5;
    assert!(!g.conclude(Conclusion::Choices(wrong)).correct);
    assert!(!g.solved);
    assert!(g.conclude(Conclusion::Choices(right)).correct);
    assert!(g.solved);
    g.reset();
    assert_eq!(g.targets(), [0.75, 6.75, 10.25]);
    assert!(g.runs.is_empty());
}

// ---------------------------------------------------------------- cmb-45 Survey + Predict + Experiment
#[test]
fn cmb_45_holds_every_measure_where_it_stands() {
    let l = lv("cmb-45");
    let r = vfield::validate_scout::ask_report(&l);
    assert!(r.holds(), "{:?}", r.failures());
    assert_eq!((r.answers, r.reader), (9, 9));
    assert!(r.copy_below <= 3 && r.copy_above <= 3 && r.visible <= 3 && r.best_fixed <= 4);
    assert!(vfield::validate::solvable(&l));
    assert_eq!(
        levels::combo_requires("cmb-45"),
        ["exp-1", "pre-1", "sur-1"]
    );
}

/// Accepted when the level was built: the horizontal moves of the exits, and of the marked places, keep every measure;
/// the vertical ones do not. If a change fixes or worsens this, update docs/07-combinations.md too.
#[test]
fn cmb_45_keeps_its_known_failures_and_no_others() {
    assert_eq!(vfield::validate_scout::ask_moves(&lv("cmb-45")), (2, 2));
}

/// The nine answers do not change when the probe's start is nudged by 0.15.
#[test]
fn cmb_45_answers_survive_a_small_nudge_of_the_start() {
    let l = lv("cmb-45");
    let table = vfield::validate_scout::ask_report(&l).table;
    for d in [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.15), (0.0, -0.15)] {
        let mut m = l.clone();
        let vfield::level::Rules::Scout(r) = &mut m.rules else {
            panic!("not a scout level")
        };
        r.start = r.start + vfield::v2(d.0, d.1);
        assert_eq!(vfield::validate_scout::ask_report(&m).table, table, "{d:?}");
    }
}

#[test]
fn cmb_45_draws_a_source_and_a_setting_and_three_right_calls_win() {
    let mut g = ScoutGame::with_seed(lv("cmb-45"), 1);
    let spec = g.spec.clone();
    assert_eq!(spec.entries(), 9);
    assert!(
        g.set_dial(3) && !g.set_dial(4),
        "scouts fly at 0, 2, 4 or 6"
    );
    for round in 0..3 {
        let e = g.entry();
        let asked = spec.asked(e).unwrap();
        assert!([1.0, 3.0, 5.0].contains(&asked));
        assert_eq!(spec.truth_field(e).intensity, asked);
        let exit = spec.true_exit(e).0.unwrap();
        assert_eq!(g.call(exit), Ok(true), "round {round}");
        if round < 2 {
            assert!(g.next_attempt());
        }
    }
    assert!(g.won);
}
