// v1.2.0: what the analog keys are doing, between the raw depths and the
// keys sent. Two steps, both pure so they can be tested without sending
// anything:
//
// 1. `physical_edge`: is the key held? The fixed t_on / t_off points, or
//    rapid trigger (movement from the shallowest / deepest point).
// 2. `KeyPad::on_edge`: what to send for that edge. Normally the key's own
//    binding; with Snap Tap, only the key of its group pressed last sends,
//    and letting go of it brings back the one pressed last of those still
//    held.

use crate::config::RapidKey;
use crate::vkname::KeyBinding;
use crate::NUM_KEYS;

/// At or below this depth a rapid trigger key counts as resting: it is never
/// pressed there, and is let go there whatever its sensitivity (so a key
/// can't stay held at the top of its travel).
pub(crate) const RT_REST_DEPTH: u8 = 3;

/// One key's press (Some(true)) or release (Some(false)) edge for this
/// depth, or None. `extreme` is the key's shallowest depth since it was let
/// go (while up) or its deepest since it was pressed (while held); it is
/// kept up to date here.
pub(crate) fn physical_edge(
    held: bool,
    extreme: &mut u8,
    depth: u8,
    (t_on, t_off): (u8, u8),
    rapid: Option<RapidKey>,
) -> Option<bool> {
    let Some(rt) = rapid.filter(|r| r.enabled) else {
        *extreme = depth;
        return if !held && depth > t_on {
            Some(true)
        } else if held && depth < t_off {
            Some(false)
        } else {
            None
        };
    };
    if !held {
        *extreme = (*extreme).min(depth);
        if depth > RT_REST_DEPTH && u16::from(depth) >= u16::from(*extreme) + u16::from(rt.down) {
            *extreme = depth;
            return Some(true);
        }
    } else {
        *extreme = (*extreme).max(depth);
        if depth <= RT_REST_DEPTH || u16::from(depth) + u16::from(rt.up) <= u16::from(*extreme) {
            *extreme = depth;
            return Some(false);
        }
    }
    None
}

/// What to send for one edge: the key index, its binding, and why.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Send {
    Press(usize, KeyBinding),
    Release(usize, KeyBinding),
    /// Let go because another key of its Snap Tap group was pressed.
    SnapRelease(usize, KeyBinding),
    /// Sent again because the key of its group pressed after it was let go.
    SnapPress(usize, KeyBinding),
}

pub(crate) struct KeyPad {
    // What each key is sending now (the binding it was pressed with, so it
    // is let go under that same binding even if the layer changed).
    out: [Option<KeyBinding>; NUM_KEYS],
    held: [bool; NUM_KEYS],
    extreme: [u8; NUM_KEYS],
    // When each key was last pressed, for Snap Tap.
    order: [u64; NUM_KEYS],
    seq: u64,
}

impl std::ops::Index<usize> for KeyPad {
    type Output = Option<KeyBinding>;
    fn index(&self, i: usize) -> &Option<KeyBinding> {
        &self.out[i]
    }
}

impl KeyPad {
    pub(crate) fn new() -> Self {
        KeyPad { out: [None; NUM_KEYS], held: [false; NUM_KEYS], extreme: [0; NUM_KEYS], order: [0; NUM_KEYS], seq: 0 }
    }

    /// Step 1 for key i, then step 2 if it changed.
    pub(crate) fn on_depth(
        &mut self,
        i: usize,
        depth: u8,
        thresholds: (u8, u8),
        rapid: Option<RapidKey>,
        group: Option<&[usize]>,
        binding: impl Fn(usize) -> KeyBinding,
    ) -> Vec<Send> {
        match physical_edge(self.held[i], &mut self.extreme[i], depth, thresholds, rapid) {
            Some(pressed) => self.on_edge(i, pressed, group, binding),
            None => Vec::new(),
        }
    }

    pub(crate) fn on_edge(
        &mut self,
        i: usize,
        pressed: bool,
        group: Option<&[usize]>,
        binding: impl Fn(usize) -> KeyBinding,
    ) -> Vec<Send> {
        let mut sends = Vec::new();
        let others = group.unwrap_or(&[]).iter().copied().filter(|&j| j != i && j < NUM_KEYS);
        if pressed {
            self.held[i] = true;
            self.seq += 1;
            self.order[i] = self.seq;
            for j in others {
                if let Some(b) = self.out[j].take() {
                    sends.push(Send::SnapRelease(j, b));
                }
            }
            if self.out[i].is_none() {
                let b = binding(i);
                self.out[i] = Some(b);
                sends.push(Send::Press(i, b));
            }
        } else {
            self.held[i] = false;
            let was_sending = self.out[i].is_some();
            if let Some(b) = self.out[i].take() {
                sends.push(Send::Release(i, b));
            }
            // Only the key that was sending hands over: letting go of one
            // already cut off by a later press changes nothing.
            if was_sending
                && let Some(j) = others.filter(|&j| self.held[j] && self.out[j].is_none()).max_by_key(|&j| self.order[j])
            {
                let b = binding(j);
                self.out[j] = Some(b);
                sends.push(Send::SnapPress(j, b));
            }
        }
        sends
    }

