//! Renders `docs/LEVEL_CATALOG.md` from the real level data. Parameters only (no simulation), so the
//! output is exactly reproducible on every platform; `tests/docs.rs` fails if the committed file is stale.
//! Regenerate with: `cargo run --release --bin catalog > docs/LEVEL_CATALOG.md`
use crate::field::{SwirlKind, Term, V2};
use crate::level::{Challenge, GustDirs, Level, Reveal, Rules, Zone};
use crate::levels;
use crate::sim::{Rect, RegionKind};

fn n(x: f64) -> String {
    format!("{}", x)
}
fn v(p: V2) -> String {
    format!("({}, {})", n(p.x), n(p.y))
}
fn rect(r: &Rect) -> String {
    format!(
        "x in [{}, {}], y in [{}, {}]",
        n(r.min.x),
        n(r.max.x),
        n(r.min.y),
        n(r.max.y)
    )
}
fn zone(z: &Zone) -> String {
    match z {
        Zone::Circle(c, r) => format!("circle centre {} radius {}", v(*c), n(*r)),
        Zone::Rect(r) => format!("rectangle {}", rect(r)),
    }
}

/// Human-readable formula for a term. `Custom` functions cannot be inspected, so the two used in the
/// shipped levels are described here by level id (keep in sync with `levels.rs`).
fn term(t: &Term, level_id: &str) -> String {
    match t {
        Term::Uniform(p) => format!("uniform flow {}", v(*p)),
        Term::Radial { c, k, soft } => format!("radial about {}: v = k d / (|d|^2 + soft^2), k = {}, soft = {} ({})", v(*c), n(*k), n(*soft), if *k < 0.0 { "attracts" } else { "repels" }),
        Term::Vortex { c, k, soft } => format!("vortex about {}: v = k perp(d) / (|d|^2 + soft^2), k = {}, soft = {} ({})", v(*c), n(*k), n(*soft), if *k > 0.0 { "counter-clockwise" } else { "clockwise" }),
        Term::GaussVortex { c, k, sigma } => format!("local sideways push about {}: v = k perp(d) exp(-|d|^2 / (2 sigma^2)), k = {}, sigma = {} ({})", v(*c), n(*k), n(*sigma), if *k < 0.0 { "clockwise" } else { "counter-clockwise" }),
        Term::Gauss { c, k, sigma } => format!("local radial push about {}: v = k d exp(-|d|^2 / (2 sigma^2)), k = {}, sigma = {} ({}; peak speed k sigma e^-1/2 at distance sigma; 5.5% of the peak at 3 sigma, 0.2% at 4 sigma)", v(*c), n(*k), n(*sigma), if *k < 0.0 { "attracts" } else { "repels" }),
        Term::Saddle { c, k } => format!("saddle at {}: v = k(-dx, +dy), k = {} (inflow along x, outflow along y)", v(*c), n(*k)),
        Term::Rotating { speed, omega, phase } => format!("rotating uniform flow: speed {}, direction angle = {} t + {}", n(*speed), n(*omega), n(*phase)),
        Term::Orbiting { kind, c, orbit, omega, phase, k, soft } => format!(
            "orbiting {} source: centre {} + {} (cos(a), sin(a)), a = {} t + {}; k = {}, soft = {}",
            if *kind == SwirlKind::Vortex { "vortex" } else { "radial" },
            v(*c),
            n(*orbit),
            n(*omega),
            n(*phase),
            n(*k),
            n(*soft)
        ),
        Term::Modulated { inner, offset, amp, omega, phase } => format!("modulated: [{}] x ({} + {} sin({} t + {}))", term(inner, level_id), n(*offset), n(*amp), n(*omega), n(*phase)),
        Term::Wave { dir, amp, wave, omega } => format!("travelling wave: {} x {} sin({} . p - {} t)", v(*dir), n(*amp), v(*wave), n(*omega)),
        Term::Custom(_) => match level_id {
            "tem-1" => "custom square wave: v = (0, tanh(4 sin(2 pi t / 12)))".to_string(),
            "ste-2" => "custom leverage field: dz = exp(-(x/1.5)^2); k = 1.3 dz - 0.35 (1 - dz) [x > 0]; v = (1.4, k y)".to_string(),
            _ => "custom function (see levels.rs)".to_string(),
        },
    }
}

