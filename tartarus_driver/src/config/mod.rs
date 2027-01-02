// Phase 4 (docs/DESIGN.md roadmap): loads key remap assignments from
// config.toml, falling back to the built-in placeholder keymaps (unchanged
// from pre-Phase-4 behavior) whenever the file is absent, unparsable, or an
// individual entry names an unrecognized key. This mirrors the project's
// established fail-open philosophy for the D-pad/wheel subsystem: a
// mistake in config.toml should never crash the driver or take down keys
// that WERE configured correctly, only fall back to a safe default for the
// specific entry that's wrong.
//
// Two separate representations exist on purpose, for two different
// consumers with different failure semantics — split into their own
// submodules since each is a substantial, mostly self-contained chunk:
//   - `load` (RawConfig etc.): used unattended at driver startup. Every field
//     is optional and every bad entry just falls back with a warning;
//     nothing here can abort startup.
//   - `payload` (ConfigPayload): used by the `configui` web page's save
//     button, a request a human is actively watching in the browser. Every
//     field is required and the first invalid name aborts the whole save
//     with a specific error message, so the user gets immediate, precise
//     feedback instead of a silently-partial write.
// The types below (DriverConfig and everything it's built from) are shared
// by both and so live here, at the top of the module tree; `load`/`payload`
// are child modules and can see private items defined here (including
// build_effect/parse_color/parse_direction, which both need).

mod load;
mod payload;

pub use load::{load, try_reload};
pub use payload::{save_mouse, ConfigPayload};

use crate::lighting::{self, Color, Effect, LayerIndicatorConfig, LightingConfig, WaveDirection};
use crate::vkname::KeyBinding;
use crate::{MAX_LAYERS, NUM_KEYS};
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

// config.toml's path is resolved at runtime relative to the running binary
// — see main.rs's `app_root()`/`config_path()` for why this isn't a
// compile-time constant.

// Built-in defaults, used whenever config.toml doesn't specify a given
// entry. These are exactly the placeholder TEST_KEYMAP / LAYER1_TEST_KEYMAP /
// D-pad-wheel-middle-click test keys the driver shipped with before Phase 4,
// so a machine with no config.toml behaves identically to before.
const DEFAULT_ANALOG: [VIRTUAL_KEY; NUM_KEYS] = crate::TEST_KEYMAP;
const DEFAULT_LAYER1: [VIRTUAL_KEY; NUM_KEYS] = crate::LAYER1_TEST_KEYMAP;
const DEFAULT_LAYER2: [VIRTUAL_KEY; NUM_KEYS] = crate::LAYER2_TEST_KEYMAP;

// v1.1.0: analog keys hold a KeyBinding (modifiers + key); the built-in
// defaults above are used as-is, as plain keys with no modifiers.
fn plain_layer(keys: [VIRTUAL_KEY; NUM_KEYS]) -> [KeyBinding; NUM_KEYS] {
    keys.map(KeyBinding::plain)
}

// index 0 = Default, 1 = Layer1, 2 = Layer2 (main.rs::MAX_LAYERS). Every
// layer is always parsed/stored, whether or not any key is assigned a
// layer switch that reaches it — harmless to keep configured either way,
// same fail-open philosophy as everything else in this module.
pub struct AnalogKeymap {
    pub layers: [[KeyBinding; NUM_KEYS]; MAX_LAYERS],
}

// What the physical "Hyper Response" thumb button sends. Since v1.1.0 it is
// assigned like any other key: a layer-switch key (the default since
// v1.1.4 is LAYER_NEXT; before it was LAYER1_HOLD, the only behavior this
// project had before v1.0.5), a
// normal key, a media key or a mouse action. The pre-v1.1.0 form
// (mode/switch_style/layer_count/modifier_key) is still read and converted
// to the matching key — see load.rs's legacy_hypershift_key.
//
// v1.1.5: each layer has its own (index 0 = Layer 1, as `analog.layers`).
// A config.toml without one for Layer 2 / Layer 3 gives them Layer 1's, so
// a Hyper that switches layers still gets you back.
pub struct HypershiftConfig {
    // v1.1.0: may be a modifier combination too ("LCTRL+F13").
    pub key: [KeyBinding; MAX_LAYERS],
}

// v1.1.5: one of these for each layer (DriverConfig::dpad, index 0 = Layer
// 1). A layer config.toml says nothing about has no assignment on these
// buttons (NONE), except Layer 1, which has the built-in defaults.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DpadKeymap {
    // v1.1.0: the D-pad and the wheel may send a modifier combination too
    // ("LCTRL+UP").
    pub left: KeyBinding,
    pub up: KeyBinding,
    pub right: KeyBinding,
    pub down: KeyBinding,
    pub wheel_up: KeyBinding,
    pub wheel_down: KeyBinding,
    pub middle_click: KeyBinding,
}

