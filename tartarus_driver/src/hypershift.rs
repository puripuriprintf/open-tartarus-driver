// Phase 3 (docs/DESIGN.md §6②), redesigned in v1.0.5: the physical "Hyper
// Response" thumb button.
//
// The button is invisible on every HID collection we can open — in its
// onboard binding it just sends a plain Alt keypress through the OS-reserved
// boot keyboard collection (Interface 0), which hidapi cannot read on
// Windows. So we detect it with a WH_KEYBOARD_LL hook on VK_MENU here (a
// fallback for when the Interception driver isn't installed — see dpad.rs's
// handle_interception_keyboard for the normal, device-aware detection path),
// and suppress the Alt event so it never reaches other applications
// ("トリガーキー自身のキーコードはOSに送信せずブロックする").
//
// Since v1.1.0 the button is assigned like any other key (config.toml's
// [hypershift] key): on_trigger_edge below, the single place both this hook
// and dpad.rs's Interception path route every edge through, just sends that
// key. Layer switching itself is no longer special to this button: any key
// assigned one of the LAYER* names (vkname::LayerAction) switches layers
// through layer_key below — the default for this button, LAYER1_HOLD, is
// the behavior this project always had (held -> Layer1, released -> Default).

use crate::vkname::LayerAction;
use crate::{eprintln, println, MAX_LAYERS};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LMENU, VK_MENU, VK_RMENU};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDI_DEVICENAME, RID_INPUT, RIM_TYPEKEYBOARD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    RegisterClassExW, SetTimer, SetWindowsHookExW, TranslateMessage, HC_ACTION, HWND_MESSAGE,
    KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_INPUT, WM_KEYDOWN,
    WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW,
};

// The active layer (0 = Default, 1 = Layer1, 2 = Layer2), always
// < main.rs::MAX_LAYERS. Only changed by layer-switch keys (layer_key below)
// and reset_layers. A static AtomicU8 (not Arc/mpsc) because the hook
// procedure below is a plain `extern "system"` fn that cannot capture state,
// and the single-threaded analog-read loop in main.rs's run_driver only
// needs a snapshot per iteration.
pub static CURRENT_LAYER: AtomicU8 = AtomicU8::new(0);

