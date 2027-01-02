use hidapi::HidApi;
use std::env;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

mod autostart;
mod config;
mod configui;
mod cursor;
mod dpad;
mod emulate;
mod hypershift;
mod keycapture;
mod keypad;
mod lighting;
mod model;
mod presets;
mod repeat;
mod tray;
mod update;
mod vkname;
mod winusb;
mod winusb_setup;
use vkname::KeyBinding;
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Console::{FreeConsole, SetConsoleCtrlHandler};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT,
};

// ===========================================================================
// Locating config.toml / logs/run.log relative to where the binary is
// actually running from
// ===========================================================================
//
// A prior version resolved these paths at COMPILE time via
// `env!("CARGO_MANIFEST_DIR")`. That bakes in the absolute path of whichever
// machine built the binary — harmless for a local `cargo build`, but it means
// a binary built on a CI runner (e.g. `D:\a\open-tartarus-driver\...`) ships
// with that CI path hardcoded, so config.toml/run.log can never be found on
// a user's machine no matter where the exe is placed (confirmed in the wild
// via the GitHub Actions release build). Resolved at runtime instead:
//   - Distributed build: the exe sits next to config.toml/logs/ (the
//     packaged release layout), so its own directory is the right base.
//   - Dev build (`cargo run`/`cargo build`, debug or release): the exe lives
//     under `tartarus_driver/target/<profile>/`, so walk back up past
//     `target/<profile>` and the crate dir to the repo root, matching where
//     config.toml has always lived for development.
pub fn app_root() -> std::path::PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let looks_like_build_profile_dir = exe_dir
        .file_name()
        .is_some_and(|n| n == "debug" || n == "release");
    if looks_like_build_profile_dir
        && let Some(target_dir) = exe_dir.parent()
        && target_dir.file_name().is_some_and(|n| n == "target")
        && let Some(repo_root) = target_dir.parent().and_then(|p| p.parent())
    {
        return repo_root.to_path_buf();
    }
    exe_dir
}

pub fn config_path() -> std::path::PathBuf {
    app_root().join("config.toml")
}

fn log_path() -> std::path::PathBuf {
    app_root().join("logs").join("run.log")
}

// v1.0.6 hot-reload: config.toml's current mtime, or None if it can't be
// stat'd (missing, or some other I/O error) — a plain sentinel rather than
// panicking/crashing, since "no file" is an ordinary, already-handled state
// (config::load()/try_reload() both fall back gracefully). Comparing two
// `Option<SystemTime>` values with `!=` also means a config.toml that's
// created for the first time WHILE the driver is already running (None ->
// Some(...)) is correctly detected as a change, not just edits to an
// existing file.
fn config_mtime_now() -> Option<std::time::SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}

// ===========================================================================
// Always-on file logging
// ===========================================================================
//
// Piping stdout through `Tee-Object` from PowerShell has repeatedly failed in
// practice (wrong shell cwd, mangled multi-line pastes, etc.), losing test
// output. So the program writes its own log directly, independent of however
// it's invoked.
//
// The actual disk write happens on its own background thread, off of
// whichever thread called println!/eprintln!. This matters because the
// D-pad/wheel/Hypershift path (dpad.rs) and the analog key-read loop below
// both log on every single keystroke/wheel-notch transition, on the same
// thread that's also responsible for actually forwarding/remapping that
// event as fast as possible — a synchronous file write (a syscall, however
// fast) sitting in that path directly adds to input latency, which runs
// against this project's whole point. println!/eprintln! now only do a
// cheap in-memory channel send; the writer thread does the real I/O
// whenever it gets to it, however far behind that ends up being.
static LOG_SENDER: OnceLock<std::sync::mpsc::Sender<String>> = OnceLock::new();

fn init_log_file() {
    let path = log_path();
    // After an automatic reconnect (tray --after <pid>), keep the previous
    // run's log: it says why the reconnect happened.
    if std::env::args().any(|a| a == "--after") {
        let _ = std::fs::copy(&path, path.with_file_name("run-before-restart.log"));
    }
    // `logs/` is gitignored and not part of a fresh clone/release download
    // (see .gitignore), so it may not exist yet; File::create alone would
    // fail since it never creates missing parent directories.
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match std::fs::File::create(&path) {
        Ok(mut file) => {
            let (tx, rx) = std::sync::mpsc::channel::<String>();
            let _ = LOG_SENDER.set(tx);
            std::thread::spawn(move || {
                use std::io::{Seek, Write};
                // `tray` mode is meant to run for days at a time, and every
                // keystroke/wheel-notch transition logs a line — cap the
                // file at ~5 MiB instead of growing it unbounded for the
                // life of the process. Restarting the file (rather than
                // deleting/renaming) keeps this thread's single open handle
                // valid throughout.
                const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
                let mut written: u64 = 0;
                for line in rx {
                    if written >= MAX_LOG_BYTES {
                        let _ = file.set_len(0);
                        let _ = file.rewind();
                        let _ = file.write_all(b"[log truncated at ~5 MiB; continuing]\n");
                        written = 0;
                    }
                    written += line.len() as u64 + 1;
                    let _ = file.write_all(line.as_bytes());
                    let _ = file.write_all(b"\n");
                }
            });
            std::println!("Logging to {}", path.display());
        }
        Err(e) => std::eprintln!(
            "WARNING: could not open log file {}: {e} (console-only)",
            path.display()
        ),
    }
}

// Shadow println!/eprintln! everywhere below this point so every existing
// call site gets file logging for free, with zero other changes needed.
// #[macro_export] (rather than relying on textual scoping) so config/'s
// submodules / configui.rs can use them too via `crate::{println, eprintln}`
// regardless of where `mod config;` etc. appear relative to these definitions.
#[macro_export]
macro_rules! println {
    () => {{ std::println!(); }};
    ($($arg:tt)*) => {{
        let s = format!($($arg)*);
        std::println!("{s}");
        if let Some(tx) = $crate::LOG_SENDER.get() {
            let _ = tx.send(s);
        }
    }};
}
#[macro_export]
macro_rules! eprintln {
    () => {{ std::eprintln!(); }};
    ($($arg:tt)*) => {{
        let s = format!($($arg)*);
        std::eprintln!("{s}");
        if let Some(tx) = $crate::LOG_SENDER.get() {
            let _ = tx.send(s);
        }
    }};
}

// Phase 4: loaded at startup (config.toml if present, else built-in
// placeholder defaults — see config/load.rs). v1.0.6: an `RwLock<Option<Arc<_>>>`
// rather than the earlier `OnceLock` specifically so `run_driver`'s loop can
// hot-swap it when config.toml changes on disk (see its ~1s mtime-poll
// block) without needing a reference threaded through every function —
// the WinUSB reader threads and the main analog-read loop both just call
// `cfg()` fresh whenever they need it. Reads (`cfg()`) are a cheap
// refcount-bump `Arc` clone; writes (reloads) happen at most ~once/sec, so
// there's no meaningful lock contention either way.
static CONFIG: RwLock<Option<Arc<config::DriverConfig>>> = RwLock::new(None);
fn cfg() -> Arc<config::DriverConfig> {
    CONFIG
        .read()
        .unwrap()
        .clone()
        .expect("CONFIG must be set at the start of main() before anything reads it")
}
fn set_cfg(new_cfg: config::DriverConfig) {
    *CONFIG.write().unwrap() = Some(Arc::new(new_cfg));
}

const VID: u16 = model::VID;
// The Tartarus Pro's; the V2 (model.rs) has no analog interface.
const PID: u16 = 0x0244;

// Interface 1 / endpoint 0x82 emits this report ID for the 20 analog keys.
// Reverse-engineered via USBPcap capture on 2026-07-18 (docs/reference/logs/capture.pcap):
// byte[0] = report ID, byte[1..=20] = one 0-255 depth value per physical key.
// Confirmed 2026-07-18 (docs/reference/logs/keymap_log.txt): byte offset N == the number
// printed on keycap N (identity mapping, no permutation).
const ANALOG_REPORT_ID: u8 = 0x06;
// key01..key20, on the Tartarus Pro and the Tartarus V2 alike.
const NUM_KEYS: usize = 20;

// Phase v1.0.5 (Hyper Shift redesign): the analog keymap now holds up to 3
// layers (index 0 = Default, 1 = Layer1, 2 = Layer2) instead of two fixed
// fields. Since v1.1.0 any key assigned a LAYER* name switches between them
// (see hypershift::layer_key).
pub const MAX_LAYERS: usize = 3;

// Hysteresis thresholds per docs/DESIGN.md §6.1 (recommended values). Phase 4:
// these are now specifically the BUILT-IN DEFAULT used by the config module
// whenever config.toml has no [actuation] section (or an invalid t_on/t_off
// pair) — see config::DriverConfig::defaults(). The actual analog loop below
// always reads the live values via cfg().actuation, never these consts
// directly.
const T_ON: u8 = 100;
const T_OFF: u8 = 80;

