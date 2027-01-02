// Human-readable key-name <-> VIRTUAL_KEY conversion, used by config.toml
// parsing and the `configui` web page. Deliberately a CLOSED vocabulary (not
// "any VK code the user types") so every name that round-trips through here
// either produces a real, intentional key or a caught error — never a
// silently wrong/unmapped virtual-key value. `all_key_names()` is the single
// source of truth for what configui.html's <select> options are allowed to
// contain (fetched from the running driver via GET /api/key-options rather
// than duplicated in the HTML, so the two can never drift apart).

use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_ADD, VK_DECIMAL, VK_DIVIDE, VK_MULTIPLY, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4,
    VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_SUBTRACT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT,
    VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE, VK_TAB, VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE,
    VK_VOLUME_UP,
};

// Named keys beyond plain digits/letters/F-keys. (name, VIRTUAL_KEY) pairs so
// vk_from_name and vk_to_name share one definition and cannot disagree.
const KEY_TABLE: &[(&str, VIRTUAL_KEY)] = &[
    ("LEFT", VK_LEFT),
    ("UP", VK_UP),
    ("RIGHT", VK_RIGHT),
    ("DOWN", VK_DOWN),
    ("SPACE", VK_SPACE),
    ("ENTER", VK_RETURN),
    ("TAB", VK_TAB),
    ("ESCAPE", VK_ESCAPE),
    ("BACKSPACE", VK_BACK),
    ("LSHIFT", VK_LSHIFT),
    ("RSHIFT", VK_RSHIFT),
    ("LCTRL", VK_LCONTROL),
    ("RCTRL", VK_RCONTROL),
    ("LALT", VK_LMENU),
    ("RALT", VK_RMENU),
    ("LWIN", VK_LWIN),
    ("RWIN", VK_RWIN),
    ("HOME", VK_HOME),
    ("END", VK_END),
    ("PAGEUP", VK_PRIOR),
    ("PAGEDOWN", VK_NEXT),
    ("INSERT", VK_INSERT),
    ("DELETE", VK_DELETE),
];

// v1.1.0: the numeric keypad, its own keys (a game can tell them from the
// main row's digits and symbols).
const NUMPAD_KEY_TABLE: &[(&str, VIRTUAL_KEY)] = &[
    ("NUMPAD0", VK_NUMPAD0),
    ("NUMPAD1", VK_NUMPAD1),
    ("NUMPAD2", VK_NUMPAD2),
    ("NUMPAD3", VK_NUMPAD3),
    ("NUMPAD4", VK_NUMPAD4),
    ("NUMPAD5", VK_NUMPAD5),
    ("NUMPAD6", VK_NUMPAD6),
    ("NUMPAD7", VK_NUMPAD7),
    ("NUMPAD8", VK_NUMPAD8),
    ("NUMPAD9", VK_NUMPAD9),
    ("NUMPAD_PLUS", VK_ADD),
    ("NUMPAD_MINUS", VK_SUBTRACT),
    ("NUMPAD_MULTIPLY", VK_MULTIPLY),
    ("NUMPAD_DIVIDE", VK_DIVIDE),
    ("NUMPAD_DECIMAL", VK_DECIMAL),
];

// v1.0.5: media/volume keys, kept in a separate table (not merged into
// KEY_TABLE) so configui's key picker can offer them as their own "Media
// Control" category (see key_names_grouped below) instead of mixed into the
// much longer basic list.
const MEDIA_KEY_TABLE: &[(&str, VIRTUAL_KEY)] = &[
    ("MEDIA_PLAY_PAUSE", VK_MEDIA_PLAY_PAUSE),
    ("MEDIA_STOP", VK_MEDIA_STOP),
    ("MEDIA_NEXT", VK_MEDIA_NEXT_TRACK),
    ("MEDIA_PREV", VK_MEDIA_PREV_TRACK),
    ("VOLUME_MUTE", VK_VOLUME_MUTE),
    ("VOLUME_DOWN", VK_VOLUME_DOWN),
    ("VOLUME_UP", VK_VOLUME_UP),
];

