//! Screen layout check, built only with `--features layout-check` (see `scripts/check_layout.sh`).
//!
//! The game walks through the menu, every chapter list and every level by itself (as opened, with all hints shown,
//! and after a launch), records what `ui` draws, and reports buttons or text that leave the canvas, overlap each
//! other, or are partly covered by a box drawn later. It needs a display, so it is not part of `cargo test`.
use macroquad::prelude::{Color, KeyCode, Rect};
use std::cell::RefCell;

struct Item {
    button: bool,
    r: Rect,
    s: String,
}

#[derive(Default)]
struct Frame {
    items: Vec<Item>,
    boxes: Vec<Rect>,
    found: Vec<String>,
}

thread_local! {
    static FRAME: RefCell<Frame> = RefCell::new(Frame::default());
    static KEYS: RefCell<Vec<KeyCode>> = const { RefCell::new(Vec::new()) };
}

pub fn set_keys(keys: Vec<KeyCode>) {
    KEYS.with(|k| *k.borrow_mut() = keys);
}

/// Stands in for macroquad's, so that the tour can press keys.
pub fn is_key_pressed(k: KeyCode) -> bool {
    macroquad::prelude::is_key_pressed(k) || KEYS.with(|v| v.borrow().contains(&k))
}

/// Stands in for macroquad's, so that flights finish within the tour.
pub fn get_frame_time() -> f32 {
    0.5
}

pub fn text(s: &str, x: f32, y: f32, size: f32) {
    if s.trim().is_empty() {
        return;
    }
    let w = macroquad::prelude::measure_text(s, None, size as u16, 1.0).width;
    let r = Rect::new(x, y - size * 0.62, w, size * 0.72);
    FRAME.with(|f| {
        let f = &mut *f.borrow_mut();
        // a line that starts in a box (a list card) has to end in it
        let start = Rect::new(r.x, r.y, 1.0, r.h);
        if let Some(b) = f.boxes.iter().rev().find(|b| inside(start, **b)) {
            if r.x + r.w > b.x + b.w + 2.0 {
                f.found.push(format!("spills out of its box: {s:?}"));
            }
        }
        f.items.push(Item {
            button: false,
            r,
            s: s.to_string(),
        });
    });
}

pub fn button(r: Rect, s: &str) {
    FRAME.with(|f| {
        f.borrow_mut().items.push(Item {
            button: true,
            r,
            s: s.to_string(),
        })
    });
}

/// How far two boxes overlap, if by more than `min` pixels both ways.
fn overlap(a: Rect, b: Rect, min: f32) -> bool {
    let x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    x > min && y > min
}

fn inside(a: Rect, b: Rect) -> bool {
    a.x >= b.x - 2.0
        && a.x + a.w <= b.x + b.w + 2.0
        && a.y >= b.y - 3.0
        && a.y + a.h <= b.y + b.h + 3.0
}

/// Stands in for macroquad's. A large opaque box hides what was drawn before it: what it hides entirely is dropped,
/// what it hides in part is a fault.
pub fn draw_rectangle(x: f32, y: f32, w: f32, h: f32, c: Color) {
    macroquad::prelude::draw_rectangle(x, y, w, h, c);
    if c.a < 0.9 || w < 100.0 || h < 40.0 {
        return;
    }
    let cover = Rect::new(x, y, w, h);
    FRAME.with(|f| {
        let f = &mut *f.borrow_mut();
        for i in &f.items {
            // a short marker on the field may sit at the edge of a box
            if !inside(i.r, cover) && overlap(i.r, cover, 2.0) && i.s.len() > 3 {
                f.found.push(format!("partly covered: {:?}", i.s));
            }
        }
        f.items
            .retain(|i| !(inside(i.r, cover) || i.s.len() <= 3 && overlap(i.r, cover, 0.0)));
        f.boxes.push(cover);
    });
}

pub fn begin() {
    FRAME.with(|f| *f.borrow_mut() = Frame::default());
}

/// The faults of the frame just drawn.
pub fn faults() -> Vec<String> {
    FRAME.with(|f| {
        let f = &mut *f.borrow_mut();
        let mut out = std::mem::take(&mut f.found);
        let canvas = Rect::new(0.0, 0.0, crate::ui::W, crate::ui::H);
        for (n, a) in f.items.iter().enumerate() {
            if !inside(a.r, canvas) {
                out.push(format!("off the screen: {:?}", a.s));
            }
            for b in &f.items[n + 1..] {
                let bad = match (a.button, b.button) {
                    (true, true) => overlap(a.r, b.r, 2.0),
                    // a button's own label lies inside it
                    (true, false) => overlap(a.r, b.r, 2.0) && !inside(b.r, a.r),
                    (false, true) => overlap(a.r, b.r, 2.0) && !inside(a.r, b.r),
                    // short markers on the field (slot and gate numbers) may sit close together
                    (false, false) => overlap(a.r, b.r, 4.0) && (a.s.len() > 3 || b.s.len() > 3),
                };
                if bad {
                    out.push(format!("overlap: {:?} and {:?}", a.s, b.s));
                }
            }
        }
        out.sort();
        out.dedup();
        out
    })
}