// The Default layer's built-in keymap (v1.1.4: a game-style left-hand layout,
// Esc 1 2 3 4 / Tab Q W E R / LShift A S D F / LCtrl Z X C, key20 = Space;
// before it was a placeholder '1'..'9','0','A'..'J').
// Phase 4: this is now specifically the BUILT-IN DEFAULT used by the config module
// whenever config.toml doesn't override a given key (or doesn't exist at
// all) — see config::DriverConfig::defaults(). Editing this array changes
// what a machine with no config.toml (or an incomplete one) falls back to.
const TEST_KEYMAP: [VIRTUAL_KEY; NUM_KEYS] = [
    VIRTUAL_KEY(0x1B), // key01 -> ESCAPE
    VIRTUAL_KEY(0x31), // key02 -> '1'
    VIRTUAL_KEY(0x32), // key03 -> '2'
    VIRTUAL_KEY(0x33), // key04 -> '3'
    VIRTUAL_KEY(0x34), // key05 -> '4'
    VIRTUAL_KEY(0x09), // key06 -> TAB
    VIRTUAL_KEY(0x51), // key07 -> 'Q'
    VIRTUAL_KEY(0x57), // key08 -> 'W'
    VIRTUAL_KEY(0x45), // key09 -> 'E'
    VIRTUAL_KEY(0x52), // key10 -> 'R'
    VIRTUAL_KEY(0xA0), // key11 -> LSHIFT
    VIRTUAL_KEY(0x41), // key12 -> 'A'
    VIRTUAL_KEY(0x53), // key13 -> 'S'
    VIRTUAL_KEY(0x44), // key14 -> 'D'
    VIRTUAL_KEY(0x46), // key15 -> 'F'
    VIRTUAL_KEY(0xA2), // key16 -> LCTRL
    VIRTUAL_KEY(0x5A), // key17 -> 'Z'
    VIRTUAL_KEY(0x58), // key18 -> 'X'
    VIRTUAL_KEY(0x43), // key19 -> 'C'
    VIRTUAL_KEY(0x20), // key20 -> SPACE
];

// TEST/PLACEHOLDER Layer1 (Hypershift) keymap — not a real layout, just enough
// to prove the layer switch end to end. key01..key20 -> F1..F20 so Layer1 hits
// are trivially distinguishable from the Default layer during testing.
const LAYER1_TEST_KEYMAP: [VIRTUAL_KEY; NUM_KEYS] = [
    VIRTUAL_KEY(0x70), // key01 -> F1
    VIRTUAL_KEY(0x71), // key02 -> F2
    VIRTUAL_KEY(0x72), // key03 -> F3
    VIRTUAL_KEY(0x73), // key04 -> F4
    VIRTUAL_KEY(0x74), // key05 -> F5
    VIRTUAL_KEY(0x75), // key06 -> F6
    VIRTUAL_KEY(0x76), // key07 -> F7
    VIRTUAL_KEY(0x77), // key08 -> F8
    VIRTUAL_KEY(0x78), // key09 -> F9
    VIRTUAL_KEY(0x79), // key10 -> F10
    VIRTUAL_KEY(0x7A), // key11 -> F11
    VIRTUAL_KEY(0x7B), // key12 -> F12
    VIRTUAL_KEY(0x7C), // key13 -> F13
    VIRTUAL_KEY(0x7D), // key14 -> F14
    VIRTUAL_KEY(0x7E), // key15 -> F15
    VIRTUAL_KEY(0x7F), // key16 -> F16
    VIRTUAL_KEY(0x80), // key17 -> F17
    VIRTUAL_KEY(0x81), // key18 -> F18
    VIRTUAL_KEY(0x82), // key19 -> F19
    VIRTUAL_KEY(0x83), // key20 -> F20
];

// TEST/PLACEHOLDER Layer2 (3rd layer) keymap — same throwaway style as
// TEST_KEYMAP/LAYER1_TEST_KEYMAP, only reachable when some key is assigned
// LAYER2_HOLD / LAYER2_TOGGLE / LAYER_NEXT. Reuses
// vkname.rs's 20 named specials (LEFT..INSERT) so it's trivially
// distinguishable from both other layers during testing without needing any
// new vkname vocabulary.
const LAYER2_TEST_KEYMAP: [VIRTUAL_KEY; NUM_KEYS] = [
    VIRTUAL_KEY(0x25), // key01 -> LEFT
    VIRTUAL_KEY(0x26), // key02 -> UP
    VIRTUAL_KEY(0x27), // key03 -> RIGHT
    VIRTUAL_KEY(0x28), // key04 -> DOWN
    VIRTUAL_KEY(0x20), // key05 -> SPACE
    VIRTUAL_KEY(0x0D), // key06 -> ENTER
    VIRTUAL_KEY(0x09), // key07 -> TAB
    VIRTUAL_KEY(0x1B), // key08 -> ESCAPE
    VIRTUAL_KEY(0x08), // key09 -> BACKSPACE
    VIRTUAL_KEY(0xA0), // key10 -> LSHIFT
    VIRTUAL_KEY(0xA1), // key11 -> RSHIFT
    VIRTUAL_KEY(0xA2), // key12 -> LCTRL
    VIRTUAL_KEY(0xA3), // key13 -> RCTRL
    VIRTUAL_KEY(0xA4), // key14 -> LALT
    VIRTUAL_KEY(0xA5), // key15 -> RALT
    VIRTUAL_KEY(0x24), // key16 -> HOME
    VIRTUAL_KEY(0x23), // key17 -> END
    VIRTUAL_KEY(0x21), // key18 -> PAGEUP
    VIRTUAL_KEY(0x22), // key19 -> PAGEDOWN
    VIRTUAL_KEY(0x2D), // key20 -> INSERT
];

// Set by console_ctrl_handler (Ctrl+C, Ctrl+Break, console window closed,
// logoff, or shutdown) so the main analog-read loop can notice and exit its
// own way — running the existing "force-release any key still logically
// held" cleanup at the bottom of main() — instead of Windows just killing
// the process outright, which would skip that cleanup and could leave a key
// stuck down on the OS. The loop's sleep granularity (500us) means this is
// noticed almost immediately, well within the few seconds Windows grants a
// console handler to actually exit.
static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

// v1.1.0: set when the keypad's connection is lost (Windows resets USB
// devices on sleep/wake, or it was unplugged). The main loop then ends like a
// shutdown, and tray mode starts a fresh copy of itself that waits for the
// keypad and sets everything up again (WinUSB claims, the analog unlock,
// lighting). Ported from miko2756's fork, commit d61846b.
pub(crate) static RESTART_REQUESTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn request_restart(reason: &str) {
    if !RESTART_REQUESTED.swap(true, Ordering::SeqCst) {
        println!("Reconnecting to the keypad: {reason}.");
    }
}

// v1.1.4: set by the settings page's "Restart" button, so a tray driver
// still waiting for the keypad restarts too (RESTART_REQUESTED alone is
// only acted on once the driver loop runs).
static RESTART_BY_USER: AtomicBool = AtomicBool::new(false);

/// The settings page's "Restart" button: the tray driver starts a fresh
/// copy of itself, which opens everything again (as after a reconnect).
/// Only the tray driver can: elsewhere nothing would start it again.
pub(crate) fn restart_from_settings() -> Result<(), String> {
    if !update::IN_TRAY.load(Ordering::SeqCst) {
        return Err("only the tray driver (tartarus_driver.exe) can restart itself".to_string());
    }
    println!("Restart asked for on the settings page.");
    // Leave the settings page a moment to read the answer.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(500));
        RESTART_BY_USER.store(true, Ordering::SeqCst);
        request_restart("restart asked for on the settings page");
    });
    Ok(())
}

unsafe extern "system" fn console_ctrl_handler(_ctrl_type: u32) -> BOOL {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
    BOOL(1) // handled: don't run Windows' default action (immediate termination)
}