// v1.1.0: mouse buttons and wheel, offered as their own "Mouse" category.
// The buttons use their real VK codes; the wheel has no VK code, so it uses
// four codes Windows reserves/leaves unassigned (0x0A, 0x0B, 0x0E, 0x0F),
// which no real key ever sends. main.rs's send_key turns all of these into
// mouse input instead of keyboard input (see mouse_action below).
pub const VK_WHEEL_UP: VIRTUAL_KEY = VIRTUAL_KEY(0x0A);
pub const VK_WHEEL_DOWN: VIRTUAL_KEY = VIRTUAL_KEY(0x0B);
pub const VK_WHEEL_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x0E);
pub const VK_WHEEL_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x0F);

// The mouse cursor keys (cursor.rs): moving the cursor while held, and
// speeding it up / slowing it down while held. No VK code either: codes
// from 0x200, past every real key code and the symbols (SYMBOL_BASE +
// character), so no real key ever sends them.
pub const VK_CURSOR_UP: VIRTUAL_KEY = VIRTUAL_KEY(0x200);
pub const VK_CURSOR_DOWN: VIRTUAL_KEY = VIRTUAL_KEY(0x201);
pub const VK_CURSOR_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x202);
pub const VK_CURSOR_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x203);
pub const VK_CURSOR_FAST: VIRTUAL_KEY = VIRTUAL_KEY(0x204);
pub const VK_CURSOR_SLOW: VIRTUAL_KEY = VIRTUAL_KEY(0x205);

/// What a cursor key does while held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorAction {
    Up,
    Down,
    Left,
    Right,
    Fast,
    Slow,
}

/// Some(..) if `vk` is one of the cursor keys.
pub fn cursor_action(vk: VIRTUAL_KEY) -> Option<CursorAction> {
    Some(match vk {
        VK_CURSOR_UP => CursorAction::Up,
        VK_CURSOR_DOWN => CursorAction::Down,
        VK_CURSOR_LEFT => CursorAction::Left,
        VK_CURSOR_RIGHT => CursorAction::Right,
        VK_CURSOR_FAST => CursorAction::Fast,
        VK_CURSOR_SLOW => CursorAction::Slow,
        _ => return None,
    })
}

const MOUSE_KEY_TABLE: &[(&str, VIRTUAL_KEY)] = &[
    ("MOUSE_LEFT", VK_LBUTTON),
    ("MOUSE_RIGHT", VK_RBUTTON),
    ("MOUSE_MIDDLE", VK_MBUTTON),
    ("MOUSE_BACK", VK_XBUTTON1),
    ("MOUSE_FORWARD", VK_XBUTTON2),
    ("WHEEL_UP", VK_WHEEL_UP),
    ("WHEEL_DOWN", VK_WHEEL_DOWN),
    ("WHEEL_LEFT", VK_WHEEL_LEFT),
    ("WHEEL_RIGHT", VK_WHEEL_RIGHT),
    ("CURSOR_UP", VK_CURSOR_UP),
    ("CURSOR_DOWN", VK_CURSOR_DOWN),
    ("CURSOR_LEFT", VK_CURSOR_LEFT),
    ("CURSOR_RIGHT", VK_CURSOR_RIGHT),
    ("CURSOR_FAST", VK_CURSOR_FAST),
    ("CURSOR_SLOW", VK_CURSOR_SLOW),
];

/// What a mouse "key" does when sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    /// A button: pressed on key-down, released on key-up. 1 = left,
    /// 2 = right, 3 = middle, 4 = back (X1), 5 = forward (X2).
    Button(u8),
    /// One wheel notch on key-down (nothing on key-up). `horizontal` is the
    /// tilt wheel; `positive` = up / right.
    Wheel { horizontal: bool, positive: bool },
}

/// Some(..) if `vk` is one of the MOUSE_KEY_TABLE entries.
pub fn mouse_action(vk: VIRTUAL_KEY) -> Option<MouseAction> {
    Some(match vk {
        VK_LBUTTON => MouseAction::Button(1),
        VK_RBUTTON => MouseAction::Button(2),
        VK_MBUTTON => MouseAction::Button(3),
        VK_XBUTTON1 => MouseAction::Button(4),
        VK_XBUTTON2 => MouseAction::Button(5),
        VK_WHEEL_UP => MouseAction::Wheel { horizontal: false, positive: true },
        VK_WHEEL_DOWN => MouseAction::Wheel { horizontal: false, positive: false },
        VK_WHEEL_LEFT => MouseAction::Wheel { horizontal: true, positive: false },
        VK_WHEEL_RIGHT => MouseAction::Wheel { horizontal: true, positive: true },
        _ => return None,
    })
}

