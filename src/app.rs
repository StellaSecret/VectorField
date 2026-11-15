//! Screens, input handling and the front end of each gameplay mode. All rules live in `vfield::modes`.
use crate::render as r;
use crate::ui::{self, alpha, rgb, text, text_c, wrap, Input, H, W};
use macroquad::prelude::*;
use std::collections::HashSet;
use vfield::modes::steer::Run as SteerRun;
use vfield::modes::*;
use vfield::modes::{SyncCondResult, SyncSpec, SYNC_DELAY_STEP};
use vfield::save::Save;
use vfield::sim::{Outcome, Trajectory};
use vfield::{
    levels, Chapter, GustDirs, Level, Reveal, Rules, ScoutAct, SourceKind, SurveyGoal, V2,
};
// The layout check presses keys and watches the boxes drawn: these take the place of macroquad's in that build only.
#[cfg(feature = "layout-check")]
use crate::layout::{draw_rectangle, get_frame_time, is_key_pressed};

const PX0: f32 = 1014.0; // panel content x
const PW: f32 = 236.0; // panel content width

fn gray() -> Color {
    rgb(170, 176, 192)
}
fn good_c() -> Color {
    rgb(0, 190, 140)
}
fn bad_c() -> Color {
    rgb(240, 120, 60)
}

// ------------------------------------------------------------------ state
pub struct Prefs {
    grid: usize,
    hc: bool,
    unlock_all: bool,
}

enum Screen {
    Menu,
    Select(Chapter),
    Play(Box<Session>),
}

#[derive(PartialEq, Clone, Copy)]
enum Nav {
    None,
    Menu,
    Next,
}

struct Anim {
    items: Vec<(Trajectory, Color)>,
    time: f64,
    speed: f64,
}
impl Anim {
    fn new(items: Vec<(Trajectory, Color)>) -> Anim {
        let d = items.iter().map(|i| i.0.duration()).fold(0.0, f64::max);
        Anim {
            items,
            time: 0.0,
            speed: (d / 2.2).clamp(2.0, 12.0),
        }
    }
    fn dur(&self) -> f64 {
        self.items
            .iter()
            .map(|i| i.0.duration())
            .fold(0.0, f64::max)
    }
    fn done(&self) -> bool {
        self.time >= self.dur() + 0.3
    }
}

#[derive(Default)]
struct St {
    /// Survey: draw lines at right angles to each arrow (they meet at a swirl's centre).
    perps: bool,
    anim: Option<Anim>,
    msg: String,
    good: Option<bool>,
    hints: usize,
    /// The hint box is hidden (the hints stay revealed; H or the button shows them again). It hides itself when the
    /// player acts in a Survey level, because it sits over the playfield.
    hints_hidden: bool,
    banner: bool,
    was_complete: bool,
    active_slot: usize,
    exp_i: f64,
    exp_choice: Option<usize>,
    exp_est: [f64; 2],
    // Survey
    tool: Tool,
    cur: V2,
    // Synchronize
    /// The clock of the field (seconds): loops when idle, runs from 0 during a playback.
    sync_clock: f64,
    sync_playing: bool,
    // Scout + Tempo: the clock of the pulsing background shown while scouting (it does not affect the scouts)
    scout_clock: f64,
    scout_paused: bool,
    /// Scout + Tempo: index of the launch phase currently selected (chosen on the timeline or with the arrows)
    scout_pick: usize,
    /// Experiment + Predict (`Challenge::Forecast`): the exit picked for each forecast intensity, and the attempt they belong to
    exp_forecast: Vec<Option<usize>>,
    exp_forecast_attempt: usize,
    /// the generic result message is drawn at the bottom of the field instead of in the panel (set by the Forecast screen,
    /// whose panel has no room for it)
    msg_in_field: bool,
    /// Time at which the last flight's last probe has arrived (the playback ends a moment after).
    sync_end: f64,
    /// Show the last flight (its trails, bars and verdict)?
    sync_show: bool,
    /// The probe whose release the keyboard and the highlighted handle act on.
    sync_sel: usize,
    // Tempo with test launches (Experiment + Tempo)
    /// The phase the next test launch uses, and the two edges of the interval the player will report.
    probe_test: f64,
    probe_from: f64,
    probe_to: f64,
    // Shape
    /// The source being dragged, and the one Delete / the Remove button act on.
    drag: Option<usize>,
    shape_sel: Option<usize>,
    /// Steer levels with sources: which kind a click places (an index into the level's kinds).
    steer_kind: usize,
    // Steer
    sel: Option<Action>,
    beat_t: f64,
    replay: Option<SteerReplay>,
}
impl St {
    fn flying(&self) -> bool {
        self.anim.as_ref().is_some_and(|a| !a.done())
    }
    fn msg_visible(&self) -> bool {
        !self.flying()
    }
}

/// Which thing a click or Space places in a Survey round.
#[derive(Default, Clone, Copy, PartialEq)]
enum Tool {
    #[default]
    Scout,
    Marker,
}

/// Playback of a recorded Steer run (re-simulated from its actions; never touches the live run).
struct SteerReplay {
    run: SteerRun,
    beat: usize,
    t: f64,
    hold: f64,
}

#[allow(clippy::large_enum_variant)]
enum Game {
    Steer(SteerGame),
    Survey(SurveyGame),
    Shape(ShapeGame),
    Sync(SyncGame),
    Scout(ScoutGame),
    Position(PositionGame),
    Predict(PredictGame),
    Tempo(TempoGame),
    Experiment(ExperimentGame),
}
impl Game {
    fn level(&self) -> &Level {
        match self {
            Game::Steer(g) => &g.level,
            Game::Survey(g) => &g.level,
            Game::Shape(g) => g.level(),
            Game::Sync(g) => g.level(),
            Game::Scout(g) => g.level(),
            Game::Position(g) => &g.level,
            Game::Predict(g) => &g.level,
            Game::Tempo(g) => &g.level,
            Game::Experiment(g) => &g.level,
        }
    }
    fn complete(&self) -> bool {
        match self {
            Game::Steer(g) => g.won,
            Game::Survey(g) => g.won,
            Game::Shape(g) => g.won,
            Game::Sync(g) => g.won,
            Game::Scout(g) => g.won,
            Game::Position(g) => g.won,
            Game::Predict(g) => g.passed(),
            Game::Tempo(g) => g.won,
            Game::Experiment(g) => g.solved,
        }
    }
}

struct Session {
    idx: usize,
    game: Game,
    st: St,
}

fn make_session(idx: usize, level: Level) -> Session {
    let mut st = St::default();
    let game = match &level.rules {
        Rules::Steer { .. } => Game::Steer(SteerGame::new(level)),
        Rules::Survey { .. } => Game::Survey(SurveyGame::new(level)),
        Rules::Shape { .. } => Game::Shape(ShapeGame::new(level)),
        Rules::Synchronize { .. } => Game::Sync(SyncGame::new(level)),
        // seeded from the clock, so the order of hidden sources differs between plays
        Rules::Scout(_) => Game::Scout(ScoutGame::with_seed(
            level,
            (macroquad::miniquad::date::now() * 1000.0) as u64,
        )),
        Rules::Position { .. } => Game::Position(PositionGame::new(level)),
        Rules::Predict { .. } => Game::Predict(PredictGame::new(level)),
        Rules::Tempo { .. } => Game::Tempo(TempoGame::new(level)),
        Rules::Experiment { range, .. } => {
            st.exp_i = range.0;
            st.exp_est = [
                range.0 + (range.1 - range.0) * 0.33,
                range.0 + (range.1 - range.0) * 0.66,
            ];
            Game::Experiment(ExperimentGame::new(level))
        }
    };
    Session { idx, game, st }
}

// ------------------------------------------------------------------ app
pub struct App {
    screen: Screen,
    levels: Vec<Level>,
    progress: HashSet<String>,
    prefs: Prefs,
    /// Did the last write of the save work? (Shown on the menu when it did not.)
    save_ok: bool,
    /// The page of the Combinations list being shown.
    combo_page: usize,
}

impl App {
    pub fn new() -> App {
        let saved = crate::storage::read()
            .map(|t| Save::parse(&t))
            .unwrap_or_default();
        App {
            screen: Screen::Menu,
            levels: levels::all(),
            progress: saved.done.into_iter().collect(),
            prefs: Prefs {
                grid: saved.grid,
                hc: saved.hc,
                unlock_all: false,
            },
            save_ok: true,
            combo_page: 0,
        }
    }

    /// Writes finished levels and the display settings. (The unlock-all switch is a session cheat and is not kept.)
    fn persist(&mut self) {
        let save = Save {
            done: self.progress.iter().cloned().collect(),
            grid: self.prefs.grid,
            hc: self.prefs.hc,
        };
        self.save_ok = crate::storage::write(&save.render());
    }

    fn chapter_levels(&self, c: Chapter) -> Vec<usize> {
        self.levels
            .iter()
            .enumerate()
            .filter(|(_, l)| l.chapter == c)
            .map(|(i, _)| i)
            .collect()
    }
    fn done(&self, i: usize) -> bool {
        self.progress.contains(self.levels[i].id)
    }
    fn chapter_unlocked(&self, c: Chapter) -> bool {
        if self.prefs.unlock_all || c != Chapter::Combo {
            return true;
        }
        ["pos-1", "pre-1", "tem-1", "exp-1"]
            .iter()
            .all(|id| self.progress.contains(*id))
    }
    fn level_unlocked(&self, c: Chapter, k: usize) -> bool {
        let ids = self.chapter_levels(c);
        let needs = vfield::levels::combo_requires(self.levels[ids[k]].id);
        self.prefs.unlock_all
            || (self.chapter_unlocked(c)
                && (k == 0 || self.done(ids[k - 1]))
                && needs.iter().all(|id| self.progress.contains(*id)))
    }

    /// The level the Next button opens after level `idx` of chapter `c`: the following one in the list, but only if the
    /// select screen would let the player open it (the level before it done, and every level it needs done).
    fn next_level_after(&self, c: Chapter, idx: usize) -> Option<usize> {
        let ids = self.chapter_levels(c);
        let p = ids.iter().position(|i| *i == idx)?;
        if p + 1 < ids.len() && self.level_unlocked(c, p + 1) {
            Some(ids[p + 1])
        } else {
            None
        }
    }

    /// Why level `k` of chapter `c` is locked (None when it is open): the level before it in the list, or a level of
    /// another chapter that it needs.
    fn lock_reason(&self, c: Chapter, k: usize) -> Option<String> {
        if self.level_unlocked(c, k) {
            return None;
        }
        let ids = self.chapter_levels(c);
        if !self.chapter_unlocked(c) {
            return Some("Finish the first level of Position, Predict, Tempo and Experiment to open this chapter.".to_string());
        }
        if k > 0 && !self.done(ids[k - 1]) {
            return Some(format!(
                "Locked: finish {} first.",
                self.levels[ids[k - 1]].id
            ));
        }
        let missing: Vec<&str> = vfield::levels::combo_requires(self.levels[ids[k]].id)
            .iter()
            .copied()
            .filter(|id| !self.progress.contains(*id))
            .collect();
        Some(format!("Locked: also finish {}.", missing.join(", ")))
    }

    /// Every screen in turn, each checked once it has been drawn; exits with status 1 if any has a fault.
    #[cfg(feature = "layout-check")]
    pub async fn layout_tour(&mut self) {
        let mut chapters: Vec<Chapter> = vec![];
        for l in &self.levels {
            if !chapters.contains(&l.chapter) {
                chapters.push(l.chapter);
            }
        }
        self.prefs.unlock_all = true;
        let shots = std::env::var("LAYOUT_SHOTS").ok();
        let (mut screens, mut bad) = (0, 0);
        // (and the second page of the Combinations list, after the last level)
        let last = 1 + chapters.len() + 3 * self.levels.len();
        for n in 0..=last {
            self.combo_page = usize::from(n == last);
            let (name, ticks, state, level) = if n == last {
                ("list-combo-page-2".to_string(), 4, 0, None)
            } else if n <= chapters.len() {
                (format!("list-{n}"), 4, 0, None)
            } else {
                let k = n - chapters.len() - 1;
                let (i, state) = (k / 3, k % 3);
                let name = format!("{}-{}", self.levels[i].id, ["open", "hint", "run"][state]);
                (name, if state == 2 { 30 } else { 7 }, state, Some(i))
            };
            match level {
                Some(i) => {
                    self.screen = Screen::Play(Box::new(make_session(i, self.levels[i].clone())))
                }
                None if n == 0 => self.screen = Screen::Menu,
                None if n == last => self.screen = Screen::Select(Chapter::Combo),
                None => self.screen = Screen::Select(chapters[n - 1]),
            }
            for tick in 0..ticks {
                let keys = match (state, tick) {
                    (1, 2..=4) => vec![KeyCode::H],
                    (2, 2) => vec![KeyCode::Key1],
                    (2, 3) => vec![KeyCode::P],
                    (2, 4) => vec![KeyCode::Space],
                    (2, 5) => vec![KeyCode::Enter],
                    _ => vec![],
                };
                crate::layout::set_keys(keys);
                // the app draws the hidden source from the clock: check the result with the longest list of winners
                if let (2, 0, Screen::Play(s)) = (state, tick, &mut self.screen) {
                    if let Game::Scout(g) = &mut s.game {
                        // (the tour commits the first choice everywhere, so a source that this solves lists nothing)
                        let worst = (0..g.spec.rules.pool.len())
                            .filter(|&e| !g.spec.winners(e).contains(&0))
                            .max_by_key(|&e| g.spec.winners(e).len());
                        if let Some(e) = worst {
                            g.hide(e);
                        }
                    }
                }
                if let (2, 6, Screen::Play(s)) = (state, tick, &mut self.screen) {
                    if let Game::Scout(g) = &mut s.game {
                        for c in 0..g.spec.components().len() {
                            g.select(c, 0);
                        }
                        let _ = g.commit();
                    }
                }
                crate::layout::begin();
                self.frame();
                if tick + 1 == ticks {
                    if let Some(dir) = &shots {
                        get_screen_data().export_png(&format!("{dir}/{name}.png"));
                    }
                    for fault in crate::layout::faults() {
                        println!("{name}: {fault}");
                        bad += 1;
                    }
                }
                next_frame().await;
            }
            screens += 1;
        }
        println!("layout check: {screens} screens, {bad} faults");
        std::process::exit(i32::from(bad > 0));
    }

    pub fn frame(&mut self) {
        clear_background(rgb(14, 16, 22));
        let inp = ui::begin_frame();
        draw_rectangle(0.0, 0.0, W, H, rgb(14, 16, 22));
        if is_key_pressed(KeyCode::U) {
            self.prefs.unlock_all = !self.prefs.unlock_all;
        }
        let screen = std::mem::replace(&mut self.screen, Screen::Menu);
        self.screen = match screen {
            Screen::Menu => self.menu(&inp),
            Screen::Select(c) => self.select(c, &inp),
            Screen::Play(mut s) => {
                let (grid, hc) = (self.prefs.grid, self.prefs.hc);
                let act = play_frame(&mut s, &inp, &mut self.prefs);
                let c = s.game.level().chapter;
                let mut changed = (grid, hc) != (self.prefs.grid, self.prefs.hc);
                if s.game.complete() && !s.st.was_complete {
                    s.st.was_complete = true;
                    s.st.banner = true;
                    changed |= self.progress.insert(s.game.level().id.to_string());
                }
                if changed {
                    self.persist();
                }
                match act {
                    Nav::None => Screen::Play(s),
                    Nav::Menu => Screen::Select(c),
                    Nav::Next => match self.next_level_after(c, s.idx) {
                        Some(i) => Screen::Play(Box::new(make_session(i, self.levels[i].clone()))),
                        None => Screen::Select(c),
                    },
                }
            }
        };
    }

    fn menu(&mut self, inp: &Input) -> Screen {
        text_c("VECTOR FIELD", W / 2.0, 100.0, 64.0, WHITE);
        text_c(
            "Read the flow. Steer the probe.",
            W / 2.0,
            150.0,
            26.0,
            gray(),
        );
        let mut next = Screen::Menu;

        // Layout: five columns. Every mechanic is a fundamental and they fill the grid in order; the capstone
        // (Combinations) takes the last column of the last row, set apart by a gap and its own label.
        let (margin, gap, card_h) = (60.0, 16.0, 132.0);
        let cw = (W - 2.0 * margin - 4.0 * gap) / 5.0;
        let col_x = |c: usize| margin + c as f32 * (cw + gap);
        let (row1_y, row_pitch) = (212.0, card_h + 38.0);
        let mechanics: Vec<Chapter> = Chapter::ALL
            .iter()
            .copied()
            .filter(|c| *c != Chapter::Combo)
            .collect();
        let mut slots: Vec<(Chapter, usize, f32)> = mechanics
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i % 5, row1_y + (i / 5) as f32 * row_pitch))
            .collect();
        // the capstone: the last column of the last row of mechanics, or a new row if that row is full
        let last_row = (mechanics.len().saturating_sub(1) / 5) as f32;
        let combo_row = if mechanics.len().is_multiple_of(5) {
            last_row + 1.0
        } else {
            last_row
        };
        let combo_y = row1_y + combo_row * row_pitch;
        slots.push((Chapter::Combo, 4, combo_y));

        text("MECHANICS", col_x(0), row1_y - 12.0, 17.0, gray());
        text("CAPSTONE", col_x(4), combo_y - 12.0, 17.0, gray());

        // the chapter to play next: the first unlocked one that is not finished
        let next_up = Chapter::ALL.iter().copied().find(|c| {
            self.chapter_unlocked(*c) && self.chapter_levels(*c).iter().any(|i| !self.done(*i))
        });

        for (c, col, y) in slots {
            let r = Rect::new(col_x(col), y, cw, card_h);
            let unlocked = self.chapter_unlocked(c);
            let ids = self.chapter_levels(c);
            let n = ids.iter().filter(|i| self.done(**i)).count();
            let hot = r.contains(inp.mouse) && unlocked;
            let col_c = chapter_color(c);
            draw_rectangle(
                r.x,
                r.y,
                r.w,
                r.h,
                if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                r.x,
                r.y,
                r.w,
                r.h,
                2.0,
                if unlocked {
                    alpha(col_c, 0.9)
                } else {
                    rgb(70, 74, 86)
                },
            );
            draw_rectangle(
                r.x,
                r.y,
                r.w,
                6.0,
                if unlocked { col_c } else { rgb(70, 74, 86) },
            );
            text(
                c.name(),
                r.x + 16.0,
                r.y + 36.0,
                26.0,
                if unlocked { WHITE } else { gray() },
            );
            if unlocked && next_up == Some(c) {
                text("NEXT", r.x + r.w - 52.0, r.y + 30.0, 15.0, col_c);
            }
            if unlocked {
                wrap(
                    c.question(),
                    r.x + 16.0,
                    r.y + 62.0,
                    r.w - 32.0,
                    17.0,
                    gray(),
                );
            } else {
                text("Locked", r.x + 16.0, r.y + 66.0, 18.0, bad_c());
                wrap(
                    "Finish level 1 of Position, Predict, Tempo and Experiment.",
                    r.x + 16.0,
                    r.y + 80.0,
                    r.w - 32.0,
                    14.0,
                    gray(),
                );
            }
            // progress: one pip per level, filled when done. More than 8 levels would not fit beside the count, so a
            // chapter that long (Combinations) shows a bar with one tick per level instead.
            if ids.len() <= 8 {
                for k in 0..ids.len() {
                    let (px, py) = (r.x + 16.0 + k as f32 * 20.0, r.y + r.h - 26.0);
                    if k < n.min(ids.len()) && self.done(ids[k]) {
                        draw_rectangle(px, py, 14.0, 14.0, if unlocked { col_c } else { gray() });
                    } else {
                        draw_rectangle_lines(
                            px,
                            py,
                            14.0,
                            14.0,
                            2.0,
                            if unlocked {
                                alpha(col_c, 0.7)
                            } else {
                                rgb(70, 74, 86)
                            },
                        );
                    }
                }
            } else {
                let (bx, by, bw) = (r.x + 16.0, r.y + r.h - 26.0, r.w - 32.0 - 52.0);
                draw_rectangle_lines(
                    bx,
                    by,
                    bw,
                    14.0,
                    2.0,
                    if unlocked {
                        alpha(col_c, 0.7)
                    } else {
                        rgb(70, 74, 86)
                    },
                );
                let done_w = bw * n as f32 / ids.len() as f32;
                draw_rectangle(bx, by, done_w, 14.0, if unlocked { col_c } else { gray() });
                for k in 1..ids.len() {
                    let tx = bx + bw * k as f32 / ids.len() as f32;
                    draw_line(tx, by + 8.0, tx, by + 14.0, 1.5, rgb(14, 16, 22));
                }
            }
            text(
                &format!("{}/{}", n, ids.len()),
                r.x + r.w - 44.0,
                r.y + r.h - 13.0,
                17.0,
                if unlocked { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                next = Screen::Select(c);
            }
        }
        let lines = [
            "Mouse: click and drag.   Space / Enter: launch or confirm.   H: hint.   R: retry.   V: replay.   Esc: back.",
            "Everything has an on-screen button; the keys are shortcuts.   U: unlock every level.   Each mechanic shows its own controls while you play.",
        ];
        for (i, l) in lines.iter().enumerate() {
            text_c(l, W / 2.0, 640.0 + i as f32 * 26.0, 18.0, gray());
        }
        settings_buttons(inp, &mut self.prefs, W / 2.0 - 142.0, 700.0, 138.0);
        text_c(
            if self.prefs.unlock_all {
                "All levels unlocked"
            } else {
                ""
            },
            W / 2.0,
            758.0,
            20.0,
            good_c(),
        );
        if !self.save_ok {
            text_c("Could not save your progress here (storage is blocked or full). It will be lost when you close the game.", W / 2.0, 784.0, 18.0, bad_c());
        }
        next
    }

    fn select(&mut self, c: Chapter, inp: &Input) -> Screen {
        if is_key_pressed(KeyCode::Escape) {
            return Screen::Menu;
        }
        text(c.name(), 60.0, 90.0, 52.0, WHITE);
        text(c.question(), 62.0, 126.0, 26.0, gray());
        let ids = self.chapter_levels(c);
        let mut next = Screen::Select(c);
        if c == Chapter::Combo {
            let label = if self.combo_page == 0 {
                "Page 2 (Tab)"
            } else {
                "Page 1 (Tab)"
            };
            if ui::button(
                inp,
                Rect::new(1040.0, 60.0, 180.0, 38.0),
                label,
                true,
                chapter_color(c),
            ) || is_key_pressed(KeyCode::Tab)
            {
                self.combo_page = 1 - self.combo_page;
            }
            let page = self.combo_page;
            // Combinations: the levels grouped under family headings in three columns (the first two families on
            // the left, the next two in the middle, the last on the right), so every row stays readable and the Back
            // button fits.
            let (mut ycol, mut last) = ([160.0f32; 3], [usize::MAX; 3]);
            let mut hovered: Option<usize> = None;
            // each column's rows shrink to fit above the Back button (at most 44 px, at least 36 px; the objective line
            // is dropped below 40 px)
            let fam_of = |i: &usize| levels::combo_family(self.levels[*i].id);
            let col_of = levels::combo_column;
            let mut pitch = [44.0f32; 3];
            for (col, p) in pitch.iter_mut().enumerate() {
                let here = |f: usize| col_of(f) == col && levels::combo_page(f) == page;
                let rows = ids.iter().filter(|i| here(fam_of(i))).count() as f32;
                let heads = (0..levels::COMBO_FAMILIES.len())
                    .filter(|&f| here(f) && ids.iter().any(|i| fam_of(i) == f))
                    .count() as f32;
                *p = ((575.0 - 26.0 * heads) / rows.max(1.0)).clamp(36.0, 44.0);
            }
            for (k, i) in ids.iter().enumerate() {
                let fam = levels::combo_family(self.levels[*i].id);
                if levels::combo_page(fam) != page {
                    continue;
                }
                let col = col_of(fam);
                let x = 60.0 + col as f32 * 400.0;
                if last[col] != fam {
                    text(
                        levels::COMBO_FAMILIES[fam],
                        x + 4.0,
                        ycol[col] + 19.0,
                        19.0,
                        chapter_color(c),
                    );
                    ycol[col] += 26.0;
                    last[col] = fam;
                }
                let r = Rect::new(x, ycol[col], 380.0, pitch[col] - 4.0);
                ycol[col] += pitch[col];
                let open = self.level_unlocked(c, k);
                let hot = open && r.contains(inp.mouse);
                draw_rectangle(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if hot {
                        rgb(54, 62, 82)
                    } else {
                        rgb(36, 41, 56)
                    },
                );
                draw_rectangle_lines(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    2.0,
                    if open {
                        chapter_color(c)
                    } else {
                        rgb(70, 74, 86)
                    },
                );
                // the level's id (cmb-N), not its position in the list, so a row matches the docs and the answer key
                text(
                    self.levels[*i].id,
                    r.x + 8.0,
                    r.y + r.h / 2.0 + 6.0,
                    17.0,
                    if open { WHITE } else { gray() },
                );
                if r.contains(inp.mouse) {
                    hovered = Some(k);
                }
                let two_lines = r.h >= 36.0;
                text(
                    &ui::fit_text(self.levels[*i].title, 20.0, r.w - 140.0),
                    r.x + 78.0,
                    if two_lines {
                        r.y + 18.0
                    } else {
                        r.y + r.h / 2.0 + 7.0
                    },
                    20.0,
                    if open { WHITE } else { gray() },
                );
                if two_lines {
                    text(
                        &ui::fit_text(self.levels[*i].objective, 13.0, r.w - 140.0),
                        r.x + 78.0,
                        r.y + 34.0,
                        13.0,
                        gray(),
                    );
                }
                let (cx, cy) = (r.x + r.w - 26.0, r.y + r.h / 2.0);
                if self.done(*i) {
                    draw_circle_lines(cx, cy, 11.0, 2.5, good_c());
                    draw_line(cx - 5.0, cy, cx - 1.0, cy + 4.0, 2.5, good_c());
                    draw_line(cx - 1.0, cy + 4.0, cx + 6.0, cy - 5.0, 2.5, good_c());
                } else if !open {
                    draw_rectangle(cx - 8.0, cy - 1.0, 16.0, 11.0, gray());
                    draw_circle_lines(cx, cy - 3.0, 5.5, 2.5, gray());
                }
                if hot && inp.pressed {
                    next = Screen::Play(Box::new(make_session(*i, self.levels[*i].clone())));
                }
            }
            // the full objective of the hovered row, next to the Back button (the rows cut it to fit)
            let (head, body, col) = match hovered {
                Some(k) => {
                    let l = &self.levels[ids[k]];
                    (
                        format!("{}  {}", l.id, l.title),
                        l.objective.to_string(),
                        if self.level_unlocked(c, k) {
                            gray()
                        } else {
                            rgb(213, 94, 0)
                        },
                    )
                }
                None => (
                    String::new(),
                    "Point at a level to read its full objective.".to_string(),
                    gray(),
                ),
            };
            if !head.is_empty() {
                text(&head, 230.0, 746.0, 17.0, WHITE);
            }
            let y2 = wrap(
                &body,
                230.0,
                if head.is_empty() { 752.0 } else { 766.0 },
                800.0,
                15.0,
                gray(),
            );
            if let Some(why) = hovered.and_then(|k| self.lock_reason(c, k)) {
                wrap(&why, 230.0, y2 + 2.0, 800.0, 15.0, col);
            }
        } else {
            // A chapter with more than 7 levels would use tighter rows so every level and the Back button fit.
            let compact = ids.len() > 7;
            // the rows must end above the Back button (y = 740): 540 px shared between the rows, at most 60 px each
            let (pitch, rh) = if compact {
                let p = (540.0 / ids.len() as f32).min(60.0);
                (p, p - 8.0)
            } else {
                (86.0, 74.0)
            };
            for (k, i) in ids.iter().enumerate() {
                let r = Rect::new(60.0, 160.0 + k as f32 * pitch, 900.0, rh);
                let open = self.level_unlocked(c, k);
                let hot = open && r.contains(inp.mouse);
                draw_rectangle(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if hot {
                        rgb(54, 62, 82)
                    } else {
                        rgb(36, 41, 56)
                    },
                );
                draw_rectangle_lines(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    2.0,
                    if open {
                        chapter_color(c)
                    } else {
                        rgb(70, 74, 86)
                    },
                );
                let (num_y, num_sz, title_y, title_sz, obj_y, obj_sz) = if compact {
                    (
                        r.y + rh * 0.72,
                        30.0,
                        r.y + rh * 0.40,
                        (rh * 0.62).min(24.0),
                        r.y + rh * 0.84,
                        (rh * 0.44).min(17.0),
                    )
                } else {
                    (r.y + 48.0, 40.0, r.y + 32.0, 28.0, r.y + 58.0, 19.0)
                };
                text(
                    &format!("{}", k + 1),
                    r.x + 22.0,
                    num_y,
                    num_sz,
                    if open { WHITE } else { gray() },
                );
                text(
                    self.levels[*i].title,
                    r.x + 80.0,
                    title_y,
                    title_sz,
                    if open { WHITE } else { gray() },
                );
                let room = r.w - 150.0;
                ui::text_fit(
                    self.levels[*i].objective,
                    r.x + 80.0,
                    obj_y,
                    obj_sz,
                    room,
                    gray(),
                );
                if self.done(*i) {
                    let (cx, cy) = (r.x + r.w - 40.0, r.y + r.h / 2.0);
                    draw_circle_lines(cx, cy, 16.0, 3.0, good_c());
                    draw_line(cx - 7.0, cy, cx - 2.0, cy + 6.0, 3.0, good_c());
                    draw_line(cx - 2.0, cy + 6.0, cx + 8.0, cy - 6.0, 3.0, good_c());
                } else if !open {
                    let (cx, cy) = (r.x + r.w - 40.0, r.y + r.h / 2.0);
                    draw_rectangle(cx - 10.0, cy - 2.0, 20.0, 14.0, gray());
                    draw_circle_lines(cx, cy - 4.0, 7.0, 3.0, gray());
                }
                if hot && inp.pressed {
                    next = Screen::Play(Box::new(make_session(*i, self.levels[*i].clone())));
                }
            }
        }
        if ui::button(
            inp,
            Rect::new(60.0, 740.0, 150.0, 38.0),
            "Back (Esc)",
            true,
            rgb(90, 96, 118),
        ) {
            next = Screen::Menu;
        }
        next
    }
}

fn chapter_color(c: Chapter) -> Color {
    match c {
        Chapter::Position => rgb(204, 121, 167),
        Chapter::Predict => rgb(86, 180, 233),
        Chapter::Tempo => rgb(240, 228, 66),
        Chapter::Experiment => rgb(0, 158, 115),
        Chapter::Steer => rgb(213, 94, 0),
        Chapter::Survey => rgb(160, 130, 255),
        Chapter::Shape => rgb(150, 215, 120),
        Chapter::Synchronize => rgb(90, 215, 205),
        Chapter::Combo => rgb(230, 159, 0),
    }
}