    /// Lets go of what key i is sending and forgets it is held, so the next
    /// depth report presses it afresh if it is still down. Returns what it
    /// was sending.
    pub(crate) fn forget(&mut self, i: usize) -> Option<KeyBinding> {
        self.held[i] = false;
        self.extreme[i] = 0;
        self.out[i].take()
    }

    /// Every key's index and what it is sending, for the keys sending now.
    #[cfg(test)]
    pub(crate) fn sending(&self) -> impl Iterator<Item = (usize, KeyBinding)> + '_ {
        self.out.iter().enumerate().filter_map(|(i, b)| b.map(|b| (i, b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

    fn key(n: usize) -> KeyBinding {
        KeyBinding::plain(VIRTUAL_KEY(0x41 + n as u16))
    }

    const RT: Option<RapidKey> = Some(RapidKey { enabled: true, down: 10, up: 20 });

    fn edges(depths: &[u8], rapid: Option<RapidKey>) -> Vec<Option<bool>> {
        let (mut held, mut extreme) = (false, 0u8);
        depths
            .iter()
            .map(|&d| {
                let e = physical_edge(held, &mut extreme, d, (100, 80), rapid);
                if let Some(p) = e {
                    held = p;
                }
                e
            })
            .collect()
    }

    #[test]
    fn fixed_points_press_past_t_on_and_release_below_t_off() {
        assert_eq!(edges(&[50, 101, 150, 90, 79, 101], None), [None, Some(true), None, None, Some(false), Some(true)]);
        // Rapid trigger turned off for the key: the fixed points again.
        let off = Some(RapidKey { enabled: false, down: 10, up: 20 });
        assert_eq!(edges(&[50, 101], off), [None, Some(true)]);
    }

    #[test]
    fn rapid_trigger_follows_the_movement() {
        // Pressed 10 deeper than the top; let go 20 up from the deepest
        // point; pressed again 10 down from the shallowest point since.
        assert_eq!(
            edges(&[5, 9, 12, 200, 185, 180, 170, 175, 181], RT),
            [None, None, Some(true), None, None, Some(false), None, None, Some(true)]
        );
    }

    #[test]
    fn rapid_trigger_lets_go_at_the_top() {
        // Pressed at 12, not 20 deeper than that, but back at rest.
        assert_eq!(edges(&[12, 14, 3], RT), [Some(true), None, Some(false)]);
        // Resting noise never presses it.
        assert_eq!(edges(&[0, 3, 0, 2], Some(RapidKey { enabled: true, down: 1, up: 1 })), [None; 4]);
    }

    #[test]
    fn snap_tap_sends_only_the_key_pressed_last() {
        let mut pad = KeyPad::new();
        let g: &[usize] = &[0, 2];
        assert_eq!(pad.on_edge(0, true, Some(g), key), [Send::Press(0, key(0))]);
        assert_eq!(pad.on_edge(2, true, Some(g), key), [Send::SnapRelease(0, key(0)), Send::Press(2, key(2))]);
        // Letting go of the later key brings the earlier one back.
        assert_eq!(pad.on_edge(2, false, Some(g), key), [Send::Release(2, key(2)), Send::SnapPress(0, key(0))]);
        assert_eq!(pad.on_edge(0, false, Some(g), key), [Send::Release(0, key(0))]);
        assert!(pad.sending().next().is_none());
    }

    #[test]
    fn snap_tap_letting_go_of_a_cut_off_key_changes_nothing() {
        let mut pad = KeyPad::new();
        let g: &[usize] = &[0, 1, 2];
        pad.on_edge(0, true, Some(g), key);
        pad.on_edge(1, true, Some(g), key);
        pad.on_edge(2, true, Some(g), key);
        // key01 was cut off by key02: letting go of it sends nothing.
        assert_eq!(pad.on_edge(0, false, Some(g), key), []);
        // key03 let go: key02, pressed after key01, comes back.
        assert_eq!(pad.on_edge(2, false, Some(g), key), [Send::Release(2, key(2)), Send::SnapPress(1, key(1))]);
    }

    #[test]
    fn keys_outside_a_group_are_not_affected() {
        let mut pad = KeyPad::new();
        pad.on_edge(0, true, None, key);
        assert_eq!(pad.on_edge(1, true, None, key), [Send::Press(1, key(1))]);
        assert_eq!(pad.sending().count(), 2);
        assert_eq!(pad.forget(0), Some(key(0)));
        assert_eq!(pad[0], None);
    }
}
