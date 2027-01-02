// Phase 3 (docs/DESIGN.md §6②), redesigned in v1.0.5: the physical "Hyper
// Response" thumb button, and layer switching.
//
// In its onboard binding the button just sends a plain Alt keypress through
// the boot keyboard interface (Interface 0). Since v1.1.0 that interface is
// read through WinUSB (winusb.rs), which hands every press/release edge to
// on_trigger_edge below; Windows never sees that Alt, so nothing has to be
// blocked and a real keyboard's Alt is never touched. (Before v1.1.0 this
// file held a WH_KEYBOARD_LL hook used when the Interception driver wasn't
// installed; both are gone.) Without WinUSB set up, the button stays a plain
// Alt key.
//
// Since v1.1.0 the button is assigned like any other key (config.toml's
// [hypershift] key): on_trigger_edge just sends that key. Layer switching
// itself is not special to this button: any key assigned one of the LAYER*
// names (vkname::LayerAction) switches layers through layer_key below. The
// default for this button is LAYER_NEXT since v1.1.4; before it was
// LAYER1_HOLD, the behavior this project always had (held -> Layer1,
// released -> Default).

use crate::vkname::LayerAction;
use crate::{println, MAX_LAYERS};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
// The active layer (0 = Default, 1 = Layer1, 2 = Layer2), always
// < main.rs::MAX_LAYERS. Only changed by layer-switch keys (layer_key below)
// and reset_layers. A static AtomicU8 because layer keys arrive from several
// threads (the analog loop, the WinUSB readers) and the single-threaded
// analog-read loop in main.rs's run_driver only needs a snapshot per
// iteration.
pub static CURRENT_LAYER: AtomicU8 = AtomicU8::new(0);

/// The active layer, as an index (0 = Layer 1).
pub(crate) fn current_layer() -> usize {
    (CURRENT_LAYER.load(Ordering::SeqCst) as usize).min(MAX_LAYERS - 1)
}

// Routes one physical Hyper Response press (`pressed = true`) or release
// (`false`) edge: sends `key`, what the button is assigned (a layer switch by
// default; since v1.1.0 possibly with modifiers, "LCTRL+F13"). winusb.rs
// calls this for every edge of the button, passing on a release the same
// binding its press sent.
pub fn on_trigger_edge(key: crate::vkname::KeyBinding, pressed: bool) {
    println!(
        "{} [hypershift] Hyper Response {} -> {}",
        crate::log_time(),
        if pressed { "DOWN" } else { "UP  " },
        crate::vkname::binding_to_name(key)
    );
    if pressed {
        crate::press_binding(key);
    } else {
        crate::release_binding(key);
    }
}

// What the layer-switch keys currently hold. The active layer is the most
// recently pressed held layer (LAYER1_HOLD / LAYER2_HOLD) still down, or else
// `base`, which the toggle/next keys move. `down` remembers which layer keys
// are down so a repeated key-down (a held D-pad or Hyper button repeats like
// any keyboard key) does nothing, and a release without a press is ignored.
pub(crate) struct LayerState {
    base: u8,
    holds: Vec<u8>,
    down: [bool; 5],
}

impl LayerState {
    pub(crate) const fn new() -> Self {
        LayerState { base: 0, holds: Vec::new(), down: [false; 5] }
    }

    fn slot(action: LayerAction) -> usize {
        match action {
            LayerAction::Hold(1) => 0,
            LayerAction::Hold(_) => 1,
            LayerAction::Toggle(1) => 2,
            LayerAction::Toggle(_) => 3,
            LayerAction::Next => 4,
        }
    }

    pub(crate) fn layer(&self) -> u8 {
        self.holds.last().copied().unwrap_or(self.base)
    }

    /// Applies one press (`pressed`) or release of a layer key and returns
    /// the layer that is active afterwards.
    pub(crate) fn apply(&mut self, action: LayerAction, pressed: bool) -> u8 {
        let slot = Self::slot(action);
        if self.down[slot] == pressed {
            return self.layer(); // key repeat, or a release with no press
        }
        self.down[slot] = pressed;
        match (action, pressed) {
            (LayerAction::Hold(n), true) => self.holds.push(n),
            (LayerAction::Hold(n), false) => {
                if let Some(i) = self.holds.iter().rposition(|&h| h == n) {
                    self.holds.remove(i);
                }
            }
            (LayerAction::Toggle(n), true) => self.base = if self.base == n { 0 } else { n },
            (LayerAction::Next, true) => self.base = (self.base + 1) % MAX_LAYERS as u8,
            (_, false) => {}
        }
        self.layer()
    }
}

static LAYER_STATE: Mutex<LayerState> = Mutex::new(LayerState::new());

// Called by main.rs's send_key for a LAYER* key from any source.
pub(crate) fn layer_key(action: LayerAction, key_up: bool) {
    let Ok(mut state) = LAYER_STATE.lock() else { return };
    let before = CURRENT_LAYER.load(Ordering::SeqCst);
    let layer = state.apply(action, !key_up);
    CURRENT_LAYER.store(layer, Ordering::SeqCst);
    if layer != before {
        println!("[layer] {action:?} {} -> layer {layer}", if key_up { "up" } else { "down" });
    }
}

// Back to Default with no layer key held — after a config reload, which
// force-releases every key first.
pub(crate) fn reset_layers() {
    if let Ok(mut state) = LAYER_STATE.lock() {
        *state = LayerState::new();
    }
    CURRENT_LAYER.store(0, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_keys_last_while_held_and_return_to_the_previous_layer() {
        let mut s = LayerState::new();
        assert_eq!(s.apply(LayerAction::Hold(1), true), 1);
        assert_eq!(s.apply(LayerAction::Hold(1), true), 1); // key repeat: no change
        assert_eq!(s.apply(LayerAction::Hold(2), true), 2); // the latest hold wins
        assert_eq!(s.apply(LayerAction::Hold(2), false), 1);
        assert_eq!(s.apply(LayerAction::Hold(1), false), 0);
        assert_eq!(s.apply(LayerAction::Hold(1), false), 0); // release without press

        // A hold over a toggled layer returns to it, not to Default.
        assert_eq!(s.apply(LayerAction::Toggle(2), true), 2);
        assert_eq!(s.apply(LayerAction::Hold(1), true), 1);
        assert_eq!(s.apply(LayerAction::Hold(1), false), 2);
    }

    #[test]
    fn toggle_and_next_move_on_press_only() {
        let mut s = LayerState::new();
        assert_eq!(s.apply(LayerAction::Toggle(1), true), 1);
        assert_eq!(s.apply(LayerAction::Toggle(1), true), 1); // repeat while held
        assert_eq!(s.apply(LayerAction::Toggle(1), false), 1); // release is inert
        assert_eq!(s.apply(LayerAction::Toggle(1), true), 0); // pressed again: back
        s.apply(LayerAction::Toggle(1), false);
        // Toggling another layer from Layer1 goes straight to it.
        s.apply(LayerAction::Toggle(1), true);
        s.apply(LayerAction::Toggle(1), false);
        assert_eq!(s.apply(LayerAction::Toggle(2), true), 2);
        s.apply(LayerAction::Toggle(2), false);
        assert_eq!(s.apply(LayerAction::Toggle(2), true), 0);
        s.apply(LayerAction::Toggle(2), false);

        for expected in [1u8, 2, 0, 1] {
            assert_eq!(s.apply(LayerAction::Next, true), expected);
            assert_eq!(s.apply(LayerAction::Next, false), expected);
        }
    }
}