// ------------------------------------------------------------------ shared play UI
fn short(l: &Level, o: Outcome) -> String {
    match o {
        Outcome::Reached(i) => match l.regions[i].kind {
            vfield::RegionKind::Exit => format!("exit {}", l.regions[i].label),
            _ => "target".into(),
        },
        Outcome::Hazard(_) => "hazard".into(),
        Outcome::Boundary => "between exits".into(),
        Outcome::Timeout => "timed out".into(),
        Outcome::Stalled => "came to rest".into(),
        Outcome::Invalid => "error".into(),
    }
}

fn panel_header(l: &Level) -> f32 {
    draw_rectangle(1000.0, 80.0, 260.0, 700.0, rgb(26, 30, 42));
    draw_rectangle_lines(1000.0, 80.0, 260.0, 700.0, 2.0, rgb(60, 66, 84));
    let n = l.id.rsplit('-').next().unwrap_or("");
    text(
        &format!("{} {}", l.chapter.name().to_uppercase(), n),
        PX0,
        108.0,
        22.0,
        chapter_color(l.chapter),
    );
    // the question can be longer than the panel is wide: wrap it, and let the caller start below it
    wrap(l.chapter.question(), PX0, 130.0, PW, 18.0, gray()).max(150.0)
}

fn show_msg(st: &St) {
    if st.msg.is_empty() || !st.msg_visible() {
        return;
    }
    let col = match st.good {
        Some(true) => good_c(),
        Some(false) => bad_c(),
        None => WHITE,
    };
    if st.msg_in_field {
        wrap(
            &st.msg,
            r::AX + 10.0,
            r::AY + r::AH - 30.0,
            r::AW - 20.0,
            18.0,
            col,
        );
    } else {
        wrap(&st.msg, PX0, 616.0, PW, 18.0, col);
    }
}

fn do_retry(g: &mut Game, st: &mut St) {
    match g {
        Game::Predict(p) => {
            if p.finished() {
                p.restart();
            }
        }
        Game::Experiment(e) => e.reset(),
        Game::Shape(g) if g.spec.forecast.is_some() => {
            g.new_forecast();
            st.shape_sel = None;
        }
        Game::Steer(g) => {
            let _ = g.retry();
            st.sel = None;
            st.beat_t = 0.0;
            st.replay = None;
        }
        Game::Sync(_) => {
            st.sync_show = false;
            st.sync_playing = false;
        }
        Game::Scout(g) => {
            g.next_attempt();
        }
        Game::Tempo(g) if g.probe.is_some() => {
            g.next_attempt();
        }
        Game::Survey(g) => {
            let _ = g.retry();
            st.tool = Tool::Scout;
            // each attempt is a new hidden source, so its hints start again
            st.hints = 0;
            st.hints_hidden = false;
        }
        _ => {}
    }
    st.anim = None;
    st.msg.clear();
    st.good = None;
    st.banner = false;
}

fn retry_enabled(g: &Game, st: &St) -> bool {
    match g {
        Game::Predict(p) => p.finished(),
        Game::Experiment(e) => !e.runs.is_empty(),
        Game::Steer(g) => {
            !g.history.is_empty() && g.phase != Phase::Advancing && st.replay.is_none()
        }
        Game::Survey(g) => g.finished(),
        // as below: moving on is offered only once a set has been answered, so R cannot throw tests away
        Game::Shape(g) if g.spec.forecast.is_some() => g.answered && !g.won,
        Game::Sync(_) => st.sync_show && !st.sync_playing,
        Game::Scout(g) => g.phase == ScoutPhase::Called,
        // a test-then-report level only moves on after a report (a retry before it would give the tests back)
        Game::Tempo(g) if g.probe.is_some() => {
            g.probe.as_ref().is_some_and(|p| p.judged.is_some()) && !g.won
        }
        _ => st.anim.is_some() || !st.msg.is_empty(),
    }
}

/// The two display settings as buttons (the keys `G` and `K` do the same): the arrow density and high-contrast arrows.
/// They are in the menu and on every play screen so that nothing in the game needs a keyboard.
fn settings_buttons(inp: &Input, prefs: &mut Prefs, x: f32, y: f32, w: f32) {
    let grid = ["off", "1/3", "2/3", "3/3"][prefs.grid.min(3)];
    if ui::button(
        inp,
        Rect::new(x, y, w, 30.0),
        &format!("Arrows: {grid}"),
        true,
        rgb(90, 96, 118),
    ) {
        prefs.grid = (prefs.grid + 1) % 4;
    }
    if ui::button(
        inp,
        Rect::new(x + w + 8.0, y, w, 30.0),
        if prefs.hc {
            "Contrast: on"
        } else {
            "Contrast: off"
        },
        true,
        rgb(90, 96, 118),
    ) {
        prefs.hc = !prefs.hc;
    }
}

fn play_frame(s: &mut Session, inp: &Input, prefs: &mut Prefs) -> Nav {
    let dt = get_frame_time() as f64;
    if is_key_pressed(KeyCode::G) {
        prefs.grid = (prefs.grid + 1) % 4;
    }
    if is_key_pressed(KeyCode::K) {
        prefs.hc = !prefs.hc;
    }
    if is_key_pressed(KeyCode::Escape) {
        return Nav::Menu;
    }
    if let Some(a) = &mut s.st.anim {
        a.time += dt * a.speed;
    }
    match &mut s.game {
        Game::Steer(g) => steer_frame(g, &mut s.st, inp, prefs, dt),
        Game::Survey(g) => survey_frame(g, &mut s.st, inp, prefs),
        Game::Shape(g) => shape_frame(g, &mut s.st, inp, prefs),
        Game::Sync(g) => sync_frame(g, &mut s.st, inp, prefs),
        Game::Scout(g) => scout_frame(g, &mut s.st, inp, prefs, dt),
        Game::Position(g) => pos_frame(g, &mut s.st, inp, prefs),
        Game::Predict(g) => predict_frame(g, &mut s.st, inp, prefs),
        Game::Tempo(g) => tempo_frame(g, &mut s.st, inp, prefs, dt),
        Game::Experiment(g) => exp_frame(g, &mut s.st, inp, prefs, dt),
    }
    let lvl = s.game.level().clone();
    // title bar
    text(lvl.title, 20.0, 40.0, 34.0, WHITE);
    ui::text_fit(lvl.objective, 20.0, 68.0, 21.0, 1240.0, gray());
    // after the frame: `end_area` repaints the header strip to hide spill, so anything drawn before it would vanish
    settings_buttons(inp, prefs, 996.0, 24.0, 128.0);
    show_msg(&s.st);
    // hints
    let nh = lvl.hints.len();
    if s.st.hints > 0 && !s.st.hints_hidden {
        let k = s.st.hints.min(nh);
        let all = hint_texts(&s.game, &lvl);
        let texts: Vec<String> = (0..k)
            .map(|i| format!("Hint {}: {}", i + 1, all[i]))
            .collect();
        let heights: Vec<f32> = texts
            .iter()
            .map(|t| ui::wrap_height(t, 520.0, 18.0) + 10.0)
            .collect();
        let h = 16.0 + heights.iter().sum::<f32>();
        let top = r::AY + r::AH - 8.0 - h;
        draw_rectangle(
            r::AX + 8.0,
            top,
            540.0,
            h,
            Color::new(0.05, 0.06, 0.09, 0.98),
        );
        draw_rectangle_lines(r::AX + 8.0, top, 540.0, h, 2.0, r::c_gate());
        let mut yy = top + 26.0;
        for (t, hh) in texts.iter().zip(&heights) {
            wrap(t, r::AX + 18.0, yy, 520.0, 18.0, WHITE);
            yy += hh;
        }
    }
    // footer buttons
    let acc = rgb(120, 130, 160);
    // Hint (H) reveals the next hint; once all are out it hides and shows the box, which covers part of the playfield.
    let all_shown = s.st.hints >= nh;
    let hint_label = if !all_shown {
        "Hint (H)"
    } else if s.st.hints_hidden {
        "Show (H)"
    } else {
        "Hide (H)"
    };
    let hint_enabled = nh > 0 && (!all_shown || s.st.hints > 0);
    if (ui::button(
        inp,
        Rect::new(PX0, 700.0, 116.0, 34.0),
        hint_label,
        hint_enabled,
        acc,
    ) || is_key_pressed(KeyCode::H))
        && hint_enabled
    {
        if !all_shown {
            s.st.hints += 1;
            s.st.hints_hidden = false;
        } else {
            s.st.hints_hidden = !s.st.hints_hidden;
        }
    }
    let retry_label = if matches!(s.game, Game::Experiment(_)) {
        "Reset (R)"
    } else if matches!(s.game, Game::Scout(_))
        || matches!(&s.game, Game::Tempo(g) if g.probe.is_some())
        || matches!(&s.game, Game::Shape(g) if g.spec.forecast.is_some())
    {
        "Next (R)"
    } else {
        "Retry (R)"
    };
    let can_retry = retry_enabled(&s.game, &s.st);
    if ui::button(
        inp,
        Rect::new(PX0 + 120.0, 700.0, 116.0, 34.0),
        retry_label,
        can_retry,
        acc,
    ) || (is_key_pressed(KeyCode::R) && can_retry)
    {
        do_retry(&mut s.game, &mut s.st);
    }
    let can_replay = match &s.game {
        Game::Steer(g) => {
            g.phase != Phase::Advancing && g.replayable().is_some() && s.st.replay.is_none()
        }
        Game::Survey(_) => true,
        Game::Sync(g) => !g.flights.is_empty() && !s.st.sync_playing,
        _ => s.st.anim.is_some(),
    };
    let replay_running = matches!(s.game, Game::Steer(_)) && s.st.replay.is_some();
    let vkey = replay_key(replay_running, can_replay, is_key_pressed(KeyCode::V));
    if vkey == ReplayKey::Stop {
        s.st.replay = None;
    }
    if ui::button(
        inp,
        Rect::new(PX0, 742.0, 116.0, 34.0),
        "Replay (V)",
        can_replay,
        acc,
    ) || vkey == ReplayKey::Start
    {
        match &s.game {
            Game::Steer(g) => {
                if let Some(run) = g.replayable() {
                    // re-simulate from the recorded actions: a replay must reproduce, not replay stored pixels
                    if let Ok(r) = g.spec.replay(&run.actions()) {
                        s.st.replay = Some(SteerReplay {
                            run: r,
                            beat: 0,
                            t: 0.0,
                            hold: 0.0,
                        });
                    }
                }
            }
            // every trail of this round flies again together
            Game::Survey(g) => s.st.anim = Some(Anim::new(survey_items(g))),
            Game::Sync(g) => sync_start_playback(g, &mut s.st),
            _ => {
                if let Some(a) = &mut s.st.anim {
                    a.time = 0.0;
                }
            }
        }
    }
    let mut action = Nav::None;
    if ui::button(
        inp,
        Rect::new(PX0 + 120.0, 742.0, 116.0, 34.0),
        "Menu (Esc)",
        true,
        acc,
    ) {
        action = Nav::Menu;
    }
    // completion banner
    let complete = s.game.complete();
    if complete && s.st.msg_visible() && s.st.banner {
        let b = Rect::new(r::AX + r::AW / 2.0 - 240.0, r::AY + 12.0, 480.0, 176.0);
        draw_rectangle(b.x, b.y, b.w, b.h, Color::new(0.06, 0.08, 0.12, 0.96));
        draw_rectangle_lines(b.x, b.y, b.w, b.h, 4.0, good_c());
        text_c(
            "Level complete",
            b.x + b.w / 2.0,
            b.y + 36.0,
            40.0,
            good_c(),
        );
        let detail = match &s.game {
            Game::Steer(g) => format!(
                "Gusts used: {} of {}   Attempts: {}",
                g.run().gusts_used(),
                g.spec.budget,
                g.attempts + 1
            ),
            Game::Survey(g) => format!(
                "Attempts: {}   Scouts used last round: {} of {}",
                g.attempts(),
                g.round().paid(),
                g.spec.budget
            ),
            Game::Sync(g) => format!("Launches used: {}", g.flights.len()),
            Game::Scout(g) => format!(
                "Calls in a row: {}   Attempts: {}",
                g.best_streak,
                g.calls.len()
            ),
            Game::Shape(g) if g.spec.forecast.is_some() => {
                format!("Every forecast right, from {} test runs.", g.attempts.len())
            }
            Game::Shape(g) => format!(
                "Launches used: {}   Sources in the winning field: {}",
                g.attempts.len(),
                g.attempts.last().map_or(0, |a| a.sources.len())
            ),
            Game::Position(g) => format!("Launches used: {}", g.attempts.len()),
            Game::Predict(g) => format!(
                "Forecasts correct: {} of {}",
                g.correct_count(),
                g.rounds.len()
            ),
            Game::Tempo(g) => format!("Launches used: {}", g.attempts.len()),
            Game::Experiment(g) => format!("Experiments run: {}", g.runs.len()),
        };
        text_c(&detail, b.x + b.w / 2.0, b.y + 74.0, 22.0, WHITE);
        if ui::button(
            inp,
            Rect::new(b.x + 20.0, b.y + 106.0, 200.0, 50.0),
            "Next (N)",
            true,
            good_c(),
        ) {
            action = Nav::Next;
        }
        if ui::button(
            inp,
            Rect::new(b.x + 260.0, b.y + 106.0, 200.0, 50.0),
            "Keep playing",
            true,
            rgb(120, 130, 160),
        ) {
            s.st.banner = false;
        }
    }
    if complete && is_key_pressed(KeyCode::N) {
        action = Nav::Next;
    }
    action
}

/// What one press of `V` does. It must do exactly one thing: stop a running Steer replay, or start a
/// replay, never both in the same frame (a previous version restarted the replay it had just stopped).
#[derive(Debug, PartialEq, Eq)]
enum ReplayKey {
    None,
    Stop,
    Start,
}
fn replay_key(running: bool, can_start: bool, v_pressed: bool) -> ReplayKey {
    if !v_pressed {
        ReplayKey::None
    } else if running {
        ReplayKey::Stop
    } else if can_start {
        ReplayKey::Start
    } else {
        ReplayKey::None
    }
}

fn space() -> bool {
    is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter)
}

fn draw_anim(st: &St) {
    if let Some(a) = &st.anim {
        for (t, c) in &a.items {
            let pts = t.upto(a.time);
            r::draw_path(&pts, *c, 3.5);
            if a.time < t.duration() {
                r::draw_probe(t.pos_at(a.time), *c);
            } else {
                r::draw_marker_end(t.end(), *c, "");
            }
        }
    }
}

// ------------------------------------------------------------------ POSITION
fn pos_frame(g: &mut PositionGame, st: &mut St, inp: &Input, prefs: &Prefs) {
    let lvl = g.level.clone();
    let slots = g.slots();
    let multi = slots.len() > 1;
    let flying = st.flying();
    let ft = match (&st.anim, flying) {
        (Some(a), true) => g.phase + a.time.min(a.dur()),
        _ => g.phase,
    };
    r::begin_area();
    r::draw_field(
        &lvl.field.with_intensity(g.intensity),
        ft,
        prefs.grid,
        prefs.hc,
    );
    for s in &slots {
        r::draw_zone(&s.zone);
    }
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    let keep = if st.anim.is_some() {
        g.attempts.len().saturating_sub(1)
    } else {
        g.attempts.len()
    };
    for a in g.attempts[..keep].iter().rev().take(3) {
        for t in &a.trajs {
            r::draw_path(&t.points, alpha(r::c_probe(), 0.22), 2.0);
        }
    }
    draw_anim(st);
    for (i, p) in g.placed.iter().enumerate() {
        if let Some(p) = p {
            r::draw_start(*p);
            if st.anim.is_none() {
                r::draw_probe(*p, if multi { r::run_color(i) } else { r::c_probe() });
            }
            if multi {
                let sp = r::w2s(*p);
                text(&format!("{}", i + 1), sp.x - 24.0, sp.y + 6.0, 22.0, WHITE);
            }
        }
    }
    r::end_area();

    // input
    if !flying && inp.pressed && r::in_area(inp.mouse) {
        if let Some(i) = g.place_at(r::s2w(inp.mouse)) {
            st.active_slot = i;
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
    }
    if multi && is_key_pressed(KeyCode::Tab) {
        st.active_slot = (st.active_slot + 1) % slots.len();
    }
    if !flying {
        let sp = if is_key_down(KeyCode::LeftShift) {
            0.25
        } else {
            1.2
        } * get_frame_time() as f64;
        let mut d = V2::ZERO;
        if is_key_down(KeyCode::Left) {
            d.x -= sp;
        }
        if is_key_down(KeyCode::Right) {
            d.x += sp;
        }
        if is_key_down(KeyCode::Up) {
            d.y += sp;
        }
        if is_key_down(KeyCode::Down) {
            d.y -= sp;
        }
        if d != V2::ZERO {
            g.nudge(st.active_slot.min(slots.len() - 1), d);
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
    }

    // panel
    let mut y = panel_header(&lvl);
    y = wrap("Click inside a shaded zone to place the probe, or use the arrow keys (Shift for fine steps).", PX0, y + 8.0, PW, 17.0, gray());
    if multi {
        y = wrap(
            &format!(
                "Probe {} selected (Tab switches). Every probe must reach its own target.",
                st.active_slot + 1
            ),
            PX0,
            y + 4.0,
            PW,
            17.0,
            WHITE,
        );
    }
    if let Some((lo, hi)) = g.intensity_range() {
        y += 8.0;
        text(
            &format!("Shared intensity: {:.2}", g.intensity),
            PX0,
            y + 14.0,
            19.0,
            WHITE,
        );
        let mut v = g.intensity;
        if ui::slider(
            inp,
            Rect::new(PX0, y + 24.0, PW, 16.0),
            &mut v,
            lo,
            hi,
            r::c_zone(),
        ) {
            g.set_intensity(v);
            st.anim = None;
        }
        if is_key_pressed(KeyCode::Minus) {
            g.set_intensity(g.intensity - 0.1);
        }
        if is_key_pressed(KeyCode::Equal) {
            g.set_intensity(g.intensity + 0.1);
        }
        y += 52.0;
    }
    if let Some(per) = g.period() {
        y = wrap(
            &format!(
                "Launch phase {:.1} s. Click the timeline below, or press , and .",
                g.phase
            ),
            PX0,
            y + 8.0,
            PW,
            17.0,
            WHITE,
        );
        if !flying {
            if is_key_pressed(KeyCode::Comma) {
                g.set_phase(g.phase - 0.25);
            }
            if is_key_pressed(KeyCode::Period) {
                g.set_phase(g.phase + 0.25);
            }
        }
        let marks: Vec<(f64, bool)> = g.attempts.iter().map(|a| (a.phase, a.success)).collect();
        let cur = if flying { ft } else { g.phase };
        if let Some(p) = ui::timeline(
            inp,
            Rect::new(r::AX, 752.0, r::AW, 28.0),
            per,
            cur,
            &marks,
            "Launch phase (triangle = reached, cross = missed)",
        ) {
            if !flying {
                g.set_phase(p);
                st.anim = None;
            }
        }
    }
    y += 10.0;
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 44.0),
        "Launch (Space)",
        g.ready() && !flying,
        chapter_color(Chapter::Position),
    );
    text(
        &format!("Launches: {}", g.attempts.len()),
        PX0,
        y + 66.0,
        18.0,
        gray(),
    );
    if (go || space()) && g.ready() && !flying {
        if let Some(a) = g.launch().cloned() {
            let items = a
                .trajs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    (
                        t.clone(),
                        if multi { r::run_color(i) } else { r::c_probe() },
                    )
                })
                .collect();
            st.anim = Some(Anim::new(items));
            st.good = Some(a.success);
            st.msg = if a.success {
                "Success! Every probe reached its target.".into()
            } else {
                let mut parts = vec![];
                for (i, t) in a.trajs.iter().enumerate() {
                    let goal = slots[i].goal;
                    let txt = if a.slot_ok[i] {
                        "reached its target".to_string()
                    } else if t.outcome == Outcome::Reached(goal) {
                        "reached the target but skipped the gate".to_string()
                    } else {
                        short(&lvl, t.outcome)
                    };
                    parts.push(if multi {
                        format!("Probe {}: {}.", i + 1, txt)
                    } else {
                        format!("Result: {}.", txt)
                    });
                }
                parts.join(" ")
            };
        }
    }
}

// ------------------------------------------------------------------ PREDICT
fn predict_frame(g: &mut PredictGame, st: &mut St, inp: &Input, prefs: &Prefs) {
    let lvl = g.level.clone();
    let round = g.round().clone();
    let exits = lvl.exits();
    r::begin_area();
    r::draw_field(&lvl.field, 0.0, prefs.grid, prefs.hc);
    for (i, reg) in lvl.regions.iter().enumerate() {
        r::draw_region(reg, g.selected == Some(i));
    }
    if !g.revealed {
        if let Reveal::Partial(secs) = g.reveal_mode() {
            let pts = round.traj.upto(secs);
            r::draw_path(&pts, alpha(r::c_probe(), 0.6), 3.0);
            r::draw_marker_end(*pts.last().unwrap(), r::c_probe(), "clue ends here");
        }
    }
    if let Some(sel) = g.selected {
        let c = r::w2s(lvl.regions[sel].center);
        let from = r::w2s(round.start);
        let edge = c + (from - c).normalize_or_zero() * (lvl.regions[sel].radius as f32 * r::PX);
        r::dashed_line(from, edge, r::c_predict(), 2.5);
        text(
            "your forecast",
            (c.x - 40.0).clamp(r::AX + 4.0, r::AX + r::AW - 110.0),
            (c.y + lvl.regions[sel].radius as f32 * r::PX + 18.0).min(r::AY + r::AH - 6.0),
            18.0,
            r::c_predict(),
        );
    }
    draw_anim(st);
    r::draw_start(round.start);
    if st.anim.is_none() {
        r::draw_probe(round.start, r::c_probe());
    }
    r::end_area();

    // input: select
    if !g.revealed {
        for e in &exits {
            let lab = lvl.regions[*e].label;
            let key = match lab {
                'A' => KeyCode::A,
                'B' => KeyCode::B,
                'C' => KeyCode::C,
                'D' => KeyCode::D,
                _ => KeyCode::Unknown,
            };
            if (inp.pressed && r::hit_region(inp, &lvl.regions[*e])) || is_key_pressed(key) {
                g.select(*e);
            }
        }
    }
    // panel
    let mut y = panel_header(&lvl);
    y = wrap(&format!("Round {} of {}. Where will the probe leave? Commit a forecast before the path is shown.", g.idx + 1, g.rounds.len()), PX0, y + 8.0, PW, 17.0, WHITE);
    y += 6.0;
    for i in 0..g.rounds.len() {
        let (x, yy) = (PX0 + i as f32 * 36.0, y);
        draw_rectangle_lines(x, yy, 28.0, 28.0, 2.0, gray());
        if let Some(rr) = g.results.get(i) {
            if rr.correct {
                draw_rectangle(x, yy, 28.0, 28.0, alpha(good_c(), 0.3));
                draw_line(x + 6.0, yy + 15.0, x + 12.0, yy + 21.0, 3.0, good_c());
                draw_line(x + 12.0, yy + 21.0, x + 23.0, yy + 7.0, 3.0, good_c());
            } else {
                draw_rectangle(x, yy, 28.0, 28.0, alpha(bad_c(), 0.3));
                draw_line(x + 7.0, yy + 7.0, x + 21.0, yy + 21.0, 3.0, bad_c());
                draw_line(x + 21.0, yy + 7.0, x + 7.0, yy + 21.0, 3.0, bad_c());
            }
        }
    }
    y += 44.0;
    text(
        &format!("Need {} correct.", g.pass_mark()),
        PX0,
        y,
        18.0,
        gray(),
    );
    y += 20.0;
    text("Your forecast:", PX0, y + 14.0, 18.0, WHITE);
    y += 22.0;
    for (k, e) in exits.iter().enumerate() {
        let sel = g.selected == Some(*e);
        let rect = Rect::new(PX0 + k as f32 * 60.0, y, 54.0, 40.0);
        if ui::button(
            inp,
            rect,
            &lvl.regions[*e].label.to_string(),
            !g.revealed,
            if sel {
                r::c_predict()
            } else {
                rgb(120, 130, 160)
            },
        ) {
            g.select(*e);
        }
        if sel {
            draw_rectangle_lines(
                rect.x - 3.0,
                rect.y - 3.0,
                rect.w + 6.0,
                rect.h + 6.0,
                3.0,
                r::c_predict(),
            );
        }
    }
    y += 54.0;
    let can_commit = g.selected.is_some() && !g.revealed;
    let commit = ui::button(
        inp,
        Rect::new(PX0, y, PW, 44.0),
        "Commit forecast (Space)",
        can_commit,
        chapter_color(Chapter::Predict),
    );
    y += 54.0;
    if can_commit && (commit || space()) {
        if let Some(res) = g.commit() {
            st.anim = Some(Anim::new(vec![(round.traj.clone(), r::c_probe())]));
            let actual = lvl.regions[round.answer].label;
            let chosen = lvl.regions[res.chosen].label;
            st.good = Some(res.correct);
            let mut m = if res.correct {
                format!("Correct! It left through exit {}.", actual)
            } else {
                format!(
                    "Not quite. You said {}; it left through exit {}.",
                    chosen, actual
                )
            };
            if g.finished() {
                m += &format!(" Score {} of {}.", g.correct_count(), g.rounds.len());
                if !g.passed() {
                    m += " Retry for fresh questions.";
                }
            }
            st.msg = m;
        }
    }
    if g.revealed && !st.flying() && !g.finished() {
        let next = ui::button(
            inp,
            Rect::new(PX0, y, PW, 44.0),
            "Next round (Space)",
            true,
            chapter_color(Chapter::Predict),
        );
        if next || space() {
            g.next_round();
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
    } else if g.finished() && !g.passed() && !st.flying() && space() {
        st.anim = None;
        st.msg.clear();
        st.good = None;
        st.banner = false;
        g.restart();
    }
}

// ------------------------------------------------------------------ TEMPO
fn tempo_frame(g: &mut TempoGame, st: &mut St, inp: &Input, prefs: &Prefs, dt: f64) {
    if g.probe.is_some() {
        return tempo_probe_frame(g, st, inp, dt);
    }
    let lvl = g.level.clone();
    let (start, period) = match &lvl.rules {
        Rules::Tempo { start, period, .. } => (*start, *period),
        _ => unreachable!(),
    };
    let flying = st.flying();
    if !flying {
        g.tick(dt);
    }
    let ft = match (&st.anim, flying) {
        (Some(a), true) => a.items[0].0.t0 + a.time.min(a.dur()),
        _ => g.clock,
    };
    r::begin_area();
    r::draw_field(&lvl.field, ft, prefs.grid, prefs.hc);
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    draw_anim(st);
    r::draw_start(start);
    if st.anim.is_none() {
        r::draw_probe(start, r::c_probe());
    }
    r::end_area();

    let marks: Vec<(f64, bool)> = g.attempts.iter().map(|a| (a.phase, a.success)).collect();
    if let Some(p) = ui::timeline(
        inp,
        Rect::new(r::AX, 752.0, r::AW, 28.0),
        period,
        ft,
        &marks,
        &format!(
            "Field phase {:.1} s of {:.0} s  (triangle = reached, cross = missed)",
            ft.rem_euclid(period),
            period
        ),
    ) {
        if !flying {
            g.set_phase(p);
            st.anim = None;
        }
    }
    if !flying {
        if is_key_pressed(KeyCode::Left) {
            g.set_phase(g.clock - 0.25);
        }
        if is_key_pressed(KeyCode::Right) {
            g.set_phase(g.clock + 0.25);
        }
    }
    let mut y = panel_header(&lvl);
    y = wrap("The field changes with time. Watch it, scrub the timeline, then launch at the moment you choose.", PX0, y + 8.0, PW, 17.0, gray());
    y += 6.0;
    if let Some(levels) = g.dial_levels().cloned() {
        // the dial (levels with one only): chosen before the launch
        let dial_accent = chapter_color(Chapter::Combo);
        text("Dial", PX0, y + 16.0, 18.0, WHITE);
        let per_row = 7usize;
        let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for i in 0..levels.len() {
            let rr = Rect::new(
                PX0 + (i % per_row) as f32 * (bw + 6.0),
                y + 22.0 + (i / per_row) as f32 * 32.0,
                bw,
                26.0,
            );
            let sel = g.dial == i;
            let hot = !flying && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(dial_accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { dial_accent } else { rgb(70, 74, 86) },
            );
            text(
                &(i + 1).to_string(),
                rr.x + 12.0,
                rr.y + 19.0,
                17.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                g.set_dial(i);
            }
        }
        y += 22.0 + levels.len().div_ceil(per_row) as f32 * 32.0;
        y = wrap(
            &format!(
                "Dial {} of {}: scales the tunable part of the field.",
                g.dial + 1,
                levels.len()
            ),
            PX0,
            y + 10.0,
            PW,
            15.0,
            gray(),
        );
        y += 4.0;
    }
    text(
        &format!("Field clock: {:.1} s", g.clock),
        PX0,
        y + 14.0,
        20.0,
        WHITE,
    );
    y += 28.0;
    if ui::button(
        inp,
        Rect::new(PX0, y, PW, 36.0),
        if g.playing {
            "Pause field (P)"
        } else {
            "Play field (P)"
        },
        !flying,
        rgb(120, 130, 160),
    ) || (is_key_pressed(KeyCode::P) && !flying)
    {
        g.playing = !g.playing;
    }
    y += 46.0;
    text("Left/Right: step the clock", PX0, y + 10.0, 16.0, gray());
    y += 24.0;
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 44.0),
        "Launch now (Space)",
        !flying,
        chapter_color(Chapter::Tempo),
    );
    y += 56.0;
    if (go || space()) && !flying {
        let a = g.launch().clone();
        st.anim = Some(Anim::new(vec![(a.traj.clone(), r::c_probe())]));
        st.good = Some(a.success);
        st.msg = if a.success {
            "Success! The timing worked.".to_string()
        } else if a.traj.outcome == Outcome::Reached(0) {
            "The probe reached the target but skipped the gate.".to_string()
        } else {
            format!(
                "Missed: {}. Scrub the timeline and compare how the field looks.",
                short(&lvl, a.traj.outcome)
            )
        };
    }
    text(
        &format!("Launches: {}", g.attempts.len()),
        PX0,
        y + 8.0,
        18.0,
        gray(),
    );
    // the result message is drawn at a fixed height below this list, and a dial row takes room above it
    let rows = if g.dial_levels().is_some() { 2 } else { 4 };
    for (i, a) in g.attempts.iter().rev().take(rows).enumerate() {
        let yy = y + 30.0 + i as f32 * 20.0;
        let c = if a.success { good_c() } else { bad_c() };
        text(
            &format!(
                "{:>5.1} s  {}",
                a.traj.t0,
                if a.success { "reached" } else { "missed" }
            ),
            PX0,
            yy,
            17.0,
            c,
        );
    }
}