// Routes one physical Hyper Response press (`pressed = true`) or release
// (`false`) edge: sends whatever key the button is assigned (a layer switch
// by default). Both detection paths (this file's hook fallback, and dpad.rs's
// Interception-based device-aware detection) funnel every edge through here.
pub fn on_trigger_edge(pressed: bool) {
    let key = crate::cfg().hypershift.key;
    println!(
        "[hypershift] Hyper Response {} -> {}",
        if pressed { "DOWN" } else { "UP  " },
        crate::vkname::vk_to_name(key)
    );
    crate::send_key(key, !pressed);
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

// ===========================================================================
// Fallback detection (Interception not available)
// ===========================================================================
//
// v1.1.0 fix: this fallback used to swallow EVERY Alt system-wide — a real
// keyboard's Alt+Tab stopped working, and so did any Alt the driver itself
// sent (Hyper assigned LALT, an analog key mapped to LALT/"LALT+..."). Now:
//   1. Injected events (LLKHF_INJECTED: our own SendInput, or another
//      program's) are never touched.
//   2. A physical Alt is held back for a moment, not dropped. A low-level
//      hook can't tell which keyboard an event came from, but Raw Input can,
//      and its WM_INPUT for the same press arrives right after the hook
//      (same thread, see the dpad.rs module comment). So the hook queues the
//      Alt and blocks it; when WM_INPUT names the Tartarus, the edge goes to
//      on_trigger_edge as before, and for any other keyboard the Alt is sent
//      again with the same scan code — Alt+Tab keeps working, a few
//      milliseconds late at most.
//   3. If no WM_INPUT arrives within ALT_DECISION_TIMEOUT, the Alt is treated
//      as a real keyboard's and sent on (fail open: the worst case is that
//      the Hyper Response button acts as a plain Alt, never that a real
//      keyboard's Alt disappears).

const ALT_DECISION_TIMEOUT: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HeldAlt {
    key_up: bool,
    extended: bool,
    at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AltDecision {
    // The Tartarus's Hyper Response button: route to on_trigger_edge(pressed).
    Trigger { pressed: bool },
    // Another keyboard's Alt: send it on (extended = Right Alt).
    Resend { key_up: bool, extended: bool },
}

// The queue of Alt events the hook has held back, waiting for Raw Input to
// name their keyboard. Pure (no Win32), so it's unit-testable.
#[derive(Default)]
struct AltDeferral {
    held: VecDeque<HeldAlt>,
}

impl AltDeferral {
    fn hold(&mut self, key_up: bool, extended: bool, at: Instant) {
        self.held.push_back(HeldAlt { key_up, extended, at });
    }

    // Raw Input reported a physical Alt event from a known device. Matched
    // to the oldest held event (events arrive in the same order on both
    // paths). None if nothing is held (e.g. it already timed out).
    fn on_raw(&mut self, from_tartarus: bool) -> Option<AltDecision> {
        let h = self.held.pop_front()?;
        Some(if from_tartarus {
            AltDecision::Trigger { pressed: !h.key_up }
        } else {
            AltDecision::Resend { key_up: h.key_up, extended: h.extended }
        })
    }

    // Held events nobody claimed in time: sent on as a real keyboard's.
    fn expire(&mut self, now: Instant) -> Vec<AltDecision> {
        let mut out = Vec::new();
        while let Some(h) = self.held.front() {
            if now.duration_since(h.at) < ALT_DECISION_TIMEOUT {
                break;
            }
            let h = self.held.pop_front().unwrap();
            out.push(AltDecision::Resend { key_up: h.key_up, extended: h.extended });
        }
        out
    }
}

static ALT_DEFERRAL: LazyLock<Mutex<AltDeferral>> = LazyLock::new(|| Mutex::new(AltDeferral::default()));

// Raw Input device handle -> is-Tartarus, so the device name is looked up
// once per device rather than on every Alt press.
static RAW_DEVICE_CACHE: LazyLock<Mutex<HashMap<isize, bool>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn apply_decision(d: AltDecision) {
    match d {
        AltDecision::Trigger { pressed } => on_trigger_edge(pressed),
        // send_key sends LALT/RALT by explicit scan code (main.rs), with the
        // injected flag set, so the hook below lets it through.
        AltDecision::Resend { key_up, extended } => {
            crate::send_key(if extended { VK_RMENU } else { VK_LMENU }, key_up)
        }
    }
}

fn raw_device_is_tartarus(device: HANDLE) -> bool {
    let key = device.0 as isize;
    if let Ok(cache) = RAW_DEVICE_CACHE.lock()
        && let Some(known) = cache.get(&key)
    {
        return *known;
    }
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32; // in characters for RIDI_DEVICENAME
    let written = unsafe {
        GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, Some(buf.as_mut_ptr().cast()), &mut len)
    };
    if written == 0 || written == u32::MAX || written as usize > buf.len() {
        return false; // can't read the name: treat as a real keyboard (fail open), don't cache
    }
    let name = String::from_utf16_lossy(&buf[..written as usize]);
    let is_tartarus = crate::dpad::hwid_string_is_tartarus(&name);
    if let Ok(mut cache) = RAW_DEVICE_CACHE.lock() {
        cache.insert(key, is_tartarus);
    }
    is_tartarus
}

// Handles one WM_INPUT: only physical (non-null device) Alt events matter.
fn on_wm_input(lparam: LPARAM) {
    let mut raw = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let got = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as _),
            RID_INPUT,
            Some((&mut raw as *mut RAWINPUT).cast()),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if got == u32::MAX || got == 0 || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return;
    }
    // Injected input (SendInput) reaches Raw Input with no device; the hook
    // never held those, so they must not consume a held entry.
    if raw.header.hDevice.0.is_null() {
        return;
    }
    let kb = unsafe { raw.data.keyboard };
    let vk = kb.VKey;
    if vk != VK_MENU.0 && vk != VK_LMENU.0 && vk != VK_RMENU.0 {
        return;
    }
    let from_tartarus = raw_device_is_tartarus(raw.header.hDevice);
    let decision = ALT_DEFERRAL.lock().ok().and_then(|mut d| d.on_raw(from_tartarus));
    if let Some(d) = decision {
        apply_decision(d);
    }
}

fn flush_expired() {
    let expired = ALT_DEFERRAL.lock().map(|mut d| d.expire(Instant::now())).unwrap_or_default();
    for d in expired {
        apply_decision(d);
    }
}

