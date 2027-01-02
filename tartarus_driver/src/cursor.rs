// The mouse cursor keys (vkname::CursorAction): CURSOR_UP/DOWN/LEFT/RIGHT
// move the cursor at a constant speed while held, CURSOR_FAST / CURSOR_SLOW
// multiply that speed while held (config.toml [mouse], config::MouseCursor).
//
// lib.rs's send_key hands every cursor key's press and release here, from
// every input path (analog keys, D-pad, wheel, Hyper). While a direction is
// held, a thread of its own sends relative mouse moves about every 8 ms,
// keeping the fractions of a pixel so slow speeds still move smoothly. The
// moves are ordinary mouse input, so Windows' pointer speed setting applies
// to them, and games that read the mouse see them too.

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::config::MouseCursor;
use crate::vkname::CursorAction;

const TICK: Duration = Duration::from_millis(8);

/// How many held keys press each action (two keys may both be CURSOR_UP).
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Held {
    up: u32,
    down: u32,
    left: u32,
    right: u32,
    fast: u32,
    slow: u32,
}

impl Held {
    fn count(&mut self, a: CursorAction) -> &mut u32 {
        match a {
            CursorAction::Up => &mut self.up,
            CursorAction::Down => &mut self.down,
            CursorAction::Left => &mut self.left,
            CursorAction::Right => &mut self.right,
            CursorAction::Fast => &mut self.fast,
            CursorAction::Slow => &mut self.slow,
        }
    }

    /// The direction held, -1 / 0 / 1 on each axis (opposite keys cancel).
    fn direction(&self) -> (f64, f64) {
        let axis = |neg: u32, pos: u32| (pos > 0) as i32 as f64 - (neg > 0) as i32 as f64;
        (axis(self.left, self.right), axis(self.up, self.down))
    }

    fn moving(&self) -> bool {
        self.direction() != (0.0, 0.0)
    }
}

/// Pixels per second along the held direction: the speed, times `fast`
/// while a CURSOR_FAST key is held and times `slow` while a CURSOR_SLOW key
/// is (both: both).
fn speed(held: &Held, m: &MouseCursor) -> f64 {
    let mut v = m.speed as f64;
    if held.fast > 0 {
        v *= m.fast as f64;
    }
    if held.slow > 0 {
        v *= m.slow as f64;
    }
    v
}

/// One step: the whole pixels to move for `secs` seconds, carrying what's
/// left over in `carry`. Diagonals move at the same speed as straight lines.
fn step(held: &Held, m: &MouseCursor, secs: f64, carry: &mut (f64, f64)) -> (i32, i32) {
    let (dx, dy) = held.direction();
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        *carry = (0.0, 0.0);
        return (0, 0);
    }
    let dist = speed(held, m) * secs / len;
    carry.0 += dx * dist;
    carry.1 += dy * dist;
    let out = (carry.0.trunc(), carry.1.trunc());
    carry.0 -= out.0;
    carry.1 -= out.1;
    (out.0 as i32, out.1 as i32)
}

struct Mover {
    held: Mutex<Held>,
    wake: Condvar,
}

static MOVER: OnceLock<Mover> = OnceLock::new();

fn mover() -> &'static Mover {
    MOVER.get_or_init(|| {
        std::thread::spawn(run);
        Mover { held: Mutex::new(Held::default()), wake: Condvar::new() }
    })
}

/// A cursor key went down (`key_up` false) or up.
pub fn key(action: CursorAction, key_up: bool) {
    let m = mover();
    let mut held = m.held.lock().unwrap();
    let n = held.count(action);
    *n = if key_up { n.saturating_sub(1) } else { n.saturating_add(1) };
    m.wake.notify_one();
}

fn run() {
    let m = mover();
    let mut carry = (0.0, 0.0);
    let mut last = Instant::now();
    loop {
        let held = {
            let mut held = m.held.lock().unwrap();
            while !held.moving() {
                carry = (0.0, 0.0);
                held = m.wake.wait(held).unwrap();
                last = Instant::now();
            }
            *held
        };
        std::thread::sleep(TICK);
        let now = Instant::now();
        // A long pause (the PC was busy or asleep) doesn't jump the cursor.
        let secs = (now - last).as_secs_f64().min(0.05);
        last = now;
        let (dx, dy) = step(&held, &crate::mouse_settings(), secs, &mut carry);
        if (dx, dy) != (0, 0) {
            crate::send_mouse_move(dx, dy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(f: impl FnOnce(&mut Held)) -> Held {
        let mut h = Held::default();
        f(&mut h);
        h
    }

    #[test]
    fn moves_at_the_speed_and_keeps_fractions() {
        let m = MouseCursor { speed: 100, fast: 2.0, slow: 0.5 };
        let right = held(|h| h.right = 1);
        let mut carry = (0.0, 0.0);
        // 100 px/s for 8 ms = 0.8 px: nothing yet, then 1 px with the carry.
        assert_eq!(step(&right, &m, 0.008, &mut carry), (0, 0));
        assert_eq!(step(&right, &m, 0.008, &mut carry), (1, 0));
        let up = held(|h| h.up = 1);
        let mut carry = (0.0, 0.0);
        assert_eq!(step(&up, &m, 1.0, &mut carry), (0, -100));
    }

    #[test]
    fn fast_and_slow_multiply_while_held() {
        let m = MouseCursor { speed: 100, fast: 2.0, slow: 0.5 };
        let mut carry = (0.0, 0.0);
        assert_eq!(step(&held(|h| { h.down = 1; h.fast = 1 }), &m, 1.0, &mut carry), (0, 200));
        assert_eq!(step(&held(|h| { h.down = 1; h.slow = 1 }), &m, 1.0, &mut carry), (0, 50));
        assert_eq!(step(&held(|h| { h.down = 1; h.fast = 1; h.slow = 1 }), &m, 1.0, &mut carry), (0, 100));
        // Fast / slow alone don't move the cursor.
        assert_eq!(step(&held(|h| h.fast = 1), &m, 1.0, &mut carry), (0, 0));
    }

    #[test]
    fn diagonals_keep_the_speed_and_opposites_cancel() {
        let m = MouseCursor { speed: 100, fast: 2.0, slow: 0.5 };
        let mut carry = (0.0, 0.0);
        let (dx, dy) = step(&held(|h| { h.right = 1; h.down = 1 }), &m, 1.0, &mut carry);
        assert_eq!((dx, dy), (70, 70)); // 100 / sqrt(2) = 70.7
        let mut carry = (0.0, 0.0);
        assert_eq!(step(&held(|h| { h.left = 1; h.right = 1 }), &m, 1.0, &mut carry), (0, 0));
    }

    #[test]
    fn two_keys_of_the_same_direction_are_counted() {
        let mut h = Held::default();
        *h.count(CursorAction::Left) += 1;
        *h.count(CursorAction::Left) += 1;
        *h.count(CursorAction::Left) -= 1;
        assert!(h.moving());
    }
}