/// A Tempo level with test launches (Experiment + Tempo): the field is hidden; the player tests launch phases, then reports
/// the interval of phases that reach the goal.
fn tempo_probe_frame(g: &mut TempoGame, st: &mut St, inp: &Input, _dt: f64) {
    let lvl = g.level.clone();
    let (start, period) = match &lvl.rules {
        Rules::Tempo { start, period, .. } => (*start, *period),
        _ => unreachable!(),
    };
    let rules = g.probe_rules().cloned().unwrap();
    let flying = st.flying();
    let accent = chapter_color(Chapter::Combo);
    if st.probe_from == 0.0 && st.probe_to == 0.0 {
        st.probe_from = period * 0.25;
        st.probe_to = period * 0.5;
    }
    r::begin_area();
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    draw_anim(st);
    r::draw_start(start);
    if st.anim.is_none() {
        r::draw_probe(start, r::c_probe());
    }
    r::end_area();

    let (results, tests_left, judged, streak) = {
        let p = g.probe.as_ref().unwrap();
        (p.results.clone(), p.tests_left, p.judged, p.streak)
    };
    // the timeline: the test phase is the cursor, the results are marks, the interval to report is a band above it
    let tl = Rect::new(r::AX, 752.0, r::AW, 28.0);
    let band_x = |ph: f64| tl.x + tl.w * (ph.rem_euclid(period) / period) as f32;
    let (a, b) = (
        st.probe_from.rem_euclid(period),
        st.probe_to.rem_euclid(period),
    );
    let band = Color::new(0.35, 0.55, 0.95, 0.45);
    if a <= b {
        draw_rectangle(band_x(a), tl.y - 14.0, band_x(b) - band_x(a), 10.0, band);
    } else {
        draw_rectangle(band_x(a), tl.y - 14.0, tl.x + tl.w - band_x(a), 10.0, band);
        draw_rectangle(tl.x, tl.y - 14.0, band_x(b) - tl.x, 10.0, band);
    }
    if let Some((wa, wb)) = g.true_window().filter(|_| judged.is_some()) {
        // after the report the true interval is shown, in green under the band
        let (wa, wb) = (wa.rem_euclid(period), wb.rem_euclid(period));
        let col = Color::new(0.0, 0.62, 0.45, 0.8);
        if wa <= wb {
            draw_rectangle(band_x(wa), tl.y - 4.0, band_x(wb) - band_x(wa), 4.0, col);
        } else {
            draw_rectangle(band_x(wa), tl.y - 4.0, tl.x + tl.w - band_x(wa), 4.0, col);
            draw_rectangle(tl.x, tl.y - 4.0, band_x(wb) - tl.x, 4.0, col);
        }
    }
    if let Some(p) = ui::timeline(
        inp,
        tl,
        period,
        st.probe_test,
        &results,
        &format!(
            "Test phase {:.1} s of {:.0} s  (triangle = reached, cross = missed; blue band = your report)",
            st.probe_test, period
        ),
    ) {
        if !flying {
            st.probe_test = p;
        }
    }

    let mut y = panel_header(&lvl);
    y = wrap(
        "The field is hidden, and it starts at a different point of its cycle each attempt. Test launch phases to find the stretch of the cycle that reaches the target, then report it.",
        PX0,
        y + 8.0,
        PW,
        17.0,
        gray(),
    );
    y += 6.0;
    text(
        &format!("Tests left: {} of {}", tests_left, rules.tests),
        PX0,
        y + 14.0,
        20.0,
        WHITE,
    );
    y += 28.0;
    let can_test = tests_left > 0 && judged.is_none() && !flying;
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 40.0),
        &format!("Test launch at {:.1} s (Space)", st.probe_test),
        can_test,
        accent,
    );
    y += 48.0;
    if (go || space()) && can_test {
        if let Some(hit) = g.test(st.probe_test) {
            let a = g.attempts.last().unwrap().clone();
            st.anim = Some(Anim::new(vec![(a.traj.clone(), r::c_probe())]));
            st.msg = if hit {
                format!("{:.1} s: the probe reached the target.", st.probe_test)
            } else {
                format!("{:.1} s: missed.", st.probe_test)
            };
        }
    }
    for (i, (ph, hit)) in results.iter().rev().take(5).enumerate() {
        let c = if *hit { good_c() } else { bad_c() };
        text(
            &format!("{:>5.1} s  {}", ph, if *hit { "reached" } else { "missed" }),
            PX0,
            y + 12.0 + i as f32 * 19.0,
            17.0,
            c,
        );
    }
    y += 12.0 + results.len().min(5) as f32 * 19.0 + 10.0;

    // the report: two edges, each moved in steps of a quarter second
    text("Report the interval", PX0, y + 14.0, 18.0, WHITE);
    y += 24.0;
    let half = (PW - 6.0) / 2.0;
    for (k, label) in ["from", "to"].iter().enumerate() {
        let val = if k == 0 {
            &mut st.probe_from
        } else {
            &mut st.probe_to
        };
        let x0 = PX0 + k as f32 * (half + 6.0);
        text(
            &format!("{} {:.2} s", label, val.rem_euclid(period)),
            x0,
            y + 14.0,
            17.0,
            WHITE,
        );
        let bw = (half - 6.0) / 2.0;
        let enabled = judged.is_none() && !flying;
        if ui::button(
            inp,
            Rect::new(x0, y + 22.0, bw, 30.0),
            "-0.25",
            enabled,
            accent,
        ) {
            *val = (*val - 0.25).rem_euclid(period);
        }
        if ui::button(
            inp,
            Rect::new(x0 + bw + 6.0, y + 22.0, bw, 30.0),
            "+0.25",
            enabled,
            accent,
        ) {
            *val = (*val + 0.25).rem_euclid(period);
        }
    }
    y += 62.0;
    let can_report = judged.is_none() && !flying;
    let report = ui::button(
        inp,
        Rect::new(PX0, y, PW, 38.0),
        "Report this interval (Enter)",
        can_report,
        accent,
    );
    y += 46.0;
    if (report || (can_report && is_key_pressed(KeyCode::Enter))) && can_report {
        if let Some(right) = g.conclude(st.probe_from, st.probe_to) {
            st.good = Some(right);
        }
    }
    text(
        &format!("Right reports in a row: {} of {}", streak, rules.streak),
        PX0,
        y + 14.0,
        17.0,
        gray(),
    );
    y += 26.0;
    if let Some(right) = judged {
        let (wa, wb) = g.true_window().unwrap();
        let msg = if right {
            format!("Right: the interval runs from {:.1} s to {:.1} s.", wa, wb)
        } else {
            format!(
                "Not within {} s on both edges. The interval ran from {:.1} s to {:.1} s.",
                rules.tol, wa, wb
            )
        };
        y = wrap(
            &msg,
            PX0,
            y + 6.0,
            PW,
            17.0,
            if right { good_c() } else { bad_c() },
        );
        y += 8.0;
        if !g.won {
            text(
                "Press Next (R) for another attempt.",
                PX0,
                y + 14.0,
                16.0,
                gray(),
            );
        }
    } else if !st.msg.is_empty() && !flying {
        wrap(&st.msg, PX0, y + 6.0, PW, 16.0, gray());
    }
}

// ------------------------------------------------------------------ EXPERIMENT
fn exp_frame(g: &mut ExperimentGame, st: &mut St, inp: &Input, prefs: &Prefs, dt: f64) {
    let lvl = g.level.clone();
    let (lo, hi) = g.range();
    let start = match &lvl.rules {
        Rules::Experiment { start, .. } => *start,
        _ => unreachable!(),
    };
    // a clocked level (`cmb-46`): the dial is the launch time, and the field pulses with it
    let clock = g.clock();
    let value = |v: f64| {
        if clock.is_some() {
            format!("t={v:.2}")
        } else {
            format!("I={v:.2}")
        }
    };
    r::begin_area();
    let (shown_field, shown_time) = if clock.is_some() {
        let flown = st
            .anim
            .as_ref()
            .filter(|_| st.flying())
            .map_or(0.0, |a| a.time);
        // while a test flies, the arrows follow that test's clock, wherever the dial has been moved since
        let from = g
            .runs
            .last()
            .filter(|_| st.flying())
            .map_or(st.exp_i, |r| r.intensity);
        (lvl.field.clone(), from + flown)
    } else {
        (lvl.field.with_intensity(st.exp_i), 0.0)
    };
    r::draw_field(&shown_field, shown_time, prefs.grid, prefs.hc);
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    let last = g.runs.len().saturating_sub(1);
    for (i, run) in g.runs.iter().enumerate() {
        if !run.visible {
            continue;
        }
        let col = r::run_color(i);
        let animating = i == last && st.flying();
        if animating {
            let a = st.anim.as_ref().unwrap();
            r::draw_path(&run.traj.upto(a.time), col, 3.5);
            r::draw_probe(run.traj.pos_at(a.time), col);
        } else {
            r::draw_path(&run.traj.points, col, 2.5);
            if clock.is_some() {
                // the exits are small and close: the run's number goes left of its end, clear of their letters, and the
                // launch time is in the list beside the field
                r::draw_marker_end(run.traj.end(), col, "");
                let s = r::w2s(run.traj.end());
                text(
                    &format!("#{}", i + 1),
                    s.x - 30.0 - 24.0 * i as f32,
                    s.y - 7.0,
                    18.0,
                    col,
                );
            } else {
                r::draw_marker_end(
                    run.traj.end(),
                    col,
                    &format!("#{} {}", i + 1, value(run.intensity)),
                );
            }
        }
    }
    r::draw_start(start);
    if g.runs.is_empty() {
        r::draw_probe(start, r::c_probe());
    }
    r::end_area();

    let flying = st.flying();
    let sp = (hi - lo) * 0.25 * dt;
    if is_key_down(KeyCode::Left) && g.clock().is_none() {
        st.exp_i = (st.exp_i - sp).max(lo);
    }
    if is_key_down(KeyCode::Right) && g.clock().is_none() {
        st.exp_i = (st.exp_i + sp).min(hi);
    }
    let mut y = panel_header(&lvl);
    y = wrap(&g.question(), PX0, y + 8.0, PW, 17.0, WHITE) + 4.0;
    text(
        &if clock.is_some() {
            format!("Launch time {:.2} s", st.exp_i)
        } else {
            format!("Intensity {:.2}", st.exp_i)
        },
        PX0,
        y + 14.0,
        19.0,
        WHITE,
    );
    y += 22.0;
    ui::slider(
        inp,
        Rect::new(PX0, y, PW, 18.0),
        &mut st.exp_i,
        lo,
        hi,
        chapter_color(Chapter::Experiment),
    );
    if clock.is_some() {
        // the dial only stops where a test can be flown; a key press moves at least one stop
        let step = vfield::level::CLOCK_STEP;
        if is_key_pressed(KeyCode::Left) {
            st.exp_i -= step / 2.0 + 1e-6;
        }
        if is_key_pressed(KeyCode::Right) {
            st.exp_i += step / 2.0 + 1e-6;
        }
        st.exp_i = ((st.exp_i / step).round() * step).clamp(lo, hi);
    }
    let forecast = g.budget().is_some();
    st.msg_in_field = forecast;
    if let vfield::level::Challenge::Forecast { guard, .. } = g.challenge() {
        // the intensities that cannot be tested: marked on the slider, with the number of test runs left
        // on a clocked level the zone wraps round the period, and reaches the last refused stop
        let (half, turns): (f64, Vec<f64>) = match clock {
            Some(p) => (guard - vfield::level::CLOCK_STEP, vec![-p, 0.0, p]),
            None => (*guard, vec![0.0]),
        };
        for tv in g.targets() {
            for turn in &turns {
                let (a, b) = (tv + turn - half, tv + turn + half);
                if b < lo || a > hi {
                    continue;
                }
                let x0 = PX0 + PW * ((a.max(lo) - lo) / (hi - lo)) as f32;
                let x1 = PX0 + PW * ((b.min(hi) - lo) / (hi - lo)) as f32;
                draw_rectangle(x0, y + 22.0, (x1 - x0).max(3.0), 5.0, r::c_hazard());
            }
        }
        text(
            &format!(
                "{} used: {} of {}. Red = refused",
                if clock.is_some() { "Launches" } else { "Runs" },
                g.runs.len(),
                g.budget().unwrap_or(0)
            ),
            PX0,
            y + 42.0,
            14.0,
            r::c_hazard(),
        );
    }
    let lim = g.rig_limit();
    if lim < hi {
        let x = PX0 + PW * ((lim - lo) / (hi - lo)) as f32;
        draw_rectangle(x, y + 22.0, PX0 + PW - x, 5.0, r::c_hazard());
        text(
            &format!("rig stops at {:.1}", lim),
            x - 90.0,
            y + 40.0,
            14.0,
            r::c_hazard(),
        );
    }
    y += if forecast { 54.0 } else { 40.0 };
    let run = ui::button(
        inp,
        Rect::new(PX0, y, 116.0, 34.0),
        if clock.is_some() {
            "Launch (Space)"
        } else {
            "Run (Space)"
        },
        !flying,
        chapter_color(Chapter::Experiment),
    );
    if (run || space()) && !flying {
        match g.run(st.exp_i) {
            Ok(i) => {
                let t = g.runs[i].traj.clone();
                st.msg = format!(
                    "Run {}: {} -> {}.",
                    i + 1,
                    value(g.runs[i].intensity),
                    short(&lvl, t.outcome)
                );
                st.good = None;
                st.anim = Some(Anim::new(vec![(t, r::run_color(i))]));
            }
            Err(e) => {
                st.msg = e;
                st.good = Some(false);
            }
        }
    }
    if ui::button(
        inp,
        Rect::new(PX0 + 120.0, y, 116.0, 34.0),
        if forecast {
            "New forecast"
        } else {
            "Reset runs"
        },
        forecast || !g.runs.is_empty(),
        rgb(120, 130, 160),
    ) {
        st.anim = None;
        st.msg.clear();
        st.good = None;
        g.reset();
    }
    y += 44.0;
    text("Runs (click to show or hide)", PX0, y + 8.0, 15.0, gray());
    y += 14.0;
    let shown = g.runs.len().min(4);
    let first = g.runs.len() - shown;
    for k in 0..shown {
        let i = first + k;
        let rr = Rect::new(PX0, y + k as f32 * 21.0, PW, 20.0);
        let col = r::run_color(i);
        if g.runs[i].visible {
            draw_circle(PX0 + 8.0, rr.y + 10.0, 6.0, col);
        } else {
            draw_circle_lines(PX0 + 8.0, rr.y + 10.0, 6.0, 2.0, col);
        }
        text(
            &format!(
                "#{}  {}  {}",
                i + 1,
                value(g.runs[i].intensity),
                short(&lvl, g.runs[i].traj.outcome)
            ),
            PX0 + 22.0,
            rr.y + 15.0,
            16.0,
            if g.runs[i].visible { WHITE } else { gray() },
        );
        if inp.pressed && rr.contains(inp.mouse) {
            g.toggle_visible(i);
        }
    }
    y += 4.0 * 21.0 + 6.0;
    if !forecast {
        text("Evidence needed", PX0, y + 8.0, 15.0, gray());
        y += 12.0;
        for (k, (label, ok)) in g.evidence().iter().enumerate() {
            let yy = y + k as f32 * 17.0;
            draw_rectangle_lines(
                PX0,
                yy,
                11.0,
                11.0,
                2.0,
                if *ok { good_c() } else { gray() },
            );
            if *ok {
                draw_line(PX0 + 2.0, yy + 6.0, PX0 + 5.0, yy + 9.0, 2.0, good_c());
                draw_line(PX0 + 5.0, yy + 9.0, PX0 + 10.0, yy + 1.0, 2.0, good_c());
            }
            text(
                label,
                PX0 + 17.0,
                yy + 11.0,
                15.0,
                if *ok { good_c() } else { gray() },
            );
        }
        y += g.evidence().len() as f32 * 17.0 + 8.0;
    }
    text("Your conclusion", PX0, y + 8.0, 15.0, gray());
    y += 14.0;
    let can = g.can_conclude();
    let choices = g.choices();
    let mut submit: Option<Conclusion> = None;
    if forecast {
        let targets = g.targets();
        if st.exp_forecast.len() != targets.len() || st.exp_forecast_attempt != g.attempt {
            st.exp_forecast = vec![None; targets.len()];
            st.exp_forecast_attempt = g.attempt;
        }
        let n = choices.len();
        let exits = lvl.exits();
        let label_w = 46.0;
        let bw = (PW - label_w - 3.0 * (n as f32 - 1.0)) / n as f32;
        for (t, tv) in targets.iter().enumerate() {
            let shown = if clock.is_some() {
                format!("{tv:.2}")
            } else {
                format!("{tv:.1}")
            };
            text(&shown, PX0, y + 19.0, 16.0, WHITE);
            for (k, exit_idx) in exits.iter().enumerate().take(n) {
                let rect = Rect::new(PX0 + label_w + k as f32 * (bw + 3.0), y + 2.0, bw, 24.0);
                let sel = st.exp_forecast[t] == Some(k);
                let label = if k + 1 == n {
                    "none".to_string()
                } else {
                    lvl.regions[*exit_idx].label.to_string()
                };
                if ui::button(
                    inp,
                    rect,
                    &label,
                    can,
                    if sel { good_c() } else { rgb(120, 130, 160) },
                ) {
                    st.exp_forecast[t] = Some(k);
                }
                if sel {
                    draw_rectangle_lines(
                        rect.x - 2.0,
                        rect.y - 2.0,
                        rect.w + 4.0,
                        rect.h + 4.0,
                        3.0,
                        good_c(),
                    );
                }
            }
            y += 32.0;
        }
        y += 4.0;
        if ui::button(
            inp,
            Rect::new(PX0, y, PW, 30.0),
            "Submit forecast",
            can && st.exp_forecast.iter().all(|c| c.is_some()),
            good_c(),
        ) {
            submit = Some(Conclusion::Choices(
                st.exp_forecast.iter().map(|c| c.unwrap()).collect(),
            ));
        }
    } else if !choices.is_empty() {
        let short_label =
            |s: &str| -> String { s.split([':', '/']).next().unwrap_or(s).trim().to_string() };
        for (k, c) in choices.iter().enumerate() {
            let rect = Rect::new(
                PX0 + (k % 2) as f32 * 120.0,
                y + (k / 2) as f32 * 30.0,
                116.0,
                26.0,
            );
            let sel = st.exp_choice == Some(k);
            if ui::button(
                inp,
                rect,
                &short_label(c),
                can,
                if sel { good_c() } else { rgb(120, 130, 160) },
            ) {
                st.exp_choice = Some(k);
            }
            if sel {
                draw_rectangle_lines(
                    rect.x - 2.0,
                    rect.y - 2.0,
                    rect.w + 4.0,
                    rect.h + 4.0,
                    3.0,
                    good_c(),
                );
            }
        }
        let k = choices.len();
        let rect = Rect::new(
            PX0 + (k % 2) as f32 * 120.0,
            y + (k / 2) as f32 * 30.0,
            116.0,
            26.0,
        );
        if ui::button(
            inp,
            rect,
            "Submit",
            can && st.exp_choice.is_some(),
            good_c(),
        ) {
            submit = Some(Conclusion::Choice(st.exp_choice.unwrap()));
        }
    } else {
        let n = g.estimate_count();
        for k in 0..n {
            text(
                &format!("Estimate {}: {:.2}", k + 1, st.exp_est[k]),
                PX0,
                y + 10.0,
                15.0,
                WHITE,
            );
            ui::slider(
                inp,
                Rect::new(PX0, y + 14.0, PW, 12.0),
                &mut st.exp_est[k],
                lo,
                hi,
                good_c(),
            );
            y += 34.0;
        }
        if ui::button(
            inp,
            Rect::new(PX0, y, PW, 30.0),
            "Report finding",
            can,
            good_c(),
        ) {
            submit = Some(Conclusion::Estimates(st.exp_est[..n].to_vec()));
        }
    }
    // the result of a run reads under the field: in the panel it ran over "Report finding"
    st.msg_in_field = true;
    if let Some(c) = submit {
        let v = g.conclude(c);
        st.msg = v.message;
        st.good = Some(v.correct);
    }
}

// ------------------------------------------------------------------ STEER
const BEAT_ANIM_SECS: f64 = 0.9;
const FIELD_ARROW: f64 = 0.5; // world units drawn per unit of speed

fn c_field() -> Color {
    r::c_predict()
}
fn c_gust() -> Color {
    r::c_gate()
}

/// Compass layout: grid cell -> (key, direction index in an 8-way set, label). `None` = wait.
const COMPASS: [(KeyCode, Option<usize>, &str); 9] = [
    (KeyCode::Q, Some(3), "Q NW"),
    (KeyCode::W, Some(2), "W N"),
    (KeyCode::E, Some(1), "E NE"),
    (KeyCode::A, Some(4), "A W"),
    (KeyCode::S, None, "S Wait"),
    (KeyCode::D, Some(0), "D E"),
    (KeyCode::Z, Some(5), "Z SW"),
    (KeyCode::X, Some(6), "X S"),
    (KeyCode::C, Some(7), "C SE"),
];

/// Map an 8-way index to the level's own direction index (`GustDirs::Four` only has E, N, W, S).
fn dir_for(dirs: GustDirs, eight: usize) -> Option<usize> {
    match dirs {
        GustDirs::Eight => Some(eight),
        GustDirs::Four => eight.is_multiple_of(2).then_some(eight / 2),
    }
}

fn end_message(e: End, g: &SteerGame) -> String {
    match e {
        End::Success => format!(
            "Reached the target on beat {} using {} gust(s).",
            g.beat(),
            g.run().gusts_used()
        ),
        End::Failed(FailReason::Boundary) => "The probe left the field.".into(),
        End::Failed(FailReason::BeatsExhausted) => {
            "Out of beats before reaching the target.".into()
        }
        End::Failed(FailReason::Invalid) => "Numerical error: the run was stopped.".into(),
        End::Failed(FailReason::Hazard) => "The probe hit a hazard.".into(),
        End::Failed(FailReason::MissedGate) => "Reached the target but skipped the gate.".into(),
        End::Failed(FailReason::WrongRegion) => "The probe ended in the wrong region.".into(),
        End::Failed(FailReason::MissedRendezvous) => {
            "Reached the target, but not within the band of the drone's arrival.".into()
        }
    }
}

fn draw_run_path(
    run: &SteerRun,
    col: Color,
    th: f32,
    gust_col: Color,
    upto_beat: Option<(usize, usize)>,
) {
    // upto_beat = (beat index in progress, number of its points to show); earlier beats are drawn fully
    for (i, b) in run.beats.iter().enumerate() {
        let pts: Vec<V2> = match upto_beat {
            Some((cur, _)) if i > cur => break,
            Some((cur, n)) if i == cur => b.points[..n.min(b.points.len())].to_vec(),
            _ => b.points.clone(),
        };
        let mut line = vec![b.from];
        line.extend(pts);
        r::draw_path(&line, col, th);
        // beat boundary tick, and a gust marker at the start of every beat that used one
        let bend = r::w2s(b.to());
        if upto_beat.is_none_or(|(cur, _)| i < cur) {
            draw_circle_lines(bend.x, bend.y, 4.0, 1.5, col);
        }
        if let Action::Gust(_) = b.action {
            let dirn = b.gust;
            r::draw_gust_marker(b.from, dirn, gust_col);
            let p = r::w2s(b.from);
            text(&format!("{}", i + 1), p.x + 6.0, p.y - 10.0, 16.0, gust_col);
        }
    }
}

/// Experiment + Survey: the dial for the next scout (buttons or Left/Right) and what each scout felt. Returns the next y.
fn scout_dial_panel(g: &mut ScoutGame, inp: &Input, mut y: f32, scouting: bool) -> f32 {
    let dials = g.spec.rules.dials.clone();
    let can = scouting && g.scouts_left() > 0;
    text("Dial for the next scout", PX0, y + 14.0, 18.0, WHITE);
    y += 24.0;
    let n = dials.len();
    let bw = (PW - 4.0 * (n as f32 - 1.0)) / n as f32;
    for (i, v) in dials.iter().enumerate() {
        let rect = Rect::new(PX0 + i as f32 * (bw + 4.0), y, bw, 30.0);
        let colour = if g.dial == i {
            good_c()
        } else {
            rgb(120, 130, 160)
        };
        if ui::button(inp, rect, &format!("{v}"), can, colour) {
            g.set_dial(i);
        }
    }
    if can && is_key_pressed(KeyCode::Left) && g.dial > 0 {
        g.set_dial(g.dial - 1);
    }
    if can && is_key_pressed(KeyCode::Right) {
        g.set_dial(g.dial + 1);
    }
    y += 36.0;
    for (i, s) in g.scouts.iter().enumerate() {
        let felt = if s.pushes.is_empty() {
            "felt nothing"
        } else {
            "felt a push"
        };
        text(
            &format!("#{} dial {}: {felt}", i + 1, dials[s.dial]),
            PX0,
            y + 14.0,
            15.0,
            r::run_color(i),
        );
        y += 19.0;
    }
    y + 8.0
}

