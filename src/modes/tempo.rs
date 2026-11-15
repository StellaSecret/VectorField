//! TEMPO - "When should I launch?"  Only the launch phase of a periodic field is chosen.
use crate::field::Field;
use crate::level::{Level, Rules, TempoProbe};
use crate::modes::Lcg;
use crate::sim::Trajectory;

#[derive(Clone, Debug)]
pub struct TempoAttempt {
    pub phase: f64,
    pub traj: Trajectory,
    pub success: bool,
}

pub struct TempoGame {
    pub level: Level,
    /// Field clock shown to the player, in [0, period).
    pub clock: f64,
    pub playing: bool,
    pub attempts: Vec<TempoAttempt>,
    pub won: bool,
    /// Combination levels: the level's own field, before the dial scales its tunable layers.
    pub field0: Field,
    /// The dial setting chosen now (`level.field` is `field0` at that setting).
    pub dial: usize,
    /// Combination levels (Experiment + Tempo): the state of the test-then-report attempt, if the level has a probe.
    pub probe: Option<ProbeState>,
}

/// The state of a test-then-report attempt.
#[derive(Clone, Debug)]
pub struct ProbeState {
    /// The hidden shift of the field's clock in this attempt.
    pub shift: f64,
    pub shift_index: usize,
    pub tests_left: usize,
    /// The test launches so far: the phase (as the player sees it) and whether the probe reached the goal.
    pub results: Vec<(f64, bool)>,
    /// Whether the report of this attempt was right, once made.
    pub judged: Option<bool>,
    pub streak: usize,
    pub best_streak: usize,
    pub attempt: usize,
    rng_state: u64,
}

/// The interval of launch phases of the field that reach the goal, as `(start edge, width)` in seconds, with the edges
/// half a scan step outside the first and last winning phase; `None` unless the winning phases form exactly one
/// interval (cyclically). Scanned at `period / 240` steps.
pub fn tempo_window(level: &Level) -> Option<(f64, f64)> {
    let Rules::Tempo {
        start,
        period,
        goal,
        ..
    } = &level.rules
    else {
        return None;
    };
    let n = 240usize;
    let step = period / n as f64;
    let ok: Vec<bool> = (0..n)
        .map(|i| level.reached_goal(&level.run(&level.field, *start, step * i as f64), *goal))
        .collect();
    let runs = (0..n).filter(|&i| ok[i] && !ok[(i + n - 1) % n]).count();
    if runs != 1 {
        return None;
    }
    let i0 = (0..n).find(|&i| ok[i] && !ok[(i + n - 1) % n])?;
    let len = (0..n).take_while(|&k| ok[(i0 + k) % n]).count();
    Some((
        (i0 as f64 * step - step / 2.0).rem_euclid(*period),
        len as f64 * step,
    ))
}

/// The distance between two times on a cycle of length `period`.
pub fn cyclic_distance(a: f64, b: f64, period: f64) -> f64 {
    let d = (a - b).rem_euclid(period);
    d.min(period - d)
}

