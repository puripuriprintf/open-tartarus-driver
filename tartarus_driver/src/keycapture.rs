// v1.1.0: configui's "Press to set", done by the driver instead of the page.
//
// A browser page can't stop Alt+F4 (closes the browser), Alt+Tab, the Win key
// and its combinations, so pressing one of them to assign it used to act on
// Windows instead. While the page captures, it asks the driver (POST
// /api/capture/start) to install a low-level keyboard hook that swallows
// every key press system-wide and records it; the page polls the recorded
// keys (GET /api/capture/state) and stops the hook when it is done. Win+L and
// Ctrl+Alt+Del are handled by Windows before any hook and still go through.
//
// Swallowing the whole keyboard is only safe for a moment, so the hook also
// goes away on its own when the page stops polling for POLL_TIMEOUT (tab
// closed, browser crashed) and in any case after MAX_DURATION. Keys sent by
// software (the driver's own remapped Tartarus keys included) are swallowed
// too but not recorded: only a real keyboard sets an assignment.

use crate::{eprintln, println};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KillTimer, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

/// The hook goes away if the page hasn't asked for the state for this long.
const POLL_TIMEOUT: Duration = Duration::from_millis(1500);
/// ...and in any case after this long.
const MAX_DURATION: Duration = Duration::from_secs(30);

static ACTIVE: AtomicBool = AtomicBool::new(false);
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
// Bumped for every hook thread, so one that is still winding down after a
// stop can't switch off the capture a new start just began.
static GENERATION: AtomicU32 = AtomicU32::new(0);
static STATE: Mutex<CaptureState> = Mutex::new(CaptureState::new());
static TIMES: Mutex<Option<(Instant, Instant)>> = Mutex::new(None); // (started, last poll)

/// What the page gets from GET /api/capture/state.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CaptureState {
    pub active: bool,
    /// Key names held right now.
    pub down: Vec<String>,
    /// Every key name pressed during this capture, in press order.
    pub order: Vec<String>,
    /// A key that has no name in this driver's vocabulary, pressed since the
    /// last poll ("0x1C" for 変換, ...).
    pub unsupported: Option<String>,
    /// v1.1.0: keys recorded as the symbol they type ("@", "{"), by key
    /// code, so their release finds the same name.
    #[serde(skip)]
    symbol_keys: Vec<(u16, String)>,
}

/// The symbol a key types on the current layout, with Shift held or not.
type SymbolOf<'a> = &'a dyn Fn(u16, bool) -> Option<char>;

impl CaptureState {
    const fn new() -> Self {
        CaptureState { active: false, down: Vec::new(), order: Vec::new(), unsupported: None, symbol_keys: Vec::new() }
    }

    /// One real key press (`down`) or release, by virtual-key code.
    #[cfg(test)]
    fn apply(&mut self, vk: u16, down: bool) {
        self.apply_with(vk, down, &|_, _| None);
    }

    /// Like apply; a key with no name of its own (the symbol keys "@ `",
    /// "[ {", ...) is recorded as the symbol it types. With Shift held that
    /// is the shifted symbol ("{"), which already means Shift, so Shift is
    /// then dropped from the combination.
    fn apply_with(&mut self, vk: u16, down: bool, symbol_of: SymbolOf) {
        let mut name = crate::vkname::vk_to_name(VIRTUAL_KEY(vk));
        if name.starts_with("0x") {
            let held = self.symbol_keys.iter().position(|(k, _)| *k == vk);
            if !down {
                if let Some(i) = held {
                    let (_, symbol) = self.symbol_keys.remove(i);
                    self.down.retain(|n| *n != symbol);
                }
                return;
            }
            if let Some(i) = held {
                name = self.symbol_keys[i].1.clone(); // auto-repeat
            } else {
                let shift = self.down.iter().any(|n| n == "LSHIFT" || n == "RSHIFT");
                let symbol = symbol_of(vk, shift)
                    .map(|c| if c == '+' { "PLUS".to_string() } else { c.to_string() })
                    .filter(|n| crate::vkname::vk_from_name(n).is_some());
                let Some(symbol) = symbol else {
                    self.unsupported = Some(name);
                    return;
                };
                if shift {
                    self.order.retain(|n| n != "LSHIFT" && n != "RSHIFT");
                }
                self.symbol_keys.push((vk, symbol.clone()));
                name = symbol;
            }
        }
        if down {
            if !self.down.contains(&name) {
                self.down.push(name.clone());
            }
            if !self.order.contains(&name) {
                self.order.push(name);
            }
        } else {
            self.down.retain(|n| *n != name);
        }
    }
}

/// Starts a capture (or starts over, if one is running).
pub fn start() {
    if let Ok(mut s) = STATE.lock() {
        *s = CaptureState::new();
    }
    if let Ok(mut t) = TIMES.lock() {
        *t = Some((Instant::now(), Instant::now()));
    }
    if ACTIVE.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || run_hook_thread(generation));
    }
}