fn scout_frame(g: &mut ScoutGame, st: &mut St, inp: &Input, prefs: &Prefs, dt: f64) {
    let accent = chapter_color(Chapter::Combo);
    let lvl = g.level().clone();
    let spec = g.spec.clone();
    let scouting = g.phase == ScoutPhase::Scouting;
    // Scout + Tempo: the background pulses, so show it evolving and let the player scrub the clock
    const PULSE_PERIOD: f64 = 12.0;
    // a sequence that chooses a launch phase pulses too (`cmb-39`)
    let timed = match &spec.rules.act {
        ScoutAct::Phase { .. } | ScoutAct::Intercept { .. } => true,
        ScoutAct::Seq(v) => v.iter().any(|a| matches!(a, ScoutAct::Phase { .. })),
        _ => false,
    };
    if timed && !st.scout_paused {
        st.scout_clock = (st.scout_clock + dt).rem_euclid(PULSE_PERIOD);
    }
    let field_t = if timed { st.scout_clock } else { 0.0 };
    r::begin_area();
    // the visible background only: the hidden source is not drawn
    // with a dial, the arrows show the setting the next scout will fly in; after the call, the probe's own (0)
    let dialled = !spec.rules.dials.is_empty();
    // an `ExitAt` asks about a setting of its own: once the scouts are spent, and after the call, show that one
    let asked = spec.asked(g.entry());
    let shown = if dialled && scouting && g.scouts_left() > 0 {
        spec.scout_field(g.dial)
    } else if let Some(v) = asked {
        lvl.field.with_intensity(v)
    } else {
        lvl.field.clone()
    };
    // a gust plan beside a dial (`cmb-40`): the arrows follow the chosen setting, so the player sees what it does to the
    // charted flow before committing (the hidden source is still not drawn)
    let shown = match &spec.rules.act {
        ScoutAct::Seq(v) if v.iter().any(|a| matches!(a, ScoutAct::Plan { .. })) => v
            .iter()
            .enumerate()
            .find_map(|(i, a)| match a {
                ScoutAct::Dial { levels, .. } => g.sel.get(i).copied().flatten().map(|c| levels[c]),
                _ => None,
            })
            .map_or(shown.clone(), |f| shown.with_intensity(f)),
        _ => shown,
    };
    r::draw_field(&shown, field_t, prefs.grid, prefs.hc);
    if dialled {
        // the marked places; after the call, the one that held the source is filled
        let held = g
            .last_call()
            .filter(|_| g.phase == ScoutPhase::Called)
            .map(|c| c.entry);
        for (i, &(_, p)) in spec.rules.pool.iter().enumerate() {
            let c = r::w2s(p);
            if held == Some(i) {
                draw_circle(c.x, c.y, 13.0, alpha(r::c_hazard(), 0.7));
            }
            draw_circle_lines(c.x, c.y, 14.0, 2.5, rgb(240, 150, 90));
            draw_line(c.x - 5.0, c.y, c.x + 5.0, c.y, 2.0, WHITE);
            draw_line(c.x, c.y - 5.0, c.x, c.y + 5.0, 2.0, WHITE);
        }
    }
    // the strip scouts may start in
    if spec.rules.scouts > 0 {
        let (a, b) = (r::w2s(spec.rules.zone.min), r::w2s(spec.rules.zone.max));
        let (x, y, w, h) = (
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        );
        draw_rectangle(x, y, w, h, alpha(accent, 0.12));
        draw_rectangle_lines(x, y, w, h, 2.0, alpha(accent, 0.6));
    }
    for reg in &lvl.regions {
        r::draw_region(reg, false);
        // the exit letters, so the call buttons can be matched to the gates
        let c = r::w2s(reg.center);
        text(&reg.label.to_string(), c.x + 20.0, c.y - 20.0, 26.0, WHITE);
    }
    // each scout's trail and the push it felt (a short arrow per sample, along the push)
    for (i, s) in g.scouts.iter().enumerate() {
        let colour = if dialled { r::run_color(i) } else { accent };
        r::draw_path(&s.trail, alpha(colour, 0.85), 2.5);
        if spec.is_two_probe() {
            draw_time_ticks(
                &s.trail,
                spec.level.sim_config().dt,
                spec.rules.scout_time,
                alpha(colour, 0.95),
            );
        }
        let o = r::w2s(s.start);
        draw_circle(o.x, o.y, 5.0, colour);
        if let Some(&end) = s.trail.last().filter(|_| dialled) {
            let e = r::w2s(end);
            draw_circle(e.x, e.y, 4.0, colour);
            text(&format!("#{}", i + 1), e.x + 6.0, e.y + 5.0, 16.0, colour);
        }
        for (p, f) in &s.pushes {
            let len = (0.25 + 0.25 * f.len()).min(0.9);
            let q = *p
                + V2 {
                    x: f.x / f.len() * len,
                    y: f.y / f.len() * len,
                };
            r::draw_arrow(r::w2s(*p), r::w2s(q), rgb(240, 200, 90), 2.5, false);
        }
    }
    let mut hover_note = String::new();
    if scouting && g.scouts_left() > 0 && r::in_area(inp.mouse) {
        let aim = r::s2w(inp.mouse);
        let sp = r::w2s(aim);
        if spec.legal_scout(aim) {
            draw_circle_lines(sp.x, sp.y, 9.0, 2.0, alpha(accent, 0.9));
        } else {
            draw_line(
                sp.x - 8.0,
                sp.y - 8.0,
                sp.x + 8.0,
                sp.y + 8.0,
                2.5,
                alpha(r::c_hazard(), 0.9),
            );
            draw_line(
                sp.x - 8.0,
                sp.y + 8.0,
                sp.x + 8.0,
                sp.y - 8.0,
                2.5,
                alpha(r::c_hazard(), 0.9),
            );
            hover_note = "Scouts start in the shaded strip.".to_string();
        }
    }
    // the act's options on the field: release slots and the places a source could be put (one set per component)
    let comps = spec.components();
    let called = g
        .last_call()
        .filter(|_| g.phase == ScoutPhase::Called)
        .map(|c| spec.decode(c.chosen));
    let mut any_release = false;
    for (ci, (act, _)) in comps.iter().enumerate() {
        let chosen_i = |i: usize| -> bool {
            match &called {
                Some(d) => d[ci] == i,
                None => g.sel.get(ci).copied().flatten() == Some(i),
            }
        };
        match act {
            // drawn once, with the first component
            ScoutAct::Meet { .. } if ci == 1 => {}
            ScoutAct::Meet { sites, .. } if !sites.is_empty() => {
                for (i, &(kind, p)) in sites.iter().enumerate() {
                    let chosen = chosen_i(i);
                    let c = r::w2s(p);
                    let col = if chosen { WHITE } else { accent };
                    draw_circle_lines(c.x, c.y, 11.0, if chosen { 3.0 } else { 1.5 }, col);
                    text(&(i + 1).to_string(), c.x - 4.0, c.y - 16.0, 16.0, col);
                    text(
                        match kind {
                            SourceKind::Repeller => "+",
                            SourceKind::Attractor => "-",
                            SourceKind::SwirlCw => "cw",
                            SourceKind::SwirlCcw => "ccw",
                        },
                        c.x - 5.0,
                        c.y + 5.0,
                        14.0,
                        col,
                    );
                }
            }
            ScoutAct::Release { starts, .. } | ScoutAct::Meet { starts, .. } => {
                any_release = true;
                for (i, &p) in starts.iter().enumerate() {
                    let chosen = chosen_i(i);
                    let c = r::w2s(p);
                    draw_poly(c.x, c.y, 4, 9.0, 0.0, rgb(14, 16, 22));
                    draw_poly_lines(
                        c.x,
                        c.y,
                        4,
                        9.0,
                        0.0,
                        if chosen { 3.0 } else { 1.5 },
                        if chosen { WHITE } else { gray() },
                    );
                    text(
                        &(i + 1).to_string(),
                        c.x - 22.0,
                        c.y + 6.0,
                        16.0,
                        if chosen { WHITE } else { gray() },
                    );
                }
            }
            ScoutAct::Cancel { sites, .. } => {
                for (i, &(kind, p)) in sites.iter().enumerate() {
                    let chosen = chosen_i(i);
                    let c = r::w2s(p);
                    let col = if kind == SourceKind::Repeller {
                        rgb(240, 150, 90)
                    } else {
                        rgb(110, 170, 240)
                    };
                    draw_circle_lines(
                        c.x,
                        c.y,
                        if chosen { 11.0 } else { 8.0 },
                        if chosen { 3.0 } else { 1.5 },
                        col,
                    );
                    // a repeller gets a plus, an attractor a minus
                    draw_line(c.x - 4.0, c.y, c.x + 4.0, c.y, 1.5, col);
                    if kind == SourceKind::Repeller {
                        draw_line(c.x, c.y - 4.0, c.x, c.y + 4.0, 1.5, col);
                    }
                    // the sites of one kind sit at the same places as the other kind's: stack the numbers
                    let dy = if kind == SourceKind::Repeller {
                        -14.0
                    } else {
                        22.0
                    };
                    text(&(i + 1).to_string(), c.x - 4.0, c.y + dy, 15.0, col);
                }
            }
            ScoutAct::Intercept { pads, .. } if ci == 0 => {
                // the launch pads: a lettered ring each (pad A feeds exit A, and so on)
                for (i, &p) in pads.iter().enumerate() {
                    let chosen = chosen_i(i);
                    let c = r::w2s(p);
                    draw_circle(c.x, c.y, 12.0, rgb(14, 16, 22));
                    draw_circle_lines(
                        c.x,
                        c.y,
                        12.0,
                        if chosen { 3.5 } else { 1.8 },
                        if chosen { WHITE } else { accent },
                    );
                    text(
                        &((b'A' + i as u8) as char).to_string(),
                        c.x - 5.0,
                        c.y + 5.0,
                        16.0,
                        if chosen { WHITE } else { accent },
                    );
                }
            }
            _ => {}
        }
    }
    if !any_release && !matches!(spec.rules.act, ScoutAct::Intercept { .. }) {
        r::draw_start(spec.rules.start);
    }
    if let ScoutAct::Delay { a_start, .. } | ScoutAct::Meet { a_start, .. } = &spec.rules.act {
        // probe A: a round marker at its start
        let a = r::w2s(*a_start);
        draw_circle_lines(a.x, a.y, 9.0, 2.5, rgb(110, 170, 240));
        text("A", a.x - 4.0, a.y - 13.0, 16.0, rgb(110, 170, 240));
    }
    if let ScoutAct::Intercept { starts, reveal, .. } = &spec.rules.act {
        // the drone: where it leaves from and the first seconds of its path, ticked each second
        let blue = rgb(110, 170, 240);
        let stub = spec.stub(g.entry());
        r::draw_path(&stub, alpha(blue, 0.95), 3.0);
        draw_time_ticks(&stub, spec.level.sim_config().dt, *reveal, blue);
        let o = r::w2s(starts[g.entry()]);
        draw_circle_lines(o.x, o.y, 9.0, 2.5, blue);
        text("drone", o.x - 16.0, o.y - 14.0, 15.0, blue);
    }
    // after the call: the main probe's true flight
    if g.phase == ScoutPhase::Called {
        let ok = g.last_call().is_some_and(|c| c.correct);
        if let Some(c) = g.last_call() {
            if let Some(pa) = spec.partner_for(c.entry, c.chosen) {
                r::draw_path(&pa, rgb(110, 170, 240), 3.0);
                if let Some(e) = pa.last() {
                    r::draw_probe(*e, rgb(110, 170, 240));
                }
            }
        }
        r::draw_path(&g.last_path, if ok { good_c() } else { r::c_hazard() }, 3.5);
        if let Some(e) = g.last_path.last() {
            r::draw_probe(*e, if ok { good_c() } else { r::c_hazard() });
        }
    }
    r::end_area();
    if timed {
        // `part`: which choice group of a sequence is the launch phase (None: the phase is the whole act)
        let (phases, part): (Vec<f64>, Option<usize>) = match &spec.rules.act {
            ScoutAct::Phase { phases, .. } => (phases.clone(), None),
            ScoutAct::Seq(v) => v
                .iter()
                .enumerate()
                .find_map(|(i, a)| match a {
                    ScoutAct::Phase { phases, .. } => Some((phases.clone(), Some(i))),
                    _ => None,
                })
                .unwrap_or_default(),
            _ => (vec![], None),
        };
        // in a sequence an option is one choice per group: keep the phase of it
        let phase_of = |o: usize| part.map_or(o, |i| g.spec.decode(o)[i]);
        let n = phases.len().max(1);
        st.scout_pick = st.scout_pick.min(n - 1);
        // after the call: the phases that worked (green) and the one chosen if it missed (cross)
        let mut marks: Vec<(f64, bool)> = vec![];
        if let Some(c) = g.last_call() {
            if g.phase == ScoutPhase::Called {
                for w in g.spec.winners(c.entry) {
                    if let Some(&p) = phases.get(phase_of(w)) {
                        marks.push((p, true));
                    }
                }
                if !c.correct {
                    if let Some(&p) = phases.get(phase_of(c.chosen)) {
                        marks.push((p, false));
                    }
                }
            }
        }
        let tl = Rect::new(r::AX, 748.0, r::AW, 26.0);
        // in a sequence the launch phase is picked with its buttons, not on the timeline
        let picks_here = scouting && part.is_none() && !phases.is_empty();
        let label = if picks_here {
            format!(
                "Click the timeline to pick the launch time: {:.1} s selected.  (background shown at {:.1} s; P pauses)",
                phases.get(st.scout_pick).copied().unwrap_or(0.0),
                st.scout_clock
            )
        } else {
            format!(
                "Background at {:.1} s. Drag to scrub, P pauses.",
                st.scout_clock
            )
        };
        if let Some(p) = ui::timeline(inp, tl, PULSE_PERIOD, st.scout_clock, &marks, &label) {
            st.scout_paused = true;
            if picks_here {
                // snap to the nearest launch phase (cyclic distance)
                let near = phases
                    .iter()
                    .enumerate()
                    .min_by(|x, y| {
                        let d = |v: f64| {
                            let d = (v - p).abs();
                            d.min(PULSE_PERIOD - d)
                        };
                        d(*x.1).partial_cmp(&d(*y.1)).unwrap()
                    })
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                st.scout_pick = near;
                st.scout_clock = phases[near];
            } else {
                st.scout_clock = p;
            }
        }
        // the launch phases on the timeline: a dot for each, a ring on the selected one
        if scouting {
            for (i, &ph) in phases.iter().enumerate() {
                let x = tl.x + tl.w * (ph / PULSE_PERIOD) as f32;
                if i == st.scout_pick {
                    draw_circle(x, tl.y + 13.0, 8.0, WHITE);
                    draw_circle(x, tl.y + 13.0, 5.0, accent);
                } else {
                    draw_circle(x, tl.y + 13.0, 3.0, alpha(accent, 0.9));
                }
            }
        }
        if is_key_pressed(KeyCode::P) {
            st.scout_paused = !st.scout_paused;
        }
        let note = if matches!(spec.rules.act, ScoutAct::Intercept { .. }) {
            "Drag the timeline to read the arrows at any time. Blue: the drone, its first 2 s ticked each second. Rings A-D: pads."
        } else {
            "Strip: click to launch a scout. Yellow arrows: push from the hidden source. Diamond: probe start. Dots on the timeline: launch times."
        };
        ui::text_fit(note, r::AX, 794.0, 15.0, r::AW, gray());
    } else {
        let legend = scout_legend(&spec);
        ui::text_fit(&legend, r::AX, r::AY + r::AH + 24.0, 16.0, r::AW, gray());
    }
    let cap = match &spec.rules.act {
        ScoutAct::Exit | ScoutAct::ExitAt { .. } => "The diamond is the main probe. Its path is shown only after you call.",
        ScoutAct::Release { .. } => "The numbered diamonds are the places the main probe can be released from. Its path is shown only after you choose.",
        ScoutAct::Cancel { .. } => "Orange plus: a repeller you could add. Blue minus: an attractor. The probe flies from the diamond after your choice.",
        ScoutAct::Plan { .. } => "The diamond is where the main probe starts. Each plan is a fixed set of gusts; the flight is shown after you choose.",
        ScoutAct::Phase { .. } => "The diamond is where the main probe starts. You choose when it is released, in the rhythm of the field; the flight is shown after you choose.",
        ScoutAct::Dial { .. } => "The diamond is where the main probe starts. You choose the dial of the background; the hidden source ignores it. The flight is shown after you choose.",
        ScoutAct::Meet { sites, .. } if !sites.is_empty() => "Numbered rings: where to add a source. Circle: probe A. Pick a spot and a delay, then commit.",
        ScoutAct::Meet { .. } => "Numbered diamonds: B's starts. Circle: probe A. Pick a start and a delay, then commit.",
        ScoutAct::Delay { .. } => "Diamond: probe B. Round marker: probe A. Both fly in the same field. Choose how long B waits after A (minus: B goes first); both flights then show.",
        ScoutAct::Intercept { .. } => "Blue: the drone and its first 2 s. Rings A-D: pads; pad A to D launches your probe into gate A to D. Choose a pad and a launch delay, then commit.",
        ScoutAct::Seq(_) => "Make a choice in every group, then commit them together. Any numbered markers on the field are options; the flight is shown after you commit.",
    };
    let cap = if asked.is_some() {
        "Rings: where the hidden source may be. Arrows: the next scout's setting; once the scouts are spent, the asked one."
    } else if dialled {
        "Rings: where the hidden repeller may be. The arrows show the dial for the next scout; the probe (diamond) flies at 0."
    } else {
        cap
    };
    if !timed {
        wrap(cap, r::AX, r::AY + r::AH + 44.0, r::AW, 15.0, gray());
    }

    // input: a click in the strip launches a scout
    if scouting && inp.pressed && r::in_area(inp.mouse) {
        let _ = g.place_scout(r::s2w(inp.mouse));
    }

    // ---- panel
    let mut y = panel_header(&lvl);
    let instruction = match &spec.rules.act {
        ScoutAct::Exit | ScoutAct::ExitAt { .. } => "Scout the hidden source, then call which exit the probe will leave through.",
        ScoutAct::Release { .. } => "Scout the hidden source, then choose where to release the probe so that it reaches the target.",
        ScoutAct::Cancel { .. } => "Scout the hidden source, then choose a source to add that brings the probe to the target.",
        ScoutAct::Plan { .. } => "Scout the hidden source, then choose the gust plan that brings the probe to the target.",
        ScoutAct::Phase { .. } => "Scout the hidden source, then choose the launch phase that brings the probe to the target.",
        ScoutAct::Dial { .. } => "Scout the hidden source, then choose the dial setting that brings the probe to the target.",
        ScoutAct::Meet { sites, .. } if !sites.is_empty() => "Scout the hidden source, add one source, and choose B's delay so both probes arrive together.",
        ScoutAct::Meet { .. } => "Scout the hidden source, then choose B's start and delay so both probes arrive together.",
        ScoutAct::Delay { .. } => "Scout the hidden source, then choose the release delay of probe B so that both probes reach the target at the same moment.",
        ScoutAct::Intercept { .. } => "A drone leaves at 0 s and you see its first 2 s. Forecast the gate it reaches by choosing a pad, then choose when to launch so that your probe and the drone enter the same gate together.",
        ScoutAct::Seq(_) => "Scout the hidden source, then make a choice in every group below and commit: all of them together must bring the probe to the target.",
    };
    let asking = asked
        .map(|v| format!("Call the exit the probe takes at dial {v}. No scout can fly at {v}."));
    let instruction = if let Some(a) = &asking {
        a.as_str()
    } else if dialled {
        "Set the dial, scout the marked places, then call the probe's exit (dial 0)."
    } else {
        instruction
    };
    y = wrap(instruction, PX0, y + 8.0, PW, 17.0, gray());
    y += 12.0;
    if spec.rules.scouts > 0 {
        text("Scouts", PX0, y + 14.0, 18.0, WHITE);
    }
    for i in 0..spec.rules.scouts {
        let (cx, cy) = (PX0 + 80.0 + i as f32 * 26.0, y + 8.0);
        if i < g.scouts.len() {
            draw_circle(cx, cy, 9.0, accent);
        } else {
            draw_circle_lines(cx, cy, 9.0, 2.0, gray());
        }
    }
    if spec.rules.scouts > 0 {
        y += 30.0;
    }
    text(
        &format!("Attempt {}", g.attempt + 1),
        PX0,
        y + 14.0,
        18.0,
        WHITE,
    );
    y += 28.0;
    text("In a row", PX0, y + 14.0, 18.0, WHITE);
    for i in 0..spec.rules.streak {
        let (cx, cy) = (PX0 + 90.0 + i as f32 * 26.0, y + 8.0);
        if i < g.streak {
            draw_circle(cx, cy, 9.0, good_c());
        } else {
            draw_circle_lines(cx, cy, 9.0, 2.0, gray());
        }
    }
    y += 34.0;
    if dialled {
        y = scout_dial_panel(g, inp, y, scouting);
    }
    let in_seq = matches!(
        spec.rules.act,
        ScoutAct::Seq(_) | ScoutAct::Intercept { .. } | ScoutAct::Meet { .. }
    );
    let keys = [
        KeyCode::Key1,
        KeyCode::Key2,
        KeyCode::Key3,
        KeyCode::Key4,
        KeyCode::Key5,
        KeyCode::Key6,
        KeyCode::Key7,
        KeyCode::Key8,
        KeyCode::Key9,
    ];
    for (ci, (act, nopt)) in comps.iter().enumerate() {
        let heading = match act {
            ScoutAct::Exit | ScoutAct::ExitAt { .. } => "Call the exit",
            ScoutAct::Release { .. } => "Release from",
            ScoutAct::Cancel { .. } => "Add a source",
            ScoutAct::Plan { .. } => "Steer with",
            ScoutAct::Phase { .. } => "Launch phase",
            ScoutAct::Dial { .. } => "Dial setting",
            ScoutAct::Delay { .. } => "Release B after A by",
            ScoutAct::Meet { sites, .. } => {
                if ci == 0 && !sites.is_empty() {
                    "Add a source at"
                } else if ci == 0 {
                    "B starts from"
                } else {
                    "Release B after A by"
                }
            }
            ScoutAct::Intercept { .. } => {
                if ci == 0 {
                    "Pad: forecast the gate"
                } else {
                    "Launch after (s)"
                }
            }
            ScoutAct::Seq(_) => "",
        };
        text(heading, PX0, y + 14.0, 18.0, WHITE);
        y += 24.0;
        if let (ScoutAct::Phase { phases, .. }, false) = (act, in_seq) {
            // pick the release time on the timeline under the field (or with the arrows), then launch
            let n = phases.len();
            let pick = st.scout_pick.min(n - 1);
            y = wrap(
                "Click the timeline under the field to pick the release time, or use the arrows.",
                PX0,
                y,
                PW,
                15.0,
                gray(),
            );
            text(
                &format!("Selected: {:.1} s", phases[pick]),
                PX0,
                y + 28.0,
                26.0,
                WHITE,
            );
            y += 40.0;
            let half = (PW - 6.0) / 2.0;
            let earlier = ui::button(
                inp,
                Rect::new(PX0, y, half, 34.0),
                "< earlier (Left)",
                scouting,
                accent,
            );
            let later = ui::button(
                inp,
                Rect::new(PX0 + half + 6.0, y, half, 34.0),
                "later > (Right)",
                scouting,
                accent,
            );
            y += 44.0;
            let mut np = pick;
            if scouting {
                if earlier || is_key_pressed(KeyCode::Left) {
                    np = (pick + n - 1) % n;
                }
                if later || is_key_pressed(KeyCode::Right) {
                    np = (pick + 1) % n;
                }
            }
            if np != pick {
                st.scout_pick = np;
                st.scout_clock = phases[np];
                st.scout_paused = true;
            }
            let go = ui::button(
                inp,
                Rect::new(PX0, y, PW, 44.0),
                &format!(
                    "Launch at {:.1} s (Enter)",
                    phases[st.scout_pick.min(n - 1)]
                ),
                scouting,
                accent,
            );
            if scouting && (go || is_key_pressed(KeyCode::Enter)) {
                g.select(ci, st.scout_pick.min(n - 1));
                let _ = g.commit();
            }
            y += 54.0;
            continue;
        }
        // A sequence with a launch phase (`cmb-39`) has many buttons: pack them, so that Commit stays on screen.
        let packed = in_seq && timed;
        // a gust plan and a dial together (`cmb-40`) go in one row each, again to keep Commit on screen
        let trimmed = matches!(&spec.rules.act, ScoutAct::Seq(v)
            if v.iter().any(|a| matches!(a, ScoutAct::Plan { .. }))
                && v.iter().any(|a| matches!(a, ScoutAct::Dial { .. } | ScoutAct::Release { .. })));
        let per_row = match act {
            _ if trimmed => 4,
            ScoutAct::Intercept { .. } => {
                if ci == 0 {
                    4
                } else {
                    7
                }
            }
            // a start and a delay (`cmb-38`) share the panel with "Commit all", so their buttons sit in one row each
            ScoutAct::Meet { .. } => *nopt,
            ScoutAct::Phase { .. } if packed => 6,
            ScoutAct::Plan { .. } if packed => 5,
            _ if in_seq && (5..=6).contains(nopt) => *nopt,
            _ if in_seq && *nopt > 6 => 5,
            _ if *nopt <= 4 => 2,
            _ => 4,
        };
        let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for i in 0..*nopt {
            let rr = Rect::new(
                PX0 + (i % per_row) as f32 * (bw + 6.0),
                y + (i / per_row) as f32 * 40.0,
                bw,
                34.0,
            );
            let label = match act {
                // seconds on the button, so no legend is needed below the group
                ScoutAct::Phase { phases, .. } if packed => format!("{}s", phases[i]),
                ScoutAct::Exit | ScoutAct::ExitAt { .. } => {
                    format!("{} ({})", spec.option_label(i), i + 1)
                }
                ScoutAct::Cancel { sites, .. } => match sites.get(i) {
                    Some((k, _)) => format!(
                        "{} {}",
                        i + 1,
                        if *k == SourceKind::Repeller { "+" } else { "-" }
                    ),
                    None => "none".to_string(),
                },
                ScoutAct::Plan { plans, .. } if i >= plans.len() => "none".to_string(),
                ScoutAct::Delay { offsets, .. } => format!("{:+.1}", offsets[i]),
                ScoutAct::Meet { offsets, .. } if ci == 1 => format!("{:+.1}", offsets[i]),
                ScoutAct::Intercept { delays, .. } => {
                    if ci == 0 {
                        ((b'A' + i as u8) as char).to_string()
                    } else {
                        format!("{}", delays[i])
                    }
                }
                _ => format!("{}", i + 1),
            };
            let picked = in_seq && g.sel.get(ci).copied().flatten() == Some(i);
            let clicked = ui::button(
                inp,
                rr,
                &label,
                scouting,
                if picked { WHITE } else { accent },
            );
            let key = if in_seq { None } else { keys.get(i).copied() };
            if (clicked || (scouting && key.is_some_and(is_key_pressed))) && scouting {
                g.select(ci, i);
                if let (ScoutAct::Phase { phases, .. }, true) = (act, in_seq) {
                    // show the background at the chosen launch time
                    st.scout_clock = phases[i];
                    st.scout_paused = true;
                }
                if !in_seq {
                    let _ = g.commit();
                }
            }
            if picked {
                draw_rectangle_lines(rr.x - 2.0, rr.y - 2.0, rr.w + 4.0, rr.h + 4.0, 3.0, WHITE);
            }
        }
        y += (*nopt).div_ceil(per_row) as f32 * 40.0 + 6.0;
        // what each option does, as text
        let detail: Vec<String> = match act {
            ScoutAct::Plan { plans, dirs, .. } => plans
                .iter()
                .enumerate()
                .map(|(i, plan)| {
                    let gusts: Vec<String> = plan
                        .iter()
                        .enumerate()
                        .filter_map(|(b, a)| {
                            a.map(|d| format!("{} at beat {}", dirs.name(d), b + 1))
                        })
                        .collect();
                    format!(
                        "{}: {}",
                        i + 1,
                        if gusts.is_empty() {
                            "no gust".to_string()
                        } else {
                            gusts.join(", ")
                        }
                    )
                })
                .collect(),
            ScoutAct::Phase { phases, .. } if !packed => vec![phases
                .iter()
                .enumerate()
                .map(|(i, p)| format!("{}: {} s", i + 1, p))
                .collect::<Vec<_>>()
                .join(",  ")],
            ScoutAct::Delay { offsets, .. } => vec![
                "Seconds B is released after A (minus: B goes first). 0 is the default."
                    .to_string(),
                offsets
                    .iter()
                    .map(|o| format!("{:+.1}", o))
                    .collect::<Vec<_>>()
                    .join(",  "),
            ],
            ScoutAct::Meet { .. } => {
                if ci == 0 {
                    vec![]
                } else {
                    vec!["Seconds; minus: B goes first.".to_string()]
                }
            }
            ScoutAct::Intercept { .. } => {
                if ci == 0 {
                    vec![
                        "Pad A to D launches your probe into gate A to D, whatever the delay."
                            .to_string(),
                    ]
                } else {
                    vec![]
                }
            }
            ScoutAct::Dial { levels, .. } => vec![levels
                .iter()
                .enumerate()
                .map(|(i, p)| format!("{}: x{}", i + 1, p))
                .collect::<Vec<_>>()
                .join(",  ")],
            _ => vec![],
        };
        // after the commit a packed panel needs the room for the result
        let detail = if (packed || trimmed) && !scouting {
            vec![]
        } else {
            detail
        };
        let detail: Vec<String> = if matches!(act, ScoutAct::Plan { .. }) && in_seq {
            detail.chunks(2).map(|two| two.join(",  ")).collect()
        } else {
            detail
        };
        for line in &detail {
            y = wrap(line, PX0, y + 4.0, PW, 15.0, gray());
        }
        if !detail.is_empty() {
            y += 6.0;
        }
    }
    if in_seq
        && scouting
        && ui::button(
            inp,
            Rect::new(PX0, y, PW, 38.0),
            "Commit all (Enter)",
            g.ready(),
            accent,
        )
        || (in_seq && scouting && g.ready() && is_key_pressed(KeyCode::Enter))
    {
        let _ = g.commit();
    }
    if in_seq && scouting {
        y += 46.0;
    }
    if let Some(c) = g.last_call().filter(|_| g.phase == ScoutPhase::Called) {
        let name = |e: Option<usize>| e.map_or("none".to_string(), |i| spec.option_label(i));
        let msg = match &spec.rules.act {
            ScoutAct::Exit | ScoutAct::ExitAt { .. } => {
                if c.correct {
                    format!("Right: it left through {}.", name(c.truth))
                } else {
                    format!(
                        "Wrong: you called {} but it left through {}.",
                        name(Some(c.chosen)),
                        if c.truth.is_none() {
                            "no exit".to_string()
                        } else {
                            name(c.truth)
                        }
                    )
                }
            }
            ScoutAct::Intercept { .. } => {
                let f = spec.intercept_flights(c.entry, c.chosen);
                let gate = |e: Option<usize>| {
                    e.map_or("no gate".to_string(), |i| {
                        format!("gate {}", (b'A' + i as u8) as char)
                    })
                };
                let works = g.spec.winners(c.entry);
                let list = vfield::modes::scout::winners_text(
                    &works
                        .iter()
                        .map(|&o| intercept_option_text(&spec, o))
                        .collect::<Vec<_>>(),
                );
                if c.correct {
                    format!(
                        "Right: both entered {} together ({:.1} s and {:.1} s).",
                        gate(f.drone_gate),
                        f.drone_arrival,
                        f.probe_arrival
                    )
                } else {
                    format!(
                        "Wrong: the drone entered {} at {:.1} s; your probe entered {} at {:.1} s. This time {} would have worked.",
                        gate(f.drone_gate),
                        f.drone_arrival,
                        gate(f.probe_gate),
                        f.probe_arrival,
                        list
                    )
                }
            }
            ScoutAct::Delay { .. } | ScoutAct::Meet { .. } => {
                let f = spec.delay_detail(&spec.truth_field(c.entry), c.chosen);
                let what = if f.a_reached && f.b_reached {
                    format!(
                        "A arrived at {:.1} s and B at {:.1} s",
                        f.a_arrival, f.b_arrival
                    )
                } else if f.a_reached {
                    "B missed the target".to_string()
                } else {
                    "A missed the target".to_string()
                };
                let list = vfield::modes::scout::winners_text(
                    &g.spec
                        .winners(c.entry)
                        .iter()
                        .map(|&o| two_probe_option_text(&spec, o))
                        .collect::<Vec<_>>(),
                );
                if c.correct {
                    format!("Right: {what}.")
                } else {
                    format!("Wrong: {what}. This time {list} would have worked.")
                }
            }
            _ => {
                let works = g.spec.winners(c.entry);
                let list = vfield::modes::scout::winners_text(
                    &works
                        .iter()
                        .map(|&o| spec.option_label(o))
                        .collect::<Vec<_>>(),
                );
                if c.correct {
                    format!(
                        "Right: {} brought the probe to the target.",
                        spec.option_label(c.chosen)
                    )
                } else {
                    format!(
                        "Wrong: {} missed the target. This time {} would have worked.",
                        spec.option_label(c.chosen),
                        list
                    )
                }
            }
        };
        y = wrap(
            &msg,
            PX0,
            y + 6.0,
            PW,
            17.0,
            if c.correct {
                good_c()
            } else {
                alpha(r::c_hazard(), 1.0)
            },
        );
        y += 10.0;
        if !g.won
            && ui::button(
                inp,
                Rect::new(PX0, y, PW, 38.0),
                "Next attempt (R)",
                true,
                accent,
            )
        {
            g.next_attempt();
        }
    } else if !hover_note.is_empty() {
        wrap(
            &hover_note,
            PX0,
            y + 6.0,
            PW,
            15.0,
            alpha(r::c_hazard(), 1.0),
        );
    } else if g.scouts.is_empty() && spec.rules.scouts > 0 {
        wrap(
            "Scouts are optional, but the hidden source changes every attempt.",
            PX0,
            y + 6.0,
            PW,
            15.0,
            gray(),
        );
    }
    let _ = st;
}

