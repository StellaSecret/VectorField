//! Scout, then delay (`cmb-35`, Survey + Synchronize): probe A flies a clear lane, probe B is aimed at an obstacle, and a
//! hidden source decides which way round B goes. B's travel time then differs by whole seconds between sources, so the
//! right release delay (five widely spaced options, B after A, minus when B goes first) is different for each source.
//! Numbers come from `validate_scout` (real simulation); the rest pins the game rules.
use vfield::modes::*;
use vfield::sim::Outcome;
use vfield::validate_scout::*;
use vfield::*;

fn lv() -> Level {
    levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-35")
        .expect("cmb-35 exists")
}
fn rules(l: &Level) -> ScoutRules {
    let Rules::Scout(r) = &l.rules else {
        panic!("cmb-35 is a Scout level")
    };
    r.clone()
}
/// The reader: three scouts at the validator's starts, triangulate, then the button that makes the probes meet.
fn read_and_pick(g: &mut ScoutGame) -> usize {
    for (x, y) in READER_STARTS {
        g.place_scout(v2(x, y)).expect("scout placed");
    }
    let samples: Vec<(V2, V2)> = g.scouts.iter().flat_map(|s| s.pushes.clone()).collect();
    let (kind, h) = estimate(&samples).expect("the scouts felt the source");
    g.spec
        .pick_nearest(&g.spec.field_with(kind, h))
        .expect("the estimate brings both probes to the target")
}

// ---------------------------------------------------------------- the level
#[test]
fn cmb_35_needs_survey_and_synchronize_and_offers_five_widely_spaced_delays() {
    let l = lv();
    assert!(levels::chapter(Chapter::Combo)
        .iter()
        .any(|c| c.id == "cmb-35"));
    assert_eq!(levels::combo_requires("cmb-35"), ["sur-1", "syn-1"]);
    let all: Vec<_> = levels::all().iter().map(|l| l.id).collect();
    for r in levels::combo_requires("cmb-35") {
        assert!(all.contains(r), "unknown prerequisite {r}");
    }
    assert!(l.hints.len() >= 2);
    assert!(validate::solvable(&l) && validate::oracle_win(&l));
    let ScoutAct::Delay { offsets, band, .. } = rules(&l).act else {
        panic!("cmb-35 chooses a delay")
    };
    assert_eq!(offsets.len(), 5);
    assert_eq!(band, 0.6);
    assert!(
        offsets.contains(&0.0),
        "the default delay is one of the options"
    );
    assert!(
        offsets.windows(2).all(|w| w[1] - w[0] >= 2.0),
        "widely spaced: {offsets:?}"
    );
    assert!(is_delay_scout(&l));
    // the target lies inside the arena, with its 0.3 moves too, like every other level's
    let tg = &l.regions[0];
    assert!(tg.center.x + tg.radius + 0.3 <= 6.0 && tg.center.y.abs() + tg.radius + 0.3 <= 4.0);
}

#[test]
fn the_hidden_source_decides_which_way_round_and_by_whole_seconds() {
    let d = delay_report(&lv());
    assert!(
        d.all_reach,
        "every source's winning flight has both probes at the target"
    );
    assert!(
        d.routes_distinct(),
        "tight over, wide over and under, once each: {:?}",
        d.routes
    );
    assert!(
        d.min_gap >= DELAY_MIN_GAP,
        "B's travel times {:?} must differ by at least {DELAY_MIN_GAP} s",
        d.b_times
    );
}

// ---------------------------------------------------------------- the bar
#[test]
fn every_control_is_needed_and_the_evidence_is_enough() {
    let l = lv();
    let r = report(&l);
    assert_eq!(r.entries, 3);
    assert!(
        r.distinct,
        "each source has its own winning delay: {:?}",
        r.exits
    );
    assert_eq!(
        r.best_fixed, 1,
        "the best fixed delay wins one source in three"
    );
    assert!(r.best_fixed < r.streak);
    assert_eq!(
        r.visible_right, 0,
        "the delay the visible field alone suggests wins nothing"
    );
    assert!(
        r.controls_needed(),
        "the default delay wins no source: {:?}",
        r.neutral_wins
    );
    assert_eq!(r.seen, r.entries, "three scouts feel every hidden source");
    assert_eq!(
        r.reader_right, r.entries,
        "the informed reader is right for every source"
    );
    assert!(
        r.tolerance >= 0.9,
        "an estimate off by 0.3 in eight directions: {:.2}",
        r.tolerance
    );
    assert!(r.ablation_holds());
}