pub fn stop() {
    ACTIVE.store(false, Ordering::SeqCst);
    let tid = HOOK_THREAD.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// The keys recorded so far; also keeps the hook alive (see POLL_TIMEOUT).
pub fn poll() -> CaptureState {
    if let Ok(mut t) = TIMES.lock()
        && let Some((_, last)) = t.as_mut()
    {
        *last = Instant::now();
    }
    let Ok(mut s) = STATE.lock() else { return CaptureState::new() };
    let mut out = s.clone();
    out.active = ACTIVE.load(Ordering::SeqCst);
    s.unsupported = None;
    out
}

fn expired() -> bool {
    TIMES
        .lock()
        .ok()
        .and_then(|t| *t)
        .is_none_or(|(started, last)| last.elapsed() > POLL_TIMEOUT || started.elapsed() > MAX_DURATION)
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && ACTIVE.load(Ordering::SeqCst) {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if kb.flags.0 & LLKHF_INJECTED.0 == 0 {
            let down = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
            if let Ok(mut s) = STATE.lock() {
                s.apply_with(kb.vkCode as u16, down, &|vk, shift| typed_symbol(vk, kb.scanCode, shift));
            }
        }
        return LRESULT(1); // swallowed: Windows and every app never see it
    }
    unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
}

/// The character `vk` types on the layout of the window in front, with
/// Shift held or not, without disturbing the keyboard's state (dead keys).
fn typed_symbol(vk: u16, scan: u32, shift: bool) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, ToUnicodeEx};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut state = [0u8; 256];
    if shift {
        state[0x10] = 0x80; // VK_SHIFT
    }
    let mut buf = [0u16; 4];
    let n = unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        ToUnicodeEx(vk as u32, scan, &state, &mut buf, 0x4, layout)
    };
    if n != 1 {
        return None;
    }
    char::from_u32(buf[0] as u32).filter(|c| crate::vkname::SYMBOLS.contains(*c))
}

fn run_hook_thread(generation: u32) {
    let current = || GENERATION.load(Ordering::SeqCst) == generation;
    unsafe {
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let module = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default();
        let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), module, 0) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("[capture] WARNING: could not install the keyboard hook: {e}");
                if current() {
                    ACTIVE.store(false, Ordering::SeqCst);
                    HOOK_THREAD.store(0, Ordering::SeqCst);
                }
                return;
            }
        };
        println!("[capture] Started — keyboard input goes to configui's \"Press to set\" only.");
        // A timer message wakes the loop regularly to check for an abandoned
        // capture; stop() posts WM_QUIT.
        let timer = SetTimer(None, 0, 100, None);
        let mut msg = MSG::default();
        while ACTIVE.load(Ordering::SeqCst) && current() && !expired() {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 || msg.message == WM_QUIT {
                break;
            }
        }
        let _ = KillTimer(None, timer);
        let _ = UnhookWindowsHookEx(hook);
        if current() {
            ACTIVE.store(false, Ordering::SeqCst);
            HOOK_THREAD.store(0, Ordering::SeqCst);
        }
        println!("[capture] Stopped.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_LSHIFT, VK_LWIN, VK_RCONTROL};

    #[test]
    fn records_held_keys_and_press_order() {
        let mut s = CaptureState::new();
        s.apply(VK_LCONTROL.0, true);
        s.apply(b'W' as u16, true);
        s.apply(b'A' as u16, true);
        s.apply(b'A' as u16, true); // auto-repeat: no second entry
        assert_eq!(s.down, ["LCTRL", "W", "A"]);
        s.apply(b'W' as u16, false);
        assert_eq!(s.down, ["LCTRL", "A"]);
        s.apply(b'A' as u16, false);
        s.apply(VK_LCONTROL.0, false);
        assert!(s.down.is_empty());
        assert_eq!(s.order, ["LCTRL", "W", "A"]);
        // Right-hand modifiers and the Win key keep their own names (the page
        // turns modifiers into the left-hand ones).
        s.apply(VK_RCONTROL.0, true);
        s.apply(VK_LWIN.0, true);
        assert_eq!(&s.order[3..], ["RCTRL", "LWIN"]);
    }

    #[test]
    fn symbol_keys_are_recorded_as_their_symbol() {
        // A JIS-like layout: the "@ `" key (0xC0) and the "[ {" key (0xDB).
        let jis = |vk: u16, shift: bool| match (vk, shift) {
            (0xC0, false) => Some('@'),
            (0xC0, true) => Some('`'),
            (0xDB, false) => Some('['),
            (0xDB, true) => Some('{'),
            _ => None,
        };
        let mut s = CaptureState::new();
        s.apply_with(VK_LCONTROL.0, true, &jis);
        s.apply_with(0xC0, true, &jis);
        s.apply_with(0xC0, true, &jis); // auto-repeat
        assert_eq!(s.down, ["LCTRL", "@"]);
        s.apply_with(0xC0, false, &jis);
        s.apply_with(VK_LCONTROL.0, false, &jis);
        assert!(s.down.is_empty());
        assert_eq!(s.order, ["LCTRL", "@"]);

        // Shift+[ is "{": Shift isn't kept on top of it.
        let mut s = CaptureState::new();
        s.apply_with(VK_LSHIFT.0, true, &jis);
        s.apply_with(0xDB, true, &jis);
        assert_eq!(s.order, ["{"]);
        s.apply_with(0xDB, false, &jis);
        s.apply_with(VK_LSHIFT.0, false, &jis);
        assert!(s.down.is_empty());

        // A key that types no symbol is still reported.
        let mut s = CaptureState::new();
        s.apply_with(0xE2, true, &jis);
        assert_eq!(s.unsupported.as_deref(), Some("0xE2"));
        assert!(s.order.is_empty());
    }

    #[test]
    fn unnamed_keys_are_reported_not_recorded() {
        let mut s = CaptureState::new();
        s.apply(0x1C, true); // VK_CONVERT (変換): not in the vocabulary
        assert_eq!(s.unsupported.as_deref(), Some("0x1C"));
        assert!(s.order.is_empty() && s.down.is_empty());
    }
}