fn steer_frame(g: &mut SteerGame, st: &mut St, inp: &Input, prefs: &Prefs, dt: f64) {
    let lvl = g.level.clone();
    let dirs = g.spec.dirs;
    let nbeats = g.spec.beats;

    // ---- advance the beat animation / replay (time only; decisions are never made for the player)
    if g.phase == Phase::Advancing {
        st.beat_t += dt / BEAT_ANIM_SECS;
        if st.beat_t >= 1.0 {
            if let Some(end) = g.finish_beat() {
                st.msg = end_message(end, g);
                st.good = Some(end == End::Success);
            }
            st.beat_t = 0.0;
        }
    }
    let mut replay_done = false;
    if let Some(rp) = &mut st.replay {
        if rp.beat < rp.run.beats.len() {
            rp.t += dt / BEAT_ANIM_SECS;
            if rp.t >= 1.0 {
                rp.t = 0.0;
                rp.beat += 1;
            }
        } else {
            rp.hold += dt;
            if rp.hold > 1.2 {
                replay_done = true;
            }
        }
    }
    if replay_done {
        st.replay = None;
    }
    let replaying = st.replay.is_some();

    // ---- draw the world
    r::begin_area();
    // In a level with a launch phase the arrows show the field at the clock of the beat being played.
    let ft = if g.spec.period.is_some() {
        g.clock()
            + (g.beat() as f64
                + if g.phase == Phase::Advancing {
                    st.beat_t.min(1.0)
                } else {
                    0.0
                })
                * g.spec.beat_time
    } else {
        0.0
    };
    r::draw_field(&g.spec.field, ft, prefs.grid, prefs.hc);
    let src_rules = g.spec.source_rules.clone();
    let steer_accent = chapter_color(Chapter::Steer);
    let can_edit_sources = src_rules.is_some() && g.phase == Phase::Ready && !replaying;
    let mut hover_note = String::new();
    if let Some(sr) = &src_rules {
        for z in &sr.zones {
            r::draw_zone(z);
        }
    }
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    if let Some(c) = g.spec.companion.clone() {
        // the drone flies by itself: show its path and when it arrives
        let path = g.spec.drone_path();
        let col = rgb(240, 170, 90);
        r::draw_path(&path, alpha(col, 0.8), 2.5);
        r::draw_start(c.start);
        let sp = r::w2s(c.start);
        text("A", sp.x - 5.0, sp.y - 18.0, 20.0, col);
        if let Some(a) = g.spec.drone_arrival {
            let e = r::w2s(path.last().copied().unwrap_or(c.start));
            text(
                &format!("A arrives {:.1} s", a),
                e.x - 70.0,
                e.y - 14.0,
                16.0,
                col,
            );
        }
    }
    if let Some(sr) = &src_rules {
        let infl = vfield::modes::influence_radius_of(sr.k, sr.sigma);
        for src in g.spec.sources.iter() {
            draw_shape_source(infl, src.pos, src.kind, steer_accent, false, false);
            if sr.kinds.len() > 1 {
                let sp = r::w2s(src.pos);
                text(
                    src.kind.short(),
                    sp.x + 14.0,
                    sp.y - 30.0,
                    16.0,
                    alpha(steer_accent, 0.95),
                );
            }
        }
        if can_edit_sources && r::in_area(inp.mouse) {
            let aim = r::s2w(inp.mouse);
            let kind = sr.kinds[st.steer_kind.min(sr.kinds.len() - 1)];
            // a click replaces the source when the limit is one, so the preview is legal if the site is
            match g.spec.site_error(aim) {
                None => draw_shape_source(infl, aim, kind, steer_accent, false, true),
                Some(e) => {
                    let sp = r::w2s(aim);
                    draw_line(
                        sp.x - 8.0,
                        sp.y - 8.0,
                        sp.x + 8.0,
                        sp.y + 8.0,
                        2.5,
                        alpha(r::c_hazard(), 0.9),
                    );
                    draw_line(
                        sp.x - 8.0,
                        sp.y + 8.0,
                        sp.x + 8.0,
                        sp.y - 8.0,
                        2.5,
                        alpha(r::c_hazard(), 0.9),
                    );
                    hover_note = e.message();
                }
            }
        }
    }
    // ghosts: oldest faintest
    let ng = g.ghosts.len();
    for (i, run) in g.ghosts.iter().enumerate() {
        let a = 0.14 + 0.16 * (i + 1) as f32 / ng.max(1) as f32;
        draw_run_path(
            run,
            alpha(rgb(200, 206, 220), a),
            2.0,
            alpha(rgb(200, 206, 220), a + 0.15),
            None,
        );
    }
    let accepting = g.accepting_input() && !replaying;
    if let Some(rp) = &st.replay {
        let n = rp
            .run
            .beats
            .get(rp.beat)
            .map_or(0, |b| (b.points.len() as f64 * rp.t).ceil() as usize);
        let cur = if rp.beat < rp.run.beats.len() {
            Some((rp.beat, n))
        } else {
            None
        };
        draw_run_path(&rp.run, r::c_probe(), 3.5, c_gust(), cur);
        let head = match cur {
            Some((b, n)) if n > 0 => {
                rp.run.beats[b].points[n.min(rp.run.beats[b].points.len()) - 1]
            }
            Some((b, _)) => rp.run.beats[b].from,
            None => rp.run.beats.last().map_or(rp.run.start, |b| b.to()),
        };
        r::draw_probe(head, r::c_probe());
        r::draw_start(rp.run.start);
    } else {
        let run = g.run();
        let cur = if g.phase == Phase::Advancing {
            g.pending_beat()
                .map(|b| (b.points.len() as f64 * st.beat_t).ceil() as usize)
        } else {
            None
        };
        draw_run_path(&run, r::c_probe(), 3.5, c_gust(), None);
        // the beat in flight
        let mut head = g.pos();
        if let (Some(n), Some(b)) = (cur, g.pending_beat()) {
            let pts = &b.points[..n.min(b.points.len())];
            let mut line = vec![b.from];
            line.extend_from_slice(pts);
            r::draw_path(&line, r::c_probe(), 3.5);
            if let Action::Gust(_) = b.action {
                r::draw_gust_marker(b.from, b.gust, c_gust());
            }
            head = line.last().copied().unwrap_or(b.from);
        }
        if let Some(z) = g.spec.start_zone {
            // the line (or box) the start point may be chosen on
            let (a, b) = (r::w2s(z.min), r::w2s(z.max));
            if (z.max.x - z.min.x).abs() < 1e-9 || (z.max.y - z.min.y).abs() < 1e-9 {
                draw_line(a.x, a.y, b.x, b.y, 4.0, alpha(WHITE, 0.25));
                for e in [a, b] {
                    draw_circle(e.x, e.y, 4.0, alpha(WHITE, 0.45));
                }
            } else {
                draw_rectangle_lines(
                    a.x.min(b.x),
                    a.y.min(b.y),
                    (a.x - b.x).abs(),
                    (a.y - b.y).abs(),
                    2.0,
                    alpha(WHITE, 0.4),
                );
            }
            if g.phase == Phase::Ready && !replaying && r::in_area(inp.mouse) {
                let m = r::s2w(inp.mouse);
                let c = V2 {
                    x: m.x.clamp(z.min.x, z.max.x),
                    y: m.y.clamp(z.min.y, z.max.y),
                };
                let sc = r::w2s(c);
                draw_circle_lines(
                    sc.x,
                    sc.y,
                    11.0,
                    2.0,
                    if g.spec.start_legal(c) {
                        alpha(WHITE, 0.7)
                    } else {
                        alpha(rgb(230, 120, 60), 0.9)
                    },
                );
            }
        }
        r::draw_start(g.spec.start);
        r::draw_probe(head, r::c_probe());
        // ---- decision overlay: field + gust = net velocity, drawn head-to-tail at the probe
        if accepting {
            let a = st.sel.unwrap_or(Action::Wait);
            let p = g.pos();
            let fv = g.field_velocity();
            let gv = g.gust_vector(a);
            let (ps, ft) = (r::w2s(p), r::w2s(p + fv * FIELD_ARROW));
            let nt = r::w2s(p + (fv + gv) * FIELD_ARROW);
            r::draw_arrow(ps, ft, c_field(), 3.0, false);
            text(
                "field",
                (ps.x + ft.x) / 2.0 - 14.0,
                (ps.y + ft.y) / 2.0 + 20.0,
                17.0,
                c_field(),
            );
            if gv != V2::ZERO {
                r::draw_arrow(ft, nt, c_gust(), 4.0, true);
                text(
                    "gust",
                    (ft.x + nt.x) / 2.0 + 10.0,
                    (ft.y + nt.y) / 2.0 + 4.0,
                    17.0,
                    c_gust(),
                );
                r::draw_arrow(ps, nt, WHITE, 2.0, false);
                text("net", nt.x - 34.0, nt.y - 8.0, 17.0, WHITE);
            }
        }
    }
    r::end_area();

    // ---- beat track under the play area: one cell per beat (arrow = gust, dot = wait)
    let track = Rect::new(r::AX, 748.0, r::AW, 32.0);
    let cw = track.w / nbeats as f32;
    let (done_beats, cur_beat) = match &st.replay {
        Some(rp) => (
            rp.run
                .beats
                .iter()
                .take(rp.beat)
                .map(|b| b.action)
                .collect::<Vec<_>>(),
            rp.beat,
        ),
        None => (
            g.history.iter().map(|b| b.action).collect::<Vec<_>>(),
            g.history.len(),
        ),
    };
    for i in 0..nbeats {
        let c = Rect::new(track.x + i as f32 * cw, track.y, cw - 4.0, track.h);
        draw_rectangle(c.x, c.y, c.w, c.h, rgb(30, 34, 46));
        let live = i == cur_beat && (accepting || g.phase == Phase::Advancing || replaying);
        draw_rectangle_lines(
            c.x,
            c.y,
            c.w,
            c.h,
            if live { 3.0 } else { 1.5 },
            if live { WHITE } else { rgb(90, 98, 120) },
        );
        text(
            &format!("{}", i + 1),
            c.x + 4.0,
            c.y + 12.0,
            14.0,
            rgb(130, 138, 160),
        );
        if let Some(a) = done_beats.get(i) {
            let mid = vec2(c.x + c.w / 2.0, c.y + c.h / 2.0 + 3.0);
            match a {
                Action::Gust(d) => {
                    let u = dirs.unit(*d);
                    let dv = vec2(u.x as f32, -(u.y as f32));
                    r::draw_arrow(mid - dv * 9.0, mid + dv * 9.0, c_gust(), 3.0, false);
                }
                Action::Wait => draw_circle(mid.x, mid.y, 3.0, rgb(150, 158, 178)),
            }
        }
    }

    // ---- start phase (levels with a period only): chosen before the first beat, then locked for the run
    let can_set_clock = g.phase == Phase::Ready && !replaying;
    if let Some(per) = g.spec.period {
        if can_set_clock {
            if is_key_pressed(KeyCode::Comma) {
                g.set_clock(g.clock() - 0.25);
            }
            if is_key_pressed(KeyCode::Period) {
                g.set_clock(g.clock() + 0.25);
            }
        }
        if let Some(p) = ui::timeline(inp, Rect::new(r::AX, 722.0, r::AW, 24.0), per, ft, &[], "") {
            if can_set_clock {
                g.set_clock(p);
            }
        }
    }

    // ---- start point (levels with a start zone only): chosen before the first beat, then locked for the run
    let can_set_start = g.phase == Phase::Ready && !replaying && g.spec.start_zone.is_some();
    if can_set_start {
        if let Some(z) = g.spec.start_zone {
            let at = |q: V2| V2 {
                x: q.x.clamp(z.min.x, z.max.x),
                y: q.y.clamp(z.min.y, z.max.y),
            };
            if inp.pressed && r::in_area(inp.mouse) {
                g.set_start(at(r::s2w(inp.mouse)));
            }
            let (dy, dx) = (
                if is_key_pressed(KeyCode::Period) {
                    0.25
                } else if is_key_pressed(KeyCode::Comma) {
                    -0.25
                } else {
                    0.0
                },
                0.0,
            );
            if dy != 0.0 {
                let p = g.start();
                g.set_start(at(V2 {
                    x: p.x + dx,
                    y: p.y + dy,
                }));
            }
        }
    }

    // ---- sources (levels with `sources` only): placed before the first beat, then locked for the run
    if can_edit_sources {
        if let Some(sr) = &src_rules {
            for (i, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4]
                .iter()
                .enumerate()
            {
                if i < sr.kinds.len() && is_key_pressed(*key) {
                    st.steer_kind = i;
                }
            }
            if is_key_pressed(KeyCode::Tab) {
                st.steer_kind = (st.steer_kind + 1) % sr.kinds.len();
            }
            let kind = sr.kinds[st.steer_kind.min(sr.kinds.len() - 1)];
            if inp.pressed && r::in_area(inp.mouse) {
                let p = r::s2w(inp.mouse);
                // with a limit of one source a click moves it, so a refused site leaves the old source alone
                if g.spec.site_error(p).is_none() {
                    if sr.max == 1 && !g.sources().is_empty() {
                        g.remove_source(0);
                    }
                    let _ = g.place_source(kind, p);
                }
            }
            if (is_key_pressed(KeyCode::Delete)
                || is_key_pressed(KeyCode::Backspace)
                || (is_mouse_button_pressed(MouseButton::Right) && r::in_area(inp.mouse)))
                && !g.sources().is_empty()
            {
                g.remove_source(g.sources().len() - 1);
            }
        }
    }

    // ---- panel
    let mut y = panel_header(&lvl);
    // a level with its own selector above the gusts has no room for the reminder; its selector explains itself
    let selector = g.spec.dial_levels.is_some() || g.spec.companion.is_some();
    if g.spec.source_rules.is_none() && !selector {
        y = wrap(
            "Each beat: choose a gust or wait, then confirm. The field does the rest.",
            PX0,
            y + 8.0,
            PW,
            17.0,
            gray(),
        );
    } else {
        y += 4.0;
    }
    y += 6.0;
    let shown_beat = if matches!(g.phase, Phase::Completed(_)) {
        g.beat()
    } else {
        (g.beat() + 1).min(nbeats)
    };
    text(
        &format!("Beat {} of {}", shown_beat, nbeats),
        PX0,
        y + 14.0,
        20.0,
        WHITE,
    );
    y += 26.0;
    if g.spec.period.is_some() {
        let note = if can_set_clock {
            "Start phase: click the strip under the play area, or press , and ."
        } else {
            "Start phase is locked for this run."
        };
        text(
            &format!("Start phase {:.1} s", g.clock()),
            PX0,
            y + 14.0,
            18.0,
            WHITE,
        );
        y = wrap(note, PX0, y + 34.0, PW, 15.0, gray());
        y += 4.0;
    }
    if let Some(levels) = g.spec.dial_levels.clone() {
        // the dial (levels with one only): chosen before the first beat, then locked for the run
        text("Dial", PX0, y + 14.0, 18.0, WHITE);
        let per_row = 5usize;
        let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for (i, _) in levels.iter().enumerate() {
            let rr = Rect::new(
                PX0 + (i % per_row) as f32 * (bw + 6.0),
                y + 22.0 + (i / per_row) as f32 * 34.0,
                bw,
                28.0,
            );
            let sel = g.spec.dial == i;
            let hot = can_set_clock && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(steer_accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { steer_accent } else { rgb(70, 74, 86) },
            );
            text(
                &(i + 1).to_string(),
                rr.x + bw / 2.0 - 4.0,
                rr.y + 20.0,
                17.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                g.set_dial(i);
            }
        }
        y += 22.0 + levels.len().div_ceil(per_row) as f32 * 34.0;
        let note = if can_set_clock {
            format!(
                "Dial setting {} of {} scales the tunable part of the field (watch the arrows). Locked once the first beat is played.",
                g.spec.dial + 1,
                levels.len()
            )
        } else {
            "The dial is locked for this run.".to_string()
        };
        y = wrap(&note, PX0, y + 2.0, PW, 15.0, gray());
        y += 4.0;
    }
    if let Some(c) = g.spec.companion.clone() {
        // the drone's release delay (levels with a drone only): chosen before the first beat
        let drone_accent = rgb(240, 170, 90);
        text("Release A at", PX0, y + 14.0, 18.0, WHITE);
        let per_row = 7usize;
        let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for (i, d) in c.delays.iter().enumerate() {
            let rr = Rect::new(
                PX0 + (i % per_row) as f32 * (bw + 6.0),
                y + 22.0 + (i / per_row) as f32 * 34.0,
                bw,
                28.0,
            );
            let sel = g.spec.drone == i;
            let hot = can_set_clock && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(drone_accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { drone_accent } else { rgb(70, 74, 86) },
            );
            text(
                &format!("{}", d),
                rr.x + bw / 2.0 - 8.0,
                rr.y + 20.0,
                15.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                g.set_drone(i);
            }
        }
        y += 22.0 + c.delays.len().div_ceil(per_row) as f32 * 34.0;
        let note = match g.spec.drone_arrival {
            Some(a) if can_set_clock => format!(
                "A is released {} s after the start and arrives at {:.1} s. Steer B to arrive within {} s of that. Locked once the first beat is played.",
                c.delays[g.spec.drone], a, c.band
            ),
            Some(a) => format!("A arrives at {:.1} s; B must arrive within {} s of that.", a, c.band),
            None => "At this release A never reaches the target: choose another.".to_string(),
        };
        y = wrap(&note, PX0, y + 2.0, PW, 15.0, gray());
        y += 4.0;
    }
    if let Some(sr) = g.spec.source_rules.clone() {
        let half = (PW - 6.0) / 2.0;
        for (i, k) in sr.kinds.iter().enumerate() {
            let rr = Rect::new(PX0 + i as f32 * (half + 6.0), y + 4.0, half, 28.0);
            let sel = st.steer_kind.min(sr.kinds.len() - 1) == i;
            let hot = can_edit_sources && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(steer_accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { steer_accent } else { rgb(70, 74, 86) },
            );
            shape_glyph(rr.x + 15.0, rr.y + 14.0, *k, WHITE, 4.0, 9.0);
            text(
                &format!("{} {}", i + 1, k.short()),
                rr.x + 30.0,
                rr.y + 19.0,
                16.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                st.steer_kind = i;
            }
        }
        y += 40.0;
        text("Source", PX0, y + 14.0, 18.0, WHITE);
        for i in 0..sr.max {
            let (cx, cy) = (PX0 + 74.0 + i as f32 * 26.0, y + 8.0);
            if i < g.spec.sources.len() {
                draw_circle(cx, cy, 9.0, steer_accent);
            } else {
                draw_circle_lines(cx, cy, 9.0, 2.0, gray());
            }
        }
        if ui::button(
            inp,
            Rect::new(PX0 + PW - 104.0, y - 6.0, 104.0, 26.0),
            "Remove (Del)",
            can_edit_sources && !g.spec.sources.is_empty(),
            rgb(90, 96, 118),
        ) {
            g.clear_sources();
        }
        y += 26.0;
        let note = if can_edit_sources {
            if hover_note.is_empty() {
                "Click the shaded area to place it."
            } else {
                hover_note.as_str()
            }
        } else {
            "The source is locked for this run."
        };
        y = wrap(
            note,
            PX0,
            y + 10.0,
            PW,
            15.0,
            if hover_note.is_empty() || !can_edit_sources {
                gray()
            } else {
                alpha(r::c_hazard(), 1.0)
            },
        );
        y += 4.0;
    }
    if g.spec.start_zone.is_some() {
        let note = if can_set_start {
            "Start point: click the start line, or press , and ."
        } else {
            "Start point is locked for this run."
        };
        text(
            &format!("Start height {:.2}", g.start().y),
            PX0,
            y + 14.0,
            18.0,
            WHITE,
        );
        y = wrap(note, PX0, y + 34.0, PW, 15.0, gray());
        y += 4.0;
    }
    text("Gusts:", PX0, y + 14.0, 18.0, WHITE);
    for i in 0..g.spec.budget {
        let (cx, cy) = (PX0 + 62.0 + i as f32 * 24.0, y + 8.0);
        if i < g.gusts_left() {
            draw_circle(cx, cy, 8.0, c_gust());
        } else {
            draw_circle_lines(cx, cy, 8.0, 2.0, gray());
        }
    }
    text(
        &format!("{} left", g.gusts_left()),
        PX0 + 70.0 + g.spec.budget as f32 * 24.0,
        y + 14.0,
        17.0,
        gray(),
    );
    y += 30.0;
    let sel = st.sel;
    let fv = g.field_velocity();
    let gv = g.gust_vector(sel.unwrap_or(Action::Wait));
    let sel_name = match sel {
        Some(Action::Gust(d)) => format!("gust {}", dirs.name(d)),
        Some(Action::Wait) => "wait".to_string(),
        None => "none yet".to_string(),
    };
    let live_c = |c: Color| if accepting { c } else { rgb(100, 106, 122) };
    text(
        &format!("Field  ({:+.1}, {:+.1})", fv.x, fv.y),
        PX0,
        y + 12.0,
        16.0,
        live_c(c_field()),
    );
    text(
        &format!("Gust   ({:+.1}, {:+.1})", gv.x, gv.y),
        PX0,
        y + 30.0,
        16.0,
        live_c(c_gust()),
    );
    text(
        &format!("Net    ({:+.1}, {:+.1})", fv.x + gv.x, fv.y + gv.y),
        PX0,
        y + 48.0,
        16.0,
        live_c(WHITE),
    );
    text(
        &format!("Selected: {}", sel_name),
        PX0,
        y + 70.0,
        17.0,
        WHITE,
    );
    y += 82.0;

    // compass 3x3 (center = wait). Keys: Q W E / A S D / Z X C, arrows for the cardinals.
    let can_act = accepting;
    for (k, (key, eight, label)) in COMPASS.iter().enumerate() {
        let (col, row) = ((k % 3) as f32, (k / 3) as f32);
        let rect = Rect::new(PX0 + col * 80.0, y + row * 38.0, 76.0, 34.0);
        let action = match eight {
            None => Some(Action::Wait),
            Some(e) => dir_for(dirs, *e).map(Action::Gust),
        };
        let usable = can_act
            && action.is_some()
            && (matches!(action, Some(Action::Wait)) || g.gusts_left() > 0);
        let is_sel = sel == action && action.is_some();
        let clicked = ui::button(
            inp,
            rect,
            label,
            usable,
            if is_sel { c_gust() } else { rgb(120, 130, 160) },
        );
        if is_sel {
            draw_rectangle_lines(
                rect.x - 3.0,
                rect.y - 3.0,
                rect.w + 6.0,
                rect.h + 6.0,
                3.0,
                c_gust(),
            );
        }
        if usable && (clicked || is_key_pressed(*key)) {
            st.sel = action;
        }
    }
    if can_act {
        for (key, e) in [
            (KeyCode::Up, 2usize),
            (KeyCode::Down, 6),
            (KeyCode::Left, 4),
            (KeyCode::Right, 0),
        ] {
            if is_key_pressed(key) {
                if let Some(d) = dir_for(dirs, e) {
                    if g.gusts_left() > 0 {
                        st.sel = Some(Action::Gust(d));
                    }
                }
            }
        }
        if is_key_pressed(KeyCode::Key0) || is_key_pressed(KeyCode::Kp0) {
            st.sel = Some(Action::Wait);
        }
    }
    y += 3.0 * 38.0 + 6.0;
    let ready = can_act && st.sel.is_some();
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 42.0),
        "Confirm (Space)",
        ready,
        chapter_color(Chapter::Steer),
    );
    if ready && (go || space()) {
        if let Some(a) = st.sel {
            if g.choose(a).is_ok() {
                st.beat_t = 0.0;
                st.sel = None;
                st.msg.clear();
                st.good = None;
            }
        }
    }
    if replaying {
        text("Replay running (V: stop)", PX0, y + 62.0, 16.0, c_gust());
    } else if !g.ghosts.is_empty() {
        text(
            &format!("Faint paths: {} earlier run(s)", g.ghosts.len()),
            PX0,
            y + 62.0,
            16.0,
            gray(),
        );
    }
}

// ------------------------------------------------------------------ Survey
fn survey_color(i: usize, free: bool) -> Color {
    if free {
        rgb(210, 210, 210)
    } else {
        r::run_color(i.saturating_sub(1))
    }
}

fn survey_items(g: &SurveyGame) -> Vec<(Trajectory, Color)> {
    g.round()
        .scouts
        .iter()
        .enumerate()
        .map(|(i, sc)| (sc.traj.clone(), survey_color(i, sc.free)))
        .collect()
}

/// Use the active tool at `p`: fly a scout there, or move the estimate marker.
fn survey_place(g: &mut SurveyGame, st: &mut St, p: V2) {
    match st.tool {
        Tool::Scout => match g.place_scout(p).map(|_| ()) {
            Ok(()) => {
                st.hints_hidden = true;
                let i = g.round().scouts.len() - 1;
                st.anim = Some(Anim::new(vec![(
                    g.round().scouts[i].traj.clone(),
                    survey_color(i, false),
                )]));
                st.msg.clear();
                st.good = None;
                if g.scouts_left() == 0 {
                    st.tool = Tool::Marker;
                }
            }
            Err(PlaceError::NoScouts) => {
                st.msg = "No scouts left. Use the marker (M) to say where the source is.".into();
                st.good = None;
            }
            Err(PlaceError::OutOfZone) => {
                st.msg = "Place scouts inside the dashed frame.".into();
                st.good = None;
            }
            Err(PlaceError::Duplicate) => {
                st.msg = "A scout is already there: it would draw the same trail.".into();
                st.good = None;
            }
            Err(PlaceError::Finished) => {}
        },
        Tool::Marker => {
            if g.place_marker(p).is_ok() {
                st.hints_hidden = true;
                st.msg.clear();
                st.good = None;
            }
        }
    }
}

/// The hint texts for a level. Mostly the level's own; the third Survey level chooses by what the free scout
/// showed (nothing, one arrow, a wedge), which the player can see, so the hint speaks to the attempt in front of them.
fn hint_texts(game: &Game, lvl: &Level) -> Vec<String> {
    if let Game::Survey(g) = game {
        if g.spec.band && !g.spec.rays {
            let n = g.spec.push_samples(&g.round().scouts[0].traj).len();
            let reach = g.spec.sense_radius();
            return match n {
                0 => vec![
                    format!("Your free scout felt nothing. A scout only feels the source from about {reach:.1} away, so the source is not near its path."),
                    "The shaded ground is where a source would already have been felt, so it is not there. Release a scout in the unshaded ground, above or below the free scout's path.".into(),
                    "Once a scout's arrows appear, extend them: the source is somewhere along that line (at right angles to it, for a swirl).".into(),
                ],
                1 => vec![
                    "One arrow gives you a line the source is on, not where along it, and not yet its kind: along the arrow for a repeller or attractor, at right angles to it for a swirl.".into(),
                    "Release a scout a little above or below that line. Its arrows give a different line, and where the lines cross is the source. Which way the arrows point around that spot tells you its kind.".into(),
                    "A scout released on the same line gives you the same line again.".into(),
                ],
                _ => vec![
                    "Extend each small arrow in both directions. If the lines meet at one spot it is a repeller or an attractor; if they do not, try lines at right angles: a swirl.".into(),
                    "Release a scout near that spot, a little above or below the free scout's path, so its arrows cross the first ones.".into(),
                    "The shaded ground is ruled out: the source is in the unshaded part.".into(),
                ],
            };
        }
    }
    lvl.hints.iter().map(|h| h.to_string()).collect()
}

fn survey_commit(g: &mut SurveyGame, st: &mut St) {
    let tol = g.spec.tol;
    st.hints_hidden = true;
    match g.commit() {
        Ok(v) if v.ok => {
            st.good = Some(true);
            st.banner = g.won;
            if g.spec.paired() {
                let n = match g.spec.goal {
                    SurveyGoal::Finds(n) => n,
                    SurveyGoal::EachKind => 1,
                };
                let next = if g.won { "" } else { " Press R for the next." };
                st.msg = format!("Found both: worst marker {:.2} from its source (within {:.2}). {} of {} found.{}", v.distance, tol, g.finds.min(n), n, next);
            } else if g.spec.typed() {
                let what = g.round().revealed_kind().map_or("source", |k| k.short());
                let (progress, next) = match g.spec.goal {
                    SurveyGoal::EachKind => (
                        format!(
                            " {} of {} kinds found.",
                            g.found.iter().filter(|f| **f).count(),
                            g.families_needed().len()
                        ),
                        !g.won,
                    ),
                    SurveyGoal::Finds(n) => {
                        (format!(" {} of {} found.", g.finds.min(n), n), !g.won)
                    }
                };
                let next = if next { " Press R for the next." } else { "" };
                st.msg = format!(
                    "Found it: {:.2} away (within {:.2}). It was a {}.{}{}",
                    v.distance, tol, what, progress, next
                );
            } else {
                st.msg = format!(
                    "Found it: your marker is {:.2} from the source (within {:.2}).",
                    v.distance, tol
                );
            }
        }
        Ok(v) => {
            let truth = g.round().revealed_kind();
            let said = g.round().marker_kind;
            let name = |k: Option<SourceKind>| k.map_or("source", |k| k.short());
            if g.spec.paired() {
                let mut m = format!(
                    "Missed: worst marker {:.2} from its source (needs {:.2}).",
                    v.distance, tol
                );
                if g.round().marker_between(tol) {
                    m.push_str(
                        " A marker sat between the two sources: from far away, two look like one.",
                    );
                }
                m.push_str(" Retry (R).");
                st.msg = m;
                st.good = Some(false);
                return;
            }
            let swirl_missed = truth.is_some_and(|k| k.is_swirl()) && !said.is_swirl();
            st.msg = if swirl_missed {
                // the one thing worth saying: why the lines never crossed
                "Missed: it was a swirl. A swirl pushes sideways, so lines along its arrows never cross. Press P: lines at right angles cross at its centre.".to_string()
            } else if !v.kind_ok && v.distance <= tol {
                format!(
                    "Right place, wrong kind: you said {}, it was {}. Retry (R).",
                    said.short(),
                    name(truth)
                )
            } else if !v.kind_ok {
                format!(
                    "Missed: {:.2} away (needs {:.2}), and it was {}, not {}. Retry (R).",
                    v.distance,
                    tol,
                    name(truth),
                    said.short()
                )
            } else {
                format!(
                    "Missed: {:.2} away (needs {:.2}). Retry (R) hides it somewhere else.",
                    v.distance, tol
                )
            };
            st.good = Some(false);
        }
        Err(CommitError::NoMarker) => {
            st.msg = "Place the marker first (M, then click).".into();
            st.good = None;
        }
        Err(CommitError::NoSecondMarker) => {
            st.msg = "Two sources are hidden: place a second marker too (click again with the Marker tool).".into();
            st.good = None;
        }
        Err(CommitError::NotPaired) | Err(CommitError::Finished) => {}
    }
}

/// The cleared band as `(centre, radius)` discs: every finished scout's quiet stretches (see `SurveySpec::cleared`).
/// Empty if the level has no band.
fn survey_band(g: &SurveyGame, animating: impl Fn(usize) -> bool) -> Vec<(V2, f64)> {
    let mut out = vec![];
    if !g.spec.band {
        return out;
    }
    for (i, sc) in g.round().scouts.iter().enumerate() {
        if !animating(i) {
            let (centres, rad) = g.spec.cleared(&sc.traj);
            out.extend(centres.into_iter().map(|c| (c, rad)));
        }
    }
    out
}

/// Spend a test on the current marker (or show the same result again for free), and say what happened.
fn survey_test(g: &mut SurveyGame, st: &mut St) {
    match g.test_estimate() {
        Ok(true) => {
            st.hints_hidden = true;
            st.msg = format!("Tested your marker. {} test(s) left this attempt.", g.tests_left());
        }
        Ok(false) => {}
        Err(TestError::NoMarker) => st.msg = "Place the marker first (M, then click), then test it.".into(),
        Err(TestError::NoTestsLeft) => st.msg = "No tests left this attempt. Commit your estimate, or place a scout and reason from the evidence.".into(),
        Err(TestError::NoSecondMarker) => st.msg = "Two sources are hidden: place both markers, then test them.".into(),
        Err(TestError::Finished) => {}
    }
    st.good = None;
}

/// Would a scout released at `p` be accepted? (Mirrors `SurveyGame::place_scout`'s checks, without spending.)
fn survey_scout_ok(g: &SurveyGame, p: V2) -> bool {
    g.scouts_left() > 0
        && g.spec.zone.contains(p)
        && !g
            .round()
            .scouts
            .iter()
            .any(|s| s.start.dist(p) < MIN_SCOUT_SEPARATION)
}

