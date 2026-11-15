//! Forecast and delay (`cmb-36`, Predict + Synchronize): a drone leaves one of three starts at clock 0 in a pulsing field
//! and only its first two seconds are shown. The player picks a pad (a forecast of the drone's exit: pad `i` feeds exit
//! `i`) and one of 13 launch delays; right if the probe and the drone enter the same exit within 0.6 s. Numbers come from
//! `validate_scout` (real simulation); the rest pins the game rules.
use vfield::modes::*;
use vfield::sim::{Outcome, RegionKind};
use vfield::validate_scout::*;
use vfield::*;

fn lv() -> Level {
    levels::combo_levels()
        .into_iter()
        .find(|l| l.id == "cmb-36")
        .expect("cmb-36 exists")
}
fn rules(l: &Level) -> ScoutRules {
    let Rules::Scout(r) = &l.rules else {
        panic!("cmb-36 is a Scout level")
    };
    r.clone()
}

// ---------------------------------------------------------------- the level
#[test]
fn cmb_36_needs_predict_and_synchronize_and_has_the_shape_of_the_design() {
    let l = lv();
    assert!(levels::chapter(Chapter::Combo)
        .iter()
        .any(|c| c.id == "cmb-36"));
    assert_eq!(levels::combo_requires("cmb-36"), ["pre-1", "syn-1"]);
    let all: Vec<_> = levels::all().iter().map(|l| l.id).collect();
    for r in levels::combo_requires("cmb-36") {
        assert!(all.contains(r), "unknown prerequisite {r}");
    }
    assert!(l.hints.len() >= 2);
    assert!(validate::solvable(&l) && validate::oracle_win(&l));
    assert!(is_intercept(&l) && !is_scout(&l) && !is_delay_scout(&l));
    let r = rules(&l);
    let ScoutAct::Intercept {
        starts,
        pads,
        delays,
        band,
        reveal,
    } = r.act.clone()
    else {
        panic!("cmb-36 is an Intercept")
    };
    assert_eq!((starts.len(), pads.len(), delays.len()), (3, 4, 13));
    assert_eq!(delays, (0..=12).map(f64::from).collect::<Vec<_>>());
    assert_eq!((band, reveal, r.streak, r.scouts), (0.6, 2.0, 3, 0));
    assert_eq!(
        r.pool.len(),
        starts.len(),
        "one placeholder source per start"
    );
    assert!(r.pool.iter().all(|_| r.k == 0.0));
    let exits: Vec<_> = l
        .regions
        .iter()
        .filter(|g| g.kind == RegionKind::Exit)
        .collect();
    assert_eq!(exits.len(), 4);
    // gates, pads and starts lie inside the arena (with the 0.3 moves for the gates)
    for g in &exits {
        assert!(g.center.x + g.radius + MOVE <= 6.0 && g.center.y.abs() + g.radius + MOVE <= 4.0);
    }
    for p in pads.iter().chain(starts.iter()) {
        assert!(p.x.abs() <= 5.7 && p.y.abs() <= 3.7, "{p:?}");
    }
    // the field pulses: it is not the same at two clocks
    let p = v2(-2.0, 0.0);
    assert_ne!(l.field.eval(p, 0.0), l.field.eval(p, 4.0));
}
const MOVE: f64 = 0.3;

// ---------------------------------------------------------------- the bar
#[test]
fn both_decisions_are_needed_and_the_winning_delays_differ_by_start() {
    let r = intercept_report(&lv());
    assert_eq!(r.entries, 3);
    assert!(r.distinct_gates, "three drones, three exits: {:?}", r.gates);
    assert_eq!(
        r.pads_ok, r.pads_total,
        "every pad feeds its own exit at every delay"
    );
    assert!(r.winners.iter().all(|w| w.len() == 1), "{:?}", r.winners);
    assert_eq!(r.best_pad, 1, "a fixed pad can win one start in three");
    assert_eq!(r.best_fixed, 1);
    assert_eq!(r.default_wins, 0, "the default delay (0) wins no start");
    assert_eq!(r.overlap_delays, 0, "the winning delays differ by start");
    // the right pad with a wrong delay loses, and a wrong pad with the right delay loses
    let spec = ScoutSpec::from_level(&lv());
    for e in 0..3 {
        let win = r.winners[e][0];
        let (pad, delay) = (win / 13, win % 13);
        for d in 0..13 {
            let ok = spec.winners(e).contains(&(pad * 13 + d));
            assert_eq!(ok, d == delay, "start {e}, right pad, delay {d}");
        }
        for p in (0..4).filter(|&p| p != pad) {
            assert!(
                !spec.winners(e).contains(&(p * 13 + delay)),
                "start {e}, pad {p}, right delay"
            );
        }
    }
}

/// The stop condition of the design: if two phases of the pulse gave the same exit from every start, neither the clock
/// nor the arrows would be needed.
#[test]
fn the_clock_and_the_stub_are_needed() {
    let r = intercept_report(&lv());
    assert!(
        r.clock_starts >= 2,
        "the exit must change with the clock for at least two starts: {}",
        r.clock_starts
    );
    assert!(
        r.static_reader < r.entries,
        "a reader that ignores the clock must go wrong somewhere: {}/{}",
        r.static_reader,
        r.entries
    );
    assert!(
        r.straight < r.entries,
        "carrying the stub straight on must not be enough: {}/{}",
        r.straight,
        r.entries
    );
}