#[test]
fn the_winning_delays_are_disjoint_and_the_default_wins_none() {
    let spec = ScoutSpec::from_level(&lv());
    let default = spec.neutral(0).expect("the default delay");
    assert_eq!(spec.options(), 5);
    let wins: Vec<Vec<usize>> = (0..3).map(|e| spec.winners(e)).collect();
    assert!(wins.iter().all(|w| !w.is_empty()), "{wins:?}");
    for i in 0..3 {
        assert!(!wins[i].contains(&default));
        for j in (i + 1)..3 {
            assert!(wins[i].iter().all(|o| !wins[j].contains(o)), "{wins:?}");
        }
    }
}

#[test]
fn each_condition_of_the_arrival_test_removes_options() {
    let d = delay_report(&lv());
    // pairs of (hidden source, delay): the band alone and reaching alone each admit more than both together
    assert!(
        d.band_only > d.wins,
        "leaving reaching out admits more: {d:?}"
    );
    assert!(
        d.reach_only > d.wins,
        "leaving the band out admits more: {d:?}"
    );
    assert!(d.each_condition_prunes());
}

#[test]
fn a_source_near_a_fork_is_far_enough_from_it_and_an_estimate_error_does_not_flip_the_route() {
    let d = delay_report(&lv());
    assert_eq!(d.fork_total, 24);
    assert_eq!(
        d.fork_ok, d.fork_total,
        "moving a hidden source by {FORK_SHIFT} in eight directions keeps B's way round"
    );
    assert!(report(&lv()).tolerance >= 0.9);
}

#[test]
fn moving_the_target_or_the_obstacle_by_a_third_keeps_the_level() {
    let moves = delay_moves(&lv());
    assert_eq!(moves.len(), 8);
    for (what, (dx, dy), m) in moves {
        assert!(
            m.ablation_holds(),
            "{what} moved ({dx}, {dy}): the ablation must still hold"
        );
        assert!(
            m.tolerance >= 0.8,
            "{what} moved ({dx}, {dy}): tolerance {:.2}",
            m.tolerance
        );
        assert_eq!(m.reader_right, m.entries, "{what} moved ({dx}, {dy})");
    }
}

// ---------------------------------------------------------------- informed against blind, and the game
#[test]
fn a_random_delay_rarely_completes_it_and_the_reader_always_does() {
    let l = lv();
    let d = delay_report(&l);
    let streak = rules(&l).streak;
    // a random delay wins a fifth of the (source, delay) pairs, so a streak of three by chance is about 0.8%
    assert!(d.blind_pair <= 0.2 + 1e-9, "{}", d.blind_pair);
    assert!(d.blind_pair.powi(streak as i32) < 0.02);
    // every fixed delay completes none, and the reader reaches the streak
    let spec = ScoutSpec::from_level(&l);
    for o in 0..spec.options() {
        let wins = (0..3).filter(|&e| spec.winners(e).contains(&o)).count();
        assert!(wins < streak, "delay {o} wins {wins} sources");
    }
    let mut g = ScoutGame::new(l);
    for attempt in 0..3 {
        assert_eq!(g.attempt, attempt);
        let pick = read_and_pick(&mut g);
        assert_eq!(
            g.call(pick),
            Ok(true),
            "attempt {attempt}: the reader chose delay {pick}"
        );
        if attempt < 2 {
            assert!(!g.won);
            assert!(g.next_attempt());
        }
    }
    assert!(g.won);
    assert_eq!(g.streak, 3);
}

#[test]
fn the_default_delay_never_completes_it_and_a_wrong_choice_resets_the_streak() {
    let mut g = ScoutGame::new(lv());
    let default = g.spec.neutral(0).unwrap();
    assert_eq!(g.call(default), Ok(false), "releasing both together fails");
    assert_eq!(g.streak, 0);
    assert!(!g.won);
}

#[test]
fn the_second_probe_is_drawn_from_the_delay_flights() {
    let spec = ScoutSpec::from_level(&lv());
    let field = spec.truth_field(0);
    let opt = spec.winners(0)[0];
    let d = spec.delay_detail(&field, opt);
    assert!(d.ok && d.a_reached && d.b_reached);
    assert_eq!(spec.partner_path(&field, opt), Some(d.a_path.clone()));
    assert_eq!(
        d.b_path,
        spec.try_option(&field, opt).1,
        "the main probe is B"
    );
    // B is released after A for a positive delay and before A for a negative one
    let ScoutAct::Delay { offsets, .. } = &spec.rules.act else {
        unreachable!()
    };
    assert!(offsets[opt] < 0.0 && d.b_arrival > 0.0 && (d.b_arrival - d.a_arrival).abs() <= 0.6);
}