/// A faint ghost of what the active tool would place at `p`.
fn survey_hover(g: &SurveyGame, tool: Tool, p: V2, accent: Color, band: &[(V2, f64)]) {
    let s = r::w2s(p);
    match tool {
        Tool::Scout => {
            if survey_scout_ok(g, p) {
                // amber when it would start on ground the band already rules out (it may still fly out of it)
                let inside = band.iter().any(|(c, rad)| c.dist(p) < *rad);
                draw_poly(s.x, s.y, 4, 13.0, 0.0, alpha(rgb(14, 16, 22), 0.6));
                draw_poly_lines(
                    s.x,
                    s.y,
                    4,
                    13.0,
                    0.0,
                    2.0,
                    if inside {
                        alpha(rgb(240, 190, 70), 0.8)
                    } else {
                        alpha(WHITE, 0.55)
                    },
                );
            } else {
                let c = alpha(bad_c(), 0.8);
                draw_line(s.x - 8.0, s.y - 8.0, s.x + 8.0, s.y + 8.0, 2.5, c);
                draw_line(s.x - 8.0, s.y + 8.0, s.x + 8.0, s.y - 8.0, 2.5, c);
            }
        }
        Tool::Marker => {
            let p = g.spec.zone.clamp(p);
            let s = r::w2s(p);
            draw_circle_lines(
                s.x,
                s.y,
                g.spec.tol as f32 * r::PX,
                1.5,
                alpha(accent, 0.35),
            );
            draw_poly_lines(s.x, s.y, 4, 12.0, 0.0, 2.0, alpha(accent, 0.55));
        }
    }
}

/// The planning aid of a Survey level with `preview` on: where a scout released at `p` would fly under the charted
/// background alone, as a pale dashed line with a ring where it ends. It uses nothing the player cannot already see
/// (the charted field), so it says nothing about the hidden source; a real trail that leaves it is the source's doing.
fn survey_preview(g: &SurveyGame, p: V2) {
    if !g.spec.preview || !survey_scout_ok(g, p) {
        return;
    }
    let t = g.spec.fly_charted(p);
    dashed_path(&t.points, alpha(WHITE, 0.5), 2.0);
    let e = r::w2s(t.end());
    draw_circle_lines(e.x, e.y, 5.0, 1.5, alpha(WHITE, 0.5));
}

/// A path drawn as dashes (three samples on, three off).
fn dashed_path(points: &[V2], col: Color, th: f32) {
    for (i, w) in points.windows(2).enumerate() {
        if (i / 3) % 2 == 0 {
            let (a, b) = (r::w2s(w[0]), r::w2s(w[1]));
            draw_line(a.x, a.y, b.x, b.y, th, col);
        }
    }
}

/// A picture key for the three kinds: what the arrows around a hidden source do. One line: three little diagrams
/// (a centre with arrows going out, in, and around) each with its words.
fn survey_kind_key(x: f32, y: f32) {
    let items = [
        ("repeller: arrows point away from it", 0),
        ("attractor: arrows point toward it", 1),
        ("swirl: arrows go around it", 2),
    ];
    let mut x = x;
    for (words, which) in items {
        let (cx, cy) = (x + 14.0, y - 5.0);
        draw_circle(cx, cy, 2.5, WHITE);
        for i in 0..4 {
            let a = std::f32::consts::FRAC_PI_4 + i as f32 * std::f32::consts::FRAC_PI_2;
            let (dir, side) = (vec2(a.cos(), a.sin()), vec2(-a.sin(), a.cos()));
            let (from, to) = match which {
                0 => (vec2(cx, cy) + dir * 6.0, vec2(cx, cy) + dir * 14.0),
                1 => (vec2(cx, cy) + dir * 14.0, vec2(cx, cy) + dir * 6.0),
                _ => (
                    vec2(cx, cy) + dir * 10.0 - side * 4.5,
                    vec2(cx, cy) + dir * 10.0 + side * 5.5,
                ),
            };
            r::draw_arrow(from, to, alpha(WHITE, 0.85), 1.5, false);
        }
        text(words, x + 34.0, y, 16.0, gray());
        x += 34.0 + measure_text(words, None, 16, 1.0).width + 26.0;
    }
}

/// After the commit: a ring of arrows around the revealed source showing what it really does (out, in or around),
/// at 0.8 and 1.6 sigma, so a miss still shows how that kind looks.
fn survey_demo_ring(spec: &SurveySpec, src: V2, kind: SourceKind) {
    let term = kind.term(src, spec.k, spec.sigma);
    for rad in [0.8 * spec.sigma, 1.6 * spec.sigma] {
        for i in 0..8 {
            let a = i as f64 * std::f64::consts::TAU / 8.0 + 0.3;
            let p = src + vfield::v2(a.cos(), a.sin()) * rad;
            let v = term.eval(p, 0.0);
            if v.len() < 0.05 {
                continue;
            }
            let tip = p + v * ((v.len() * 0.6).clamp(0.12, 0.5) / v.len());
            r::draw_arrow(r::w2s(p), r::w2s(tip), alpha(WHITE, 0.6), 2.0, false);
        }
    }
}

/// The trail indices of the ticks that mark each second of a scout's flight (the trail is sampled every `dt`): a trail is
/// `seconds` long unless the scout reached the target or hit something first, so a shorter trail has fewer ticks.
fn tick_indices(len: usize, dt: f64, seconds: f64) -> Vec<(usize, usize)> {
    let per = (1.0 / dt).round() as usize;
    if per == 0 {
        return vec![];
    }
    (1..=(seconds.floor() as usize))
        .map(|sec| (sec, sec * per))
        .take_while(|&(_, i)| i < len)
        .collect()
}
/// One tick per second of a scout's flight along its trail, with a number every 2 s.
fn draw_time_ticks(trail: &[V2], dt: f64, seconds: f64, col: Color) {
    for (sec, i) in tick_indices(trail.len(), dt, seconds) {
        let p = r::w2s(trail[i]);
        let q = r::w2s(trail[i - 1]);
        let (dx, dy) = (p.x - q.x, p.y - q.y);
        let l = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / l, dx / l);
        let half = if sec % 2 == 0 { 7.0 } else { 4.0 };
        draw_line(
            p.x - nx * half,
            p.y - ny * half,
            p.x + nx * half,
            p.y + ny * half,
            2.0,
            col,
        );
        if sec % 2 == 0 {
            text(
                &format!("{sec}s"),
                p.x + nx * 12.0 - 7.0,
                p.y + ny * 12.0 + 5.0,
                14.0,
                col,
            );
        }
    }
}
/// A `Delay` or `Meet` option in the words on its buttons.
fn two_probe_option_text(spec: &ScoutSpec, opt: usize) -> String {
    match &spec.rules.act {
        ScoutAct::Delay { offsets, .. } => format!("{:+.1} s", offsets[opt]),
        ScoutAct::Meet { offsets, .. } => {
            let c = spec.decode(opt);
            let first = if matches!(&spec.rules.act, ScoutAct::Meet { sites, .. } if !sites.is_empty())
            {
                "spot"
            } else {
                "start"
            };
            format!("{first} {} with {:+.1} s", c[0] + 1, offsets[c[1]])
        }
        _ => spec.option_label(opt),
    }
}
/// An `Intercept` option as the player reads it: the pad and the launch delay.
fn intercept_option_text(spec: &ScoutSpec, opt: usize) -> String {
    let ScoutAct::Intercept { delays, .. } = &spec.rules.act else {
        return spec.option_label(opt);
    };
    let parts = spec.decode(opt);
    format!(
        "pad {} at {} s",
        (b'A' + parts[0] as u8) as char,
        delays[parts[1]]
    )
}
/// The line under the field of a scout level that says what the strip and the arrows are; for a delay level it also says
/// how long a scout flies and what the ticks on its trail are.
fn scout_legend(spec: &ScoutSpec) -> String {
    if spec.is_two_probe() {
        format!(
            "Strip: click to launch a scout. It flies {} s from the start of the clock; ticks mark each second. Yellow arrows: the push it felt.",
            spec.rules.scout_time
        )
    } else {
        "Shaded strip: where scouts may start. Click it to launch a scout. Yellow arrows: the push a scout felt from the hidden source.".to_string()
    }
}
/// Small arrows along a trail: the extra push the scout felt beyond the charted flow. They point away from the
/// source, so lines drawn back along them meet at it; a longer arrow is a stronger push.
fn survey_push(spec: &SurveySpec, traj: &Trajectory, col: Color, perps: bool) {
    // reading aids first, so the arrows sit on top of them
    if spec.rays && spec.typed() {
        // One family of lines at a time (P switches): lines along the arrows, or lines at right angles to them. A line
        // is as strong as its arrow, so the long arrows near the source speak loudest and weak ones barely show.
        for (p, push) in spec.push_samples_at(traj, 2.0 * PUSH_EVERY, PUSH_MIN) {
            let d = if perps { push.perp() } else { push } * (1.0 / push.len());
            let (a, b) = (r::w2s(p - d * 9.0), r::w2s(p + d * 9.0));
            draw_line(
                a.x,
                a.y,
                b.x,
                b.y,
                1.5,
                alpha(col, (push.len() as f32 * 0.4).clamp(0.08, 0.32)),
            );
        }
    } else if spec.rays {
        for (p, dir) in spec.push_rays(traj) {
            let (a, b) = (r::w2s(p), r::w2s(p + dir * spec.ray_length()));
            draw_line(
                a.x,
                a.y,
                b.x,
                b.y,
                1.5,
                alpha(col, if spec.paired() { 0.45 } else { 0.2 }),
            );
        }
    }
    for (p, push) in spec.push_samples(traj) {
        let len = (push.len() * 0.45).clamp(0.12, 0.7);
        let tip = p + push * (len / push.len());
        r::draw_arrow(r::w2s(p), r::w2s(tip), alpha(col, 0.9), 2.0, false);
    }
}

fn survey_frame(g: &mut SurveyGame, st: &mut St, inp: &Input, prefs: &Prefs) {
    let lvl = g.level.clone();
    let accent = chapter_color(Chapter::Survey);
    let flying = st.flying();
    let replay_all = st.anim.as_ref().is_some_and(|a| a.items.len() > 1);

    r::begin_area();
    // The cleared band goes under everything else, as opaque discs so that overlaps merge into one even tone.
    // Only finished trails clear anything; a scout still flying has not told us yet.
    let band_scouts = g.round().scouts.len();
    let animating = |i: usize| st.anim.is_some() && (replay_all || i + 1 == band_scouts);
    let band = survey_band(g, animating);
    let tone = r::bg();
    let tone = Color::new(tone.r + 0.035, tone.g + 0.045, tone.b + 0.07, 1.0);
    for (c, rad) in &band {
        let s = r::w2s(*c);
        draw_circle(s.x, s.y, *rad as f32 * r::PX, tone);
    }
    r::draw_field(&lvl.field, 0.0, prefs.grid, prefs.hc);
    r::draw_zone_frame(&g.spec.zone);
    {
        let rd = g.round();
        let n = rd.scouts.len();
        for (i, sc) in rd.scouts.iter().enumerate() {
            let col = survey_color(i, sc.free);
            // the newest scout (or all of them, on a replay) flies through the animation; older ones are static
            let animated = st.anim.is_some() && (replay_all || i + 1 == n);
            if !animated {
                r::draw_path(&sc.traj.points, col, 3.5);
                r::draw_chevrons(&sc.traj.points, col, 1.4);
                r::draw_marker_end(sc.traj.end(), col, "");
                survey_push(&g.spec, &sc.traj, col, st.perps);
            }
            r::draw_start(sc.start);
            let sp = r::w2s(sc.start);
            text(
                &if sc.free {
                    "F".to_string()
                } else {
                    format!("{}", i)
                },
                sp.x - 26.0,
                sp.y + 6.0,
                22.0,
                col,
            );
        }
        if let Some(a) = &st.anim {
            for (t, c) in &a.items {
                let pts = t.upto(a.time);
                r::draw_path(&pts, *c, 3.5);
                r::draw_chevrons(&pts, *c, 1.4);
                if a.time < t.duration() {
                    r::draw_probe(t.pos_at(a.time), *c);
                } else {
                    r::draw_marker_end(t.end(), *c, "");
                    survey_push(&g.spec, t, *c, st.perps);
                }
            }
        }
        if !g.finished() {
            if let Some(test) = &rd.test {
                for (i, (t, sc)) in test.trails.iter().zip(&rd.scouts).enumerate() {
                    dashed_path(&t.points, alpha(survey_color(i, sc.free), 0.9), 2.0);
                }
                for at in std::iter::once(test.at).chain(test.at2) {
                    let s = r::w2s(at);
                    draw_poly_lines(s.x, s.y, 4, 9.0, 0.0, 1.5, alpha(WHITE, 0.5));
                }
            }
        }
        for (slot, marker) in [rd.marker, rd.marker2].into_iter().enumerate() {
            if let Some(m) = marker {
                r::draw_estimate(m, g.spec.tol, accent);
                let s = r::w2s(m);
                if g.spec.paired() {
                    text(
                        if slot == 0 { "A" } else { "B" },
                        s.x + 14.0,
                        s.y - 12.0,
                        18.0,
                        alpha(accent, 0.95),
                    );
                } else if g.spec.typed() {
                    text(
                        rd.marker_kind.short(),
                        s.x + 14.0,
                        s.y - 12.0,
                        16.0,
                        alpha(accent, 0.9),
                    );
                }
            }
        }
        if let Some(src) = rd.revealed_source() {
            let sources: Vec<V2> = std::iter::once(src).chain(rd.revealed_partner()).collect();
            for &c in &sources {
                r::draw_source(c, g.spec.sigma);
            }
            if let Some(k) = rd.revealed_kind() {
                for &c in &sources {
                    survey_demo_ring(&g.spec, c, k);
                }
                if g.spec.typed() {
                    let s = r::w2s(src);
                    text(k.short(), s.x + 14.0, s.y + 24.0, 16.0, WHITE);
                }
            }
            // an arrow from each marker to the source it answered (the better of the two assignments)
            if let (Some(m1), Some(m2), 2) = (rd.marker, rd.marker2, sources.len()) {
                let (a, b) = (sources[0], sources[1]);
                let straight = m1.dist(a).max(m2.dist(b));
                let swapped = m1.dist(b).max(m2.dist(a));
                let (s1, s2) = if straight <= swapped { (a, b) } else { (b, a) };
                r::draw_arrow(r::w2s(m1), r::w2s(s1), alpha(WHITE, 0.7), 2.0, true);
                r::draw_arrow(r::w2s(m2), r::w2s(s2), alpha(WHITE, 0.7), 2.0, true);
            } else if let Some(m) = rd.marker {
                r::draw_arrow(r::w2s(m), r::w2s(src), alpha(WHITE, 0.7), 2.0, true);
            }
        }
    }
    // Placement preview under the mouse. A scout cannot be taken back, so show where it would start
    // (and whether the click would be refused) before it is spent. Only a level with the planning aid on
    // also shows a path (the charted one, with nothing hidden: see `survey_preview`).
    if !flying && !g.finished() && st.tool == Tool::Scout {
        let aim = if r::in_area(inp.mouse) {
            r::s2w(inp.mouse)
        } else {
            st.cur
        };
        survey_preview(g, aim);
    }
    if !flying && !g.finished() && r::in_area(inp.mouse) {
        survey_hover(g, st.tool, r::s2w(inp.mouse), accent, &band);
    }
    if !flying && !g.finished() {
        let c = r::w2s(st.cur);
        draw_line(c.x - 12.0, c.y, c.x + 12.0, c.y, 1.5, alpha(WHITE, 0.45));
        draw_line(c.x, c.y - 12.0, c.x, c.y + 12.0, 1.5, alpha(WHITE, 0.45));
    }
    r::end_area();
    if g.spec.typed() {
        survey_kind_key(r::AX, r::AY + r::AH + 24.0);
    } else {
        text(
            "Small arrows on a trail: the extra push the scout felt beyond the charted flow. They point away from the source.",
            r::AX,
            r::AY + r::AH + 24.0,
            16.0,
            gray(),
        );
    }
    let mut ly = r::AY + r::AH + 44.0;
    let aids = match (g.spec.rays, g.spec.band) {
        _ if g.spec.paired() && g.spec.rays => "Short lines run back along each arrow. Extend them: where they would meet is a source. From far away, two look like one.",
        _ if g.spec.typed() && g.spec.rays && st.perps => "Faint lines at right angles to each arrow: they meet at a swirl's centre. Press the Guide lines button (or P) to go back to lines along the arrows.",
        _ if g.spec.typed() && g.spec.rays => "Faint lines along each arrow: they meet at a repeller or an attractor. Guide lines button (P): lines at right angles instead (for a swirl).",
        (true, true) => "Faint lines run back along each arrow: where they cross is the source. Shaded: a source there would already have been felt.",
        (true, false) => "Faint lines run back along each arrow. Where they cross is the source.",
        (false, true) if g.spec.preview => "Pale dashes: where a scout released at the cursor would fly with nothing hidden. Shaded: a source there would already have been felt.",
        (false, true) => "Shaded: a source there would already have been felt.",
        (false, false) => "",
    };
    if !aids.is_empty() {
        ui::text_fit(aids, r::AX, ly, 16.0, r::AW, gray());
        ly += 20.0;
    }
    if g.round().test.is_some() && !g.finished() {
        text(
            if g.spec.paired() {
                "Thin dashes: what each scout would have done if the sources were at the small diamonds (your last test)."
            } else {
                "Thin dashes: what each scout would have done if the source were at the small diamond (your last test)."
            },
            r::AX,
            ly,
            16.0,
            gray(),
        );
    }

    // input
    if !flying && !g.finished() {
        if is_key_pressed(KeyCode::S) {
            st.tool = Tool::Scout;
        }
        if is_key_pressed(KeyCode::M) {
            st.tool = Tool::Marker;
        }
        if is_key_pressed(KeyCode::Tab) {
            st.tool = if st.tool == Tool::Scout {
                Tool::Marker
            } else {
                Tool::Scout
            };
        }
        let sp = if is_key_down(KeyCode::LeftShift) {
            0.8
        } else {
            3.5
        } * get_frame_time() as f64;
        let mut d = V2::ZERO;
        if is_key_down(KeyCode::Left) {
            d.x -= sp;
        }
        if is_key_down(KeyCode::Right) {
            d.x += sp;
        }
        if is_key_down(KeyCode::Up) {
            d.y += sp;
        }
        if is_key_down(KeyCode::Down) {
            d.y -= sp;
        }
        if d != V2::ZERO {
            st.cur = g.spec.zone.clamp(V2 {
                x: st.cur.x + d.x,
                y: st.cur.y + d.y,
            });
        }
        if inp.pressed && r::in_area(inp.mouse) {
            survey_place(g, st, r::s2w(inp.mouse));
        } else if space() {
            survey_place(g, st, st.cur);
        }
        if is_key_pressed(KeyCode::C) {
            survey_commit(g, st);
        }
        if is_key_pressed(KeyCode::T) {
            survey_test(g, st);
        }
        if g.spec.typed() && is_key_pressed(KeyCode::Y) {
            let _ = g.set_marker_kind(g.round().marker_kind.next());
        }
        if g.spec.typed() && g.spec.rays && is_key_pressed(KeyCode::P) {
            st.perps = !st.perps;
        }
    }

    // panel
    let mut y = panel_header(&lvl);
    let attempt = match g.spec.goal {
        SurveyGoal::Finds(n) if n > 1 => {
            format!("Attempt {} ({}/{})", g.attempts(), g.finds.min(n), n)
        }
        _ => format!("Attempt {}", g.attempts()),
    };
    text(
        &attempt,
        PX0 + PW - measure_text(&attempt, None, 18, 1.0).width,
        108.0,
        18.0,
        gray(),
    );
    if g.spec.goal == SurveyGoal::EachKind {
        // which kinds have been found: the level is complete when all three are
        let cw = (PW - 12.0) / 3.0;
        for f in 0..3 {
            let x = PX0 + f as f32 * (cw + 6.0);
            let found = g.found[f];
            if found {
                draw_rectangle(x, y + 4.0, cw, 24.0, alpha(accent, 0.35));
            }
            draw_rectangle_lines(
                x,
                y + 4.0,
                cw,
                24.0,
                1.5,
                if found { accent } else { gray() },
            );
            let name = SourceKind::FAMILY_NAMES[f];
            let w = measure_text(name, None, 16, 1.0).width;
            text(
                name,
                x + (cw - w) / 2.0,
                y + 21.0,
                16.0,
                if found { WHITE } else { gray() },
            );
        }
        y += 34.0;
    }
    let intro = if g.spec.paired() {
        "Two hidden sources push the flow away from themselves. Mark both: each marker must be within 0.6 of a different source."
    } else if g.spec.goal == SurveyGoal::EachKind {
        "A hidden source pushes away, pulls in, or pushes sideways. Find one of each kind. Y sets the marker's kind."
    } else if g.spec.typed() && g.spec.band && !g.spec.rays {
        "The source may push away, pull in, or push sideways. Shaded ground is ruled out. No guide lines: extend the arrows yourself. Y sets the marker's kind."
    } else if g.spec.band && !g.spec.rays {
        // the third level: say what is new, in about the same space
        "A hidden source pushes the flow away from itself. Scouts show what it did to them. Shaded ground is ruled out. No guide lines now: extend the arrows yourself."
    } else {
        "A hidden source pushes the flow away from itself. The arrows show only the charted background: scouts show what the current really does."
    };
    y = wrap(intro, PX0, y + 8.0, PW, 17.0, gray());
    y += 10.0;
    text("Scouts left", PX0, y + 14.0, 19.0, WHITE);
    for i in 0..g.spec.budget {
        let (cx, cy) = (PX0 + 130.0 + i as f32 * 28.0, y + 8.0);
        if i < g.scouts_left() {
            draw_circle(cx, cy, 10.0, accent);
        } else {
            draw_circle_lines(cx, cy, 10.0, 2.0, gray());
        }
    }
    y += 34.0;
    let live = !flying && !g.finished();
    let half = (PW - 8.0) / 2.0;
    let sc = ui::button(
        inp,
        Rect::new(PX0, y, half, 36.0),
        "Scout (S)",
        live,
        if st.tool == Tool::Scout {
            accent
        } else {
            rgb(90, 96, 118)
        },
    );
    let mk = ui::button(
        inp,
        Rect::new(PX0 + half + 8.0, y, half, 36.0),
        "Marker (M)",
        live,
        if st.tool == Tool::Marker {
            accent
        } else {
            rgb(90, 96, 118)
        },
    );
    if sc {
        st.tool = Tool::Scout;
    }
    if mk {
        st.tool = Tool::Marker;
    }
    y += 46.0;
    y = wrap(
        if st.tool == Tool::Scout {
            "Release scouts near where you suspect the source: a trail only bends close to it."
        } else {
            if g.spec.paired() {
                "Click to place marker A, again for B. Then a click moves the nearer one."
            } else {
                "Click to place the estimate; click again to move it."
            }
        },
        PX0,
        y,
        PW,
        17.0,
        WHITE,
    );
    y += 16.0;
    if g.spec.paired() {
        for (slot, marker) in [g.round().marker, g.round().marker2]
            .into_iter()
            .enumerate()
        {
            let name = if slot == 0 { "A" } else { "B" };
            let at = y + 14.0 + slot as f32 * 22.0;
            match marker {
                Some(m) => text(
                    &format!("Marker {}: ({:.1}, {:.1})", name, m.x, m.y),
                    PX0,
                    at,
                    19.0,
                    WHITE,
                ),
                None => text(
                    &format!("Marker {}: not placed", name),
                    PX0,
                    at,
                    19.0,
                    gray(),
                ),
            }
        }
        y += 22.0;
    } else {
        match g.round().marker {
            Some(m) => text(
                &format!("Marker: ({:.1}, {:.1})", m.x, m.y),
                PX0,
                y + 14.0,
                19.0,
                WHITE,
            ),
            None => text("Marker: not placed", PX0, y + 14.0, 19.0, gray()),
        }
    }
    y = if g.spec.paired() {
        // the tolerance rule is in the intro; no room here for a second explanation next to two marker lines
        y + 26.0
    } else if g.spec.typed() {
        // room for the kind button: the tolerance is given in the result instead
        y + 46.0
    } else {
        wrap(
            &format!("Counts as found within {:.2} of the source.", g.spec.tol),
            PX0,
            y + 40.0,
            PW,
            17.0,
            gray(),
        )
    };
    let ready =
        live && g.round().marker.is_some() && (!g.spec.paired() || g.round().marker2.is_some());
    if ui::button(
        inp,
        Rect::new(PX0, y + 8.0, PW, 42.0),
        "Commit position (C)",
        ready,
        accent,
    ) {
        survey_commit(g, st);
    }
    y += 62.0;
    if live && g.spec.typed() {
        let label = format!("Marker kind (Y): {}", g.round().marker_kind.short());
        if ui::button(inp, Rect::new(PX0, y, PW, 34.0), &label, true, accent) {
            let _ = g.set_marker_kind(g.round().marker_kind.next());
        }
        y += 44.0;
        if g.spec.rays {
            let label = format!(
                "Guide lines (P): {}",
                if st.perps { "across" } else { "along" }
            );
            if ui::button(
                inp,
                Rect::new(PX0, y, PW, 34.0),
                &label,
                true,
                rgb(90, 96, 118),
            ) {
                st.perps = !st.perps;
            }
            y += 44.0;
        }
    }
    if live {
        let label = format!("Test estimate (T): {} left", g.tests_left());
        let testable =
            g.round().marker.is_some() && (!g.spec.paired() || g.round().marker2.is_some());
        if ui::button(
            inp,
            Rect::new(PX0, y, PW, 34.0),
            &label,
            testable,
            rgb(90, 96, 118),
        ) {
            survey_test(g, st);
        }
        y += 44.0;
    }
    if let (Some(a), Some(b)) = (g.round().revealed_source(), g.round().revealed_partner()) {
        wrap(
            &format!(
                "The sources were at ({:.1}, {:.1}) and ({:.1}, {:.1}). Press R for the next pair.",
                a.x, a.y, b.x, b.y
            ),
            PX0,
            y,
            PW,
            17.0,
            WHITE,
        );
    } else if let Some(src) = g.round().revealed_source() {
        let what = if g.spec.typed() {
            format!(
                "The source was a {} at",
                g.round().revealed_kind().map_or("source", |k| k.name())
            )
        } else {
            "The source was at".to_string()
        };
        wrap(
            &format!(
                "{} ({:.1}, {:.1}). Press R for a new hidden position.",
                what, src.x, src.y
            ),
            PX0,
            y,
            PW,
            17.0,
            WHITE,
        );
    }
}

// ------------------------------------------------------------------ SHAPE
fn shape_result(o: Outcome) -> &'static str {
    match o {
        Outcome::Reached(_) => "reached the target",
        Outcome::Hazard(_) => "hit the obstacle",
        Outcome::Boundary => "left the field",
        Outcome::Timeout => "ran out of time",
        Outcome::Stalled => "came to rest",
        Outcome::Invalid => "hit a numerical fault",
    }
}

fn shape_kind_words(k: SourceKind) -> &'static str {
    match k {
        SourceKind::Repeller => "pushes the flow away from itself",
        SourceKind::Attractor => "pulls the flow toward itself",
        SourceKind::SwirlCcw => "pushes the flow sideways, counter-clockwise around itself",
        SourceKind::SwirlCw => "pushes the flow sideways, clockwise around itself",
    }
}

/// Arrows around `(cx, cy)` showing what a kind of source does: out, in, or around (counter-clockwise on the
/// screen for `SwirlCcw`, as the world turns).
fn shape_glyph(cx: f32, cy: f32, kind: SourceKind, col: Color, inner: f32, outer: f32) {
    for i in 0..4 {
        let a = std::f32::consts::FRAC_PI_4 + i as f32 * std::f32::consts::FRAC_PI_2;
        let (dir, side) = (vec2(a.cos(), a.sin()), vec2(-a.sin(), a.cos()));
        let mid = (inner + outer) * 0.5;
        let half = (outer - inner) * 0.5;
        let c = vec2(cx, cy);
        let (from, to) = match kind {
            SourceKind::Repeller => (c + dir * inner, c + dir * outer),
            SourceKind::Attractor => (c + dir * outer, c + dir * inner),
            // `side` turns clockwise on a y-down screen, so counter-clockwise is its negative
            SourceKind::SwirlCcw => (c + dir * mid + side * half, c + dir * mid - side * half),
            SourceKind::SwirlCw => (c + dir * mid - side * half, c + dir * mid + side * half),
        };
        r::draw_arrow(from, to, col, 2.0, false);
    }
}

/// A placed (or about-to-be-placed) source: its influence ring, a disc and the kind's arrows.
fn draw_shape_source(
    influence: f64,
    p: V2,
    kind: SourceKind,
    col: Color,
    selected: bool,
    ghost: bool,
) {
    let s = r::w2s(p);
    let a = if ghost { 0.45 } else { 1.0 };
    let rad = influence as f32 * r::PX;
    for k in (0..48).step_by(2) {
        let (a0, a1) = (
            k as f32 / 48.0 * std::f32::consts::TAU,
            (k + 1) as f32 / 48.0 * std::f32::consts::TAU,
        );
        draw_line(
            s.x + rad * a0.cos(),
            s.y + rad * a0.sin(),
            s.x + rad * a1.cos(),
            s.y + rad * a1.sin(),
            1.5,
            alpha(col, 0.45 * a),
        );
    }
    draw_circle(s.x, s.y, 9.0, alpha(BLACK, a));
    draw_circle(s.x, s.y, 7.0, alpha(col, a));
    shape_glyph(s.x, s.y, kind, alpha(WHITE, 0.9 * a), 13.0, 24.0);
    if selected {
        draw_circle_lines(s.x, s.y, 30.0, 2.0, alpha(WHITE, 0.85));
    }
}