// v1.1.0: layer switching, offered as its own "Layer Switch" category and
// assignable to any key (analog keys, D-pad, wheel, middle click, Hyper).
// Like the wheel these have no VK code: they use codes Windows leaves
// unassigned (0x97-0x9B), which no real key ever sends. main.rs's send_key
// hands them to hypershift::layer_key instead of sending any input.
pub const VK_LAYER1_HOLD: VIRTUAL_KEY = VIRTUAL_KEY(0x97);
pub const VK_LAYER2_HOLD: VIRTUAL_KEY = VIRTUAL_KEY(0x98);
pub const VK_LAYER1_TOGGLE: VIRTUAL_KEY = VIRTUAL_KEY(0x99);
pub const VK_LAYER2_TOGGLE: VIRTUAL_KEY = VIRTUAL_KEY(0x9A);
pub const VK_LAYER_NEXT: VIRTUAL_KEY = VIRTUAL_KEY(0x9B);

const LAYER_KEY_TABLE: &[(&str, VIRTUAL_KEY)] = &[
    ("LAYER1_HOLD", VK_LAYER1_HOLD),
    ("LAYER2_HOLD", VK_LAYER2_HOLD),
    ("LAYER1_TOGGLE", VK_LAYER1_TOGGLE),
    ("LAYER2_TOGGLE", VK_LAYER2_TOGGLE),
    ("LAYER_NEXT", VK_LAYER_NEXT),
];

/// What a layer-switch "key" does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerAction {
    /// That layer while the key is held; back to the previous one on release.
    Hold(u8),
    /// Each press switches to that layer, or back to Default if already on it.
    Toggle(u8),
    /// Each press moves to the next layer: Default -> Layer1 -> Layer2 -> Default.
    Next,
}

/// Some(..) if `vk` is one of the LAYER_KEY_TABLE entries.
pub fn layer_action(vk: VIRTUAL_KEY) -> Option<LayerAction> {
    Some(match vk {
        VK_LAYER1_HOLD => LayerAction::Hold(1),
        VK_LAYER2_HOLD => LayerAction::Hold(2),
        VK_LAYER1_TOGGLE => LayerAction::Toggle(1),
        VK_LAYER2_TOGGLE => LayerAction::Toggle(2),
        VK_LAYER_NEXT => LayerAction::Next,
        _ => return None,
    })
}

// v1.1.0: "no assignment" — the key does nothing at all (its own input is
// still swallowed, like any remapped key). Offered first in configui's
// picker. Uses 0x07, a code Windows reserves and no real key ever sends;
// main.rs's send_key ignores it.
pub const VK_NONE: VIRTUAL_KEY = VIRTUAL_KEY(0x07);

const NONE_KEY_TABLE: &[(&str, VIRTUAL_KEY)] = &[("NONE", VK_NONE)];

const NUM_F_KEYS: u16 = 24;

// v1.1.0: symbols typed with the keyboard ("@", "{", "~", ...), named by the
// character itself ("+" is "PLUS", since "+" joins a combination). Which key
// types a symbol, and whether Shift is needed, depends on the keyboard
// layout ("@" is its own key on a Japanese keyboard, Shift+2 on a US one),
// so a symbol is not a key code: it is kept as SYMBOL_BASE + its character
// code — above 0xFF, where no real key code is — and resolved against the
// foreground window's layout when pressed (lib.rs ModifierHolds).
pub const SYMBOLS: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
pub const SYMBOL_BASE: u16 = 0x100;

/// The character of a symbol "key" (SYMBOL_BASE + character), if `vk` is one.
pub fn symbol_char(vk: VIRTUAL_KEY) -> Option<char> {
    let code = vk.0.checked_sub(SYMBOL_BASE)?;
    let c = char::from_u32(code as u32)?;
    SYMBOLS.contains(c).then_some(c)
}

fn symbol_name(c: char) -> String {
    if c == '+' { "PLUS".to_string() } else { c.to_string() }
}