// ---------------------------------------------------------------- what a player can read off the screen
/// Every flight of every hidden source and delay: nobody leaves the arena, probe A (which flies a clear lane) is never
/// thrown by the hidden source, and no probe loops. (The first version let a late-released A be thrown out of the arena.)
#[test]
fn no_probe_leaves_the_arena_and_a_flies_clear_of_the_hidden_source() {
    let l = lv();
    let spec = ScoutSpec::from_level(&l);
    let ScoutAct::Delay {
        a_start, offsets, ..
    } = spec.rules.act.clone()
    else {
        unreachable!()
    };
    let sigma = rules(&l).sigma;
    for e in 0..3 {
        let field = spec.truth_field(e);
        let (_, source) = spec.hidden(e);
        for &off in &offsets {
            let (ta, tb) = if off >= 0.0 { (0.0, off) } else { (-off, 0.0) };
            let a = l.run(&field, a_start, ta);
            let b = l.run(&field, spec.rules.start, tb);
            assert_eq!(
                a.outcome,
                Outcome::Reached(0),
                "source {e}, delay {off}: A reaches the target"
            );
            assert_ne!(
                b.outcome,
                Outcome::Boundary,
                "source {e}, delay {off}: B stays in the arena"
            );
            let nearest = a
                .points
                .iter()
                .map(|p| p.dist(source))
                .fold(f64::INFINITY, f64::min);
            assert!(
                nearest >= 2.0 * sigma,
                "source {e}, delay {off}: A passes {nearest:.2} from the hidden source"
            );
            assert!(
                a.duration() < 12.0 && b.duration() < 14.0,
                "no looping flights"
            );
        }
    }
}

/// A scout always flies six seconds from clock 0, so a scout launched at a probe's own start is a ruler for that probe: at
/// the winning delay the real flight stays within 0.6 of it. The strip covers both probes' starts.
#[test]
fn a_scout_launched_at_a_probes_start_shows_its_winning_flight() {
    let l = lv();
    let spec = ScoutSpec::from_level(&l);
    let ScoutAct::Delay {
        a_start, offsets, ..
    } = spec.rules.act.clone()
    else {
        unreachable!()
    };
    let zone = rules(&l).zone;
    for start in [a_start, spec.rules.start] {
        assert!(
            start.x >= zone.min.x
                && start.x <= zone.max.x
                && start.y >= zone.min.y
                && start.y <= zone.max.y
        );
    }
    for e in 0..3 {
        let field = spec.truth_field(e);
        let off = offsets[spec.winners(e)[0]];
        let (ta, tb) = if off >= 0.0 { (0.0, off) } else { (-off, 0.0) };
        for (start, t0) in [(a_start, ta), (spec.rules.start, tb)] {
            let real = l.run(&field, start, t0);
            let scout = spec.scout(e, start);
            let n = scout.trail.len().min(real.points.len());
            let gap = (0..n)
                .map(|k| real.points[k].dist(scout.trail[k]))
                .fold(0.0, f64::max);
            assert!(
                gap <= 0.6,
                "source {e}: the winning flight strays {gap:.2} from a scout launched at its start"
            );
        }
    }
}

// ---------------------------------------------------------------- cmb-38: a start and a delay
fn lv38() -> Level {
    levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-38")
        .expect("cmb-38 exists")
}

#[test]
fn cmb_38_each_source_has_its_own_start_and_delay() {
    let l = lv38();
    let spec = ScoutSpec::from_level(&l);
    assert_eq!(
        levels::combo_requires("cmb-38"),
        ["pos-1", "sur-1", "syn-1"]
    );
    assert!(validate::solvable(&l) && validate::oracle_win(&l));
    assert_eq!(spec.options(), 12);
    let cells: Vec<Vec<Vec<usize>>> = (0..3)
        .map(|e| spec.winners(e).iter().map(|&o| spec.decode(o)).collect())
        .collect();
    assert_eq!(
        cells,
        [vec![vec![0, 0]], vec![vec![1, 1]], vec![vec![2, 3]]]
    );
    // with the default start one source can still be won, with the default delay none: both choices matter
    assert_eq!(report(&l).neutral_wins, [Some(1), Some(0)]);
}