// Low-level keyboard hook procedure. Runs on the hook thread's message pump.
// Only physical Alt (VK_MENU / VK_LMENU / VK_RMENU without LLKHF_INJECTED)
// is held back; everything else passes through via CallNextHookEx.
unsafe extern "system" fn hypershift_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = event.vkCode as u16;
        let injected = event.flags.0 & LLKHF_INJECTED.0 != 0;
        if !injected && (vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0) {
            let key_up = match wparam.0 as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => Some(false),
                WM_KEYUP | WM_SYSKEYUP => Some(true),
                _ => None,
            };
            if let Some(key_up) = key_up {
                let extended = event.flags.0 & LLKHF_EXTENDED.0 != 0;
                if let Ok(mut d) = ALT_DEFERRAL.lock() {
                    d.hold(key_up, extended, Instant::now());
                    return LRESULT(1); // held; sent on or used as the trigger once WM_INPUT says whose it is
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn raw_input_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            on_wm_input(lparam);
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER => {
            flush_expired();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// A message-only window that receives every keyboard's Raw Input (even in
// the background, RIDEV_INPUTSINK) plus a short timer for expire().
unsafe fn create_raw_input_window(hinstance: HINSTANCE) -> Option<HWND> {
    let class_name = w!("TartarusHypershiftRawInput");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(raw_input_wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe {
        if RegisterClassExW(&wc) == 0 {
            return None;
        }
        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!(""),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )
        .ok()?;
        let device = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06, // keyboard
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32).ok()?;
        SetTimer(hwnd, 1, 10, None);
        Some(hwnd)
    }
}

// Installs the WH_KEYBOARD_LL hook and the Raw Input window on one dedicated
// thread with its own message pump (SetWindowsHookExW needs a live
// GetMessage loop on the installing thread, and keeping both on the same
// thread is what makes the hook-then-WM_INPUT order dependable). This is a
// separate thread from the analog HID read loop, which is fine: it only
// touches Win32 hook/Raw Input APIs, never a HidDevice handle. The thread
// runs for the process lifetime; Windows removes the hook at process exit.
pub fn spawn_hypershift_hook_thread() {
    std::thread::spawn(|| unsafe {
        let hinstance = GetModuleHandleW(None)
            .map(|module| HINSTANCE(module.0))
            .unwrap_or_default();
        if create_raw_input_window(hinstance).is_none() {
            // Without Raw Input there is no way to tell keyboards apart, and
            // holding every Alt would break a real keyboard's Alt again —
            // so don't hook at all: the Hyper Response button then acts as a
            // plain Alt, and real keyboards are untouched.
            eprintln!(
                "WARNING: failed to set up Raw Input for Hypershift; Hyper Response will act as a \
                 plain Alt key (real keyboards are not affected)."
            );
            return;
        }
        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hypershift_hook_proc), hinstance, 0) {
            Ok(_hook) => println!(
                "Hypershift hook installed: the Tartarus's Alt (Hyper Response button) is routed \
                 through on_trigger_edge (sends config.toml's [hypershift] key); other keyboards' Alt is \
                 passed on after a few milliseconds."
            ),
            Err(e) => {
                eprintln!("WARNING: failed to install WH_KEYBOARD_LL hook: {e} (Hypershift disabled)");
                return;
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tartarus_alt_becomes_a_trigger_and_others_are_resent() {
        let t = Instant::now();
        let mut d = AltDeferral::default();
        d.hold(false, false, t);
        d.hold(true, false, t);
        assert_eq!(d.on_raw(true), Some(AltDecision::Trigger { pressed: true }));
        assert_eq!(d.on_raw(true), Some(AltDecision::Trigger { pressed: false }));

        d.hold(false, true, t); // Right Alt on a real keyboard
        assert_eq!(d.on_raw(false), Some(AltDecision::Resend { key_up: false, extended: true }));
        // Nothing held: a stray WM_INPUT is ignored.
        assert_eq!(d.on_raw(false), None);
    }

    #[test]
    fn unclaimed_alt_is_resent_after_the_timeout() {
        let t = Instant::now();
        let mut d = AltDeferral::default();
        d.hold(false, false, t);
        assert!(d.expire(t + Duration::from_millis(10)).is_empty());
        assert_eq!(
            d.expire(t + ALT_DECISION_TIMEOUT),
            vec![AltDecision::Resend { key_up: false, extended: false }]
        );
        assert_eq!(d.on_raw(true), None); // late WM_INPUT finds nothing left
    }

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