fn symbol_from_name(name: &str) -> Option<VIRTUAL_KEY> {
    let c = if name == "PLUS" {
        '+'
    } else {
        let mut chars = name.chars();
        let c = chars.next()?;
        if chars.next().is_some() || c == '+' || !SYMBOLS.contains(c) {
            return None;
        }
        c
    };
    Some(VIRTUAL_KEY(SYMBOL_BASE + c as u16))
}

/// Parses a human-readable key name (case-insensitive) into a VIRTUAL_KEY.
/// Accepts: single digits "0".."9", single letters "A".."Z", "F1".."F24",
/// and the names in KEY_TABLE. Returns None for anything else.
pub fn vk_from_name(name: &str) -> Option<VIRTUAL_KEY> {
    let upper = name.trim().to_ascii_uppercase();

    if let Some(rest) = upper.strip_prefix('F')
        && let Ok(n) = rest.parse::<u16>()
        && (1..=NUM_F_KEYS).contains(&n)
    {
        return Some(VIRTUAL_KEY(VK_F1.0 + n - 1));
    }

    if upper.len() == 1 {
        let c = upper.as_bytes()[0];
        if c.is_ascii_digit() || c.is_ascii_uppercase() {
            return Some(VIRTUAL_KEY(c as u16));
        }
    }

    if let Some(vk) = symbol_from_name(&upper) {
        return Some(vk);
    }

    KEY_TABLE
        .iter()
        .chain(NUMPAD_KEY_TABLE)
        .chain(MEDIA_KEY_TABLE)
        .chain(MOUSE_KEY_TABLE)
        .chain(LAYER_KEY_TABLE)
        .chain(NONE_KEY_TABLE)
        .find(|(n, _)| *n == upper)
        .map(|(_, vk)| *vk)
}

/// Inverse of vk_from_name. Every VIRTUAL_KEY this crate ever assigns via
/// config (built-in defaults or a loaded config.toml, both always sourced
/// from vk_from_name) round-trips back to its original name; anything else
/// falls back to a "0xNN" string so the configui page can still display it
/// (as an unselectable option) instead of silently showing the wrong key.
pub fn vk_to_name(vk: VIRTUAL_KEY) -> String {
    let code = vk.0;

    if (VK_F1.0..VK_F1.0 + NUM_F_KEYS).contains(&code) {
        return format!("F{}", code - VK_F1.0 + 1);
    }
    if (b'0' as u16..=b'9' as u16).contains(&code) || (b'A' as u16..=b'Z' as u16).contains(&code) {
        return (code as u8 as char).to_string();
    }
    if let Some(c) = symbol_char(vk) {
        return symbol_name(c);
    }
    KEY_TABLE
        .iter()
        .chain(NUMPAD_KEY_TABLE)
        .chain(MEDIA_KEY_TABLE)
        .chain(MOUSE_KEY_TABLE)
        .chain(LAYER_KEY_TABLE)
        .chain(NONE_KEY_TABLE)
        .find(|(_, k)| k.0 == code)
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| format!("0x{code:02X}"))
}

/// Every name vk_from_name accepts, in display order. Used to populate
/// configui.html's dropdowns via GET /api/key-options so the web page's
/// vocabulary can never drift from what the driver actually accepts.
pub fn all_key_names() -> Vec<String> {
    let mut names: Vec<String> = ('0'..='9').map(String::from).collect();
    names.extend(('A'..='Z').map(String::from));
    names.extend((1..=NUM_F_KEYS).map(|n| format!("F{n}")));
    names.extend(KEY_TABLE.iter().map(|(n, _)| n.to_string()));
    names.extend(SYMBOLS.chars().map(symbol_name));
    names.extend(NUMPAD_KEY_TABLE.iter().map(|(n, _)| n.to_string()));
    names
}