// Left/Right pairs whose scan codes SendInput's own wVk-only path (wScan=0,
// no KEYEVENTF_SCANCODE — what every other key here relies on) does not
// reliably preserve. Confirmed on real hardware/Valorant (2026-07-27):
// LSHIFT arrived as RSHIFT, and RSHIFT arrived as nothing at all. Unlike
// Ctrl/Alt, Shift's two sides don't share a base scan code distinguished by
// the extended-key flag — they are genuinely different PC/AT Set 1 codes
// (0x2A vs 0x36) with no such flag to fall back on, so this pair is where
// Windows' own wVk->scancode derivation is known to fail. Ctrl/Alt use the
// same base code (Ctrl=0x1D, Alt=0x38) as their Left variant, extended for
// Right — included here too since they share the same theoretical risk
// (SendInput deriving the wrong one from wVk alone), even though only Shift
// has been confirmed broken in practice so far.
//
// Every other key (letters, digits, F-keys, media keys, etc.) keeps using
// the plain wVk-only path below unchanged, since that's already
// hardware-verified working — this table only overrides the handful of
// keys where it isn't.
fn explicit_scan_code(vk: VIRTUAL_KEY) -> Option<(u16, bool)> {
    // (scan code, is_extended)
    match vk {
        VK_LSHIFT => Some((0x2A, false)),
        VK_RSHIFT => Some((0x36, false)),
        VK_LCONTROL => Some((0x1D, false)),
        VK_RCONTROL => Some((0x1D, true)),
        VK_LMENU => Some((0x38, false)),
        VK_RMENU => Some((0x38, true)),
        _ => None,
    }
}

// v1.1.0: mouse buttons/wheel assigned like keys (vkname::MOUSE_KEY_TABLE).
// Returns the (flags, mouseData) to send, or None when nothing is sent (a
// wheel notch fires on key-down only).
fn mouse_input_for(action: vkname::MouseAction, key_up: bool) -> Option<(MOUSE_EVENT_FLAGS, u32)> {
    use vkname::MouseAction;
    const WHEEL_DELTA: i32 = 120;
    Some(match (action, key_up) {
        (MouseAction::Button(1), false) => (MOUSEEVENTF_LEFTDOWN, 0),
        (MouseAction::Button(1), true) => (MOUSEEVENTF_LEFTUP, 0),
        (MouseAction::Button(2), false) => (MOUSEEVENTF_RIGHTDOWN, 0),
        (MouseAction::Button(2), true) => (MOUSEEVENTF_RIGHTUP, 0),
        (MouseAction::Button(3), false) => (MOUSEEVENTF_MIDDLEDOWN, 0),
        (MouseAction::Button(3), true) => (MOUSEEVENTF_MIDDLEUP, 0),
        // XBUTTON1 = 1, XBUTTON2 = 2 in mouseData.
        (MouseAction::Button(b @ (4 | 5)), up) => {
            (if up { MOUSEEVENTF_XUP } else { MOUSEEVENTF_XDOWN }, (b - 3) as u32)
        }
        (MouseAction::Button(_), _) => return None,
        (MouseAction::Wheel { .. }, true) => return None,
        (MouseAction::Wheel { horizontal, positive }, false) => {
            let delta = if positive { WHEEL_DELTA } else { -WHEEL_DELTA };
            (if horizontal { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL }, delta as u32)
        }
    })
}

/// Hands one input event to Windows. Under `cargo test` nothing is sent:
/// tests drive the same key paths as the real driver (emulate.rs presses
/// key05, which types "5"), and those keys used to land in whatever window
/// had the focus while the tests ran.
fn send_input(input: INPUT) {
    if cfg!(test) {
        return;
    }
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}
fn send_mouse(action: vkname::MouseAction, key_up: bool) {
    let Some((flags, data)) = mouse_input_for(action, key_up) else { return };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    send_input(input);
}

/// A relative mouse move (the cursor keys, cursor.rs).
fn send_mouse_move(dx: i32, dy: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } },
    };
    send_input(input);
}

/// The cursor keys' [mouse] settings; the defaults before a config is set.
fn mouse_settings() -> config::MouseCursor {
    CONFIG.read().ok().and_then(|c| c.as_ref().map(|c| c.mouse)).unwrap_or_default()
}

fn send_key(vk: VIRTUAL_KEY, key_up: bool) {
    if vk == vkname::VK_NONE {
        return; // "no assignment": the key does nothing
    }
    if let Some(action) = vkname::cursor_action(vk) {
        cursor::key(action, key_up);
        return;
    }
    if let Some(action) = vkname::layer_action(vk) {
        hypershift::layer_key(action, key_up);
        return;
    }
    if let Some(action) = vkname::mouse_action(vk) {
        send_mouse(action, key_up);
        return;
    }
    // v1.1.0: software auto-repeat (see repeat.rs) — SendInput keys never
    // repeat on their own.
    if key_up {
        repeat::key_up(vk);
    } else {
        repeat::key_down(vk);
    }
    send_keyboard(vk, key_up);
}

/// One auto-repeat key-down (repeat.rs), like a real keyboard's typematic
/// repeat: another key-down with no key-up in between.
pub(crate) fn send_repeat(vk: VIRTUAL_KEY) {
    send_keyboard(vk, false);
}

fn send_keyboard(vk: VIRTUAL_KEY, key_up: bool) {
    let key_up_flag = if key_up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let ki = match explicit_scan_code(vk) {
        // Scan-code-based send: wVk is ignored by SendInput once
        // KEYEVENTF_SCANCODE is set, so it's left at 0 per the documented
        // contract for that flag.
        Some((scan, extended)) => {
            let mut flags = key_up_flag | KEYEVENTF_SCANCODE;
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            }
        }
        // Unchanged, hardware-verified path for every other key.
        None => KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: key_up_flag,
            time: 0,
            dwExtraInfo: 0,
        },
    };
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki },
    };
    send_input(input);
}

// v1.1.0: an analog key may hold modifiers around its key ("LCTRL+C"). Two
// keys can share a modifier (key05 = "LCTRL+C", key06 = "LCTRL+V"), so each
// modifier is counted: it goes down when the first binding using it is
// pressed and up only when the last one is released. A binding whose own
// key is a modifier (plain "LCTRL") counts towards it the same way.
//
// A symbol ("@", "{", see vkname::SYMBOLS) is turned into the key that types
// it on the current keyboard layout when pressed, plus the modifiers that
// needs (Shift for "{"); they're counted like the binding's own modifiers,
// and the same key is let go on release even if the layout changed meanwhile.
#[derive(Default)]
pub(crate) struct ModifierHolds {
    counts: [u8; vkname::MODIFIERS.len()],
    /// Symbols held now: (symbol, the key sent for it, modifier bits it added).
    symbols: Vec<(VIRTUAL_KEY, VIRTUAL_KEY, u8)>,
}

/// What a symbol resolves to: the key that types it and the MODIFIERS bits
/// it needs, or None if the layout can't type it.
pub(crate) type SymbolResolver<'a> = &'a dyn Fn(char) -> Option<(VIRTUAL_KEY, u8)>;

impl ModifierHolds {
    // Bits of MODIFIERS this binding holds, its own key included.
    fn mod_bits(b: KeyBinding) -> u8 {
        b.mods | vkname::modifier_index(b.key).map_or(0, |i| 1 << i)
    }

    /// Key events (vk, key_up) to send for pressing `b`: modifiers first,
    /// then its keys in order ("W+A+S+D": W, A, S, D).
    #[cfg(test)]
    pub(crate) fn press(&mut self, b: KeyBinding) -> Vec<(VIRTUAL_KEY, bool)> {
        self.press_with(b, &|_| None)
    }

    pub(crate) fn press_with(&mut self, b: KeyBinding, resolve: SymbolResolver) -> Vec<(VIRTUAL_KEY, bool)> {
        let mut bits = Self::mod_bits(b);
        let mut keys = Vec::new();
        for key in b.keys().filter(|k| vkname::modifier_index(*k).is_none()) {
            match vkname::symbol_char(key) {
                Some(c) => match resolve(c) {
                    Some((real, need)) => {
                        bits |= need;
                        self.symbols.push((key, real, need));
                        keys.push(real);
                    }
                    None => eprintln!("[keys] \"{c}\" can't be typed with the current keyboard layout"),
                },
                None => keys.push(key),
            }
        }
        let mut events = Vec::new();
        for (i, (_, vk)) in vkname::MODIFIERS.iter().enumerate() {
            if bits & (1 << i) != 0 {
                if self.counts[i] == 0 {
                    events.push((*vk, false));
                }
                self.counts[i] = self.counts[i].saturating_add(1);
            }
        }
        events.extend(keys.into_iter().map(|k| (k, false)));
        events
    }

    /// Key events to send for releasing `b`: its keys first (last pressed
    /// first), then modifiers (in reverse order) that no other held binding
    /// still needs.
    pub(crate) fn release(&mut self, b: KeyBinding) -> Vec<(VIRTUAL_KEY, bool)> {
        let mut bits = Self::mod_bits(b);
        let mut events = Vec::new();
        for key in b.keys().rev().filter(|k| vkname::modifier_index(*k).is_none()) {
            if vkname::symbol_char(key).is_some() {
                // Not held if the layout couldn't type it.
                if let Some(pos) = self.symbols.iter().rposition(|s| s.0 == key) {
                    let (_, real, need) = self.symbols.remove(pos);
                    bits |= need;
                    events.push((real, true));
                }
            } else {
                events.push((key, true));
            }
        }
        for (i, (_, vk)) in vkname::MODIFIERS.iter().enumerate().rev() {
            if bits & (1 << i) != 0 && self.counts[i] > 0 {
                self.counts[i] -= 1;
                if self.counts[i] == 0 {
                    events.push((*vk, true));
                }
            }
        }
        events
    }
}