fn shape_frame(g: &mut ShapeGame, st: &mut St, inp: &Input, prefs: &Prefs) {
    let lvl = g.level().clone();
    let accent = chapter_color(Chapter::Shape);
    let flying = st.flying();
    let spec = g.spec.clone();
    let multi_kind = spec.kinds.len() > 1;
    let mouse_w = r::s2w(inp.mouse);
    let over = r::in_area(inp.mouse);

    // ---- input (before drawing, so this frame already shows the edit)
    let mut edited = false;
    if !flying {
        for (i, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4]
            .iter()
            .enumerate()
        {
            if is_key_pressed(*key) {
                let _ = g.select(i);
            }
        }
        if is_key_pressed(KeyCode::Tab) {
            g.cycle_kind();
        }
        // keyboard cursor, as in Survey
        let step = if is_key_down(KeyCode::LeftShift) {
            0.25
        } else {
            1.2
        } * get_frame_time() as f64;
        let mut d = V2::ZERO;
        if is_key_down(KeyCode::Left) {
            d.x -= step;
        }
        if is_key_down(KeyCode::Right) {
            d.x += step;
        }
        if is_key_down(KeyCode::Up) {
            d.y += step;
        }
        if is_key_down(KeyCode::Down) {
            d.y -= step;
        }
        if d != V2::ZERO {
            st.cur = lvl.bounds.clamp(st.cur + d);
        }
        let mut place_at: Option<V2> = None;
        let marker = shape_slot_under(&spec, inp.mouse);
        if inp.pressed && over && marker.is_some() {
            // a numbered start marker (levels with `start_slots` only): start from it, place nothing
            edited |= marker.is_some_and(|i| g.set_slot(i));
        } else if inp.pressed && over {
            st.cur = mouse_w;
            if let Some(i) = g.source_at(mouse_w, 0.35) {
                st.drag = Some(i);
                st.shape_sel = Some(i);
            } else {
                place_at = Some(mouse_w);
            }
        }
        if is_key_pressed(KeyCode::P) {
            // from the keyboard: place at the cursor, or (when no sources are left) move the selected source there
            place_at = Some(st.cur);
        }
        if let Some(p) = place_at {
            match g.place(p) {
                Ok(i) => {
                    st.shape_sel = Some(i);
                    edited = true;
                }
                Err(vfield::modes::ShapePlaceError::Full)
                    if st.shape_sel.is_some() && g.source_at(p, 0.35).is_none() && !inp.pressed =>
                {
                    let i = st.shape_sel.unwrap().min(g.sources.len() - 1);
                    match g.move_source(i, p) {
                        Ok(()) => edited = true,
                        Err(e) => {
                            st.msg = e.message();
                            st.good = Some(false);
                        }
                    }
                }
                Err(e) => {
                    st.msg = e.message();
                    st.good = Some(false);
                }
            }
        }
        if let Some(i) = st.drag {
            if inp.down {
                if over && g.move_source(i, mouse_w).is_ok() {
                    edited = true;
                }
            } else {
                st.drag = None;
            }
        }
        let remove = is_key_pressed(KeyCode::Delete)
            || is_key_pressed(KeyCode::Backspace)
            || is_key_pressed(KeyCode::X);
        if remove {
            if let Some(i) = st.shape_sel.filter(|i| *i < g.sources.len()) {
                g.remove(i);
                st.shape_sel = None;
                st.drag = None;
                edited = true;
            }
        }
        if is_mouse_button_pressed(MouseButton::Right) && over {
            if let Some(i) = g.source_at(mouse_w, 0.35) {
                g.remove(i);
                st.shape_sel = None;
                st.drag = None;
                edited = true;
            }
        }
        if edited {
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
    }
    if st.shape_sel.is_some_and(|i| i >= g.sources.len()) {
        st.shape_sel = None;
    }

    // ---- drawing
    r::begin_area();
    // The arrows are the *combined* field, so a placed or dragged source visibly reshapes them. No path is drawn
    // for the player before a launch: only what has already been flown is shown.
    let flat = g.field();
    // In a level with a launch phase the arrows show the field at that clock (and move on as the probe flies).
    let ft = match (spec.period, &st.anim, flying) {
        (Some(_), Some(a), true) => g.phase + a.time.min(a.dur()),
        (Some(_), _, _) => g.phase,
        (None, _, _) => 0.0,
    };
    r::draw_field(&flat, ft, prefs.grid, prefs.hc);
    for z in &spec.zones {
        let b = z.bbox();
        if b.width() * b.height() < 0.4 * lvl.bounds.width() * lvl.bounds.height() {
            r::draw_zone(z);
        } else {
            r::draw_zone_frame(z);
        }
    }
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    // the markers follow this frame's input, so read the chosen slot from the game and not from the copy
    if g.spec.slots.is_empty() {
        r::draw_start(spec.start);
    } else {
        draw_shape_slots(&g.spec, inp, !flying);
    }
    let forecast = spec.forecast.is_some();
    st.msg_in_field = forecast;
    if forecast {
        draw_shape_forecast_marks(g, accent);
    }
    let keep = if st.anim.is_some() {
        g.attempts.len().saturating_sub(1)
    } else {
        g.attempts.len()
    };
    let shown = if forecast { g.attempts.len() } else { 3 };
    for (i, a) in g.attempts[..keep].iter().enumerate().rev().take(shown) {
        if forecast {
            r::draw_path(&a.traj.points, alpha(r::run_color(i), 0.75), 2.0);
            for src in &a.sources {
                let sp = r::w2s(src.pos);
                shape_glyph(sp.x, sp.y, src.kind, r::run_color(i), 4.0, 9.0);
                text(
                    &format!("#{}", i + 1),
                    sp.x + 11.0,
                    sp.y + 5.0,
                    15.0,
                    r::run_color(i),
                );
            }
        } else {
            r::draw_path(&a.traj.points, alpha(r::c_probe(), 0.22), 2.0);
        }
    }
    draw_anim(st);
    for (i, src) in g.sources.iter().enumerate() {
        draw_shape_source(
            spec.influence_radius(),
            src.pos,
            src.kind,
            accent,
            st.shape_sel == Some(i),
            false,
        );
        if multi_kind {
            let sp = r::w2s(src.pos);
            text(
                src.kind.short(),
                sp.x + 14.0,
                sp.y - 30.0,
                16.0,
                alpha(accent, 0.95),
            );
        }
    }
    // what a click would do here
    let mut hover_note = String::new();
    if !flying {
        let aim = if over { mouse_w } else { st.cur };
        let on_source = g.source_at(aim, 0.35).is_some();
        let on_marker = over && shape_slot_under(&spec, inp.mouse).is_some();
        if !on_source && !on_marker && st.drag.is_none() {
            match g.can_place(aim) {
                Ok(()) => {
                    draw_shape_source(spec.influence_radius(), aim, g.kind(), accent, false, true)
                }
                Err(e) => {
                    let s = r::w2s(aim);
                    draw_line(
                        s.x - 8.0,
                        s.y - 8.0,
                        s.x + 8.0,
                        s.y + 8.0,
                        2.5,
                        alpha(r::c_hazard(), 0.9),
                    );
                    draw_line(
                        s.x - 8.0,
                        s.y + 8.0,
                        s.x + 8.0,
                        s.y - 8.0,
                        2.5,
                        alpha(r::c_hazard(), 0.9),
                    );
                    hover_note = e.message();
                }
            }
        }
        let c = r::w2s(st.cur);
        draw_line(c.x - 12.0, c.y, c.x + 12.0, c.y, 1.5, alpha(WHITE, 0.45));
        draw_line(c.x, c.y - 12.0, c.x, c.y + 12.0, 1.5, alpha(WHITE, 0.45));
    }
    r::end_area();
    if spec.period.is_some() {
        text("Click: place a source.  Drag: move it.  Del, X or right-click: remove it.  No path is shown until you launch.", r::AX, r::AY + r::AH + 12.0, 15.0, gray());
    } else {
        text(
            "Dashed ring: how far a source visibly changes the arrows. Dashed frame or shading: where sources may go. No path is shown until you launch.",
            r::AX,
            r::AY + r::AH + 24.0,
            16.0,
            gray(),
        );
        text("Click: place a source.   Drag: move it.   Del, X or right-click: remove it.   Arrows move the cursor, P places at it.   1-4 or Tab: kind.", r::AX, r::AY + r::AH + 46.0, 16.0, gray());
    }

    // ---- panel
    let mut y = panel_header(&lvl);
    if forecast {
        if shape_forecast_panel(g, st, inp, y, flying) {
            shape_launch(g, st);
        }
        return;
    }
    y = wrap(
        "Place sources to bend the flow, then launch the probe.",
        PX0,
        y + 8.0,
        PW,
        16.0,
        gray(),
    );
    y += 8.0;
    if !spec.slots.is_empty() {
        y = shape_slot_buttons(g, st, inp, y, !flying);
    }
    if multi_kind {
        for (i, k) in spec.kinds.iter().enumerate() {
            let rr = Rect::new(PX0, y, PW, 26.0);
            let sel = g.sel == i;
            let hot = !flying && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { accent } else { rgb(70, 74, 86) },
            );
            shape_glyph(rr.x + 16.0, rr.y + 13.0, *k, WHITE, 4.0, 9.0);
            text(
                &format!("{}  {}", i + 1, k.short()),
                rr.x + 36.0,
                rr.y + 19.0,
                18.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                let _ = g.select(i);
            }
            y += 29.0;
        }
        y = wrap(
            &format!("A {} {}.", g.kind().short(), shape_kind_words(g.kind())),
            PX0,
            y + 14.0,
            PW,
            17.0,
            WHITE,
        );
    } else {
        shape_glyph(PX0 + 14.0, y + 14.0, g.kind(), WHITE, 5.0, 11.0);
        text(
            &format!("Source: {}", g.kind().short()),
            PX0 + 36.0,
            y + 20.0,
            19.0,
            WHITE,
        );
        y = wrap(
            &format!("A {} {}.", g.kind().short(), shape_kind_words(g.kind())),
            PX0,
            y + 38.0,
            PW,
            17.0,
            gray(),
        );
    }
    y += 10.0;
    text("Sources", PX0, y + 14.0, 19.0, WHITE);
    for i in 0..spec.max_sources {
        let (cx, cy) = (PX0 + 100.0 + i as f32 * 28.0, y + 8.0);
        if i < g.sources.len() {
            draw_circle(cx, cy, 10.0, accent);
        } else {
            draw_circle_lines(cx, cy, 10.0, 2.0, gray());
        }
    }
    y += 34.0;
    let half = (PW - 8.0) / 2.0;
    let can_remove = !flying && st.shape_sel.is_some();
    if ui::button(
        inp,
        Rect::new(PX0, y, half, 32.0),
        "Remove (Del)",
        can_remove,
        rgb(90, 96, 118),
    ) {
        if let Some(i) = st.shape_sel {
            g.remove(i);
            st.shape_sel = None;
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
    }
    if ui::button(
        inp,
        Rect::new(PX0 + half + 8.0, y, half, 32.0),
        "Clear all",
        !flying && !g.sources.is_empty(),
        rgb(90, 96, 118),
    ) {
        g.clear();
        st.shape_sel = None;
        st.anim = None;
        st.msg.clear();
        st.good = None;
    }
    y += 40.0;
    if !hover_note.is_empty() && st.msg.is_empty() {
        y = wrap(
            &hover_note,
            PX0,
            y + 4.0,
            PW,
            16.0,
            alpha(r::c_hazard(), 1.0),
        );
    }
    if let Some((lo, hi)) = g.intensity_range() {
        y += 4.0;
        text(
            &format!("Background intensity: {:.2}", g.intensity),
            PX0,
            y + 14.0,
            19.0,
            WHITE,
        );
        let mut v = g.intensity;
        if ui::slider(
            inp,
            Rect::new(PX0, y + 24.0, PW, 16.0),
            &mut v,
            lo,
            hi,
            r::c_zone(),
        ) && !flying
        {
            g.set_intensity(v);
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
        if !flying && is_key_pressed(KeyCode::Minus) {
            g.set_intensity(g.intensity - 0.1);
            st.anim = None;
        }
        if !flying && is_key_pressed(KeyCode::Equal) {
            g.set_intensity(g.intensity + 0.1);
            st.anim = None;
        }
        y = wrap(
            "Sources ignore the dial: only the background changes.",
            PX0,
            y + 50.0,
            PW,
            15.0,
            gray(),
        );
    }
    if let Some(per) = g.period() {
        y = wrap(&format!("Launch phase {:.1} s. Click the timeline below, or press , and .   Sources do not pulse.", g.phase), PX0, y + 8.0, PW, 16.0, WHITE);
        if !flying {
            if is_key_pressed(KeyCode::Comma) {
                g.set_phase(g.phase - 0.25);
                st.anim = None;
            }
            if is_key_pressed(KeyCode::Period) {
                g.set_phase(g.phase + 0.25);
                st.anim = None;
            }
        }
        let marks: Vec<(f64, bool)> = g.attempts.iter().map(|a| (a.phase, a.success)).collect();
        if let Some(p) = ui::timeline(
            inp,
            Rect::new(r::AX, 752.0, r::AW, 28.0),
            per,
            ft,
            &marks,
            "Launch phase (triangle = reached, cross = missed)",
        ) {
            if !flying {
                g.set_phase(p);
                st.anim = None;
                st.msg.clear();
                st.good = None;
            }
        }
    }
    y += 8.0;
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 44.0),
        "Launch (Space)",
        !flying,
        accent,
    );
    text(
        &format!("Launches: {}", g.attempts.len()),
        PX0,
        y + 66.0,
        18.0,
        gray(),
    );
    if (go || space()) && !flying {
        shape_launch(g, st);
    }
}

/// The one place the Shape screen flies a probe: the Launch button or Space.
/// The numbered start marker under the mouse, if any (levels with `start_slots` only).
fn shape_slot_under(spec: &ShapeSpec, mouse: Vec2) -> Option<usize> {
    (0..spec.slots.len())
        .filter(|&i| r::w2s(spec.slots[i]).distance(mouse) < 12.0)
        .min_by(|&a, &b| {
            r::w2s(spec.slots[a])
                .distance(mouse)
                .total_cmp(&r::w2s(spec.slots[b]).distance(mouse))
        })
}

/// The numbered start markers on the field; the chosen one is larger and filled in the chapter's colour.
fn draw_shape_slots(spec: &ShapeSpec, inp: &Input, can_choose: bool) {
    let accent = chapter_color(Chapter::Shape);
    let hover = shape_slot_under(spec, inp.mouse).filter(|_| can_choose);
    for (i, &p) in spec.slots.iter().enumerate() {
        let c = r::w2s(p);
        let chosen = i == spec.slot;
        let col = if chosen {
            accent
        } else if hover == Some(i) {
            WHITE
        } else {
            gray()
        };
        draw_poly_lines(
            c.x,
            c.y,
            4,
            if chosen { 11.0 } else { 8.0 },
            0.0,
            if chosen || hover == Some(i) { 3.0 } else { 1.5 },
            col,
        );
        text(&(i + 1).to_string(), c.x + 13.0, c.y + 5.0, 15.0, col);
    }
}

/// The same choice as numbered buttons in the panel, in rows of seven. Returns the height below them.
fn shape_slot_buttons(
    g: &mut ShapeGame,
    st: &mut St,
    inp: &Input,
    y: f32,
    can_choose: bool,
) -> f32 {
    let accent = chapter_color(Chapter::Shape);
    text("Start from", PX0, y + 14.0, 18.0, WHITE);
    let per_row = 7usize;
    let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
    let n = g.spec.slots.len();
    for i in 0..n {
        let rr = Rect::new(
            PX0 + (i % per_row) as f32 * (bw + 6.0),
            y + 20.0 + (i / per_row) as f32 * 28.0,
            bw,
            24.0,
        );
        let sel = g.spec.slot == i;
        let hot = can_choose && rr.contains(inp.mouse);
        draw_rectangle(
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            if sel {
                alpha(accent, 0.30)
            } else if hot {
                rgb(54, 62, 82)
            } else {
                rgb(36, 41, 56)
            },
        );
        draw_rectangle_lines(
            rr.x,
            rr.y,
            rr.w,
            rr.h,
            2.0,
            if sel { accent } else { rgb(70, 74, 86) },
        );
        text(
            &(i + 1).to_string(),
            rr.x + 12.0,
            rr.y + 18.0,
            17.0,
            if sel { WHITE } else { gray() },
        );
        if hot && inp.pressed && g.set_slot(i) {
            st.anim = None;
            st.msg.clear();
            st.good = None;
        }
    }
    y + 28.0 + n.div_ceil(per_row) as f32 * 28.0
}

fn shape_launch(g: &mut ShapeGame, st: &mut St) {
    if let Some(why) = g.refusal() {
        st.msg = why;
        st.good = Some(false);
        return;
    }
    let a = g.launch().clone();
    st.anim = Some(Anim::new(vec![(a.traj.clone(), r::c_probe())]));
    if g.spec.forecast.is_some() {
        st.good = None;
        st.msg = format!(
            "Test {}: the probe {}.",
            g.attempts.len(),
            shape_result(a.traj.outcome)
        );
        if let vfield::sim::Outcome::Reached(e) = a.traj.outcome {
            st.msg = format!(
                "Test {}: the probe left by gate {}.",
                g.attempts.len(),
                g.level().regions[e].label
            );
        }
        return;
    }
    st.good = Some(a.success);
    st.msg = if a.success {
        "Success! The probe reached the target.".into()
    } else if a.sources.is_empty() {
        format!(
            "With no sources the probe {}. Change the field and launch again.",
            shape_result(a.traj.outcome)
        )
    } else {
        format!(
            "The probe {}. Change the field and launch again.",
            shape_result(a.traj.outcome)
        )
    };
}

/// Shape + Predict: the refused bands for the selected kind (both sides of the stream) and the sources to forecast.
fn draw_shape_forecast_marks(g: &ShapeGame, accent: Color) {
    let Some(f) = g.spec.forecast.as_ref() else {
        return;
    };
    let zone = g.spec.zones[0].bbox();
    let h0 = g.spec.start.y;
    for t in g.targets().iter().filter(|t| t.kind == g.kind()) {
        for side in [-1.0, 1.0] {
            let mid = h0 + side * (t.pos.y - h0).abs();
            let top = r::w2s(vfield::v2(zone.min.x, mid + f.guard));
            let bottom = r::w2s(vfield::v2(zone.max.x, mid - f.guard));
            draw_rectangle(
                top.x,
                top.y,
                bottom.x - top.x,
                bottom.y - top.y,
                alpha(r::c_hazard(), 0.13),
            );
        }
    }
    for (i, t) in g.targets().iter().enumerate() {
        let s = r::w2s(t.pos);
        draw_circle_lines(s.x, s.y, 15.0, 2.5, accent);
        shape_glyph(s.x, s.y, t.kind, WHITE, 4.0, 9.0);
        text(
            &format!("{}: {}", i + 1, t.kind.short()),
            s.x + 18.0,
            s.y - 10.0,
            16.0,
            WHITE,
        );
    }
}

/// The side panel of a Shape forecast level. Returns true when the player asks for a test run.
fn shape_forecast_panel(g: &mut ShapeGame, st: &mut St, inp: &Input, y: f32, flying: bool) -> bool {
    let accent = chapter_color(Chapter::Shape);
    let targets = g.targets();
    if st.exp_forecast.len() != targets.len() || st.exp_forecast_attempt != g.set {
        st.exp_forecast = vec![None; targets.len()];
        st.exp_forecast_attempt = g.set;
    }
    let mut y = wrap(
        "Test sources, then name the exit gate for each ringed source. Red: refused for this kind.",
        PX0,
        y + 6.0,
        PW,
        15.0,
        gray(),
    );
    y += 6.0;
    let half = (PW - 8.0) / 2.0;
    for (i, k) in g.spec.kinds.clone().iter().enumerate() {
        let rr = Rect::new(PX0 + i as f32 * (half + 8.0), y, half, 28.0);
        let col = if g.sel == i { accent } else { rgb(90, 96, 118) };
        if ui::button(inp, rr, k.short(), !flying, col) {
            let _ = g.select(i);
        }
    }
    y += 36.0;
    let left = g.tests_left().unwrap_or(0);
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 36.0),
        &format!("Test (Space): {left} left"),
        !flying && left > 0 && !g.answered,
        accent,
    );
    y += 44.0;
    for (i, a) in g.attempts.iter().enumerate() {
        let gate = match a.traj.outcome {
            vfield::sim::Outcome::Reached(e) => g.level().regions[e].label,
            _ => '-',
        };
        if let Some(s) = a.sources.first() {
            text(
                &format!(
                    "#{} {} height {:+.2}: {}",
                    i + 1,
                    s.kind.short(),
                    s.pos.y - g.spec.start.y,
                    gate
                ),
                PX0,
                y + 14.0,
                15.0,
                r::run_color(i),
            );
        }
        y += 19.0;
    }
    y = y.max(380.0);
    text("Your forecast (gate)", PX0, y + 10.0, 15.0, gray());
    y += 18.0;
    let exits = g.level().exits();
    let n = exits.len() as f32;
    let label_w = 22.0;
    let bw = (PW - label_w - 2.0 * (n - 1.0)) / n;
    let can = g.can_forecast() && !flying;
    for (t, target) in targets.iter().enumerate() {
        text(&format!("{}", t + 1), PX0 + 4.0, y + 18.0, 17.0, WHITE);
        for (k, &e) in exits.iter().enumerate() {
            let rect = Rect::new(PX0 + label_w + k as f32 * (bw + 2.0), y + 1.0, bw, 24.0);
            let sel = st.exp_forecast[t] == Some(k);
            let label = g.level().regions[e].label.to_string();
            let col = if sel { good_c() } else { rgb(120, 130, 160) };
            if ui::button(inp, rect, &label, can, col) {
                st.exp_forecast[t] = Some(k);
            }
        }
        text(
            &format!(
                "{} at {:+.2}",
                target.kind.short(),
                target.pos.y - g.spec.start.y
            ),
            PX0 + label_w,
            y + 40.0,
            13.0,
            gray(),
        );
        y += 46.0;
    }
    let ready = can && st.exp_forecast.iter().all(|c| c.is_some());
    if ui::button(
        inp,
        Rect::new(PX0, y, half, 30.0),
        "Submit",
        ready,
        good_c(),
    ) {
        let gates: Vec<usize> = st.exp_forecast.iter().flatten().copied().collect();
        if let Some(ok) = g.forecast(&gates) {
            st.good = Some(ok);
            st.msg = if ok {
                "Confirmed. Every forecast matches the simulation.".into()
            } else {
                "At least one forecast is wrong. Press New forecast for a new set.".into()
            };
        }
    }
    if ui::button(
        inp,
        Rect::new(PX0 + half + 8.0, y, half, 30.0),
        "New forecast",
        !flying,
        rgb(120, 130, 160),
    ) {
        g.new_forecast();
        st.shape_sel = None;
        st.anim = None;
        st.msg.clear();
        st.good = None;
    }
    if !g.answered && g.attempts.len() < 2 {
        text("Run at least 2 tests first.", PX0, y + 46.0, 13.0, gray());
    }
    go || (space() && !flying)
}

// ------------------------------------------------------------------ SYNCHRONIZE
const SYNC_NAMES: [&str; 3] = ["A", "B", "C"];
/// The playback runs this many times faster than the field clock.
const SYNC_SPEED: f64 = 3.0;
/// The timeline strip under the play area.
const TL_Y: f32 = 726.0;
const TL_LANE: f32 = 18.0;

fn sync_color(i: usize) -> Color {
    [rgb(86, 180, 233), rgb(240, 200, 60), rgb(204, 121, 167)][i % 3]
}

/// Seconds shown on the timeline: every release, plus time for the slowest flight.
fn sync_axis(spec: &SyncSpec) -> f64 {
    spec.max_delay + 10.0
}
fn sync_tx(spec: &SyncSpec, t: f64) -> f32 {
    r::AX + (t / sync_axis(spec)) as f32 * r::AW
}
fn sync_t_at(spec: &SyncSpec, x: f32) -> f64 {
    ((x - r::AX) / r::AW) as f64 * sync_axis(spec)
}

fn sync_region_word(l: &Level, region: usize) -> &'static str {
    match l.regions[region].kind {
        vfield::sim::RegionKind::Target => "the target",
        _ => "the gate",
    }
}

/// One condition in words: who got where, when, and whether that is allowed. Early and late are stated, the fix is not.
fn sync_cond_text(l: &Level, c: &SyncCondResult) -> (String, bool) {
    let (a, b) = (SYNC_NAMES[c.cond.a], SYNC_NAMES[c.cond.b]);
    let (Some(off), Some(miss)) = (c.offset(), c.miss()) else {
        let who = if c.at_a.is_none() { a } else { b };
        let reg = if c.at_a.is_none() {
            c.cond.ra
        } else {
            c.cond.rb
        };
        return (
            format!(
                "Probe {who} never reached {}, so there is nothing to compare.",
                sync_region_word(l, reg)
            ),
            false,
        );
    };
    let allowed = if (c.cond.lo + c.cond.hi).abs() < 1e-9 {
        format!("within {:.1} s", c.cond.hi)
    } else {
        format!("{:.1} to {:.1} s after", c.cond.lo, c.cond.hi)
    };
    let when = if off >= 0.0 {
        format!("{:.1} s after", off)
    } else {
        format!("{:.1} s before", -off)
    };
    let place = if c.cond.ra == c.cond.rb {
        format!("reached {}", sync_region_word(l, c.cond.rb))
    } else {
        format!(
            "reached {} (probe {a} reached {})",
            sync_region_word(l, c.cond.rb),
            sync_region_word(l, c.cond.ra)
        )
    };
    let verdict = if miss == 0.0 {
        "in sync".to_string()
    } else if miss > 0.0 {
        format!("{:.1} s too late", miss)
    } else {
        format!("{:.1} s too early", -miss)
    };
    (
        format!("Probe {b} {place} {when} probe {a}; allowed {allowed}: {verdict}."),
        miss == 0.0,
    )
}

/// Play the last flight again on the shared clock (the Launch button and the Replay button both start it).
fn sync_start_playback(g: &SyncGame, st: &mut St) {
    if let Some(f) = g.flights.last() {
        st.sync_end = f
            .trajs
            .iter()
            .zip(&f.delays)
            .map(|(t, d)| d + t.duration())
            .fold(0.0, f64::max);
        st.sync_clock = 0.0;
        st.sync_playing = true;
        st.sync_show = true;
        st.msg.clear();
        st.good = None;
    }
}