/// The keyboard keys (all_key_names) split the way configui's picker shows
/// them once "Keyboard" is chosen: (group id, names), in display order.
pub fn keyboard_groups() -> Vec<(&'static str, Vec<String>)> {
    let table = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    vec![
        ("letters", ('A'..='Z').map(String::from).collect()),
        ("digits", ('0'..='9').map(String::from).collect()),
        ("symbols", SYMBOLS.chars().map(symbol_name).collect()),
        ("modifiers", MODIFIERS.iter().map(|(n, _)| n.to_string()).collect()),
        ("function", (1..=NUM_F_KEYS).map(|n| format!("F{n}")).collect()),
        ("numpad", NUMPAD_KEY_TABLE.iter().map(|(n, _)| n.to_string()).collect()),
        ("navigation", table(&["LEFT", "UP", "RIGHT", "DOWN", "HOME", "END", "PAGEUP", "PAGEDOWN", "INSERT", "DELETE"])),
        ("other", table(&["SPACE", "ENTER", "TAB", "ESCAPE", "BACKSPACE"])),
    ]
}

/// Every name vk_from_name accepts, split into the categories configui.html's
/// key picker offers. Used by configui.rs's GET /api/key-options.
pub struct KeyNameGroups {
    pub none: Vec<String>,
    pub basic: Vec<String>,
    pub media: Vec<String>,
    pub mouse: Vec<String>,
    pub layer: Vec<String>,
}

pub fn key_names_grouped() -> KeyNameGroups {
    let names = |t: &[(&str, VIRTUAL_KEY)]| t.iter().map(|(n, _)| n.to_string()).collect();
    KeyNameGroups {
        none: names(NONE_KEY_TABLE),
        basic: all_key_names(),
        media: names(MEDIA_KEY_TABLE),
        mouse: names(MOUSE_KEY_TABLE),
        layer: names(LAYER_KEY_TABLE),
    }
}

// v1.1.0: modifier + key combinations ("LCTRL+C") for the analog keys.
// The modifiers a binding may hold, in the fixed order they're pressed and
// written back out. Bit i of KeyBinding::mods = MODIFIERS[i].
pub const MODIFIERS: [(&str, VIRTUAL_KEY); 8] = [
    ("LCTRL", VK_LCONTROL),
    ("RCTRL", VK_RCONTROL),
    ("LSHIFT", VK_LSHIFT),
    ("RSHIFT", VK_RSHIFT),
    ("LALT", VK_LMENU),
    ("RALT", VK_RMENU),
    ("LWIN", VK_LWIN),
    ("RWIN", VK_RWIN),
];

/// The index into MODIFIERS of `vk`, if it is one of the eight modifiers.
pub fn modifier_index(vk: VIRTUAL_KEY) -> Option<usize> {
    MODIFIERS.iter().position(|(_, m)| *m == vk)
}

/// The most non-modifier keys one assignment may hold ("W+A+S+D" is 4).
pub const MAX_BINDING_KEYS: usize = 6;

/// One key's assignment: zero or more modifiers held around one or more
/// keys. A plain key (the only form before v1.1.0) is just `mods == 0` with
/// no extra keys. `key` is the first key; `extra[..n_extra]` are the others,
/// in the order they are pressed ("W+A+S+D": key W, extra A S D).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeyBinding {
    pub mods: u8,
    pub key: VIRTUAL_KEY,
    pub extra: [VIRTUAL_KEY; MAX_BINDING_KEYS - 1],
    pub n_extra: u8,
}

impl KeyBinding {
    pub const fn plain(key: VIRTUAL_KEY) -> Self {
        KeyBinding { mods: 0, key, extra: [VIRTUAL_KEY(0); MAX_BINDING_KEYS - 1], n_extra: 0 }
    }

    /// Every key of the binding (not its modifiers), in press order.
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = VIRTUAL_KEY> + '_ {
        std::iter::once(self.key).chain(self.extra[..self.n_extra as usize].iter().copied())
    }
}

fn modifier_bit(name: &str) -> Option<usize> {
    let upper = name.to_ascii_uppercase();
    MODIFIERS.iter().position(|(n, _)| *n == upper)
}

