// ===========================================================================
// D-pad / scroll-wheel / wheel-click: defaults and held-key bookkeeping
// ===========================================================================
//
// The Tartarus Pro's 8-way D-pad sends plain arrow keys through its boot
// keyboard interface, its scroll wheel and wheel click a standard mouse
// wheel / middle button. Since v1.1.0 those interfaces are read through
// Microsoft's inbox WinUSB driver (see winusb.rs), which replaced the
// Interception kernel filter used before: kernel-level anti-cheat flags
// Interception. This file keeps what is shared by every input path: the
// built-in default keys and the list of remapped keys currently held, so
// they can be released at shutdown.

use crate::vkname::KeyBinding;
use std::sync::Mutex;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

// The config module's built-in defaults for the D-pad/wheel/middle-click
// (see config::DriverConfig::defaults()). v1.1.4: the arrow keys, the mouse
// wheel and the middle button (before they were placeholder letters K/W/L/S,
// O/P and M).
pub const DPAD_ARROW_TEST_KEYMAP_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x25); // LEFT
pub const DPAD_ARROW_TEST_KEYMAP_UP: VIRTUAL_KEY = VIRTUAL_KEY(0x26); // UP
pub const DPAD_ARROW_TEST_KEYMAP_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x27); // RIGHT
pub const DPAD_ARROW_TEST_KEYMAP_DOWN: VIRTUAL_KEY = VIRTUAL_KEY(0x28); // DOWN
pub const WHEEL_UP_TEST_KEY: VIRTUAL_KEY = crate::vkname::VK_WHEEL_UP; // wheel up -> WHEEL_UP (scrolls one notch per notch rolled)
pub const WHEEL_DOWN_TEST_KEY: VIRTUAL_KEY = crate::vkname::VK_WHEEL_DOWN; // wheel down -> WHEEL_DOWN
pub const MIDDLE_CLICK_TEST_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0x04); // middle click -> MOUSE_MIDDLE (held)

// Remapped keys currently held down (D-pad arrows / middle-click), so
// main.rs's run_driver can force-release them at shutdown exactly like the
// analog keys.
static DPAD_HELD_TEST_KEYS: Mutex<Vec<KeyBinding>> = Mutex::new(Vec::new());

/// Presses or releases `b` — its modifiers too (v1.1.0: the wheel click may
/// be a combination), shared with the analog keys so a modifier two keys
/// hold together stays down until both let go.
pub(crate) fn dpad_send_test_key(b: KeyBinding, key_up: bool) {
    if key_up {
        crate::release_binding(b);
    } else {
        crate::press_binding(b);
    }
    let Ok(mut held) = DPAD_HELD_TEST_KEYS.lock() else {
        return;
    };
    if key_up {
        if let Some(pos) = held.iter().position(|k| *k == b) {
            held.remove(pos);
        }
    } else {
        held.push(b);
    }
}

// Shutdown safety: force-release any remapped D-pad/middle-click key still
// logically held so we never leave a stuck key on the OS (mirrors the analog
// force-release at the end of run_driver in main.rs).
pub fn release_held_dpad_test_keys() {
    let held: Vec<KeyBinding> = match DPAD_HELD_TEST_KEYS.lock() {
        Ok(mut h) => h.drain(..).collect(),
        Err(_) => return,
    };
    for b in held {
        crate::release_binding(b);
    }
}