fn sync_frame(g: &mut SyncGame, st: &mut St, inp: &Input, prefs: &Prefs) {
    let lvl = g.level().clone();
    let spec = g.spec.clone();
    let n = spec.probes();
    let dt = get_frame_time() as f64;
    let accent = chapter_color(Chapter::Synchronize);

    // ---- the field clock and the playback
    if st.sync_playing {
        st.sync_clock += dt * SYNC_SPEED;
        if st.sync_clock >= st.sync_end + 0.8 {
            st.sync_playing = false;
            st.sync_clock = 0.0;
        }
    } else {
        st.sync_clock = (st.sync_clock + dt) % spec.period;
    }
    let playing = st.sync_playing;

    // ---- input
    if !playing {
        for (i, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3]
            .iter()
            .enumerate()
        {
            if i < n && is_key_pressed(*key) {
                st.sync_sel = i;
            }
        }
        st.sync_sel = st.sync_sel.min(n - 1);
        let big = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let by = if big { 0.5 } else { 0.1 };
        if is_key_pressed(KeyCode::Left) {
            g.nudge(st.sync_sel, -by);
        }
        if is_key_pressed(KeyCode::Right) {
            g.nudge(st.sync_sel, by);
        }
        // sources (levels with `sources` only): click the placement area to place or move it, Delete or right-click to remove
        if let Some(sr) = spec.source_rules.clone() {
            if is_key_pressed(KeyCode::Tab) {
                st.steer_kind = (st.steer_kind + 1) % sr.kinds.len();
            }
            let kind = sr.kinds[st.steer_kind.min(sr.kinds.len() - 1)];
            if inp.pressed && r::in_area(inp.mouse) {
                let p = r::s2w(inp.mouse);
                // with a limit of one source a click moves it, so a refused site leaves the old source alone
                if spec.site_error(p).is_none() {
                    if sr.max == 1 && !g.sources().is_empty() {
                        g.remove_source(0);
                    }
                    if g.place_source(kind, p).is_ok() {
                        st.sync_show = false; // the last flight was in the old field
                    }
                }
            }
            if (is_key_pressed(KeyCode::Delete)
                || is_key_pressed(KeyCode::Backspace)
                || (is_mouse_button_pressed(MouseButton::Right) && r::in_area(inp.mouse)))
                && !g.sources().is_empty()
            {
                g.remove_source(g.sources().len() - 1);
                st.sync_show = false;
            }
        }
        // start slots (levels with `start_slots` only): click a numbered marker to start that probe from it
        if let Some((_, slots)) = spec.slots.clone() {
            if inp.pressed && r::in_area(inp.mouse) {
                // the nearest marker within reach (markers can be less than 30 px apart)
                if let Some(i) = (0..slots.len())
                    .filter(|&i| r::w2s(slots[i]).distance(inp.mouse) < 20.0)
                    .min_by(|&a, &b| {
                        r::w2s(slots[a])
                            .distance(inp.mouse)
                            .total_cmp(&r::w2s(slots[b]).distance(inp.mouse))
                    })
                {
                    if g.set_slot(i) {
                        st.sync_show = false; // the last flight started somewhere else
                    }
                }
            }
        }
        // dragging a release handle on the timeline
        let lane_of = |y: f32| -> Option<usize> {
            (0..n).find(|i| {
                y >= TL_Y + 18.0 + *i as f32 * TL_LANE - 2.0
                    && y < TL_Y + 18.0 + (*i as f32 + 1.0) * TL_LANE
            })
        };
        if inp.pressed {
            if let Some(i) = lane_of(inp.mouse.y)
                .filter(|_| inp.mouse.x >= r::AX && inp.mouse.x <= r::AX + r::AW)
            {
                st.drag = Some(i);
                st.sync_sel = i;
            }
        }
        if let Some(i) = st.drag {
            if inp.down {
                g.set_delay(i, sync_t_at(&spec, inp.mouse.x));
            } else {
                st.drag = None;
            }
        }
    }

    // ---- drawing: the field at the field clock, the regions, the starts
    r::begin_area();
    r::draw_field(&spec.field, st.sync_clock, prefs.grid, prefs.hc);
    let can_edit_sources = spec.source_rules.is_some() && !playing;
    let mut hover_note = String::new();
    if let Some(sr) = &spec.source_rules {
        for z in &sr.zones {
            r::draw_zone(z);
        }
    }
    for reg in &lvl.regions {
        r::draw_region(reg, false);
    }
    if let Some(sr) = &spec.source_rules {
        let infl = vfield::modes::influence_radius_of(sr.k, sr.sigma);
        for src in spec.sources.iter() {
            draw_shape_source(infl, src.pos, src.kind, accent, false, false);
            if sr.kinds.len() > 1 {
                let sp = r::w2s(src.pos);
                text(
                    src.kind.short(),
                    sp.x + 14.0,
                    sp.y - 30.0,
                    16.0,
                    alpha(accent, 0.95),
                );
            }
        }
        if can_edit_sources && r::in_area(inp.mouse) {
            let aim = r::s2w(inp.mouse);
            let kind = sr.kinds[st.steer_kind.min(sr.kinds.len() - 1)];
            match spec.site_error(aim) {
                None => draw_shape_source(infl, aim, kind, accent, false, true),
                Some(e) => {
                    let sp = r::w2s(aim);
                    draw_line(
                        sp.x - 8.0,
                        sp.y - 8.0,
                        sp.x + 8.0,
                        sp.y + 8.0,
                        2.5,
                        alpha(r::c_hazard(), 0.9),
                    );
                    draw_line(
                        sp.x - 8.0,
                        sp.y + 8.0,
                        sp.x + 8.0,
                        sp.y - 8.0,
                        2.5,
                        alpha(r::c_hazard(), 0.9),
                    );
                    hover_note = e.message();
                }
            }
        }
    }
    if let Some((probe, slots)) = &spec.slots {
        for (i, &p) in slots.iter().enumerate() {
            let c = r::w2s(p);
            let chosen = i == spec.slot;
            let hot = !playing && c.distance(inp.mouse) < 20.0;
            draw_poly_lines(
                c.x,
                c.y,
                4,
                if chosen { 11.0 } else { 9.0 },
                0.0,
                if chosen || hot { 3.0 } else { 1.5 },
                if chosen {
                    sync_color(*probe)
                } else if hot {
                    WHITE
                } else {
                    gray()
                },
            );
            text(
                &(i + 1).to_string(),
                c.x + 12.0,
                c.y + 20.0,
                16.0,
                if chosen { sync_color(*probe) } else { gray() },
            );
        }
    }
    for (i, s) in spec.starts.iter().enumerate() {
        r::draw_start(*s);
        let p = r::w2s(*s);
        text(SYNC_NAMES[i], p.x - 5.0, p.y - 18.0, 20.0, sync_color(i));
    }
    if let Some(f) = g.flights.last().filter(|_| st.sync_show) {
        for (i, t) in f.trajs.iter().enumerate() {
            let c = sync_color(i);
            if playing {
                let local = st.sync_clock - f.delays[i];
                if local < 0.0 {
                    continue; // still waiting at its start
                }
                r::draw_path(&t.upto(local), c, 3.5);
                if local < t.duration() {
                    r::draw_probe(t.pos_at(local), c);
                } else {
                    r::draw_marker_end(t.end(), c, SYNC_NAMES[i]);
                }
            } else {
                r::draw_path(&t.points, alpha(c, 0.75), 3.0);
                r::draw_marker_end(t.end(), c, SYNC_NAMES[i]);
            }
        }
    }
    r::end_area();

    // ---- the timeline strip
    draw_rectangle(r::AX, TL_Y, r::AW, 74.0, rgb(24, 28, 38));
    draw_rectangle_lines(r::AX, TL_Y, r::AW, 74.0, 1.5, rgb(70, 76, 94));
    let mut t = 0.0;
    while t <= sync_axis(&spec) + 1e-9 {
        let x = sync_tx(&spec, t);
        let cycle = (t / spec.period).fract().abs() < 1e-9
            || ((t / spec.period).fract() - 1.0).abs() < 1e-9;
        draw_line(
            x,
            TL_Y + if cycle { 2.0 } else { 10.0 },
            x,
            TL_Y + 16.0,
            if cycle { 2.0 } else { 1.0 },
            rgb(120, 128, 150),
        );
        if (t as i64) % 2 == 0 && t.fract() == 0.0 {
            // the last number sits left of its tick so that it stays inside the bar
            let back = if t + 1.0 > sync_axis(&spec) {
                14.0
            } else {
                4.0
            };
            text(
                &format!("{}", t as i64),
                x - back,
                TL_Y + 14.0,
                12.0,
                gray(),
            );
        }
        t += 1.0;
    }
    let flight = g.flights.last().filter(|_| st.sync_show).cloned();
    for (i, name) in SYNC_NAMES.iter().enumerate().take(n) {
        let y = TL_Y + 18.0 + i as f32 * TL_LANE;
        let c = sync_color(i);
        draw_rectangle(r::AX + 1.0, y, r::AW - 2.0, TL_LANE - 3.0, rgb(33, 38, 52));
        if let Some(f) = flight.as_ref() {
            let stale = f.delays[i] != g.delays[i];
            // the allowed band for this probe, placed by the flight that just happened (not by the answer)
            for cr in f.conds.iter().filter(|cr| cr.cond.b == i) {
                if let Some(a) = cr.at_a {
                    let (x0, x1) = (
                        sync_tx(&spec, a + cr.cond.lo),
                        sync_tx(&spec, a + cr.cond.hi),
                    );
                    draw_rectangle(
                        x0,
                        y,
                        (x1 - x0).max(2.0),
                        TL_LANE - 3.0,
                        if cr.ok() {
                            alpha(good_c(), 0.30)
                        } else {
                            alpha(r::c_hazard(), 0.28)
                        },
                    );
                }
            }
            let x0 = sync_tx(&spec, f.delays[i]);
            let end = f.delays[i] + f.trajs[i].duration();
            let x1 = sync_tx(&spec, end);
            draw_rectangle(
                x0,
                y + 4.0,
                (x1 - x0).max(1.0),
                5.0,
                alpha(c, if stale { 0.25 } else { 0.7 }),
            );
            if f.reached[i] {
                draw_line(
                    x1,
                    y,
                    x1,
                    y + TL_LANE - 3.0,
                    2.5,
                    if stale { alpha(WHITE, 0.4) } else { WHITE },
                );
                text(
                    &format!("{:.1}", end),
                    x1 + 4.0,
                    y + 12.0,
                    13.0,
                    if stale { gray() } else { WHITE },
                );
            }
        }
        // the release handle: where this probe is set to leave
        let hx = sync_tx(&spec, g.delays[i]);
        draw_rectangle(hx - 5.0, y - 1.0, 10.0, TL_LANE - 1.0, c);
        if st.sync_sel == i {
            draw_rectangle_lines(hx - 7.0, y - 3.0, 14.0, TL_LANE + 3.0, 2.0, WHITE);
        }
        text(name, r::AX + 6.0, y + 12.0, 14.0, c);
    }
    let cx = sync_tx(&spec, st.sync_clock);
    draw_line(cx, TL_Y + 16.0, cx, TL_Y + 74.0, 1.5, alpha(accent, 0.8));

    // ---- panel
    let mut y = panel_header(&lvl);
    y = wrap(
        "Choose when each probe leaves, then launch them together. They fly the same field.",
        PX0,
        y + 8.0,
        PW,
        16.0,
        gray(),
    );
    y += 8.0;
    for (i, name) in SYNC_NAMES.iter().enumerate().take(n) {
        let hot = !playing && Rect::new(PX0, y, PW, 30.0).contains(inp.mouse);
        let sel = st.sync_sel == i;
        draw_rectangle(
            PX0,
            y,
            PW,
            30.0,
            if sel {
                alpha(sync_color(i), 0.28)
            } else if hot {
                rgb(54, 62, 82)
            } else {
                rgb(36, 41, 56)
            },
        );
        draw_rectangle_lines(
            PX0,
            y,
            PW,
            30.0,
            2.0,
            if sel { sync_color(i) } else { rgb(70, 74, 86) },
        );
        draw_circle(PX0 + 16.0, y + 15.0, 7.0, sync_color(i));
        text(
            &format!("{}  leaves at {:.1} s", *name, g.delays[i]),
            PX0 + 32.0,
            y + 21.0,
            18.0,
            WHITE,
        );
        if hot && inp.pressed && inp.mouse.x < PX0 + PW - 60.0 {
            st.sync_sel = i;
        }
        if ui::button(
            inp,
            Rect::new(PX0 + PW - 56.0, y + 3.0, 24.0, 24.0),
            "-",
            !playing,
            rgb(90, 96, 118),
        ) {
            st.sync_sel = i;
            g.nudge(i, -SYNC_DELAY_STEP);
        }
        if ui::button(
            inp,
            Rect::new(PX0 + PW - 28.0, y + 3.0, 24.0, 24.0),
            "+",
            !playing,
            rgb(90, 96, 118),
        ) {
            st.sync_sel = i;
            g.nudge(i, SYNC_DELAY_STEP);
        }
        y += 34.0;
    }
    if let Some((probe, slots)) = spec.slots.clone() {
        text(
            &format!("{} starts from", SYNC_NAMES[probe]),
            PX0,
            y + 16.0,
            18.0,
            WHITE,
        );
        // the slot buttons wrap into rows of seven below the label (thirteen slots do not fit in one row)
        let per_row = 7usize;
        let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for i in 0..slots.len() {
            let rr = Rect::new(
                PX0 + (i % per_row) as f32 * (bw + 6.0),
                y + 22.0 + (i / per_row) as f32 * 32.0,
                bw,
                26.0,
            );
            let sel = spec.slot == i;
            let hot = !playing && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(sync_color(probe), 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel {
                    sync_color(probe)
                } else {
                    rgb(70, 74, 86)
                },
            );
            text(
                &(i + 1).to_string(),
                rr.x + 12.0,
                rr.y + 19.0,
                17.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed && g.set_slot(i) {
                st.sync_show = false;
            }
        }
        y += 22.0 + slots.len().div_ceil(per_row) as f32 * 32.0;
        y = wrap(
            "Click a numbered marker on the field, or a number here, to start it from there.",
            PX0,
            y + 2.0,
            PW,
            15.0,
            gray(),
        );
        y += 4.0;
    }
    if let Some(levels) = spec.dial_levels.clone() {
        // the dial (levels with one only): chosen before the delays; changing it clears the last flight
        text("Dial", PX0, y + 16.0, 18.0, WHITE);
        let per_row = 7usize;
        let bw = (PW - 6.0 * (per_row as f32 - 1.0)) / per_row as f32;
        for i in 0..levels.len() {
            let rr = Rect::new(
                PX0 + (i % per_row) as f32 * (bw + 6.0),
                y + 22.0 + (i / per_row) as f32 * 32.0,
                bw,
                26.0,
            );
            let sel = spec.dial == i;
            let hot = !playing && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { accent } else { rgb(70, 74, 86) },
            );
            text(
                &(i + 1).to_string(),
                rr.x + 12.0,
                rr.y + 19.0,
                17.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed && g.set_dial(i) {
                st.sync_show = false;
            }
        }
        y += 22.0 + levels.len().div_ceil(per_row) as f32 * 32.0;
        y = wrap(
            &format!(
                "Dial setting {} of {} scales the tunable part of the field (watch the arrows).",
                spec.dial + 1,
                levels.len()
            ),
            PX0,
            y + 2.0,
            PW,
            15.0,
            gray(),
        );
        y += 4.0;
    }
    if let Some(sr) = spec.source_rules.clone() {
        let half = (PW - 6.0) / 2.0;
        for (i, k) in sr.kinds.iter().enumerate() {
            let rr = Rect::new(PX0 + i as f32 * (half + 6.0), y + 2.0, half, 28.0);
            let sel = st.steer_kind.min(sr.kinds.len() - 1) == i;
            let hot = can_edit_sources && rr.contains(inp.mouse);
            draw_rectangle(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                if sel {
                    alpha(accent, 0.30)
                } else if hot {
                    rgb(54, 62, 82)
                } else {
                    rgb(36, 41, 56)
                },
            );
            draw_rectangle_lines(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                2.0,
                if sel { accent } else { rgb(70, 74, 86) },
            );
            shape_glyph(rr.x + 15.0, rr.y + 14.0, *k, WHITE, 4.0, 9.0);
            text(
                k.short(),
                rr.x + 30.0,
                rr.y + 19.0,
                16.0,
                if sel { WHITE } else { gray() },
            );
            if hot && inp.pressed {
                st.steer_kind = i;
            }
        }
        y += 38.0;
        text("Source", PX0, y + 14.0, 18.0, WHITE);
        for i in 0..sr.max {
            let (cx, cy) = (PX0 + 74.0 + i as f32 * 26.0, y + 8.0);
            if i < spec.sources.len() {
                draw_circle(cx, cy, 9.0, accent);
            } else {
                draw_circle_lines(cx, cy, 9.0, 2.0, gray());
            }
        }
        if ui::button(
            inp,
            Rect::new(PX0 + PW - 104.0, y - 6.0, 104.0, 26.0),
            "Remove (Del)",
            can_edit_sources && !spec.sources.is_empty(),
            rgb(90, 96, 118),
        ) {
            g.clear_sources();
            st.sync_show = false;
        }
        y += 26.0;
        let note = if hover_note.is_empty() {
            "Click the shaded area to place or move it. Tab: kind."
        } else {
            hover_note.as_str()
        };
        y = wrap(
            note,
            PX0,
            y + 10.0,
            PW,
            15.0,
            if hover_note.is_empty() {
                gray()
            } else {
                alpha(r::c_hazard(), 1.0)
            },
        );
    }
    y += 6.0;
    let go = ui::button(
        inp,
        Rect::new(PX0, y, PW, 44.0),
        "Launch (Space)",
        !playing,
        accent,
    );
    text(
        &format!("Launches: {}", g.flights.len()),
        PX0,
        y + 66.0,
        18.0,
        gray(),
    );
    if (go || space()) && !playing {
        g.launch();
        sync_start_playback(g, st);
    }
    // What the last flight showed, in one place (after the playback): a probe that never arrived, then every condition
    // with how far outside its allowed range it was. The panel is the only place the verdict is written.
    let mut yy = y + 90.0;
    if let (Some(f), false) = (flight.as_ref(), playing) {
        if f.success {
            yy = wrap(
                "Synchronized! Every condition holds.",
                PX0,
                yy,
                PW,
                16.0,
                good_c(),
            ) + 6.0;
        }
        for (i, ok) in f.reached.iter().enumerate() {
            if !ok {
                yy = wrap(
                    &format!(
                        "Probe {} {}. Release it at another time.",
                        SYNC_NAMES[i],
                        shape_result(f.trajs[i].outcome)
                    ),
                    PX0,
                    yy,
                    PW,
                    15.0,
                    alpha(r::c_hazard(), 1.0),
                ) + 4.0;
            }
        }
        for c in &f.conds {
            // a condition that mentions a probe that never arrived has nothing to compare (said above)
            if c.offset().is_none() {
                continue;
            }
            let (msg, ok) = sync_cond_text(&lvl, c);
            yy = wrap(
                &msg,
                PX0,
                yy,
                PW,
                15.0,
                if ok {
                    good_c()
                } else {
                    alpha(r::c_hazard(), 1.0)
                },
            ) + 4.0;
        }
    }
    wrap("Timeline (bottom): seconds on the field clock; long ticks mark each cycle. A bar is a flight and a white tick its arrival; the shaded band is where the other probe's arrival is allowed. Drag a handle, or use 1-3 and Left / Right. V replays.", PX0, (yy + 14.0).max(470.0), PW, 12.0, gray());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_v_press_does_exactly_one_thing() {
        // running replay: V stops it, and must not also start a new one
        assert_eq!(replay_key(true, false, true), ReplayKey::Stop);
        assert_eq!(replay_key(true, true, true), ReplayKey::Stop);
        // idle with something to replay: V starts it
        assert_eq!(replay_key(false, true, true), ReplayKey::Start);
        // nothing to replay, or no key press: nothing happens
        assert_eq!(replay_key(false, false, true), ReplayKey::None);
        assert_eq!(replay_key(true, true, false), ReplayKey::None);
        assert_eq!(replay_key(false, true, false), ReplayKey::None);
    }

    // ---- Survey front end: the state transitions the screen drives, tested without a window ----
    fn survey_state() -> (SurveyGame, St) {
        (
            SurveyGame::new(vfield::levels::survey_levels().remove(0)),
            St::default(),
        )
    }

    #[test]
    fn placing_the_last_scout_switches_to_the_marker_tool() {
        let (mut g, mut st) = survey_state();
        assert!(st.tool == Tool::Scout);
        survey_place(&mut g, &mut st, vfield::v2(-2.0, 2.0));
        assert!(st.tool == Tool::Scout, "a scout is still available");
        assert!(
            st.anim.as_ref().is_some_and(|a| a.items.len() == 1),
            "the new trail flies on its own"
        );
        survey_place(&mut g, &mut st, vfield::v2(1.0, -2.0));
        assert_eq!(g.scouts_left(), 0);
        assert!(
            st.tool == Tool::Marker,
            "with no scouts left the next click can only be the estimate"
        );
    }

    #[test]
    fn rejected_placements_explain_themselves_and_cost_nothing() {
        let (mut g, mut st) = survey_state();
        survey_place(&mut g, &mut st, vfield::v2(40.0, 0.0));
        assert!(st.msg.contains("frame") && g.scouts_left() == g.spec.budget);
        let free = g.spec.free;
        survey_place(&mut g, &mut st, free);
        assert!(st.msg.contains("already") && g.scouts_left() == g.spec.budget);
        for i in 0..g.spec.budget {
            survey_place(
                &mut g,
                &mut st,
                vfield::v2(-2.0 + 3.0 * i as f64, 2.0 - 4.0 * i as f64),
            );
        }
        assert_eq!(g.scouts_left(), 0);
        // the tool has moved on to the marker, so a click now places the estimate rather than failing...
        assert!(st.tool == Tool::Marker);
        // ...and only a player who switches back to scouting is told why it does nothing
        st.tool = Tool::Scout;
        survey_place(&mut g, &mut st, vfield::v2(3.0, 3.0));
        assert!(st.msg.contains("No scouts left"), "{}", st.msg);
        assert_eq!(g.round().scouts.len(), 1 + g.spec.budget);
    }

    #[test]
    fn the_marker_tool_places_and_moves_the_estimate_without_spending_scouts() {
        let (mut g, mut st) = survey_state();
        st.tool = Tool::Marker;
        survey_place(&mut g, &mut st, vfield::v2(1.0, 1.0));
        survey_place(&mut g, &mut st, vfield::v2(-1.0, 0.5));
        assert_eq!(g.round().marker, Some(vfield::v2(-1.0, 0.5)));
        assert_eq!(g.scouts_left(), g.spec.budget);
        assert_eq!(g.round().scouts.len(), 1);
    }

    #[test]
    fn committing_without_a_marker_says_so_and_does_not_end_the_round() {
        let (mut g, mut st) = survey_state();
        survey_commit(&mut g, &mut st);
        assert!(st.msg.contains("marker") && !g.finished() && st.good.is_none() && !st.banner);
    }

    fn typed_state() -> (SurveyGame, St) {
        (
            SurveyGame::new(levels::survey_levels().remove(1)),
            St::default(),
        )
    }

    /// Answer the current round correctly through the interface's own commit.
    fn answer(g: &mut SurveyGame, st: &mut St) {
        let (src, kind) = g.round().truth();
        g.set_marker(src).unwrap();
        g.set_marker_kind(kind).unwrap();
        survey_commit(g, st);
    }

    #[test]
    fn a_right_place_with_the_wrong_kind_is_called_that_and_a_missed_swirl_is_explained() {
        let (mut g, mut st) = typed_state();
        // round 1 is a repeller: say "attractor" at the right place
        let (src, _) = g.round().truth();
        g.set_marker(src).unwrap();
        g.set_marker_kind(SourceKind::Attractor).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(
            st.msg.contains("wrong kind")
                && st.msg.contains("repeller")
                && st.good == Some(false)
                && !st.banner,
            "{}",
            st.msg
        );
        assert!(
            !st.msg.contains("sideways"),
            "only a swirl gets the swirl explanation"
        );
        // find the repeller and then the attractor, so that a swirl comes up
        for _ in 0..2 {
            g.retry().unwrap();
            answer(&mut g, &mut st);
        }
        g.retry().unwrap();
        let (src, kind) = g.round().truth();
        assert!(
            kind.is_swirl(),
            "after a repeller and an attractor, a swirl"
        );
        g.set_marker(vfield::v2(src.x + 2.0, src.y)).unwrap();
        g.set_marker_kind(SourceKind::Repeller).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(
            st.msg.contains("Missed")
                && st.msg.contains("swirl")
                && st.msg.contains("sideways")
                && st.msg.contains("P"),
            "{}",
            st.msg
        );
        assert!(
            st.msg.len() <= 140,
            "the message must fit above the buttons ({} chars)",
            st.msg.len()
        );
        // a swirl found completes the level and says so
        g.retry().unwrap();
        answer(&mut g, &mut st);
        assert!(
            st.msg.contains("Found it")
                && st.msg.contains("It was a swirl")
                && st.msg.contains("3 of 3")
                && st.banner
                && g.won,
            "{}",
            st.msg
        );
    }

    fn pair_state() -> (SurveyGame, St) {
        (
            SurveyGame::new(levels::survey_levels().remove(3)),
            St::default(),
        )
    }

    #[test]
    fn two_of_them_asks_for_both_markers_names_the_ghost_and_counts_finds() {
        let (mut g, mut st) = pair_state();
        survey_commit(&mut g, &mut st);
        assert!(st.msg.contains("marker") && !g.finished(), "{}", st.msg);
        let truth = g.round().truth_sources();
        g.place_marker(vfield::v2(0.0, 0.0)).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(
            st.msg.contains("second marker") && !g.finished() && st.good.is_none(),
            "{}",
            st.msg
        );
        survey_test(&mut g, &mut st);
        assert!(st.msg.contains("both markers"), "{}", st.msg);
        // the ghost: both markers between the sources
        let mid = (truth[0] + truth[1]) * 0.5;
        g.set_marker(mid).unwrap();
        g.set_marker2(mid).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(
            st.msg.starts_with("Missed")
                && st.msg.contains("between the two sources")
                && st.good == Some(false)
                && !st.banner,
            "{}",
            st.msg
        );
        assert!(
            st.msg.len() <= 140,
            "the message must fit above the buttons ({} chars)",
            st.msg.len()
        );
        // a miss that is not the ghost does not say so
        g.retry().unwrap();
        let t = g.round().truth_sources();
        // both markers pushed outward, away from the midpoint: wrong, but not between the sources
        let mid = (t[0] + t[1]) * 0.5;
        g.set_marker(t[0] + (t[0] - mid) * 0.7).unwrap();
        g.set_marker2(t[1] + (t[1] - mid) * 0.7).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(
            st.msg.starts_with("Missed") && !st.msg.contains("between"),
            "{}",
            st.msg
        );
        // a pair found is progress toward four, not the end
        g.retry().unwrap();
        let t = g.round().truth_sources();
        g.set_marker(t[1]).unwrap();
        g.set_marker2(t[0]).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(
            st.msg.starts_with("Found both")
                && st.msg.contains("1 of 4 found")
                && st.msg.contains("Press R")
                && !st.banner
                && !g.won,
            "{}",
            st.msg
        );
        assert!(st.msg.len() <= 140, "{} chars", st.msg.len());
    }

    #[test]
    fn a_new_survey_attempt_starts_with_its_hints_closed_and_acting_hides_the_box() {
        let (g, mut st) = pair_state();
        let mut game = Game::Survey(g);
        st.hints = 3;
        st.hints_hidden = true;
        do_retry(&mut game, &mut st);
        assert_eq!(
            (st.hints, st.hints_hidden),
            (0, false),
            "each attempt is a new source, so its hints start again"
        );
        // the box covers the playfield, so the player's next action hides it
        let Game::Survey(g) = &mut game else {
            unreachable!()
        };
        st.hints = 2;
        st.hints_hidden = false;
        survey_place(g, &mut st, vfield::v2(-2.0, 0.5));
        assert!(
            st.hints_hidden && st.hints == 2,
            "placing a scout hides the hints without forgetting them"
        );
        st.hints_hidden = false;
        survey_place(g, &mut st, vfield::v2(-2.0, 0.5));
        st.tool = Tool::Marker;
        st.hints_hidden = false;
        survey_place(g, &mut st, vfield::v2(0.0, 0.0));
        assert!(st.hints_hidden, "placing a marker hides them too");
        st.hints_hidden = false;
        survey_commit(g, &mut st);
        assert!(
            st.hints_hidden,
            "so does a commit, even one that is refused"
        );
    }

    #[test]
    fn finding_one_kind_is_progress_and_not_a_finished_level() {
        let (mut g, mut st) = typed_state();
        answer(&mut g, &mut st);
        assert!(st.good == Some(true) && !st.banner && !g.won, "{}", st.msg);
        assert!(
            st.msg.contains("1 of 3 kinds found") && st.msg.contains("Press R"),
            "{}",
            st.msg
        );
        assert!(st.msg.len() <= 140, "{} chars", st.msg.len());
        g.retry().unwrap();
        answer(&mut g, &mut st);
        assert!(
            st.msg.contains("2 of 3") && !st.banner && !g.won,
            "{}",
            st.msg
        );
    }

    #[test]
    fn the_third_levels_hints_follow_what_the_free_scout_showed() {
        let lvl = levels::survey_levels().remove(2);
        let mut texts = std::collections::HashSet::new();
        for a in 0..6 {
            let mut g = SurveyGame::new(lvl.clone());
            for _ in 0..a {
                g.set_marker(g.spec.zone.clamp(vfield::v2(0.0, 0.0)))
                    .unwrap();
                g.commit().unwrap();
                g.retry().unwrap();
            }
            let hints = hint_texts(&Game::Survey(g), &lvl);
            assert_eq!(hints.len(), 3);
            texts.insert(hints[0].clone());
        }
        assert_eq!(
            texts.len(),
            3,
            "quiet, one arrow and a wedge each get their own first hint"
        );
    }

    #[test]
    fn a_hit_shows_the_banner_and_a_miss_does_not() {
        let (mut g, mut st) = survey_state();
        let src = g.spec.source_for_attempt(0);
        g.set_marker(vfield::v2(src.x + 0.1, src.y)).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(st.good == Some(true) && st.banner && g.won && st.msg.contains("Found it"));
        let (mut g, mut st) = survey_state();
        g.set_marker(vfield::v2(-5.0, -3.0)).unwrap();
        survey_commit(&mut g, &mut st);
        assert!(st.good == Some(false) && !st.banner && !g.won && st.msg.contains("Missed"));
    }

    #[test]
    fn scout_trails_of_a_delay_level_are_ticked_each_second_and_the_legend_says_how_long_they_fly()
    {
        // 6 s sampled every 0.02 s: 301 points, a tick at 1 s, 2 s, ... 6 s
        let ticks = tick_indices(301, 0.02, 6.0);
        assert_eq!(
            ticks,
            vec![(1, 50), (2, 100), (3, 150), (4, 200), (5, 250), (6, 300)]
        );
        // a scout that reached the target after 2.4 s has only two ticks
        assert_eq!(tick_indices(121, 0.02, 6.0), vec![(1, 50), (2, 100)]);
        assert!(tick_indices(10, 0.02, 6.0).is_empty());
        let l = levels::combo_levels()
            .into_iter()
            .find(|l| l.id == "cmb-35")
            .unwrap();
        let legend = scout_legend(&ScoutSpec::from_level(&l));
        assert!(legend.contains("flies 6 s") && legend.contains("ticks mark each second"));
        // other scout levels keep their legend
        let other = levels::combo_levels()
            .into_iter()
            .find(|l| l.id == "cmb-16")
            .unwrap();
        assert!(!scout_legend(&ScoutSpec::from_level(&other)).contains("ticks"));
    }

    #[test]
    fn replay_gathers_every_trail_of_the_round_with_the_free_scout_distinguished() {
        let (mut g, mut st) = survey_state();
        survey_place(&mut g, &mut st, vfield::v2(-2.0, 2.0));
        let items = survey_items(&g);
        assert_eq!(items.len(), 2);
        assert_ne!(
            (items[0].1.r, items[0].1.g, items[0].1.b),
            (items[1].1.r, items[1].1.g, items[1].1.b)
        );
        // retry is only offered once the round is committed
        assert!(!retry_enabled(
            &Game::Survey(SurveyGame::new(vfield::levels::survey_levels().remove(0))),
            &st
        ));
        let mut done = SurveyGame::new(vfield::levels::survey_levels().remove(0));
        done.set_marker(vfield::v2(0.0, 0.0)).unwrap();
        done.commit().unwrap();
        assert!(retry_enabled(&Game::Survey(done), &st));
    }

    #[test]
    fn progress_and_settings_survive_a_restart() {
        // The only test that reads VFIELD_SAVE_DIR, so setting it here cannot disturb another.
        let dir = std::env::temp_dir().join(format!("vfield-app-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("VFIELD_SAVE_DIR", &dir);
        let mut app = App::new();
        assert!(app.progress.is_empty() && app.prefs.grid == 2 && !app.prefs.hc);
        app.progress.insert("pos-1".into());
        app.progress.insert("sur-5".into());
        app.prefs.grid = 0;
        app.prefs.hc = true;
        app.prefs.unlock_all = true;
        app.persist();
        assert!(app.save_ok);
        let again = App::new();
        assert!(
            again.progress.contains("pos-1")
                && again.progress.contains("sur-5")
                && again.progress.len() == 2
        );
        assert_eq!((again.prefs.grid, again.prefs.hc), (0, true));
        assert!(
            !again.prefs.unlock_all,
            "the unlock-all cheat is for one session only"
        );
        // a level finished earlier opens the next one after a restart
        let sur = again.chapter_levels(Chapter::Survey);
        assert!(
            !again.level_unlocked(Chapter::Survey, 1),
            "sur-1 is not done, so sur-2 stays locked"
        );
        let mut app = again;
        app.progress.insert("sur-1".into());
        assert!(app.level_unlocked(Chapter::Survey, 1) && sur.len() == 5);
        // Next does not skip the lock: after cmb-8 it opens cmb-9 only when cmb-9's own prerequisites are done
        let mut app = App::new();
        app.progress.clear();
        for id in ["pos-1", "pre-1", "tem-1", "exp-1", "shp-1"] {
            app.progress.insert(id.into());
        }
        let combo = app.chapter_levels(Chapter::Combo);
        let pos = |id: &str| combo.iter().position(|i| app.levels[*i].id == id).unwrap();
        for id in [
            "cmb-1", "cmb-2", "cmb-3", "cmb-4", "cmb-5", "cmb-6", "cmb-7", "cmb-8",
        ] {
            app.progress.insert(id.into());
        }
        let (i8, i9) = (combo[pos("cmb-8")], combo[pos("cmb-9")]);
        assert_eq!(
            app.next_level_after(Chapter::Combo, i8),
            None,
            "cmb-9 needs syn-1"
        );
        assert!(app
            .lock_reason(Chapter::Combo, pos("cmb-9"))
            .unwrap()
            .contains("syn-1"));
        app.progress.insert("syn-1".into());
        assert_eq!(app.next_level_after(Chapter::Combo, i8), Some(i9));
        // a level cannot be open while the one before it is not done
        app.progress.remove("cmb-3");
        assert!(!app.level_unlocked(Chapter::Combo, pos("cmb-4")));
        assert_eq!(
            app.lock_reason(Chapter::Combo, pos("cmb-4")).unwrap(),
            "Locked: finish cmb-3 first."
        );
        // a save that cannot be written is reported, not hidden
        std::env::set_var(
            "VFIELD_SAVE_DIR",
            dir.join(vfield::save::file::FILE).join("x"),
        ); // a file is in the way
        app.persist();
        assert!(!app.save_ok);
        std::env::remove_var("VFIELD_SAVE_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