/// Parses "KEY", "MOD+...+KEY" or, since v1.1.0, several keys at once:
/// "W+A+S+D", "LCTRL+W+A" (case-insensitive, spaces around '+' allowed).
/// Parts that are one of MODIFIERS are the modifiers (each at most once) and
/// the rest are the keys, pressed in the order written (at most
/// MAX_BINDING_KEYS, none twice). When every part is a modifier, the last one
/// is the key ("LCTRL+LSHIFT" = Shift held with Ctrl). A layer-switch key and
/// NONE combine with nothing. Returns None otherwise.
pub fn binding_from_name(name: &str) -> Option<KeyBinding> {
    let parts: Vec<&str> = name.split('+').map(str::trim).collect();
    for p in &parts {
        vk_from_name(p)?;
    }
    let all_mods = parts.iter().all(|p| modifier_bit(p).is_some());
    let (mod_names, key_names): (Vec<&str>, Vec<&str>) = if all_mods {
        let (last, rest) = parts.split_last()?;
        (rest.to_vec(), vec![*last])
    } else {
        parts.iter().partition(|p| modifier_bit(p).is_some())
    };
    let keys: Vec<VIRTUAL_KEY> = key_names.iter().map(|n| vk_from_name(n)).collect::<Option<_>>()?;
    if keys.is_empty() || keys.len() > MAX_BINDING_KEYS {
        return None;
    }
    if parts.len() > 1 && keys.iter().any(|&k| layer_action(k).is_some() || k == VK_NONE) {
        return None;
    }
    for (i, k) in keys.iter().enumerate() {
        if keys[..i].contains(k) {
            return None;
        }
    }
    let mut mods = 0u8;
    for m in mod_names {
        let i = modifier_bit(m)?;
        if mods & (1 << i) != 0 || keys.contains(&MODIFIERS[i].1) {
            return None;
        }
        mods |= 1 << i;
    }
    let mut b = KeyBinding::plain(keys[0]);
    b.mods = mods;
    for &k in &keys[1..] {
        b.extra[b.n_extra as usize] = k;
        b.n_extra += 1;
    }
    Some(b)
}