impl TempoGame {
    pub fn new(level: Level) -> Self {
        assert!(matches!(level.rules, Rules::Tempo { .. }));
        TempoGame {
            field0: level.field.clone(),
            level,
            clock: 0.0,
            playing: true,
            attempts: vec![],
            won: false,
            dial: 0,
            probe: None,
        }
        .with_probe()
    }
    fn with_probe(mut self) -> Self {
        let pr = match &self.level.rules {
            Rules::Tempo { probe: Some(p), .. } => p.clone(),
            _ => return self,
        };
        let mut rng = Lcg(self.level.seed ^ 0x7E3D_91C5_A24B_6F08);
        let i = (rng.next() % pr.shifts.len() as u64) as usize;
        self.probe = Some(ProbeState {
            shift: pr.shifts[i],
            shift_index: i,
            tests_left: pr.tests,
            results: vec![],
            judged: None,
            streak: 0,
            best_streak: 0,
            attempt: 0,
            rng_state: rng.0,
        });
        self.playing = false;
        self
    }
    /// The test-then-report rules of the level, if it has them.
    pub fn probe_rules(&self) -> Option<&TempoProbe> {
        match &self.level.rules {
            Rules::Tempo { probe, .. } => probe.as_ref(),
            _ => None,
        }
    }
    /// The interval of phases that reach the goal in this attempt, in the phases the player sees: `(start edge, end edge)`.
    pub fn true_window(&self) -> Option<(f64, f64)> {
        let st = self.probe.as_ref()?;
        let (a, w) = tempo_window(&self.level)?;
        let p = self.period();
        Some((
            (a - st.shift).rem_euclid(p),
            (a + w - st.shift).rem_euclid(p),
        ))
    }
    /// A test launch at `phase` (the phase the player sees): shows whether the probe reached the goal and where it flew.
    /// `None` when there is no test left, the report is already made, or the level has no probe.
    pub fn test(&mut self, phase: f64) -> Option<bool> {
        let p = self.period();
        let (start, goal) = match &self.level.rules {
            Rules::Tempo { start, goal, .. } => (*start, *goal),
            _ => return None,
        };
        let st = self.probe.as_mut()?;
        if st.tests_left == 0 || st.judged.is_some() {
            return None;
        }
        let phase = phase.rem_euclid(p);
        let traj = self
            .level
            .run(&self.level.field, start, (phase + st.shift).rem_euclid(p));
        let hit = self.level.reached_goal(&traj, goal);
        st.tests_left -= 1;
        st.results.push((phase, hit));
        self.attempts.push(TempoAttempt {
            phase,
            traj,
            success: hit,
        });
        Some(hit)
    }
    /// Report the interval of launch phases that reach the goal, from `from` to `to` (as the player sees the phases, going
    /// round the cycle). Right if both edges are within the level's tolerance of the true ones. `None` if a report was
    /// already made in this attempt.
    pub fn conclude(&mut self, from: f64, to: f64) -> Option<bool> {
        let tol = self.probe_rules()?.tol;
        let need = self.probe_rules()?.streak;
        let p = self.period();
        let (a, b) = self.true_window()?;
        let st = self.probe.as_mut()?;
        if st.judged.is_some() {
            return None;
        }
        let right = cyclic_distance(from, a, p) <= tol && cyclic_distance(to, b, p) <= tol;
        st.judged = Some(right);
        st.streak = if right { st.streak + 1 } else { 0 };
        st.best_streak = st.best_streak.max(st.streak);
        if st.streak >= need {
            self.won = true;
        }
        Some(right)
    }
    /// Start the next attempt: a new hidden shift (never the one just used), all tests back. False if no report was made
    /// yet or the level is won.
    pub fn next_attempt(&mut self) -> bool {
        let Some(pr) = self.probe_rules().cloned() else {
            return false;
        };
        let won = self.won;
        let Some(st) = self.probe.as_mut() else {
            return false;
        };
        if st.judged.is_none() || won {
            return false;
        }
        if pr.shifts.len() > 1 {
            let mut rng = Lcg(st.rng_state);
            loop {
                let i = (rng.next() % pr.shifts.len() as u64) as usize;
                if i != st.shift_index {
                    st.shift_index = i;
                    break;
                }
            }
            st.rng_state = rng.0;
        }
        st.shift = pr.shifts[st.shift_index];
        st.tests_left = pr.tests;
        st.results.clear();
        st.judged = None;
        st.attempt += 1;
        self.attempts.clear();
        true
    }
    /// The dial settings on offer (the first is the default), if the level has a dial.
    pub fn dial_levels(&self) -> Option<&Vec<f64>> {
        match &self.level.rules {
            Rules::Tempo { dial, .. } => dial.as_ref(),
            _ => None,
        }
    }
    /// Choose the dial setting. Returns whether it changed. It scales the tunable layers of the field.
    pub fn set_dial(&mut self, i: usize) -> bool {
        let Some(&level) = self.dial_levels().and_then(|v| v.get(i)) else {
            return false;
        };
        if i == self.dial {
            return false;
        }
        self.dial = i;
        self.level.field = self.field0.with_intensity(level);
        true
    }
    pub fn period(&self) -> f64 {
        match &self.level.rules {
            Rules::Tempo { period, .. } => *period,
            _ => unreachable!(),
        }
    }
    /// Let the field evolve in real time so the player can watch it.
    pub fn tick(&mut self, dt: f64) {
        if self.playing {
            self.clock = (self.clock + dt).rem_euclid(self.period());
        }
    }
    /// Scrub the timeline (pauses playback).
    pub fn set_phase(&mut self, ph: f64) {
        self.clock = ph.rem_euclid(self.period());
        self.playing = false;
    }
    /// Commit: release the probe at the current clock phase.
    pub fn launch(&mut self) -> &TempoAttempt {
        let (start, goal) = match &self.level.rules {
            Rules::Tempo { start, goal, .. } => (*start, *goal),
            _ => unreachable!(),
        };
        let traj = self.level.run(&self.level.field, start, self.clock);
        let success = self.level.reached_goal(&traj, goal);
        self.won |= success;
        self.attempts.push(TempoAttempt {
            phase: self.clock,
            traj,
            success,
        });
        self.attempts.last().unwrap()
    }
}