fn rules(l: &Level) -> Vec<String> {
    match &l.rules {
        Rules::Position { slots, period, intensity } => {
            let mut out = vec!["mechanic: **Position**".to_string()];
            for (i, s) in slots.iter().enumerate() {
                out.push(format!("release zone {}: {}; its probe must reach region {} ({})", i + 1, zone(&s.zone), s.goal, l.regions[s.goal].label));
            }
            out.push(match period {
                Some(p) => format!("launch phase is also chosen, period {} s", n(*p)),
                None => "launch phase: fixed (0)".into(),
            });
            out.push(match intensity {
                Some((a, b)) => format!("shared intensity is also chosen, range [{}, {}]", n(*a), n(*b)),
                None => format!("intensity: fixed ({})", n(l.field.intensity)),
            });
            out
        }
        Rules::Predict { zone: z, rounds, pass, reveal } => vec![
            "mechanic: **Predict**".to_string(),
            format!("start zone (release points are drawn from it): {}", zone(z)),
            format!("rounds: {}; correct answers needed: {}", rounds, pass),
            match reveal {
                Reveal::Hidden => "reveal before commit: nothing".to_string(),
                Reveal::Partial(s) => format!("reveal before commit: the first {} s of the true path", n(*s)),
            },
        ],
        Rules::Tempo { start, period, goal, dial, probe } => {
            let mut lines = vec!["mechanic: **Tempo**".to_string(), format!("fixed start {}", v(*start)), format!("field period {} s", n(*period)), format!("goal region {} ({})", goal, l.regions[*goal].label)];
            if let Some(pr) = probe {
                lines.push(format!("the field is hidden and its clock is shifted by an unknown amount each attempt (one of {} shifts, never the same twice in a row); the player has {} test launches, each showing only whether the probe reached the goal and where it flew, then reports the interval of launch phases that reach it, right when both edges are within {} s of the true ones; {} right reports in a row complete the level", pr.shifts.len(), pr.tests, n(pr.tol), pr.streak));
            }
            if let Some(d) = dial {
                lines.push(format!("the dial is also chosen before the launch, from {} numbered settings ({}; the first is the default)", d.len(), d.iter().map(|x| n(*x)).collect::<Vec<_>>().join(", ")));
            }
            lines
        }
        Rules::Experiment { start, range, challenge } => {
            let ch = match challenge {
                Challenge::ExitShift { center } => format!("ExitShift about {}: clockwise / counter-clockwise / neither", v(*center)),
                Challenge::Return => "Return: does the exit sequence revisit an exit?".to_string(),
                Challenge::Extrapolate { limit, target } => format!("Extrapolate: rig runs up to intensity {}, question asks about intensity {}", n(*limit), n(*target)),
                Challenge::Threshold { from, to, tol } => format!("Threshold: intensity where exit {} becomes exit {}, tolerance +/-{}", l.regions[*from].label, l.regions[*to].label, n(*tol)),
                Challenge::Interval { exit, tol } => format!("Interval: both ends of the intensity band leaving through exit {}, tolerance +/-{}", l.regions[*exit].label, n(*tol)),
                Challenge::Forecast { budget, guard, pool, clock: Some(period) } => format!("Forecast over launch time (period {} s): at most {} test launches, then the exit at {} launch times that may not be tested (sets, seconds: {:?}; a test within {} s of one is refused)", n(*period), budget, pool.first().map_or(0, |p| p.len()), pool, n(*guard - 0.25)),
                Challenge::Forecast { budget, guard, pool, clock: None } => format!("Forecast: at most {} test runs, then the exit at {} untested intensities (sets: {:?}; a run within {} of a forecast intensity is refused)", budget, pool.first().map_or(0, |p| p.len()), pool, guard),
            };
            vec!["mechanic: **Experiment**".to_string(), format!("fixed start {}", v(*start)), format!("{} range [{}, {}]", if matches!(challenge, Challenge::Forecast { clock: Some(_), .. }) { "launch time" } else { "intensity" }, n(range.0), n(range.1)), format!("challenge: {}", ch)]
        }
        Rules::Scout(r) => {
            use crate::level::ScoutAct;
            // one sentence per component of the final choice
            let describe = |act: &ScoutAct, in_seq: bool| -> String {
                let goal_at = |g: &usize| v(l.regions[*g].center);
                match act {
                    ScoutAct::Exit => format!("call which of {} exits the main probe will take: {}", r.exits.len(), r.exits.iter().map(|&i| format!("{} at {}", l.regions[i].label, v(l.regions[i].center))).collect::<Vec<_>>().join(", ")),
                    ScoutAct::ExitAt { asks } => format!("call which of {} exits the main probe will take when the dial is at the asked setting (one of {}, drawn with the source; no scout can fly there): {}", r.exits.len(), asks.iter().map(|a| n(*a)).collect::<Vec<_>>().join(", "), r.exits.iter().map(|&i| format!("{} at {}", l.regions[i].label, v(l.regions[i].center))).collect::<Vec<_>>().join(", ")),
                    ScoutAct::Release { starts, goal } => format!("choose the release slot of the main probe from {} numbered slots ({}), which must reach the target at {}", starts.len(), starts.iter().enumerate().map(|(i, p)| format!("{} at {}", i + 1, v(*p))).collect::<Vec<_>>().join(", "), goal_at(goal)),
                    ScoutAct::Cancel { sites, goal } => format!("choose one source to add from {} numbered options{} ({}), same strength and width as the hidden ones; the probe from {} must reach the target at {}", sites.len() + in_seq as usize, if in_seq { ", the last being none" } else { "" }, sites.iter().enumerate().map(|(i, (k, p))| format!("{} {} at {}", i + 1, k.name(), v(*p))).collect::<Vec<_>>().join(", "), v(r.start), goal_at(goal)),
                    ScoutAct::Plan { plans, goal, dirs, strength, beat_time } => format!("choose one of {} fixed gust plans{} (strength {}, {} s per beat; {}) so that the probe from {} reaches the target at {}", plans.len() + in_seq as usize, if in_seq { ", the last being no gust" } else { "" }, n(*strength), n(*beat_time), plans.iter().enumerate().map(|(i, p)| format!("{}: {}", i + 1, p.iter().enumerate().filter_map(|(b, a)| a.map(|d| format!("{} at beat {}", dirs.name(d), b + 1))).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; "), v(r.start), goal_at(goal)),
                    ScoutAct::Phase { phases, goal } => format!("choose the launch phase of the main probe from {} numbered options ({} s; the first is the default), which must reach the target at {}", phases.len(), phases.iter().map(|p| n(*p)).collect::<Vec<_>>().join(", "), goal_at(goal)),
                    ScoutAct::Dial { levels, goal } => format!("choose the dial setting from {} numbered options ({}; the first is the default; hidden sources ignore the dial), so that the probe reaches the target at {}", levels.len(), levels.iter().map(|p| n(*p)).collect::<Vec<_>>().join(", "), goal_at(goal)),
                    ScoutAct::Intercept { starts, pads, delays, band, reveal } => format!("a drone is released at 0 s from one of {} starts ({}), a different one each attempt, and only the first {} s of its path are shown; choose the pad ({} lettered pads at {}; the probe from pad i is meant for exit i) and the launch delay of the probe ({} options: {} s; the first is the default); the probe and the drone must enter the same exit within {} s of each other", starts.len(), starts.iter().enumerate().map(|(i, p)| format!("{} at {}", i + 1, v(*p))).collect::<Vec<_>>().join(", "), n(*reveal), pads.len(), pads.iter().map(|p| v(*p)).collect::<Vec<_>>().join(", "), delays.len(), delays.iter().map(|d| n(*d)).collect::<Vec<_>>().join(", "), n(*band)),
                    ScoutAct::Meet { a_start, offsets, band, goal, sites, .. } if !sites.is_empty() => format!("choose which one of {} sources to add ({}), then how long the main probe B (from {}) is released after probe A (from {}) from {} numbered options ({} s; negative: B goes first); both probes must reach the target at {} and arrive within {} s of each other", sites.len(), sites.iter().map(|(k, p)| format!("{:?} at {}", k, v(*p))).collect::<Vec<_>>().join(", "), v(r.start), v(*a_start), offsets.len(), offsets.iter().map(|p| n(*p)).collect::<Vec<_>>().join(", "), goal_at(goal), n(*band)),
                    ScoutAct::Meet { a_start, starts, offsets, band, goal, .. } => format!("choose which of {} numbered starts probe B leaves from ({}; the first is the default), then how long B is released after probe A (from {}) from {} numbered options ({} s; negative: B goes first; the one at 0 is the default); both probes must reach the target at {} and arrive within {} s of each other", starts.len(), starts.iter().map(|p| v(*p)).collect::<Vec<_>>().join(", "), v(*a_start), offsets.len(), offsets.iter().map(|p| n(*p)).collect::<Vec<_>>().join(", "), goal_at(goal), n(*band)),
                    ScoutAct::Delay { a_start, offsets, band, goal } => format!("choose how long the main probe B (from {}) is released after probe A (from {}) from {} numbered options ({} s; negative: B goes first; the one at 0 is the default); both probes must reach the target at {} and arrive within {} s of each other", v(r.start), v(*a_start), offsets.len(), offsets.iter().map(|p| n(*p)).collect::<Vec<_>>().join(", "), goal_at(goal), n(*band)),
                    ScoutAct::Seq(_) => unreachable!(),
                }
            };
            let (mech, act) = match &r.act {
                ScoutAct::Exit => ("Scout, then call (Survey + Predict)", format!("then {}; the call is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::ExitAt { .. } => ("Scout, then call at another setting (Survey + Predict + Experiment)", format!("then {}; the call is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::Release { .. } => ("Scout, then release (Survey + Position)", format!("then {}; the choice is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::Cancel { .. } => ("Scout, then cancel (Survey + Shape)", format!("then {}; the choice is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::Plan { .. } => ("Scout, then steer (Survey + Steer)", format!("then {}; the choice is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::Phase { .. } => ("Scout, then time it (Survey + Tempo)", format!("then {}; the choice is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::Intercept { .. } => ("Forecast and delay (Predict + Synchronize)", format!("{}; the choice is committed before the probes fly", describe(&r.act, false))),
                ScoutAct::Meet { sites, .. } if !sites.is_empty() => ("Scout, then add a source and delay (Survey + Shape + Synchronize)", format!("then {}; both choices are committed before the probes fly", describe(&r.act, false))),
                ScoutAct::Meet { .. } => ("Scout, then start and delay (Survey + Synchronize + Position)", format!("then {}; both choices are committed before the probes fly", describe(&r.act, false))),
                ScoutAct::Delay { .. } => ("Scout, then delay (Survey + Synchronize)", format!("then {}; the choice is committed before the probes fly", describe(&r.act, false))),
                ScoutAct::Dial { .. } => ("Scout, then set the dial (Survey + Experiment)", format!("then {}; the choice is committed before the probe flies", describe(&r.act, false))),
                ScoutAct::Seq(acts) => ("Scout, then act in several steps (Survey plus more than one other mechanic)", format!("then, one after another: {}; all the choices are committed together and one flight judges them", acts.iter().enumerate().map(|(i, a)| format!("({}) {}", i + 1, describe(a, true))).collect::<Vec<_>>().join("; "))),
            };
            let ask = matches!(r.act, ScoutAct::ExitAt { .. });
            let act = if r.dials.is_empty() {
                act
            } else if ask {
                format!("each scout flies at a chosen dial setting ({}; the first is the default); the places of the hidden sources are marked; {}", r.dials.iter().map(|d| n(*d)).collect::<Vec<_>>().join(", "), act)
            } else {
                format!("each scout flies at a chosen dial setting ({}; the first is the default and the main probe's); the places of the hidden sources are marked; {}", r.dials.iter().map(|d| n(*d)).collect::<Vec<_>>().join(", "), act)
            };
            let mech = if r.dials.is_empty() || ask { mech } else { "Scout with a dial (Experiment + Survey)" };
            if matches!(r.act, ScoutAct::Intercept { .. }) {
                return vec![
                    format!("mechanic: **{}**", mech),
                    "the field layers above are the whole field, visible to the player (it changes with the clock); nothing is hidden in it, and the pool only places the drone's starts".to_string(),
                    act,
                    format!("a drone start is drawn at random each attempt, never the one just used; {} correct choices in a row complete the level; a wrong one resets the streak", r.streak),
                    format!("run time limit: {} s", n(l.max_time)),
                ];
            }
            let probe = match &r.act {
                ScoutAct::Exit | ScoutAct::ExitAt { .. } => format!("the main probe starts at {}", v(r.start)),
                _ => format!("the main probe starts at {} unless a choice moves it", v(r.start)),
            };
            vec![
                format!("mechanic: **{}**", mech),
                probe,
                "the field layers above are the visible background; a hidden source is added to it in every flight".to_string(),
                format!("hidden sources (one is drawn at random each attempt, never the one just used; strength {}, width {}): {}", n(r.k), n(r.sigma), r.pool.iter().map(|(k, p)| format!("{} at {}", k.name(), v(*p))).collect::<Vec<_>>().join(", ")),
                format!("up to {} scouts per attempt, started anywhere in [{}, {}] x [{}, {}], each flying {} s; the push each feels is shown (as in Survey)", r.scouts, n(r.zone.min.x), n(r.zone.max.x), n(r.zone.min.y), n(r.zone.max.y), n(r.scout_time)),
                act,
                format!("{} correct choices in a row complete the level; a wrong one resets the streak", r.streak),
                format!("run time limit: {} s", n(l.max_time)),
            ]
        }
        Rules::Synchronize { starts, goals, period, max_delay, conds, sources: sync_sources, start_slots, dial } => {
            let mut lines = vec![
                "mechanic: **Synchronize**".to_string(),
                format!("{} probes fly the same field; the player chooses only each probe's release delay (0 to {} s, in steps of {} s; the field clock at release)", starts.len(), n(*max_delay), n(crate::modes::SYNC_DELAY_STEP)),
                format!("field period {} s", n(*period)),
            ];
            for (i, (s, g)) in starts.iter().zip(goals).enumerate() {
                lines.push(format!("probe {} starts at {} and must reach region {} ({})", i, v(*s), g, l.regions[*g].label));
            }
            for c in conds {
                lines.push(format!("condition: probe {} must enter region {} ({}) between {:+} and {:+} s after probe {} enters region {} ({})", c.b, c.rb, l.regions[c.rb].label, n(c.lo), n(c.hi), c.a, c.ra, l.regions[c.ra].label));
            }
            if let Some(s) = sync_sources {
                lines.push(format!("sources are also placed (they change the field every probe flies): up to {} of {} (strength {}, width {}), inside the placement area", s.max, s.kinds.iter().map(|k| k.name()).collect::<Vec<_>>().join(" / "), n(s.k), n(s.sigma)));
            }
            if let Some((probe, slots)) = start_slots {
                lines.push(format!("probe {} is also released from one of {} numbered start slots (slot 1 is its default): {}", probe, slots.len(), slots.iter().enumerate().map(|(i, p)| format!("{} at {}", i + 1, v(*p))).collect::<Vec<_>>().join(", ")));
            }
            if let Some(v) = dial {
                lines.push(format!("the dial is also chosen first, from {} numbered settings ({}; the first is the default)", v.len(), v.iter().map(|x| n(*x)).collect::<Vec<_>>().join(", ")));
            }
            lines.push(format!("run time limit: {} s per probe", n(l.max_time)));
            lines
        }
        Rules::Shape { start, zones, kinds, k, sigma, forecast: Some(f), .. } => vec![
            "mechanic: **Shape + Predict**".to_string(),
            format!("probe starts at {}; there is no target, the right edge holds exit gates", v(*start)),
            format!("source kinds: {}; one at a time, strength k = {}, width sigma = {}", kinds.iter().map(|k| k.short()).collect::<Vec<_>>().join(", "), n(*k), n(*sigma)),
            format!("placement areas: {}", zones.iter().map(zone).collect::<Vec<_>>().join("; ")),
            format!("at most {} test runs, then the exit gate for each source of the set in play; a test of the same kind within {} in height (either side of the stream, any x) of a forecast source is refused", f.budget, n(f.guard)),
            format!("forecast sets: {}", f.pool.iter().map(|s| s.iter().map(|(k, p)| format!("{} {}", k.short(), v(*p))).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>().join(" / ")),
        ],
        Rules::Shape { start, goal, zones, kinds, sources, k, sigma, period, intensity, start_slots, .. } => [vec![
            "mechanic: **Shape**".to_string(),
            "the field layers above are the fixed background; the player adds sources to them".to_string(),
            format!("probe starts at {}; it must reach region {} ({}), and any hazard ends the run", v(*start), goal, l.regions[*goal].label),
            format!("source kinds offered: {}", kinds.iter().map(|k| k.short()).collect::<Vec<_>>().join(", ")),
            format!("up to {} source(s), each with strength k = {} and width sigma = {} (Gauss terms); none on a target or obstacle, none within {} of another", sources, n(*k), n(*sigma), n(crate::modes::SHAPE_MIN_SEPARATION)),
            format!("placement areas: {}", zones.iter().map(zone).collect::<Vec<_>>().join("; ")),
            "sources can be moved and removed freely; launching is free and repeatable; no path is shown before a launch".to_string(),
            match period {
                Some(p) => format!("launch phase is also chosen, period {} s (sources do not change with it)", n(*p)),
                None => "launch phase: fixed (0)".into(),
            },
            match intensity {
                Some((a, b)) => format!("background intensity is also chosen, range [{}, {}] (sources ignore it)", n(*a), n(*b)),
                None => format!("intensity: fixed ({})", n(l.field.intensity)),
            },
            format!("run time limit: {} s", n(l.max_time)),
        ], start_slots.iter().map(|s| format!("the player also chooses the start, from {} numbered places (slot 1 is the default): {}", s.len(), s.iter().enumerate().map(|(i, p)| format!("{} at {}", i + 1, v(*p))).collect::<Vec<_>>().join(", "))).collect()].concat(),
        Rules::Survey { zone: z, free, scouts, k, sigma, tol, rays, band, preview, pool, kinds, partners, goal } => vec![
            "mechanic: **Survey**".to_string(),
            "the field layers above are the *charted background*; the hidden source is added to them and is not listed".to_string(),
            if kinds.iter().all(|k| *k == crate::field::SourceKind::Repeller) {
                format!("hidden source: local repeller (Gauss term), strength k = {}, width sigma = {}, position unknown", n(*k), n(*sigma))
            } else {
                format!("hidden source: a local repeller, attractor or swirl (Gauss terms), kind and position unknown and to be given by the marker; strength k = {}, width sigma = {}", n(*k), n(*sigma))
            },
            format!("scouts may be placed anywhere in {}; each leaves a {} s trail", zone(z), n(l.max_time)),
            format!("free scout flown at the start of every attempt from {}; {} further scouts can be placed", v(*free), scouts),
            format!("one commit per attempt; correct within {} of the source", n(*tol)),
            format!("estimate tests per attempt: {} (each shows what the scouts would have done if the source were at the marker)", crate::modes::TESTS_PER_ROUND),
            format!("reading aid: faint rays back along each push arrow {}", if *rays { "on" } else { "off" }),
            format!("reading aid: shaded band where a source would already have been felt {}", if *band { "on" } else { "off" }),
            format!("planning aid: preview of where a scout would fly under the charted background alone, shown while aiming {}", if *preview { "on" } else { "off" }),
            match goal {
                crate::level::SurveyGoal::EachKind => "the level is complete when a repeller, an attractor and a swirl have each been found; each attempt hides the first of those not yet found (so a miss gives another of the same kind), using the positions below in order".to_string(),
                crate::level::SurveyGoal::Finds(n) => format!("the level is complete after {} attempt(s) found; attempts use the positions below in order on the first pass, then reshuffled each pass", n),
            },
            if partners.iter().any(|p| p.is_some()) {
                "two sources are hidden at once (identical repellers); the player has two markers, and a commit is found when each marker is within the tolerance of a different source, in either assignment".to_string()
            } else {
                "one source is hidden per attempt".to_string()
            },
            format!(
                "hidden positions: {}",
                pool.iter()
                    .zip(kinds)
                    .zip(partners)
                    .map(|((p, kd), partner)| {
                        let one = if kinds.iter().all(|x| *x == crate::field::SourceKind::Repeller) { v(*p) } else { format!("{} {}", kd.short(), v(*p)) };
                        match partner {
                            Some(b) => format!("{} + {}", one, v(*b)),
                            None => one,
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ),

        ],
        Rules::Steer { start, beats, gust_budget, gust_strength, dirs, beat_time, goal, period, start_zone, sources, dial, companion } => vec![
            "mechanic: **Steer**".to_string(),
            format!("fixed start {}", v(*start)),
            format!("beats {}; gust budget {}; gust strength {}; beat length {} s", beats, gust_budget, n(*gust_strength), n(*beat_time)),
            format!("gust directions: {}", if *dirs == GustDirs::Eight { "8 (E, NE, N, NW, W, SW, S, SE)" } else { "4 (E, N, W, S)" }),
            format!("goal region {} ({})", goal, l.regions[*goal].label),
            match period {
                Some(p) => format!("launch phase is also chosen before the first beat, period {} s", n(*p)),
                None => "launch phase: fixed (0)".into(),
            },
            match start_zone {
                Some(z) => format!("start point is also chosen inside [{}, {}] x [{}, {}] before the first beat", n(z.min.x), n(z.max.x), n(z.min.y), n(z.max.y)),
                None => "start point: fixed".into(),
            },
            match sources {
                Some(s) => format!("sources are also placed before the first beat: up to {} of {} (strength {}, width {}), inside the placement area", s.max, s.kinds.iter().map(|k| k.name()).collect::<Vec<_>>().join(" / "), n(s.k), n(s.sigma)),
                None => "sources: none".into(),
            },
            match companion {
                Some(c) => format!("a drone starts at {} and flies the unsteered field by itself, released at one of {} numbered delays ({} s; the first is the default); the steered probe must reach the goal within {} s of the drone's arrival", v(c.start), c.delays.len(), c.delays.iter().map(|x| n(*x)).collect::<Vec<_>>().join(", "), n(c.band)),
                None => "companion drone: none".into(),
            },
            match dial {
                Some(v) => format!("the dial is also chosen before the first beat, from {} numbered settings ({}; the first is the default)", v.len(), v.iter().map(|x| n(*x)).collect::<Vec<_>>().join(", ")),
                None => "dial: not offered".into(),
            },
        ],
    }
}

pub fn render() -> String {
    let mut s = String::new();
    s.push_str("# Level catalog\n\n");
    s.push_str("Generated from `src/levels.rs` by `src/catalog.rs`; do not edit by hand. Regenerate with\n`cargo run --release --bin catalog > docs/LEVEL_CATALOG.md` (a test fails if this file is out of date).\n\n");
    s.push_str("World coordinates: x to the right, y up. Every level uses the bounds x in [-6, 6], y in [-4, 4]. Region indices are positions in the level's region list. Levels are listed in play order.\n");
    for l in levels::all() {
        s.push_str(&format!(
            "\n## {} - {} ({})\n\n",
            l.id,
            l.title,
            l.chapter.name()
        ));
        s.push_str(&format!("- objective: {}\n", l.objective));
        for (i, h) in l.hints.iter().enumerate() {
            s.push_str(&format!("- hint {}: {}\n", i + 1, h));
        }
        s.push_str(&format!(
            "- bounds: {}; simulation time limit: {} s; seed: {}\n",
            rect(&l.bounds),
            n(l.max_time),
            l.seed
        ));
        s.push_str("- field layers (summed; a *tunable* layer is multiplied by the intensity):\n");
        for (i, ly) in l.field.layers.iter().enumerate() {
            s.push_str(&format!(
                "  {}. {} - {}\n",
                i + 1,
                if ly.tunable { "tunable" } else { "fixed" },
                term(&ly.term, l.id)
            ));
        }
        if l.field.layers.iter().any(|x| x.tunable) {
            s.push_str(&format!("  (default intensity {})\n", n(l.field.intensity)));
        }
        s.push_str("- regions:\n");
        for (i, r) in l.regions.iter().enumerate() {
            let kind = match r.kind {
                RegionKind::Target => "target",
                RegionKind::Exit => "exit",
                RegionKind::Hazard => "hazard",
                RegionKind::Gate => "gate",
            };
            s.push_str(&format!(
                "  {}. {} '{}' centre {} radius {}\n",
                i,
                kind,
                r.label,
                v(r.center),
                n(r.radius)
            ));
        }
        s.push_str("- rules:\n");
        for r in rules(&l) {
            s.push_str(&format!("  - {}\n", r));
        }
    }
    s
}