impl DpadKeymap {
    /// Nothing assigned to any of them.
    pub const NONE: DpadKeymap = {
        let n = KeyBinding::plain(crate::vkname::VK_NONE);
        DpadKeymap { left: n, up: n, right: n, down: n, wheel_up: n, wheel_down: n, middle_click: n }
    };
}

// Hysteresis thresholds (docs/DESIGN.md §6.1) on the raw 0-255 analog depth
// scale. t_off MUST be strictly less than t_on for the hysteresis to behave
// sensibly (a key that's "down" at depth > t_on and "up" at depth < t_off);
// load()/ConfigPayload::validate() both enforce this and reject/fallback
// otherwise rather than accepting a combination that can't work.
pub struct Actuation {
    pub t_on: u8,
    pub t_off: u8,
    // Some((t_on, t_off)) overrides the global pair above for that one key;
    // None means "use the global pair". Index i corresponds to key(i+1).
    pub per_key: [Option<(u8, u8)>; NUM_KEYS],
}

impl Actuation {
    /// The (t_on, t_off) pair the analog loop should actually use for key
    /// index i (0-based) — its per-key override if it has one, else the
    /// global pair.
    pub fn for_key(&self, i: usize) -> (u8, u8) {
        self.per_key[i].unwrap_or((self.t_on, self.t_off))
    }
}

/// Rapid trigger (v1.1.4) for one key: instead of the fixed t_on / t_off
/// points, the key counts as pressed once it has gone `down` deeper than
/// the shallowest point since it was let go, and as let go once it has
/// come back `up` from the deepest point since it was pressed. Both are on
/// the same 0-255 depth scale (configui shows them in mm, about 4.0 mm at
/// 255: RT_FULL_TRAVEL_MM).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RapidKey {
    pub enabled: bool,
    pub down: u8,
    pub up: u8,
}

pub struct RapidTrigger {
    pub global: RapidKey,
    // Some = this key's own setting (on or off), None = the global one.
    pub per_key: [Option<RapidKey>; NUM_KEYS],
}

impl RapidTrigger {
    /// The setting key index i (0-based) uses.
    pub fn for_key(&self, i: usize) -> RapidKey {
        self.per_key[i].unwrap_or(self.global)
    }
}

/// Rapid trigger's sensitivity when config.toml doesn't say: about 0.4 mm.
pub const RT_DEFAULT_DEPTH: u8 = 26;
/// How far a rapid trigger sensitivity may go (1-64, about 0.02-1.0 mm;
/// configui offers 0.1-1.0 mm).
pub const RT_MAX_DEPTH: u8 = 64;
/// The depth configui takes for a key pressed all the way (255), to show
/// rapid trigger in mm. Razer doesn't publish the Tartarus Pro's travel.
#[allow(dead_code)]
pub const RT_FULL_TRAVEL_MM: f32 = 4.0;

/// Snap Tap (v1.1.4): in each group, only the key pressed last sends its
/// key; let go of it and the one pressed last of those still held sends
/// again. Groups hold key indices (0-based), each key in one group at most.
/// The mouse cursor keys (CURSOR_UP/DOWN/LEFT/RIGHT move the cursor while
/// held, CURSOR_FAST / CURSOR_SLOW change the speed while held), config.toml
/// [mouse]. Set on configui's Settings page, which saves it at once: like
/// [configui] ui it is not part of a page's or a preset's keymap, so Save
/// and switching presets keep it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseCursor {
    /// Pixels per second (before Windows' own pointer speed setting).
    pub speed: u32,
    /// The speed is multiplied by this while CURSOR_FAST is held.
    pub fast: f32,
    /// ... and by this while CURSOR_SLOW is held.
    pub slow: f32,
}

pub const MOUSE_SPEED_MIN: u32 = 50;
pub const MOUSE_SPEED_MAX: u32 = 5000;
pub const MOUSE_FAST_MIN: f32 = 1.0;
pub const MOUSE_FAST_MAX: f32 = 10.0;
pub const MOUSE_SLOW_MIN: f32 = 0.05;
pub const MOUSE_SLOW_MAX: f32 = 1.0;

impl Default for MouseCursor {
    fn default() -> Self {
        MouseCursor { speed: 600, fast: 2.0, slow: 0.5 }
    }
}