/// Inverse of binding_from_name: modifiers in MODIFIERS order, then the keys
/// in press order.
pub fn binding_to_name(b: KeyBinding) -> String {
    let mut parts: Vec<String> = MODIFIERS
        .iter()
        .enumerate()
        .filter(|(i, _)| b.mods & (1 << i) != 0)
        .map(|(_, (n, _))| n.to_string())
        .collect();
    parts.extend(b.keys().map(vk_to_name));
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_keys_have_names_and_actions() {
        for (name, action) in [
            ("CURSOR_UP", CursorAction::Up),
            ("CURSOR_DOWN", CursorAction::Down),
            ("CURSOR_LEFT", CursorAction::Left),
            ("CURSOR_RIGHT", CursorAction::Right),
            ("CURSOR_FAST", CursorAction::Fast),
            ("CURSOR_SLOW", CursorAction::Slow),
        ] {
            let vk = vk_from_name(name).unwrap();
            assert_eq!(vk_to_name(vk), name);
            assert_eq!(cursor_action(vk), Some(action));
            assert_eq!(symbol_char(vk), None);
            assert!(key_names_grouped().mouse.contains(&name.to_string()));
        }
        // A diagonal as one key, and with a modifier.
        let b = binding_from_name("CURSOR_UP+CURSOR_LEFT").unwrap();
        assert_eq!(binding_to_name(b), "CURSOR_UP+CURSOR_LEFT");
        assert!(binding_from_name("LSHIFT+CURSOR_RIGHT").is_some());
        assert_eq!(cursor_action(VK_WHEEL_UP), None);
    }

    #[test]
    fn bindings_round_trip_and_reject_bad_forms() {
        for name in ["C", "LCTRL+C", "LCTRL+LSHIFT+ESCAPE", "RALT+F24", "LWIN+D", "LCTRL+LSHIFT"] {
            let b = binding_from_name(name).unwrap_or_else(|| panic!("{name} should parse"));
            assert_eq!(binding_to_name(b), name);
        }
        // Order and case don't matter on input; output is canonical.
        assert_eq!(binding_to_name(binding_from_name("lshift + lctrl + c").unwrap()), "LCTRL+LSHIFT+C");
        assert_eq!(binding_from_name("C").unwrap(), KeyBinding::plain(vk_from_name("C").unwrap()));
        for bad in ["", "LCTRL+", "+C", "LCTRL+LCTRL+C", "FOO+C", "LCTRL+LCTRL", "LCTRL+NOPE"] {
            assert_eq!(binding_from_name(bad), None, "{bad:?} should be rejected");
        }
    }

    #[test]
    fn several_keys_combine_in_press_order() {
        for name in ["W+A", "W+A+S+D", "LCTRL+W+A", "LCTRL+LSHIFT+A+B+C+D+E+F", "LSHIFT+MOUSE_LEFT+W"] {
            let b = binding_from_name(name).unwrap_or_else(|| panic!("{name} should parse"));
            assert_eq!(binding_to_name(b), name);
        }
        let b = binding_from_name("w + a + s + d").unwrap();
        let keys: Vec<String> = b.keys().map(vk_to_name).collect();
        assert_eq!(keys, ["W", "A", "S", "D"]);
        assert_eq!(b.mods, 0);
        // Modifiers may be written anywhere; they come first in the output.
        assert_eq!(binding_to_name(binding_from_name("W+LCTRL+A").unwrap()), "LCTRL+W+A");
        for bad in [
            "W+W",                     // the same key twice
            "A+B+C+D+E+F+G",           // more than MAX_BINDING_KEYS keys
            "W+LAYER1_HOLD",           // a layer switch combines with nothing
            "NONE+W",
            "W+A+",                    // empty part
        ] {
            assert_eq!(binding_from_name(bad), None, "{bad:?} should be rejected");
        }
    }

    #[test]
    fn modifier_keys_follow_the_fixed_order() {
        let b = binding_from_name("LSHIFT+LCTRL+C").unwrap();
        assert_eq!(b.mods, 0b101); // LCTRL (bit 0) + LSHIFT (bit 2)
        assert_eq!(modifier_index(VK_LMENU), Some(4));
        assert_eq!(modifier_index(VK_SPACE), None);
    }

    #[test]
    fn symbols_round_trip() {
        assert_eq!(SYMBOLS.chars().count(), 32);
        for c in SYMBOLS.chars() {
            let name = if c == '+' { "PLUS".to_string() } else { c.to_string() };
            let vk = vk_from_name(&name).unwrap_or_else(|| panic!("{name} should parse"));
            assert_eq!(symbol_char(vk), Some(c));
            assert_eq!(vk_to_name(vk), name);
        }
        assert_eq!(vk_from_name("+"), None); // "PLUS" instead
        assert_eq!(vk_from_name("plus"), vk_from_name("PLUS"));
        assert_eq!(symbol_char(VIRTUAL_KEY(b'A' as u16)), None);
        assert_eq!(symbol_char(VIRTUAL_KEY(SYMBOL_BASE + b'a' as u16)), None);
        for name in ["LCTRL+@", "LSHIFT+[", "PLUS", "LCTRL+PLUS", "W+~", "\\", "\""] {
            let b = binding_from_name(name).unwrap_or_else(|| panic!("{name} should parse"));
            assert_eq!(binding_to_name(b), name);
        }
    }

    #[test]
    fn numpad_keys_round_trip_and_differ_from_the_main_row() {
        for (name, vk) in NUMPAD_KEY_TABLE {
            assert_eq!(vk_from_name(name), Some(*vk));
            assert_eq!(vk_to_name(*vk), *name);
        }
        assert_ne!(vk_from_name("NUMPAD1"), vk_from_name("1"));
        assert_ne!(vk_from_name("NUMPAD_PLUS"), vk_from_name("PLUS"));
        assert_eq!(binding_to_name(binding_from_name("lctrl+numpad_plus").unwrap()), "LCTRL+NUMPAD_PLUS");
    }

    #[test]
    fn keyboard_groups_cover_every_keyboard_key_once() {
        let mut grouped: Vec<String> = keyboard_groups().into_iter().flat_map(|(_, names)| names).collect();
        let mut all = all_key_names();
        grouped.sort();
        all.sort();
        assert_eq!(grouped, all);
    }

    #[test]
    fn digits_and_letters_round_trip() {
        for c in '0'..='9' {
            let vk = vk_from_name(&c.to_string()).unwrap();
            assert_eq!(vk_to_name(vk), c.to_string());
        }
        for c in 'A'..='Z' {
            let vk = vk_from_name(&c.to_string()).unwrap();
            assert_eq!(vk_to_name(vk), c.to_string());
        }
    }

    #[test]
    fn function_keys_round_trip_and_are_bounded() {
        for n in 1..=24 {
            let name = format!("F{n}");
            let vk = vk_from_name(&name).unwrap();
            assert_eq!(vk_to_name(vk), name);
        }
        assert_eq!(vk_from_name("F0"), None);
        assert_eq!(vk_from_name("F25"), None);
    }

    #[test]
    fn named_specials_round_trip() {
        for (name, _) in KEY_TABLE {
            let vk = vk_from_name(name).unwrap();
            assert_eq!(vk_to_name(vk), *name);
        }
    }

    #[test]
    fn mouse_names_round_trip_and_map_to_mouse_actions() {
        for (name, vk) in MOUSE_KEY_TABLE {
            assert_eq!(vk_from_name(name), Some(*vk));
            assert_eq!(vk_to_name(*vk), *name);
            // A button / wheel, or a cursor key.
            assert!(mouse_action(*vk).is_some() != cursor_action(*vk).is_some(), "{name}");
        }
        assert_eq!(mouse_action(VK_LBUTTON), Some(MouseAction::Button(1)));
        assert_eq!(mouse_action(VK_WHEEL_DOWN), Some(MouseAction::Wheel { horizontal: false, positive: false }));
        assert_eq!(mouse_action(VK_SPACE), None);
        // Mouse actions combine with modifiers like any key (Ctrl+wheel = zoom).
        assert!(binding_from_name("LCTRL+WHEEL_UP").is_some());
    }

    #[test]
    fn layer_names_round_trip_and_take_no_modifiers() {
        for (name, vk) in LAYER_KEY_TABLE {
            assert_eq!(vk_from_name(name), Some(*vk));
            assert_eq!(vk_to_name(*vk), *name);
            assert!(layer_action(*vk).is_some(), "{name}");
            assert!(mouse_action(*vk).is_none(), "{name}");
            assert_eq!(binding_from_name(name), Some(KeyBinding::plain(*vk)));
        }
        assert_eq!(layer_action(VK_LAYER2_HOLD), Some(LayerAction::Hold(2)));
        assert_eq!(layer_action(VK_LAYER1_TOGGLE), Some(LayerAction::Toggle(1)));
        assert_eq!(layer_action(VK_LAYER_NEXT), Some(LayerAction::Next));
        assert_eq!(layer_action(VK_SPACE), None);
        assert_eq!(binding_from_name("LCTRL+LAYER1_HOLD"), None);
    }

    #[test]
    fn none_round_trips_and_takes_no_modifiers() {
        assert_eq!(vk_from_name("none"), Some(VK_NONE));
        assert_eq!(vk_to_name(VK_NONE), "NONE");
        assert_eq!(binding_from_name("NONE"), Some(KeyBinding::plain(VK_NONE)));
        assert_eq!(binding_from_name("LCTRL+NONE"), None);
        assert!(mouse_action(VK_NONE).is_none() && layer_action(VK_NONE).is_none());
    }

    #[test]
    fn media_keys_round_trip() {
        for (name, _) in MEDIA_KEY_TABLE {
            let vk = vk_from_name(name).unwrap();
            assert_eq!(vk_to_name(vk), *name);
        }
    }

    #[test]
    fn key_names_grouped_matches_all_key_names_plus_media() {
        let KeyNameGroups { none, basic, media, mouse, layer } = key_names_grouped();
        assert_eq!(none, vec!["NONE".to_string()]);
        assert_eq!(mouse.len(), MOUSE_KEY_TABLE.len());
        assert_eq!(layer.len(), LAYER_KEY_TABLE.len());
        assert_eq!(basic, all_key_names());
        assert_eq!(media.len(), MEDIA_KEY_TABLE.len());
        for (name, _) in MEDIA_KEY_TABLE {
            assert!(media.contains(&name.to_string()));
            assert!(!basic.contains(&name.to_string()));
        }
    }

    #[test]
    fn case_insensitive_and_unknown_names_rejected() {
        assert_eq!(vk_from_name("left"), Some(VK_LEFT));
        assert_eq!(vk_from_name("f1"), vk_from_name("F1"));
        assert_eq!(vk_from_name("NOT_A_KEY"), None);
        assert_eq!(vk_from_name(""), None);
    }

    #[test]
    fn all_key_names_are_all_individually_valid() {
        let names = all_key_names();
        assert!(names.len() > 50);
        for name in &names {
            assert!(vk_from_name(name).is_some(), "{name} did not round-trip");
        }
    }
}