#[test]
fn the_informed_reader_always_wins_and_a_blind_player_almost_never_does() {
    let l = lv();
    let r = intercept_report(&l);
    assert_eq!(r.reader, r.entries, "the coarse reader (1 s steps)");
    assert_eq!(r.reader_fine, r.entries, "and at half the step");
    // blind: a random pad and delay win about one attempt in 52 times the number of winning delays
    assert!((r.blind - 1.0 / 52.0).abs() < 1e-9, "{}", r.blind);
    assert!(r.blind.powi(3) < 1e-4);
    // play the reader through the game
    let mut g = ScoutGame::new(l.clone());
    let mut guard = 0;
    while !g.won && guard < 20 {
        guard += 1;
        let pick = intercept_reader_pick(&l, g.entry()).expect("the reader picks");
        assert_eq!(g.call(pick), Ok(true), "attempt {guard}");
        g.next_attempt();
    }
    assert!(g.won);
    assert_eq!(g.calls.len(), 3, "three attempts in a row");
}

/// A weak point of a pool of three starts, reported: a player who memorises one (pad, delay) per start (the game shows it
/// after a miss) needs this many attempts.
#[test]
fn memorising_one_answer_per_start_takes_about_six_attempts() {
    let r = intercept_report(&lv());
    assert!(
        (5.0..8.0).contains(&r.memoriser_mean) && r.memoriser_max <= 12,
        "memoriser: mean {:.2}, worst {}",
        r.memoriser_mean,
        r.memoriser_max
    );
}

#[test]
fn gates_and_drone_starts_can_each_move_by_a_third() {
    let l = lv();
    // together, as the validator does
    let moves = intercept_moves(&l);
    assert_eq!(moves.len(), 8);
    for (what, (dx, dy), ok) in moves {
        assert!(ok, "{what} moved ({dx}, {dy})");
    }
    // and one at a time: each gate and each start in four directions
    for (dx, dy) in [(MOVE, 0.0), (-MOVE, 0.0), (0.0, MOVE), (0.0, -MOVE)] {
        for gate in 0..4 {
            let mut m = l.clone();
            m.regions[gate].center = m.regions[gate].center + v2(dx, dy);
            assert!(
                intercept_ablation_holds(&m),
                "gate {gate} moved ({dx}, {dy})"
            );
        }
        for start in 0..3 {
            let mut m = l.clone();
            if let Rules::Scout(sr) = &mut m.rules {
                if let ScoutAct::Intercept { starts, .. } = &mut sr.act {
                    starts[start] = starts[start] + v2(dx, dy);
                }
            }
            assert!(
                intercept_ablation_holds(&m),
                "start {start} moved ({dx}, {dy})"
            );
        }
    }
}

// ---------------------------------------------------------------- the game
#[test]
fn the_drone_start_is_drawn_at_random_and_never_the_one_just_used() {
    for seed in 0..30 {
        let mut g = ScoutGame::with_seed(lv(), seed);
        let mut last = None;
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..24 {
            let e = g.entry();
            assert_ne!(Some(e), last, "seed {seed}");
            seen.insert(e);
            last = Some(e);
            let _ = g.call(0);
            g.next_attempt();
        }
        assert_eq!(seen.len(), 3, "every start comes up");
    }
}

#[test]
fn only_the_first_two_seconds_of_the_drones_path_are_shown() {
    let l = lv();
    let spec = ScoutSpec::from_level(&l);
    for e in 0..3 {
        let stub = spec.stub(e);
        let full = spec.intercept_flights(e, 0).drone_path;
        assert_eq!(stub.len(), 101, "2 s sampled every 0.02 s");
        assert_eq!(
            stub[..],
            full[..101],
            "the stub is the start of the real path"
        );
        assert!(full.len() > 300, "the drone flies on for many seconds");
    }
}

#[test]
fn a_wrong_pad_or_a_wrong_delay_loses_and_the_right_choice_wins() {
    let mut g = ScoutGame::new(lv());
    let e = g.entry();
    let win = g.spec.winners(e)[0];
    let (pad, delay) = (win / 13, win % 13);
    // select both components and commit, as the screen does
    let wrong_pad = ((pad + 1) % 4) * 13 + delay;
    assert_eq!(g.spec.decode(win), vec![pad, delay]);
    assert_eq!(g.call(wrong_pad), Ok(false));
    assert_eq!(g.streak, 0);
    g.next_attempt();
    let e2 = g.entry();
    let w2 = g.spec.winners(e2)[0];
    let wrong_delay = (w2 / 13) * 13 + (w2 % 13 + 1) % 13;
    assert_eq!(g.call(wrong_delay), Ok(false));
    g.next_attempt();
    let e3 = g.entry();
    assert_eq!(g.call(g.spec.winners(e3)[0]), Ok(true));
    assert_eq!(g.streak, 1);
}

#[test]
fn every_probe_from_a_pad_ends_in_its_own_exit_at_every_delay() {
    let l = lv();
    let spec = ScoutSpec::from_level(&l);
    let ScoutAct::Intercept { pads, delays, .. } = spec.rules.act.clone() else {
        unreachable!()
    };
    let field = spec.truth_field(0);
    for (p, &pad) in pads.iter().enumerate() {
        for &d in &delays {
            let t = l.run(&field, pad, d);
            assert_eq!(t.outcome, Outcome::Reached(p), "pad {p}, delay {d}");
            assert!(
                t.duration() >= 2.5,
                "a real flight, not a pad inside its gate"
            );
        }
    }
}

#[test]
fn the_catalog_describes_the_act_and_the_reader_summary_names_the_clock() {
    let l = lv();
    let cat = catalog::render();
    let section = cat
        .split("## cmb-36")
        .nth(1)
        .and_then(|t| t.split("\n## ").next())
        .expect("cmb-36 is in the catalog");
    assert!(
        section.contains("drone") && section.contains("13 options"),
        "{section}"
    );
    let s = summarize(&l);
    assert!(s.contains("ignores the clock 0/3"), "{s}");
}