impl MouseCursor {
    /// An error (in Japanese, shown on the page) if a value is out of range.
    pub fn check(&self) -> Result<(), String> {
        if !(MOUSE_SPEED_MIN..=MOUSE_SPEED_MAX).contains(&self.speed) {
            return Err(format!("マウスカーソル: 速さは {MOUSE_SPEED_MIN}〜{MOUSE_SPEED_MAX} にしてください"));
        }
        if !(MOUSE_FAST_MIN..=MOUSE_FAST_MAX).contains(&self.fast) {
            return Err(format!("マウスカーソル: 加速の倍率は {MOUSE_FAST_MIN}〜{MOUSE_FAST_MAX} にしてください"));
        }
        if !(MOUSE_SLOW_MIN..=MOUSE_SLOW_MAX).contains(&self.slow) {
            return Err(format!("マウスカーソル: 減速の倍率は {MOUSE_SLOW_MIN}〜{MOUSE_SLOW_MAX} にしてください"));
        }
        Ok(())
    }
}

pub struct SnapTap {
    pub enabled: bool,
    pub groups: Vec<Vec<usize>>,
}

impl SnapTap {
    /// The group key index i is in, if Snap Tap is on.
    pub fn group_of(&self, i: usize) -> Option<&[usize]> {
        if !self.enabled {
            return None;
        }
        self.groups.iter().find(|g| g.contains(&i)).map(|g| g.as_slice())
    }
}

/// Checks Snap Tap groups given as key numbers (1-based): each has at least
/// 2 keys, every key is key01..key20 and in one group only. Returns them as
/// key indices (0-based).
pub fn snap_tap_groups_from_numbers(groups: &[Vec<usize>]) -> Result<Vec<Vec<usize>>, String> {
    let mut seen = [false; NUM_KEYS];
    let mut out = Vec::new();
    for (g, keys) in groups.iter().enumerate() {
        if keys.len() < 2 {
            return Err(format!("Snap Tap の組 {} にはキーが 2 つ以上必要です", g + 1));
        }
        let mut group = Vec::new();
        for &n in keys {
            if !(1..=NUM_KEYS).contains(&n) {
                return Err(format!("Snap Tap の組 {}: key{n:02} はありません", g + 1));
            }
            if seen[n - 1] {
                return Err(format!("Snap Tap: key{n:02} が 2 つ以上の組に入っています"));
            }
            seen[n - 1] = true;
            group.push(n - 1);
        }
        out.push(group);
    }
    Ok(out)
}

pub struct DriverConfig {
    pub analog: AnalogKeymap,
    pub hypershift: HypershiftConfig,
    pub dpad: [DpadKeymap; MAX_LAYERS],
    pub actuation: Actuation,
    pub rapid_trigger: RapidTrigger,
    pub snap_tap: SnapTap,
    pub mouse: MouseCursor,
    // None (the default, when config.toml has no [lighting] section) means
    // "don't touch the device's LEDs at all" — unlike the keymap/actuation
    // fields, lighting has no forced built-in default, since there's no
    // reason to overwrite whatever color/effect the device (or Synapse,
    // historically) last set unless the user opts in.
    pub lighting: Option<LightingConfig>,
    // None (the default) means "don't show the layer" — same opt-in
    // philosophy as `lighting` above. Some(cfg) means the main loop shows
    // the layer in use with the side lamps and/or the key lighting
    // (lighting::show_layer, from run_driver in lib.rs).
    pub layer_indicator: Option<LayerIndicatorConfig>,
    // `configui`'s own display language ("en" | "ja"), not read by the driver
    // itself at all — persisted here purely so the browser page remembers
    // the user's choice across restarts instead of resetting every time.
    pub configui: ConfiguiSettings,
}

#[cfg(test)]
mod language_tests {
    use super::*;

    #[test]
    fn japanese_windows_means_japanese() {
        assert_eq!(language_for_langid(0x0411), "ja"); // ja-JP
        assert_eq!(language_for_langid(0x0409), "en"); // en-US
        assert_eq!(language_for_langid(0x0809), "en"); // en-GB
        assert_eq!(language_for_langid(0x0804), "en"); // zh-CN
        assert_eq!(language_for_langid(0x040c), "en"); // fr-FR
        assert!(["en", "ja"].contains(&system_language()));
        assert_eq!(ConfiguiSettings::default().language, system_language());
    }
}

pub struct ConfiguiSettings {
    pub language: String,
    /// Which configui page is served: "new" (v1.1.0) or "classic" (the
    /// page before it). Only set by hand in config.toml; every save keeps it.
    pub ui: String,
}

impl Default for ConfiguiSettings {
    fn default() -> Self {
        ConfiguiSettings { language: system_language().to_string(), ui: "new".to_string() }
    }
}

/// configui's language when config.toml doesn't say (v1.1.4): Japanese if
/// Windows shows its own screens in Japanese or formats dates and numbers
/// the Japanese way (Japanese users often run English Windows), English
/// otherwise. Before v1.1.4 it was always English. A config.toml saved from
/// configui always has the language written in it, so this only matters
/// until then.
pub fn system_language() -> &'static str {
    use windows::Win32::Globalization::{GetUserDefaultLangID, GetUserDefaultUILanguage};
    // SAFETY: both take nothing and only return a language id: the display
    // language and the language of the user's format (locale).
    let (ui, format) = unsafe { (GetUserDefaultUILanguage(), GetUserDefaultLangID()) };
    if language_for_langid(ui) == "ja" { "ja" } else { language_for_langid(format) }
}

