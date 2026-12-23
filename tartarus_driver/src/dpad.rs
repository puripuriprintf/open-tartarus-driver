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

// TEST/PLACEHOLDER D-pad keymap — same throwaway style as main.rs's
// TEST_KEYMAP. The letters deliberately avoid everything TEST_KEYMAP
// ('1'..'0', 'A'..'J') and LAYER1_TEST_KEYMAP (F1..F20) already use (which
// rules out the obvious W/A/S/D set: A and D are taken), so remapped output
// is unambiguous during testing. These are the config module's built-in
// defaults for the D-pad/wheel/middle-click (see config::DriverConfig::defaults()).
pub const DPAD_ARROW_TEST_KEYMAP_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x4B); // 'K'
pub const DPAD_ARROW_TEST_KEYMAP_UP: VIRTUAL_KEY = VIRTUAL_KEY(0x57); // 'W'
pub const DPAD_ARROW_TEST_KEYMAP_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x4C); // 'L'
pub const DPAD_ARROW_TEST_KEYMAP_DOWN: VIRTUAL_KEY = VIRTUAL_KEY(0x53); // 'S'
pub const WHEEL_UP_TEST_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0x4F); // wheel up -> 'O' (tap per notch)
pub const WHEEL_DOWN_TEST_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0x50); // wheel down -> 'P' (tap per notch)
pub const MIDDLE_CLICK_TEST_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0x4D); // middle click -> 'M' (held)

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