static MODIFIER_HOLDS: Mutex<ModifierHolds> =
    Mutex::new(ModifierHolds { counts: [0; vkname::MODIFIERS.len()], symbols: Vec::new() });

/// The key that types `c` on the keyboard layout of the window in front
/// (the one that gets the input), and the modifiers it needs.
fn resolve_symbol(c: char) -> Option<(VIRTUAL_KEY, u8)> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, VkKeyScanExW};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let scan = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        VkKeyScanExW(c as u16, GetKeyboardLayout(thread))
    };
    symbol_from_scan(scan)
}

/// VkKeyScanExW's answer -> (key, MODIFIERS bits): its high byte is 1 Shift,
/// 2 Ctrl, 4 Alt (sent as the left-hand keys); -1 means no key types it.
fn symbol_from_scan(scan: i16) -> Option<(VIRTUAL_KEY, u8)> {
    if scan == -1 {
        return None;
    }
    let (vk, state) = ((scan as u16) & 0xFF, ((scan as u16) >> 8) & 0xFF);
    if state & !0x07 != 0 {
        return None; // needs a Japanese-input or other layout-specific state
    }
    let bit = |name: &str| vkname::MODIFIERS.iter().position(|(n, _)| *n == name).map_or(0, |i| 1u8 << i);
    let mut bits = 0;
    if state & 1 != 0 {
        bits |= bit("LSHIFT");
    }
    if state & 2 != 0 {
        bits |= bit("LCTRL");
    }
    if state & 4 != 0 {
        bits |= bit("LALT");
    }
    Some((VIRTUAL_KEY(vk), bits))
}

pub(crate) fn press_binding(b: KeyBinding) {
    let events = MODIFIER_HOLDS.lock().map(|mut h| h.press_with(b, &resolve_symbol)).unwrap_or_else(|_| vec![(b.key, false)]);
    for (vk, up) in events {
        send_key(vk, up);
    }
}

pub(crate) fn release_binding(b: KeyBinding) {
    let events = MODIFIER_HOLDS.lock().map(|mut h| h.release(b)).unwrap_or_else(|_| vec![(b.key, true)]);
    for (vk, up) in events {
        send_key(vk, up);
    }
}

// docs/DESIGN.md §6② step 3: on the transition BACK TO Default (from any other
// layer — not on every transition, and specifically not on the Default ->
// Layer1/Layer2 press edge), force-send KeyUp for every key still logically
// down so nothing stays stuck sending a non-Default layer's key after
// returning to Default. (If the physical key is still past T_ON afterwards,
// the next report re-presses it fresh under Default.) A key already held
// when Hyper Shift engages (leaving Default) deliberately keeps sending
// whatever it was pressed with for the rest of that hold — this is the
// original, hardware-verified momentary design, and generalizing it to fire
// on every transition (tried briefly during v1.0.5 development) turned out
// to be a real regression: it force-released+re-pressed an already-held key
// the instant Hyper Shift engaged, sending both the Default and the new
// layer's key back-to-back instead of a clean switch. Shared by the real
// driver loop and `emulate` mode (see emulate.rs) so both exercise this edge
// exactly the same way.
//
// v1.1.0: a key that is itself a layer switch (LAYER*) is left alone unless
// `include_layer_keys`: releasing it here would re-press it on the next
// report while it is still held — for a toggle key that is the very press
// that just returned to Default, which would switch straight back. Its own
// physical release still goes through normally. A config reload passes true
// to release everything.
pub(crate) fn force_keyup_on_layer_change(pad: &mut keypad::KeyPad, start: Instant, include_layer_keys: bool) {
    for i in 0..NUM_KEYS {
        if !include_layer_keys && pad[i].is_some_and(|b| vkname::layer_action(b.key).is_some()) {
            continue;
        }
        if let Some(b) = pad.forget(i) {
            release_binding(b);
            println!(
                "[t={:>8.3}s] key{:02} UP   (forced: Hyper Shift layer changed)",
                start.elapsed().as_secs_f64(),
                i + 1
            );
        }
    }
}

fn layer_name(layer: usize) -> String {
    if layer == 0 {
        "Default".to_string()
    } else {
        format!("Layer{layer}")
    }
}

// Runs the hysteresis + keymap + SendInput decision for one already-parsed
// analog report: `depths[i]` is the 0-255 depth for key(i+1) (report ID 6,
// bytes[1..=NUM_KEYS]). `layer` is the active Hyper Shift layer index (0 =
// Default, per hypershift::CURRENT_LAYER — always < MAX_LAYERS). Shared by
// the real driver loop (fed from an actual HID read) and `emulate` mode (fed
// from a synthetic depth array typed at a terminal — see emulate.rs), so
// both exercise identical logic bit-for-bit.
pub(crate) fn process_key_depths(depths: &[u8; NUM_KEYS], layer: usize, pad: &mut keypad::KeyPad, start: Instant) {
    let cfg = cfg();
    // v1.1.0: a keypad with plain on/off keys (the Tartarus V2) sends
    // 0 / 255, so the actuation settings (and rapid trigger) don't apply.
    let analog = model::current().analog();
    let t = |s: &Instant| s.elapsed().as_secs_f64();
    for (i, &depth) in depths.iter().enumerate() {
        let thresholds = if analog { cfg.actuation.for_key(i) } else { (127, 128) };
        let rapid = analog.then(|| cfg.rapid_trigger.for_key(i));
        let binding = |k: usize| cfg.analog.layers[layer][k];
        for send in pad.on_depth(i, depth, thresholds, rapid, cfg.snap_tap.group_of(i), binding) {
            match send {
                keypad::Send::Press(k, b) | keypad::Send::SnapPress(k, b) => {
                    press_binding(b);
                    let why = if matches!(send, keypad::Send::SnapPress(..)) { ", Snap Tap: back" } else { "" };
                    println!(
                        "[t={:>8.3}s] key{:02} DOWN (depth={:#04x}, layer={}, sends {}{why})",
                        t(&start),
                        k + 1,
                        depths[k],
                        layer_name(layer),
                        vkname::binding_to_name(b)
                    );
                }
                keypad::Send::Release(k, b) | keypad::Send::SnapRelease(k, b) => {
                    release_binding(b);
                    let why = if matches!(send, keypad::Send::SnapRelease(..)) {
                        format!(", Snap Tap: key{:02} pressed", i + 1)
                    } else {
                        String::new()
                    };
                    println!("[t={:>8.3}s] key{:02} UP   (depth={:#04x}{why})", t(&start), k + 1, depths[k]);
                }
            }
        }
    }
}

// Filters hidapi's device list down to the Tartarus Pro's collections that
// are actually readable: matching VID/PID, minus the two boot collections
// (Usage Page 0x01, Usage 0x02 "Mouse" / 0x06 "Keyboard") that Windows' HID
// class driver claims exclusively (ReadFile on them always fails with
// ACCESS_DENIED). Shared by open_analog_devices below (which exits the
// process if this comes back empty — fine for the driver's fail-fast CLI
// startup) and configui's try_open_analog_devices (which must fail soft
// instead, since it runs inside the long-lived config web server).
pub(crate) fn analog_device_infos(api: &HidApi) -> Vec<hidapi::DeviceInfo> {
    api.device_list()
        .filter(|d| d.vendor_id() == VID && d.product_id() == PID)
        .filter(|d| !(d.usage_page() == 0x0001 && (d.usage() == 0x0002 || d.usage() == 0x0006)))
        .cloned()
        .collect()
}

fn open_analog_devices(api: &HidApi) -> Vec<(i32, hidapi::HidDevice)> {
    let infos = analog_device_infos(api);

    if infos.is_empty() {
        eprintln!(
            "Tartarus Pro (VID {:#06x} / PID {:#06x}) not found. Is it plugged in?",
            VID, PID
        );
        std::process::exit(1);
    }

    let mut devices = Vec::new();
    for info in &infos {
        match info.open_device(api) {
            Ok(device) => {
                if let Err(e) = device.set_blocking_mode(false) {
                    eprintln!(
                        "[if{}] failed to set non-blocking mode: {e}",
                        info.interface_number()
                    );
                    continue;
                }
                devices.push((info.interface_number(), device));
            }
            Err(e) => {
                eprintln!(
                    "[if{}] failed to open (skipping): {e}",
                    info.interface_number()
                );
            }
        }
    }

    if devices.is_empty() {
        eprintln!("No interfaces could be opened.");
        std::process::exit(1);
    }

    devices
}