/// "ja" for a Japanese LANGID (primary language 0x11), else "en".
fn language_for_langid(langid: u16) -> &'static str {
    if langid & 0x3ff == 0x11 { "ja" } else { "en" }
}

impl DriverConfig {
    pub fn defaults() -> Self {
        DriverConfig {
            analog: AnalogKeymap {
                layers: [plain_layer(DEFAULT_ANALOG), plain_layer(DEFAULT_LAYER1), plain_layer(DEFAULT_LAYER2)],
            },
            hypershift: HypershiftConfig { key: [KeyBinding::plain(crate::vkname::VK_LAYER_NEXT); MAX_LAYERS] },
            dpad: [
                DpadKeymap {
                    left: KeyBinding::plain(crate::dpad::DPAD_ARROW_TEST_KEYMAP_LEFT),
                    up: KeyBinding::plain(crate::dpad::DPAD_ARROW_TEST_KEYMAP_UP),
                    right: KeyBinding::plain(crate::dpad::DPAD_ARROW_TEST_KEYMAP_RIGHT),
                    down: KeyBinding::plain(crate::dpad::DPAD_ARROW_TEST_KEYMAP_DOWN),
                    wheel_up: KeyBinding::plain(crate::dpad::WHEEL_UP_TEST_KEY),
                    wheel_down: KeyBinding::plain(crate::dpad::WHEEL_DOWN_TEST_KEY),
                    middle_click: KeyBinding::plain(crate::dpad::MIDDLE_CLICK_TEST_KEY),
                },
                DpadKeymap::NONE,
                DpadKeymap::NONE,
            ],
            actuation: Actuation {
                t_on: crate::T_ON,
                t_off: crate::T_OFF,
                per_key: [None; NUM_KEYS],
            },
            rapid_trigger: RapidTrigger {
                global: RapidKey { enabled: false, down: RT_DEFAULT_DEPTH, up: RT_DEFAULT_DEPTH },
                per_key: [None; NUM_KEYS],
            },
            snap_tap: SnapTap { enabled: false, groups: Vec::new() },
            mouse: MouseCursor::default(),
            lighting: None,
            layer_indicator: None,
            configui: ConfiguiSettings::default(),
        }
    }
}

fn parse_color(s: &str) -> Result<Color, String> {
    lighting::parse_hex_color(s).ok_or_else(|| format!("\"{s}\" は RRGGBB形式の16進数カラーコードではありません"))
}

fn parse_direction(s: &str) -> Result<WaveDirection, String> {
    match s {
        "left" => Ok(WaveDirection::Left),
        "right" => Ok(WaveDirection::Right),
        other => Err(format!("wave_direction は \"left\" または \"right\" である必要があります(値: \"{other}\")")),
    }
}

/// Builds an Effect from its string/numeric parts. Shared by load's
/// RawLighting handling and payload's validate()/save path so the two
/// can never disagree about what's valid. "none" is handled by callers
/// before this (it means "no Effect at all", not a variant of one).
fn build_effect(effect_name: &str, color: &str, wave_direction: &str, reactive_speed: u8) -> Result<Effect, String> {
    match effect_name {
        "off" => Ok(Effect::Off),
        "static" => Ok(Effect::Static(parse_color(color)?)),
        "breathing" => Ok(Effect::Breathing(parse_color(color)?)),
        "spectrum" => Ok(Effect::Spectrum),
        "wave" => Ok(Effect::Wave(parse_direction(wave_direction)?)),
        "reactive" => {
            if !(1..=4).contains(&reactive_speed) {
                return Err(format!("reactive_speed は1〜4である必要があります(値: {reactive_speed})"));
            }
            Ok(Effect::Reactive { speed: reactive_speed, color: parse_color(color)? })
        }
        other => Err(format!("\"{other}\" は認識できないライティングエフェクト名です")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_pre_phase4_placeholder_keymaps() {
        let cfg = DriverConfig::defaults();
        assert_eq!(cfg.analog.layers[0], plain_layer(crate::TEST_KEYMAP));
        assert_eq!(cfg.analog.layers[1], plain_layer(crate::LAYER1_TEST_KEYMAP));
        assert_eq!(cfg.analog.layers[2], plain_layer(crate::LAYER2_TEST_KEYMAP));
        assert_eq!(cfg.dpad[0].left, KeyBinding::plain(crate::dpad::DPAD_ARROW_TEST_KEYMAP_LEFT));
    }
}