#[test]
fn cmb_38_passes_the_scout_bar_and_keeps_it_when_moved_except_tolerance() {
    let l = lv38();
    let r = report(&l);
    assert!(r.distinct && r.reader_right == 3 && r.visible_right == 0 && r.best_fixed == 1);
    assert!(r.tolerance >= 0.9, "{}", r.tolerance);
    let d = delay_report(&l);
    assert!(d.all_reach && d.wins == 3 && d.reach_only > 3 && d.band_only >= 3);
    let moved = delay_moves(&l);
    for (name, mv, m) in &moved {
        assert!(
            m.distinct && m.reader_right == 3 && m.best_fixed == 1,
            "{name} {mv:?}"
        );
    }
    // KNOWN SHORTFALLS (docs/07-combinations.md), pinned so that changing them is a decision
    let thin = moved.iter().filter(|m| m.2.tolerance < 0.9).count();
    assert_eq!(thin, 3, "moved variants under the 90% tolerance");
    assert_eq!((d.fork_ok, d.fork_total), (12, 24), "cmb-35 has 24 of 24");
}

#[test]
fn cmb_38_no_flight_leaves_the_arena_and_a_keeps_clear() {
    let spec = ScoutSpec::from_level(&lv38());
    for e in 0..3 {
        let field = spec.truth_field(e);
        for o in 0..spec.options() {
            let d = spec.delay_detail(&field, o);
            assert!(d
                .a_path
                .iter()
                .chain(&d.b_path)
                .all(|p| spec.level.bounds.contains(*p)));
            let near = d
                .a_path
                .iter()
                .map(|p| p.dist(spec.hidden(e).1))
                .fold(f64::INFINITY, f64::min);
            assert!(near >= 2.0 * spec.rules.sigma, "{e} {o} {near}");
        }
    }
}

#[test]
fn cmb_38_the_game_takes_a_start_then_a_delay() {
    let mut g = ScoutGame::new(lv38());
    let want = g.spec.decode(g.spec.winners(g.entry())[0]);
    g.select(0, want[0]);
    assert!(!g.ready(), "the delay is still to be chosen");
    g.select(1, want[1]);
    assert!(g.ready());
    let _ = g.commit();
    assert!(g.last_call().is_some_and(|c| c.correct));
}

// ---------------------------------------------------------------- Survey + Shape + Synchronize (cmb-47)
#[test]
fn cmb_47_each_source_has_its_own_spot_and_delay_and_passes_the_scout_bar() {
    let l = levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-47")
        .expect("cmb-47 exists");
    assert_eq!(levels::combo_family("cmb-47"), 4);
    assert_eq!(
        levels::combo_requires("cmb-47"),
        ["shp-1", "sur-1", "syn-1"]
    );
    assert!(validate::solvable(&l) && validate::oracle_win(&l));
    let spec = ScoutSpec::from_level(&l);
    assert_eq!(spec.options(), 12);
    let cells: Vec<Vec<Vec<usize>>> = (0..3)
        .map(|e| spec.winners(e).iter().map(|&o| spec.decode(o)).collect())
        .collect();
    assert_eq!(
        cells,
        [vec![vec![0, 1]], vec![vec![1, 3]], vec![vec![2, 2]]]
    );
    let r = report(&l);
    assert!(r.distinct && r.reader_right == 3 && r.visible_right == 0 && r.best_fixed == 1);
    assert!(r.tolerance >= 0.9, "{}", r.tolerance);
}

#[test]
fn cmb_47_keeps_the_bar_when_nudged_except_one_tolerance() {
    let l = levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-47")
        .expect("cmb-47 exists");
    let mut thin = 0;
    for (x, y) in [(0.15, 0.0), (-0.15, 0.0), (0.0, 0.15), (0.0, -0.15)] {
        let mv = vfield::field::v2(x, y);
        for move_target in [true, false] {
            let mut m = l.clone();
            if move_target {
                for g in &mut m.regions {
                    g.center = g.center + mv;
                }
            } else if let vfield::level::Rules::Scout(rules) = &mut m.rules {
                for s in &mut rules.pool {
                    s.1 = s.1 + mv;
                }
            }
            let r = report(&m);
            assert!(
                r.distinct && r.reader_right == 3 && r.visible_right == 0 && r.best_fixed == 1,
                "{move_target} {mv:?}"
            );
            thin += usize::from(r.tolerance < 0.9);
        }
    }
    // KNOWN SHORTFALL (docs/07-combinations.md): the sources moved up by 0.15 leave 79% tolerance
    assert_eq!(thin, 1);
}

#[test]
fn cmb_47_the_game_takes_a_spot_then_a_delay() {
    let l = levels::all()
        .into_iter()
        .find(|l| l.id == "cmb-47")
        .expect("cmb-47 exists");
    let mut g = ScoutGame::new(l);
    let want = g.spec.decode(g.spec.winners(g.entry())[0]);
    g.select(0, want[0]);
    assert!(!g.ready(), "the delay is still to be chosen");
    g.select(1, want[1]);
    assert!(g.ready());
    let _ = g.commit();
    assert!(g.last_call().is_some_and(|c| c.correct));
}