// Interface 2's control channel (analog unlock, lighting). Normally an HID
// feature report; when interface 2 is bound to WinUSB (winusb\setup-winusb.ps1)
// the HID collection no longer exists and the same report goes out as a
// WinUSB control transfer instead.
pub(crate) enum ControlChannel {
    Hid(hidapi::HidDevice),
    WinUsb(&'static winusb::WinUsbDevice),
}

impl ControlChannel {
    pub(crate) fn send_feature_report(&self, data: &[u8]) -> Result<(), String> {
        match self {
            ControlChannel::Hid(d) => d.send_feature_report(data).map_err(|e| e.to_string()),
            ControlChannel::WinUsb(d) => d.send_feature_report(data),
        }
    }

    /// Reads the device's reply to the last command into `buf` (91 bytes,
    /// `buf[0]` = report ID 0, then the 90-byte razer_report).
    pub(crate) fn get_feature_report(&self, buf: &mut [u8; 91]) -> Result<(), String> {
        buf[0] = 0;
        match self {
            ControlChannel::Hid(d) => d.get_feature_report(buf).map(|_| ()).map_err(|e| e.to_string()),
            ControlChannel::WinUsb(d) => d.get_feature_report(&mut buf[1..]),
        }
    }
}

fn open_razer_control_device(api: &HidApi) -> Option<ControlChannel> {
    let model = model::current();
    // The mouse collection.
    let is_control = |d: &hidapi::DeviceInfo| d.usage_page() == 0x0001 && d.usage() == 0x0002;
    let info = api
        .device_list()
        .find(|d| d.vendor_id() == VID && d.product_id() == model.pid() && is_control(d))
        .cloned();
    if let Some(info) = info {
        match info.open_device(api) {
            Ok(d) => return Some(ControlChannel::Hid(d)),
            Err(e) => eprintln!(
                "[razer] Interface {} (Razer Control Device) open failed: {e}",
                model.control_interface()
            ),
        }
    }
    winusb::device().map(ControlChannel::WinUsb)
}

/// v1.1.2, the Tartarus V2: logs its device mode and puts it back in normal
/// mode (0) if it isn't. Razer Synapse switches it to driver mode (3), and
/// a keypad left in that mode may send its keys differently.
fn v2_normal_mode(ctrl: &ControlChannel) {
    match razer_transact(ctrl, 0x00, 0x84, &[0x00, 0x00]) {
        Ok(reply) if reply[9] == 0x00 => println!("[razer] Tartarus V2 device mode: 0 (normal)"),
        Ok(reply) => {
            println!("[razer] Tartarus V2 device mode: {} — putting it back in normal mode", reply[9]);
            match razer_transact(ctrl, 0x00, 0x04, &[0x00, 0x00]) {
                Ok(_) => println!("[razer] Tartarus V2 is in normal mode now"),
                Err(e) => eprintln!("WARNING: [razer] couldn't put the Tartarus V2 in normal mode: {e}"),
            }
        }
        Err(e) => println!("[razer] Tartarus V2 device mode couldn't be read: {e}"),
    }
}

/// Sends a command (transaction 0x1F) and reads its reply (the 91-byte
/// buffer, report ID first: status at [1], args from [9]).
fn razer_transact(ctrl: &ControlChannel, class: u8, id: u8, args: &[u8]) -> Result<[u8; 91], String> {
    let cmd = build_razer_cmd(0x1F, class, id, args);
    ctrl.send_feature_report(&cmd)?;
    std::thread::sleep(Duration::from_millis(5));
    let mut buf = [0u8; 91];
    ctrl.get_feature_report(&mut buf)?;
    if buf[1] != 0x02 || buf[7] != class || buf[8] != id {
        return Err(format!("not accepted (status {:#04x})", buf[1]));
    }
    Ok(buf)
}

// Build an arbitrary razer_report (91 bytes incl. leading report-ID 0 byte).
// CRC = XOR of struct bytes 2..88 (i.e. buf[3..89] here, after the report-ID byte).
fn build_razer_cmd(txn: u8, class: u8, cmd: u8, args: &[u8]) -> [u8; 91] {
    let mut buf = [0u8; 91];
    buf[2] = txn;
    buf[6] = args.len() as u8; // data_size
    buf[7] = class;
    buf[8] = cmd;
    buf[9..9 + args.len()].copy_from_slice(args);
    let mut crc = 0u8;
    for b in &buf[3..89] {
        crc ^= *b;
    }
    buf[89] = crc;
    buf
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// Seconds since the process started, for log lines from the input threads
// (timing tells key chatter apart from auto-repeat when reading run.log).
static PROCESS_START: OnceLock<Instant> = OnceLock::new();

pub(crate) fn log_time() -> String {
    format!("[t={:>9.3}s]", PROCESS_START.get_or_init(Instant::now).elapsed().as_secs_f64())
}

/// The whole program; src/main.rs (tartarus_driver.exe) and
/// src/console_main.rs (tartarus_driver_console.exe) only call this.
/// `tray_build`: the build without a console window, which goes to the tray
/// when started with no argument.
pub fn run(tray_build: bool) {
    PROCESS_START.get_or_init(Instant::now);
    init_log_file();
    println!("tartarus_driver v{VERSION}");

    let subcommand = env::args().nth(1);
    match subcommand.as_deref() {
        Some("configui") => {
            configui::run_configui_server();
            return;
        }
        Some("tray") => {
            run_tray_mode();
            return;
        }
        // v1.1.0: tartarus_driver.exe has no console (see build.rs), so with
        // no argument it goes to the tray; tartarus_driver_console.exe runs
        // the driver in its terminal, as before.
        None if tray_build => {
            run_tray_mode();
            return;
        }
        Some("emulate") => {
            emulate::run_emulator();
            return;
        }
        _ => {}
    }

    // Historical one-shot investigation subcommands (`razerheartbeat`,
    // `razermode`, `razerinit`/`razerburst`, `enumall`, and the earlier
    // `rawinputlog`) were removed 2026-07-20 once Phase 1-3 and the
    // D-pad/wheel/middle-click remap were all fully verified on real hardware
    // and superseded them — their findings are preserved in
    // `docs/research_internal.md` and this file's other doc comments (e.g.
    // the device-mode-3 unlock sequence right below).

    // No argument (the normal day-to-day invocation) -> run indefinitely,
    // stopped only by Ctrl+C/console close (see console_ctrl_handler below).
    // An explicit numeric argument still time-boxes the run, as before —
    // useful for scripted tests. 0 explicitly also means "forever".
    let duration_secs: u64 = subcommand.and_then(|s| s.parse().ok()).unwrap_or(0);
    let run_forever = duration_secs == 0;

    unsafe {
        if SetConsoleCtrlHandler(Some(console_ctrl_handler), true).is_err() {
            eprintln!(
                "WARNING: failed to install Ctrl+C handler — stopping via Ctrl+C may leave a \
                 key stuck down if one happens to be held at that exact moment. Ctrl+C still \
                 works to end the process, just without the usual cleanup."
            );
        }
    }

    run_driver(run_forever, duration_secs);
    if RESTART_REQUESTED.load(Ordering::SeqCst) {
        // Only tray mode reconnects on its own.
        eprintln!("The keypad's connection was lost; start tartarus_driver again once it is back.");
    }
}

// `tray` subcommand: a background, console-window-free mode with a system
// tray icon instead (see tray.rs). Detaches the console (best-effort —
// there may not even be one, e.g. if launched from a shortcut) so this
// doesn't leave a window open, starts configui's web server so the tray
// menu's "設定を開く" always has something to point the browser at, spawns
// the tray icon itself, then runs the exact same driver loop as the normal
// path — indefinitely, stopped by the tray menu's "終了" (or Ctrl+C, on the
// off chance a console is still attached after all).
fn run_tray_mode() {
    unsafe {
        let _ = FreeConsole();
    }
    // A WinUSB change made from the settings page reconnects this copy.
    winusb_setup::RECONNECTS_ITSELF.store(true, Ordering::SeqCst);

    // Started by an automatic reconnect: wait for the old copy to finish
    // exiting, so the keypad, the WinUSB interfaces and the settings port
    // are free before this one claims them. After sleep, the old copy can
    // take many seconds to exit: Windows only lets it go once its I/O on the
    // dead USB connections has been torn down.
    let args: Vec<String> = std::env::args().collect();
    let after_pid = args
        .iter()
        .position(|a| a == "--after")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse::<u32>().ok());
    if let Some(pid) = after_pid {
        println!("Restarted to reconnect the keypad; waiting for the previous copy (pid {pid}) to exit...");
        unsafe {
            use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(h, 60_000);
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
        }
    }

    // Only one tray driver at a time: a second copy would fight the first
    // for the keypad and send every key twice. The mutex handle is leaked on
    // purpose so it lives as long as this process. A restarted copy keeps
    // trying for a minute, in case the old one is still on its way out.
    let give_up = Instant::now() + Duration::from_secs(if after_pid.is_some() { 60 } else { 0 });
    loop {
        let taken = unsafe {
            use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
            use windows::Win32::System::Threading::CreateMutexW;
            match CreateMutexW(None, true, windows::core::w!("Local\\TartarusDriverTray")) {
                Ok(h) if GetLastError() == ERROR_ALREADY_EXISTS => {
                    let _ = CloseHandle(h);
                    false
                }
                // Never closed: the handle holds the lock until exit.
                Ok(_) => true,
                Err(_) => true,
            }
        };
        if taken {
            break;
        }
        if Instant::now() >= give_up {
            println!("tartarus_driver is already running; this copy exits.");
            // Let the log thread write that line before the process ends.
            std::thread::sleep(Duration::from_millis(300));
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if after_pid.is_some() {
        println!("Previous copy has exited; reconnecting.");
    }

    // Restarted to turn WinUSB on or off (winusb_setup.rs): this copy never
    // opens the keypad, so Windows can switch the interfaces' drivers at
    // once. The settings page and the tray icon stay up meanwhile; then a
    // normal copy takes over.
    let winusb_action = args
        .iter()
        .position(|a| a == "--winusb")
        .and_then(|i| args.get(i + 1))
        .and_then(|a| winusb_setup::Action::from_arg(a));
    if let Some(action) = winusb_action {
        winusb_setup::mark_busy(action);
    }
    // ...and the copy after it is told how that went, for the settings page.
    if let Some(done) = args.iter().position(|a| a == "--winusb-done").and_then(|i| args.get(i + 1)) {
        winusb_setup::remember(done);
    }

    std::thread::spawn(configui::run_configui_server);
    tray::spawn_tray_icon_thread();
    // Not while switching WinUSB: the copy after it checks.
    if winusb_action.is_none() {
        update::on_tray_start();
    }

    if let Some(action) = winusb_action {
        winusb_setup::run_now(action);
        // Leave the settings page a moment to read the result.
        std::thread::sleep(Duration::from_secs(2));
        let done = winusb_setup::last_as_arg().unwrap_or_default();
        restart_tray_copy(&["--winusb-done", &done]);
    }

    // The keypad may not be plugged in (or ready yet, right after a wake or
    // a replug): wait for it instead of exiting. The tray icon and the
    // settings page stay available meanwhile.
    let mut announced = false;
    loop {
        if keypad_ready() {
            break;
        }
        if SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
            return;
        }
        if let Some(action) = winusb_setup::handover() {
            restart_tray_copy(&["--winusb", action.as_arg()]);
        }
        // An update (or a rollback) was put in place: start the new files.
        if update::RESTART_FOR_UPDATE.load(Ordering::SeqCst) || RESTART_BY_USER.load(Ordering::SeqCst) {
            restart_tray_copy(&[]);
        }
        if !announced {
            println!("Waiting for the Tartarus Pro or Tartarus V2 to be plugged in...");
            announced = true;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if announced {
        // Give Windows a moment to finish setting up all of its interfaces.
        std::thread::sleep(Duration::from_secs(2));
    }

    // A wake-from-sleep while still waiting for the keypad needs no restart:
    // everything below is opened fresh anyway.
    RESTART_REQUESTED.store(false, Ordering::SeqCst);
    run_driver(true, 0);

    if RESTART_REQUESTED.load(Ordering::SeqCst) && !SHUTDOWN_REQUESTED.load(Ordering::SeqCst) {
        match winusb_setup::handover() {
            Some(action) => restart_tray_copy(&["--winusb", action.as_arg()]),
            None => restart_tray_copy(&[]),
        }
    }
}

/// A keypad is plugged in and ready to be opened: the Pro once its analog
/// interface is up, the V2 as soon as it is listed.
fn keypad_ready() -> bool {
    match model::detect() {
        Some(model::Model::Pro) => HidApi::new().is_ok_and(|api| !analog_device_infos(&api).is_empty()),
        Some(model::Model::V2) => true,
        None => false,
    }
}

/// Starts a fresh tray copy that takes over once this one has exited (it
/// waits for this pid), then ends this process at once. `extra` is added to
/// its arguments.
/// Starts `exe` with `args` in `dir`, passing on none of this process's
/// handles (v1.1.4). std's Command lets the child inherit every inheritable
/// handle, and the settings page's open connections were among them: after
/// a restart they stayed open in the new copy, nobody answered on them, and
/// the page waited for ever ("Restarting..." never ended).
fn spawn_without_handles(exe: &std::path::Path, args: &[&str], dir: &std::path::Path) -> Result<(), String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, BOOL};
    use windows::Win32::System::Threading::{
        CreateProcessW, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW,
    };
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        s.encode_wide().chain(std::iter::once(0)).collect()
    };
    let mut line = format!("\"{}\"", exe.display());
    for a in args {
        if a.contains(' ') {
            line.push_str(&format!(" \"{a}\""));
        } else {
            line.push(' ');
            line.push_str(a);
        }
    }
    let mut line = wide(std::ffi::OsStr::new(&line));
    let app = wide(exe.as_os_str());
    let dir = wide(dir.as_os_str());
    let startup = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is to a NUL-terminated buffer or struct that
    // lives until the call returns; the command line buffer is writable, as
    // CreateProcessW needs.
    unsafe {
        CreateProcessW(
            PCWSTR(app.as_ptr()),
            PWSTR(line.as_mut_ptr()),
            None,
            None,
            BOOL(0), // inherit no handles
            CREATE_NO_WINDOW,
            None,
            PCWSTR(dir.as_ptr()),
            &startup,
            &mut info,
        )
        .map_err(|e| e.to_string())?;
        let _ = CloseHandle(info.hThread);
        let _ = CloseHandle(info.hProcess);
    }
    Ok(())
}

fn restart_tray_copy(extra: &[&str]) -> ! {
    {
        tray::remove_icon();
        // After an update the running exe has been renamed to .old: start
        // the new one, at the exe's usual name.
        let exe = if update::RESTART_FOR_UPDATE.load(Ordering::SeqCst) {
            Ok(app_root().join("tartarus_driver.exe"))
        } else {
            std::env::current_exe()
        };
        match exe {
            Ok(exe) => {
                let pid = std::process::id().to_string();
                let mut args = vec!["tray", "--after", pid.as_str()];
                args.extend_from_slice(extra);
                if let Err(e) = spawn_without_handles(&exe, &args, &app_root()) {
                    eprintln!("Couldn't restart the driver: {e}. Start it again (tartarus_driver.exe).");
                }
            }
            Err(e) => eprintln!("Couldn't restart the driver: {e}. Start it again (tartarus_driver.exe)."),
        }
        // Give the log thread a moment, then end at once. A normal exit runs
        // every library's shutdown code, which can hang on the keypad's dead
        // USB handles after sleep and keep the new copy waiting.
        std::thread::sleep(Duration::from_millis(200));
        unsafe {
            use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
            let _ = TerminateProcess(GetCurrentProcess(), 0);
        }
        std::process::exit(0);
    }
}

// The actual analog-key-read + hysteresis + SendInput driver loop, shared by
// the normal (console) invocation and `tray` mode. `duration_secs` is
// ignored when `run_forever` is true.
fn run_driver(run_forever: bool, duration_secs: u64) {
    let api = HidApi::new().expect("hidapi init failed");

    // v1.1.0: the Tartarus Pro or the Tartarus V2 (model.rs).
    let model = model::detect().unwrap_or(model::Model::Pro);
    model::set_current(model);

    // Reverse-engineered 2026-07-18 (see try_razer_mode / docs/research_internal.md
    // §2): the device only streams analog reports on Interface 1
    // after Interface 2 (Razer Control Device) is told to enter "device mode 3"
    // via this class-0x00/cmd-0x04 feature report. Synapse sends this at
    // startup and mode 0 on exit; this is the *entire* lock/unlock mechanism —
    // no Synapse process needs to be running, we just need to send this once.
    // The V2 has plain keys, read through WinUSB below: nothing to open here.
    let devices = if model == model::Model::Pro { open_analog_devices(&api) } else { Vec::new() };

    // Phase 4: load config.toml (or built-in placeholder defaults) once,
    // before the WinUSB reader threads start — they read it via cfg() fresh
    // on every event, and v1.0.6's
    // hot-reload (below) is the only thing that ever calls set_cfg() again
    // after this. Loaded here (rather than after the unlock block below)
    // because the lighting command, if any is configured, is sent once at
    // startup right alongside the mode-3 unlock, using the same Interface 2
    // handle.
    set_cfg(config::load());
    let mut config_mtime = config_mtime_now();
    let mut last_reload_check = Instant::now();

    // Kept open (not just a local inside this block) for the lifetime of the
    // function: the layer indicator (below) needs to send a command on
    // every Hypershift press/release, using this same Interface 2 handle.
    let ctrl = open_razer_control_device(&api);
    match &ctrl {
        Some(ctrl) => {
            // Only the Pro needs it (it unlocks the analog reports). On
            // the V2 "driver mode" changes what the keys send.
            if model == model::Model::Pro {
                let cmd = build_razer_cmd(0x01, 0x00, 0x04, &[0x03, 0x00]);
                match ctrl.send_feature_report(&cmd) {
                    Ok(()) => println!("Sent device-mode-3 unlock command to Interface 2."),
                    Err(e) => eprintln!("WARNING: failed to send unlock command: {e} (analog data may not flow)"),
                }
            }
            if model == model::Model::V2 {
                v2_normal_mode(ctrl);
            }
            if let Some(lighting_cfg) = &cfg().lighting {
                lighting::apply(ctrl, lighting_cfg);
            }
            if let Some(indicator) = &cfg().layer_indicator {
                // Start in the Default-layer state (the side lamp may still
                // be lit from Synapse); the loop below shows every change.
                lighting::reset_layer_indicator(ctrl, indicator);
            }
        }
        None if model == model::Model::Pro => {
            eprintln!("WARNING: Interface 2 (Razer Control Device) not found; analog data may not flow.")
        }
        None => eprintln!("WARNING: the {}'s control interface wasn't found; lighting stays as it is.", model.name()),
    }

    if model != model::Model::Pro {
        println!(
            "Running {} — press keys on the {} now.",
            if run_forever { "until Ctrl+C".to_string() } else { format!("for {duration_secs}s") },
            model.name()
        );
    } else if run_forever {
        println!(
            "Opened {} HID interface(s). Running until Ctrl+C — press keys on the Tartarus Pro now.",
            devices.len()
        );
    } else {
        println!(
            "Opened {} HID interface(s). Running for {duration_secs}s — press keys on the Tartarus Pro now.",
            devices.len()
        );
    }

    // v1.1.0: D-pad / Hyper Response / wheel / wheel-click remapping goes
    // through WinUSB only (see winusb.rs). The Interception kernel filter is
    // no longer used: kernel-level anti-cheat flags it. Without WinUSB set
    // up, those inputs simply stay as Windows' normal arrows / Alt / wheel,
    // and nothing hooks or blocks the user's real keyboard.
    // The V2's keys come from the WinUSB keyboard thread as on/off edges.
    let (digital_tx, digital_rx) = std::sync::mpsc::channel::<winusb::KeyInput>();
    let digital_tx = if model == model::Model::Pro { None } else { Some(digital_tx) };
    let winusb_on = winusb::spawn_input_threads(digital_tx);
    if !winusb_on {
        if model == model::Model::Pro {
            eprintln!(
                "WARNING: WinUSB isn't set up for the keypad, so the D-pad, the Hyper Response button and \
                 the wheel keep their normal Windows behavior (no remapping) — {}.",
                winusb::SETUP_HINT
            );
        } else {
            eprintln!(
                "WARNING: WinUSB isn't set up for the {}, so none of its keys are remapped (they type what \
                 they normally do) — {}.",
                model.name(),
                winusb::SETUP_HINT
            );
        }
    }
    let mut digital_depths = [0u8; NUM_KEYS];

    // NOTE: reading these HidDevice handles from a *different* thread than the
    // one that opened them silently returned zero reports in testing on
    // Windows (2026-07-18) even though the exact same read loop works fine
    // on the opening thread. So for now this stays single-threaded: read +
    // hysteresis + SendInput all happen in the same loop. Revisit docs/DESIGN.md's
    // two-thread split later if this turns out to matter for latency.
    // Per-key "logically down" tracking. Some(vk) = down, storing the VK that
    // was actually sent at press time, so KeyUp (normal, forced-by-layer-exit,
    // or forced-at-shutdown) always releases under the keymap the key was
    // pressed with, even if the layer changed in between.
    let mut pressed_vk = keypad::KeyPad::new();
    let mut layer_prev: usize = 0;
    let mut muted_prev = false;
    // Same clock as log_time(), so analog-key and D-pad/Hyper log lines line up.
    let start = *PROCESS_START.get_or_init(Instant::now);
    let deadline = Duration::from_secs(duration_secs);
    let mut buf = [0u8; 64];

    // Last time any analog interface answered a read (with data or "nothing
    // new" — they are non-blocking). Reads only fail like this once the
    // device is gone (sleep/wake, unplugged).
    let mut last_alive = Instant::now();

    while !SHUTDOWN_REQUESTED.load(Ordering::SeqCst)
        && !RESTART_REQUESTED.load(Ordering::SeqCst)
        && (run_forever || start.elapsed() < deadline)
    {
        // v1.0.6 hot-reload: check config.toml's mtime at most once/sec (a
        // stat() syscall on every 500us tick would be wasteful; ~1s is
        // still plenty responsive for "saved via configui or a text
        // editor"). try_reload() either returns a fully-parsed new config
        // (swapped in below) or None (old config kept as-is) — see its doc
        // comment in config/load.rs for why a syntax error must never fall back
        // to hardcoded defaults on a live reload the way startup's load()
        // does.
        if last_reload_check.elapsed() >= Duration::from_secs(1) {
            last_reload_check = Instant::now();
            let mtime = config_mtime_now();
            if mtime != config_mtime {
                config_mtime = mtime;
                match config::try_reload() {
                    Some(new_cfg) => {
                        set_cfg(new_cfg);
                        println!("config.toml reloaded — new settings now active.");
                        // Any keymap/actuation/layer meaning a currently-held
                        // key had may no longer be valid under the new
                        // config: force a clean reset, same spirit as the
                        // "returned to Default" edge below.
                        force_keyup_on_layer_change(&mut pressed_vk, start, true);
                        hypershift::reset_layers();
                        if let Some(ctrl) = &ctrl {
                            if let Some(lighting_cfg) = &cfg().lighting {
                                lighting::apply(ctrl, lighting_cfg);
                            }
                            match &cfg().layer_indicator {
                                Some(indicator) => lighting::reset_layer_indicator(ctrl, indicator),
                                None => lighting::release_side_lamps(ctrl, "layer indicator turned off"),
                            }
                        }
                    }
                    None => eprintln!(
                        "WARNING: config.toml changed but could not be reloaded (missing or \
                         invalid TOML) — keeping the previous settings until this is fixed."
                    ),
                }
            }
        }

        let layer = hypershift::CURRENT_LAYER.load(Ordering::SeqCst) as usize;

        // On any Hyper Shift layer change: show it with the layer indicator
        // (if configured): the side lamp and/or the key lighting on the Pro,
        // the side LED on the V2.
        if layer != layer_prev
            && let Some(ctrl) = &ctrl
            && let Some(indicator) = &cfg().layer_indicator
        {
            lighting::show_layer(ctrl, cfg().lighting.as_ref(), indicator, layer);
        }
        // Force-send KeyUp for every key still logically down, but ONLY on
        // the transition back to Default (from any other layer) — NOT on
        // every transition. This matches the original, hardware-verified
        // momentary design exactly (docs/DESIGN.md §6② step 3): a key already
        // held when Hyper Shift engages keeps sending whatever it was
        // pressed with for the rest of that hold, and only gets forcibly
        // reset when the layer returns to Default. v1.0.5 initially
        // generalized this to fire on EVERY transition (including the
        // Default->Layer1 press edge), which turned out to be a real
        // regression: an analog key already held under Default would get an
        // immediate KeyUp+KeyDown pair the instant Hyper Shift engaged,
        // visibly sending BOTH the Default and Layer1 key in quick
        // succession (e.g. "1" then "6") instead of a clean switch —
        // reverted back to this narrower, originally-verified condition.
        if layer_prev != 0 && layer == 0 {
            force_keyup_on_layer_change(&mut pressed_vk, start, false);
        }
        layer_prev = layer;

        // v1.1.0: while configui measures key depths the keys do nothing.
        // Anything held when it starts is let go first.
        let muted = configui::input_muted();
        if muted && !muted_prev {
            force_keyup_on_layer_change(&mut pressed_vk, start, true);
            println!("{} key input paused while key depths are being measured", log_time());
        } else if !muted && muted_prev {
            println!("{} key input back on (measuring stopped)", log_time());
        }
        muted_prev = muted;

        // The V2: apply every key change that came in since the last pass.
        let mut digital_changed = false;
        while let Ok(input) = digital_rx.try_recv() {
            match input {
                winusb::KeyInput::Edge(i, pressed) if i < NUM_KEYS => {
                    digital_depths[i] = if pressed { 255 } else { 0 };
                    digital_changed = true;
                }
                winusb::KeyInput::Edge(..) => {}
            }
        }
        if digital_changed && !muted {
            process_key_depths(&digital_depths, layer, &mut pressed_vk, start);
        }

        let mut any_alive = false;
        for (_interface, device) in &devices {
            if let Ok(len) = device.read(&mut buf) {
                any_alive = true;
                if muted || len < 1 + NUM_KEYS || buf[0] != ANALOG_REPORT_ID {
                    continue;
                }
                let mut depths = [0u8; NUM_KEYS];
                depths.copy_from_slice(&buf[1..1 + NUM_KEYS]);
                process_key_depths(&depths, layer, &mut pressed_vk, start);
            }
        }
        if model != model::Model::Pro {
            // Nothing is read here: check now and then that it's still
            // plugged in (its WinUSB threads also notice a lost connection).
            if last_alive.elapsed() > Duration::from_secs(2) {
                if model::detect() == Some(model) {
                    last_alive = Instant::now();
                } else if run_forever {
                    request_restart("the keypad was unplugged (or went to sleep)");
                }
            }
        } else if any_alive {
            last_alive = Instant::now();
        } else if run_forever && last_alive.elapsed() > Duration::from_secs(3) {
            request_restart("the keypad stopped responding (sleep, or unplugged)");
        }
        std::thread::sleep(Duration::from_micros(500));
    }

    // Quitting: the key lighting gets back its Default look (if a layer was
    // in use), and the side lamps this driver lit go out.
    if let Some(ctrl) = &ctrl {
        if layer_prev != 0
            && let Some(indicator) = &cfg().layer_indicator
        {
            lighting::show_layer(ctrl, cfg().lighting.as_ref(), indicator, 0);
        }
        lighting::release_side_lamps(ctrl, "quitting");
    }

    // Safety: force-release any key still held when the loop ends so we
    // never leave a stuck key pressed on the OS.
    for i in 0..NUM_KEYS {
        if let Some(b) = pressed_vk.forget(i) {
            release_binding(b);
        }
    }
    dpad::release_held_dpad_test_keys();

    println!("Done.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use vkname::binding_from_name;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_LCONTROL;

    fn vk(name: &str) -> VIRTUAL_KEY {
        vkname::vk_from_name(name).unwrap()
    }

    #[test]
    fn mouse_actions_become_the_right_mouse_input() {
        use vkname::MouseAction;
        assert_eq!(mouse_input_for(MouseAction::Button(1), false), Some((MOUSEEVENTF_LEFTDOWN, 0)));
        assert_eq!(mouse_input_for(MouseAction::Button(1), true), Some((MOUSEEVENTF_LEFTUP, 0)));
        assert_eq!(mouse_input_for(MouseAction::Button(5), false), Some((MOUSEEVENTF_XDOWN, 2)));
        let up = MouseAction::Wheel { horizontal: false, positive: true };
        assert_eq!(mouse_input_for(up, false), Some((MOUSEEVENTF_WHEEL, 120)));
        assert_eq!(mouse_input_for(up, true), None); // one notch per press
        let left = MouseAction::Wheel { horizontal: true, positive: false };
        assert_eq!(mouse_input_for(left, false), Some((MOUSEEVENTF_HWHEEL, (-120i32) as u32)));
    }

    #[test]
    fn combination_presses_modifiers_first_and_releases_them_last() {
        let mut h = ModifierHolds::default();
        let b = binding_from_name("LCTRL+LSHIFT+C").unwrap();
        assert_eq!(h.press(b), vec![(vk("LCTRL"), false), (vk("LSHIFT"), false), (vk("C"), false)]);
        assert_eq!(h.release(b), vec![(vk("C"), true), (vk("LSHIFT"), true), (vk("LCTRL"), true)]);
    }

    #[test]
    fn several_keys_press_in_order_and_release_in_reverse() {
        let mut h = ModifierHolds::default();
        let b = binding_from_name("LCTRL+W+A").unwrap();
        assert_eq!(h.press(b), vec![(VK_LCONTROL, false), (vk("W"), false), (vk("A"), false)]);
        assert_eq!(h.release(b), vec![(vk("A"), true), (vk("W"), true), (VK_LCONTROL, true)]);
        let wasd = binding_from_name("W+A+S+D").unwrap();
        assert_eq!(
            h.press(wasd),
            vec![(vk("W"), false), (vk("A"), false), (vk("S"), false), (vk("D"), false)]
        );
        assert_eq!(
            h.release(wasd),
            vec![(vk("D"), true), (vk("S"), true), (vk("A"), true), (vk("W"), true)]
        );
    }

    #[test]
    fn shared_modifier_stays_down_until_the_last_binding_is_released() {
        let mut h = ModifierHolds::default();
        let copy = binding_from_name("LCTRL+C").unwrap();
        let paste = binding_from_name("LCTRL+V").unwrap();
        let plain_ctrl = binding_from_name("LCTRL").unwrap();
        assert_eq!(h.press(copy), vec![(VK_LCONTROL, false), (vk("C"), false)]);
        assert_eq!(h.press(paste), vec![(vk("V"), false)]);
        assert_eq!(h.press(plain_ctrl), vec![]);
        assert_eq!(h.release(copy), vec![(vk("C"), true)]);
        assert_eq!(h.release(plain_ctrl), vec![]);
        assert_eq!(h.release(paste), vec![(vk("V"), true), (VK_LCONTROL, true)]);
        // A plain key passes straight through.
        let a = KeyBinding::plain(vk("A"));
        assert_eq!(h.press(a), vec![(vk("A"), false)]);
        assert_eq!(h.release(a), vec![(vk("A"), true)]);
    }

    #[test]
    fn symbols_bring_the_modifiers_their_layout_needs() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LSHIFT, VK_OEM_3, VK_OEM_4};
        // A US-like layout: "{" is Shift+[ (VK_OEM_4), "@" is Shift+2;
        // a JIS-like one types "@" with its own key (VK_OEM_3).
        let us = |c: char| match c {
            '{' => Some((VK_OEM_4, 1 << 2)),
            '@' => Some((vk("2"), 1 << 2)),
            _ => None,
        };
        let jis = |c: char| (c == '@').then_some((VK_OEM_3, 0));
        let b = |n: &str| vkname::binding_from_name(n).unwrap();

        let mut h = ModifierHolds::default();
        assert_eq!(h.press_with(b("{"), &us), vec![(VK_LSHIFT, false), (VK_OEM_4, false)]);
        assert_eq!(h.release(b("{")), vec![(VK_OEM_4, true), (VK_LSHIFT, true)]);
        assert_eq!(h.press_with(b("LCTRL+@"), &us), vec![(VK_LCONTROL, false), (VK_LSHIFT, false), (vk("2"), false)]);
        assert_eq!(h.release(b("LCTRL+@")), vec![(vk("2"), true), (VK_LSHIFT, true), (VK_LCONTROL, true)]);
        assert_eq!(h.press_with(b("@"), &jis), vec![(VK_OEM_3, false)]);
        assert_eq!(h.release(b("@")), vec![(VK_OEM_3, true)]);

        // Shift held by another key stays down after the symbol is let go.
        assert_eq!(h.press_with(b("LSHIFT+A"), &us), vec![(VK_LSHIFT, false), (vk("A"), false)]);
        assert_eq!(h.press_with(b("{"), &us), vec![(VK_OEM_4, false)]);
        assert_eq!(h.release(b("{")), vec![(VK_OEM_4, true)]);
        assert_eq!(h.release(b("LSHIFT+A")), vec![(vk("A"), true), (VK_LSHIFT, true)]);

        // A symbol the layout can't type sends nothing, and nothing on release.
        assert_eq!(h.press_with(b("~"), &jis), vec![]);
        assert_eq!(h.release(b("~")), vec![]);
    }

    /// This PC's layout (read-only): `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_how_symbols_are_typed_here() {
        for c in vkname::SYMBOLS.chars() {
            std::println!("{c:?} -> {:?}", resolve_symbol(c).map(|(k, m)| (format!("{:#04X}", k.0), m)));
        }
    }

    #[test]
    fn vk_key_scan_answers_are_read() {
        assert_eq!(symbol_from_scan(-1), None);
        assert_eq!(symbol_from_scan(0x0132), Some((vk("2"), 1 << 2))); // Shift + '2'
        assert_eq!(symbol_from_scan(0x00C0), Some((VIRTUAL_KEY(0xC0), 0)));
        assert_eq!(symbol_from_scan(0x0631), Some((vk("1"), (1 << 0) | (1 << 4)))); // Ctrl+Alt (AltGr)
        assert_eq!(symbol_from_scan(0x0831), None);
    }
}
