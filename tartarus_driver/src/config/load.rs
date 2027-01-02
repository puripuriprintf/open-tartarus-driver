// Unattended parsing path: config.toml -> DriverConfig, used at driver
// startup and by v1.0.6's hot-reload. Every field is optional and every bad
// entry just falls back to a built-in default with a warning — see the
// module doc comment in config/mod.rs for how this differs from payload.rs's
// stricter, interactive-save semantics.

use super::{
    build_effect, snap_tap_groups_from_numbers, Actuation, ConfiguiSettings, DpadKeymap, DriverConfig, HypershiftConfig, MouseCursor,
    RapidKey, RapidTrigger, SnapTap, MOUSE_FAST_MAX, MOUSE_FAST_MIN, MOUSE_SLOW_MAX, MOUSE_SLOW_MIN, MOUSE_SPEED_MAX,
    MOUSE_SPEED_MIN, RT_MAX_DEPTH,
};
use crate::lighting::{
    lamps_from_names, parse_hex_color, IndicatorMode, LayerIndicatorConfig, LightingConfig,
    DEFAULT_LAYER_COLORS, DEFAULT_LAYER_LAMPS,
};
use crate::vkname::{binding_from_name, vk_from_name, vk_to_name, KeyBinding, VK_LAYER1_HOLD, VK_LAYER1_TOGGLE, VK_LAYER_NEXT};
use crate::{eprintln, println, MAX_LAYERS, NUM_KEYS};
use serde::Deserialize;
use std::collections::HashMap;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_LMENU};

#[derive(Deserialize, Default)]
struct RawKeys {
    default: Option<HashMap<String, String>>,
    layer1: Option<HashMap<String, String>>,
    layer2: Option<HashMap<String, String>>,
}

#[derive(Deserialize, Default)]
struct RawHypershift {
    // v1.1.0 form: what the Hyper button sends, like any other key.
    key: Option<String>,
    // Pre-v1.1.0 form, still read so an existing config.toml keeps working
    // (see legacy_hypershift_key). configui only ever writes `key`.
    mode: Option<String>,
    switch_style: Option<String>,
    layer_count: Option<u8>,
    modifier_key: Option<String>,
    // v1.1.5: Layer 2's / Layer 3's (`layer1 = { key = "..." }`); without
    // one, Layer 1's.
    layer1: Option<RawKey>,
    layer2: Option<RawKey>,
}

// v1.1.5: [dpad], [wheel] and [middle_click] are Layer 1's buttons, and
// their `layer1` / `layer2` (inline tables, the same fields) Layer 2's and
// Layer 3's. A layer without one has nothing assigned to them.
#[derive(Deserialize, Default)]
struct RawDpad {
    left: Option<String>,
    up: Option<String>,
    right: Option<String>,
    down: Option<String>,
    layer1: Option<Box<RawDpad>>,
    layer2: Option<Box<RawDpad>>,
}

#[derive(Deserialize, Default)]
struct RawWheel {
    up: Option<String>,
    down: Option<String>,
    layer1: Option<Box<RawWheel>>,
    layer2: Option<Box<RawWheel>>,
}

#[derive(Deserialize, Default)]
struct RawMiddleClick {
    key: Option<String>,
    layer1: Option<RawKey>,
    layer2: Option<RawKey>,
}

#[derive(Deserialize, Default)]
struct RawKey {
    key: Option<String>,
}

// The section name each layer's buttons are read from, for the warnings.
const LAYER_SECTIONS: [&str; MAX_LAYERS] = ["", ".layer1", ".layer2"];

#[derive(Deserialize, Default)]
struct RawPerKeyActuation {
    t_on: Option<u8>,
    t_off: Option<u8>,
}

#[derive(Deserialize, Default)]
struct RawActuation {
    t_on: Option<u8>,
    t_off: Option<u8>,
    per_key: Option<HashMap<String, RawPerKeyActuation>>,
}

#[derive(Deserialize, Default)]
struct RawRapidKey {
    enabled: Option<bool>,
    down: Option<u8>,
    up: Option<u8>,
}

#[derive(Deserialize, Default)]
struct RawRapidTrigger {
    enabled: Option<bool>,
    down: Option<u8>,
    up: Option<u8>,
    per_key: Option<HashMap<String, RawRapidKey>>,
}

#[derive(Deserialize, Default)]
struct RawSnapTap {
    enabled: Option<bool>,
    // Each group: key names ("key06", "key08").
    groups: Option<Vec<Vec<String>>>,
}

#[derive(Deserialize, Default)]
struct RawLighting {
    effect: Option<String>,
    color: Option<String>,
    brightness: Option<u8>,
    wave_direction: Option<String>,
    reactive_speed: Option<u8>,
}

#[derive(Deserialize, Default)]
struct RawLayerIndicator {
    enabled: Option<bool>,
    mode: Option<String>,
    layer1_color: Option<String>,
    layer2_color: Option<String>,
    default_lamps: Option<Vec<String>>,
    layer1_lamps: Option<Vec<String>>,
    layer2_lamps: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
struct RawMouse {
    speed: Option<i64>,
    fast: Option<f64>,
    slow: Option<f64>,
}

#[derive(Deserialize, Default)]
struct RawConfigui {
    language: Option<String>,
    ui: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawConfig {
    keys: Option<RawKeys>,
    hypershift: Option<RawHypershift>,
    dpad: Option<RawDpad>,
    wheel: Option<RawWheel>,
    middle_click: Option<RawMiddleClick>,
    // v1.1.4: the Tartarus V2 Pro's [thumb] section and key21..key27 (v1.1.0-
    // v1.1.3) are no longer read: a config.toml that still has them loads as
    // if they weren't there.
    actuation: Option<RawActuation>,
    rapid_trigger: Option<RawRapidTrigger>,
    snap_tap: Option<RawSnapTap>,
    mouse: Option<RawMouse>,
    lighting: Option<RawLighting>,
    layer_indicator: Option<RawLayerIndicator>,
    configui: Option<RawConfigui>,
}

fn apply_analog_map(target: &mut [KeyBinding; NUM_KEYS], provided: &HashMap<String, String>, section: &str) {
    for (i, slot) in target.iter_mut().enumerate() {
        let key_name = format!("key{:02}", i + 1);
        let Some(name) = provided.get(&key_name) else {
            continue;
        };
        match binding_from_name(name) {
            Some(b) => *slot = b,
            None => eprintln!(
                "WARNING: config.toml [{section}] {key_name} = \"{name}\" is not a recognized \
                 key name or modifier combination (e.g. \"LCTRL+C\"); keeping the built-in \
                 default for this key."
            ),
        }
    }
}

fn apply_single_binding(target: &mut KeyBinding, provided: &Option<String>, field: &str) {
    let Some(name) = provided else { return };
    match binding_from_name(name) {
        Some(b) => *target = b,
        None => eprintln!(
            "WARNING: config.toml {field} = \"{name}\" is not a recognized key name or modifier \
             combination (e.g. \"LCTRL+UP\"); keeping the built-in default."
        ),
    }
}

// Applies [hypershift], if present: `key` (v1.1.0), or else the pre-v1.1.0
// mode/switch_style/layer_count/modifier_key, converted to the key that
// behaves the same way. A bad `key` keeps the default with a warning.
//
// v1.1.5: Layer 2 and Layer 3 get Layer 1's key unless `layer1` / `layer2`
// says otherwise (a bad name there keeps Layer 1's).
fn apply_hypershift(target: &mut HypershiftConfig, provided: &Option<RawHypershift>) {
    let Some(raw) = provided else { return };
    apply_hypershift_layer1(&mut target.key[0], raw);
    for layer in 1..MAX_LAYERS {
        target.key[layer] = target.key[0];
        let own = if layer == 1 { &raw.layer1 } else { &raw.layer2 };
        if let Some(own) = own {
            apply_single_binding(&mut target.key[layer], &own.key, &format!("hypershift{}.key", LAYER_SECTIONS[layer]));
        }
    }
}

fn apply_hypershift_layer1(target: &mut KeyBinding, raw: &RawHypershift) {
    if let Some(name) = &raw.key {
        match binding_from_name(name) {
            Some(b) => *target = b,
            None => eprintln!(
                "WARNING: config.toml [hypershift] key = \"{name}\" is not a recognized key name or \
                 modifier combination; \
                 keeping the default (\"LAYER_NEXT\")."
            ),
        }
        return;
    }
    if let Some(vk) = legacy_hypershift_key(raw) {
        *target = KeyBinding::plain(vk);
        println!(
            "config.toml [hypershift] uses the pre-v1.1.0 settings (mode/switch_style/...); \
             treating them as key = \"{}\". Saving from configui writes the new form.",
            vk_to_name(vk)
        );
    }
}

// Layer 2's (`layer1`) or Layer 3's (`layer2`) part of a section.
fn upper<T>(layer: usize, layer1: Option<T>, layer2: Option<T>) -> Option<T> {
    if layer == 1 { layer1 } else { layer2 }
}

// [dpad], [wheel] and [middle_click], with their `layer1` / `layer2`.
fn apply_buttons(cfg: &mut [DpadKeymap; MAX_LAYERS], raw: &RawConfig) {
    for (layer, target) in cfg.iter_mut().enumerate() {
        let dpad = raw.dpad.as_ref().and_then(|d| if layer == 0 { Some(d) } else { upper(layer, d.layer1.as_deref(), d.layer2.as_deref()) });
        let at = LAYER_SECTIONS[layer];
        if let Some(d) = dpad {
            apply_single_binding(&mut target.left, &d.left, &format!("dpad{at}.left"));
            apply_single_binding(&mut target.up, &d.up, &format!("dpad{at}.up"));
            apply_single_binding(&mut target.right, &d.right, &format!("dpad{at}.right"));
            apply_single_binding(&mut target.down, &d.down, &format!("dpad{at}.down"));
        }
        let wheel = raw.wheel.as_ref().and_then(|w| if layer == 0 { Some(w) } else { upper(layer, w.layer1.as_deref(), w.layer2.as_deref()) });
        if let Some(w) = wheel {
            apply_single_binding(&mut target.wheel_up, &w.up, &format!("wheel{at}.up"));
            apply_single_binding(&mut target.wheel_down, &w.down, &format!("wheel{at}.down"));
        }
        if let Some(mc) = &raw.middle_click {
            let key = if layer == 0 { &mc.key } else { match upper(layer, mc.layer1.as_ref(), mc.layer2.as_ref()) { Some(k) => &k.key, None => &None } };
            apply_single_binding(&mut target.middle_click, key, &format!("middle_click{at}.key"));
        }
    }
}

// The key a pre-v1.1.0 [hypershift] section behaves as, or None if it has
// none of those fields. Unrecognized values fall back the same way they
// did before v1.1.0 (mode -> layer_switch, switch_style -> momentary,
// layer_count -> 2, modifier_key -> LALT).
fn legacy_hypershift_key(raw: &RawHypershift) -> Option<VIRTUAL_KEY> {
    if raw.mode.is_none() && raw.switch_style.is_none() && raw.layer_count.is_none() && raw.modifier_key.is_none() {
        return None;
    }
    Some(match raw.mode.as_deref() {
        Some("modifier_key") => raw.modifier_key.as_deref().and_then(vk_from_name).unwrap_or(VK_LMENU),
        _ => match raw.switch_style.as_deref() {
            Some("toggle") if raw.layer_count == Some(3) => VK_LAYER_NEXT,
            Some("toggle") => VK_LAYER1_TOGGLE,
            _ => VK_LAYER1_HOLD,
        },
    })
}

// Applies [actuation], if present, as a pair (not per-field) because t_off
// must stay strictly less than t_on for the hysteresis to make sense — a
// half-applied update (only one of the two overridden) could silently
// produce a broken combination that neither the file nor the built-in
// defaults intended.
fn apply_actuation(target: &mut Actuation, provided: &Option<RawActuation>) {
    let Some(raw) = provided else { return };
    let t_on = raw.t_on.unwrap_or(target.t_on);
    let t_off = raw.t_off.unwrap_or(target.t_off);
    if t_off >= t_on {
        eprintln!(
            "WARNING: config.toml [actuation] t_off ({t_off}) must be less than t_on ({t_on}); \
             keeping the built-in defaults for both (t_on={}, t_off={}).",
            crate::T_ON,
            crate::T_OFF
        );
    } else {
        target.t_on = t_on;
        target.t_off = t_off;
    }
    apply_per_key_actuation(target, &raw.per_key);
}

// Applies [actuation.per_key.keyNN] overrides, if present. Same pair-not-
// per-field reasoning as apply_actuation: a key with only one of t_on/t_off
// overridden falls back to the (already-resolved) global pair entirely
// rather than mixing one overridden value with the global default for the
// other, which could easily produce a t_off >= t_on combination by accident.
fn apply_per_key_actuation(target: &mut Actuation, provided: &Option<HashMap<String, RawPerKeyActuation>>) {
    let Some(map) = provided else { return };
    for i in 0..NUM_KEYS {
        let key_name = format!("key{:02}", i + 1);
        let Some(raw) = map.get(&key_name) else {
            continue;
        };
        let t_on = raw.t_on.unwrap_or(target.t_on);
        let t_off = raw.t_off.unwrap_or(target.t_off);
        if t_off >= t_on {
            eprintln!(
                "WARNING: config.toml [actuation.per_key] {key_name}: t_off ({t_off}) must be \
                 less than t_on ({t_on}); this key will use the global actuation values instead."
            );
            continue;
        }
        target.per_key[i] = Some((t_on, t_off));
    }
}

// A rapid trigger sensitivity is 1..=RT_MAX_DEPTH; anything else keeps
// `fallback` with a warning.
fn rapid_depth(value: Option<u8>, fallback: u8, field: &str) -> u8 {
    match value {
        None => fallback,
        Some(v) if (1..=RT_MAX_DEPTH).contains(&v) => v,
        Some(v) => {
            eprintln!(
                "WARNING: config.toml {field} = {v} must be 1-{RT_MAX_DEPTH}; using {fallback} instead."
            );
            fallback
        }
    }
}

// Applies [rapid_trigger] and its [rapid_trigger.per_key] (v1.1.4). A key's
// own entry fills what it leaves out from the global setting.
fn apply_rapid_trigger(target: &mut RapidTrigger, provided: &Option<RawRapidTrigger>) {
    let Some(raw) = provided else { return };
    let g = &mut target.global;
    g.enabled = raw.enabled.unwrap_or(g.enabled);
    g.down = rapid_depth(raw.down, g.down, "[rapid_trigger] down");
    g.up = rapid_depth(raw.up, g.up, "[rapid_trigger] up");
    let global = *g;
    let Some(map) = &raw.per_key else { return };
    for (i, slot) in target.per_key.iter_mut().enumerate() {
        let key_name = format!("key{:02}", i + 1);
        let Some(k) = map.get(&key_name) else { continue };
        let field = format!("[rapid_trigger.per_key] {key_name}");
        *slot = Some(RapidKey {
            enabled: k.enabled.unwrap_or(global.enabled),
            down: rapid_depth(k.down, global.down, &format!("{field} down")),
            up: rapid_depth(k.up, global.up, &format!("{field} up")),
        });
    }
}

// Applies [mouse]. A value out of range keeps the default, with a warning.
fn apply_mouse(target: &mut MouseCursor, provided: &Option<RawMouse>) {
    let Some(raw) = provided else { return };
    let def = MouseCursor::default();
    if let Some(v) = raw.speed {
        if (MOUSE_SPEED_MIN as i64..=MOUSE_SPEED_MAX as i64).contains(&v) {
            target.speed = v as u32;
        } else {
            eprintln!("WARNING: config.toml [mouse] speed = {v} is not {MOUSE_SPEED_MIN}-{MOUSE_SPEED_MAX}; using {}.", def.speed);
        }
    }
    if let Some(v) = raw.fast {
        if (MOUSE_FAST_MIN as f64..=MOUSE_FAST_MAX as f64).contains(&v) {
            target.fast = v as f32;
        } else {
            eprintln!("WARNING: config.toml [mouse] fast = {v} is not {MOUSE_FAST_MIN}-{MOUSE_FAST_MAX}; using {}.", def.fast);
        }
    }
    if let Some(v) = raw.slow {
        if (MOUSE_SLOW_MIN as f64..=MOUSE_SLOW_MAX as f64).contains(&v) {
            target.slow = v as f32;
        } else {
            eprintln!("WARNING: config.toml [mouse] slow = {v} is not {MOUSE_SLOW_MIN}-{MOUSE_SLOW_MAX}; using {}.", def.slow);
        }
    }
}

// Applies [snap_tap] (v1.1.4). A bad group list leaves Snap Tap off.
fn apply_snap_tap(target: &mut SnapTap, provided: &Option<RawSnapTap>) {
    let Some(raw) = provided else { return };
    let mut numbers = Vec::new();
    for group in raw.groups.iter().flatten() {
        let mut keys = Vec::new();
        for name in group {
            match name.trim().to_ascii_lowercase().strip_prefix("key").and_then(|n| n.parse::<usize>().ok()) {
                Some(n) => keys.push(n),
                None => {
                    eprintln!("WARNING: config.toml [snap_tap] \"{name}\" is not a key name like \"key06\"; Snap Tap stays off.");
                    return;
                }
            }
        }
        numbers.push(keys);
    }
    match snap_tap_groups_from_numbers(&numbers) {
        Ok(groups) => {
            target.groups = groups;
            target.enabled = raw.enabled.unwrap_or(false);
        }
        Err(e) => eprintln!("WARNING: config.toml [snap_tap]: {e}; Snap Tap stays off."),
    }
}

// Applies [lighting], if present. Unlike the keymap sections, there is no
// per-field fallback here: an effect + its parameters are a cohesive unit
// (e.g. "reactive" without a valid color doesn't degrade gracefully into
// some other effect), so any problem leaves cfg.lighting at its default
// (None — "don't touch the LEDs") rather than applying a partial/guessed
// effect. effect = "none" (or the section/field being entirely absent) both
// mean the same thing: no lighting management this run.
fn apply_lighting(target: &mut Option<LightingConfig>, provided: &Option<RawLighting>) {
    let Some(raw) = provided else { return };
    let Some(name) = &raw.effect else { return };
    if name == "none" {
        return;
    }
    let color = raw.color.as_deref().unwrap_or("FFFFFF");
    let wave_direction = raw.wave_direction.as_deref().unwrap_or("left");
    let reactive_speed = raw.reactive_speed.unwrap_or(2);
    match build_effect(name, color, wave_direction, reactive_speed) {
        Ok(effect) => *target = Some(LightingConfig { effect, brightness: raw.brightness }),
        Err(msg) => eprintln!(
            "WARNING: config.toml [lighting] could not be applied ({msg}); the device's LEDs \
             will not be changed this run."
        ),
    }
}

// Applies [layer_indicator], if present. Bad values fall back to their
// defaults with a warning. `color` (the profile LED of the first Tartarus
// builds) is no longer used: the V2 is taken to light its lamps as the Pro.
fn apply_layer_indicator(target: &mut Option<LayerIndicatorConfig>, provided: &Option<RawLayerIndicator>) {
    let Some(raw) = provided else { return };
    if raw.enabled != Some(true) {
        return;
    }
    let layer_colors = [(1, &raw.layer1_color), (2, &raw.layer2_color)].map(|(n, provided)| {
        let default = DEFAULT_LAYER_COLORS[n - 1];
        let name = provided.as_deref().unwrap_or(default);
        parse_hex_color(name).unwrap_or_else(|| {
            eprintln!(
                "WARNING: config.toml [layer_indicator] layer{n}_color = \"{name}\" is not an \
                 RRGGBB color; using {default}."
            );
            parse_hex_color(default).unwrap()
        })
    });
    let mode_name = raw.mode.as_deref().unwrap_or("lamp");
    let mode = IndicatorMode::from_name(mode_name).unwrap_or_else(|| {
        eprintln!(
            "WARNING: config.toml [layer_indicator] mode = \"{mode_name}\" is not \"lamp\", \"keys\" \
             or \"both\"; using \"lamp\"."
        );
        IndicatorMode::Lamp
    });
    let lamps = [("default", &raw.default_lamps), ("layer1", &raw.layer1_lamps), ("layer2", &raw.layer2_lamps)];
    let mut layer = 0;
    let layer_lamps = lamps.map(|(n, provided)| {
        let default = DEFAULT_LAYER_LAMPS[layer];
        layer += 1;
        match provided {
            None => default,
            Some(names) => lamps_from_names(names).unwrap_or_else(|bad| {
                eprintln!(
                    "WARNING: config.toml [layer_indicator] {n}_lamps has \"{bad}\", which is not \
                     \"orange\", \"green\" or \"blue\"; using the default lamp."
                );
                default
            }),
        }
    });
    *target = Some(LayerIndicatorConfig { mode, layer_colors, layer_lamps });
}

// Applies [configui], if present. Purely a UI preference (never read by the
// driver's own analog loop), so an invalid value just falls back to the
// default ("en") with a warning rather than affecting anything functional.
fn apply_configui(target: &mut ConfiguiSettings, provided: &Option<RawConfigui>) {
    let Some(raw) = provided else { return };
    match raw.ui.as_deref() {
        None => {}
        Some(ui @ ("new" | "classic")) => target.ui = ui.to_string(),
        Some(ui) => eprintln!(
            "WARNING: config.toml [configui] ui = \"{ui}\" is not \"new\" or \"classic\"; using \"new\"."
        ),
    }
    let Some(lang) = &raw.language else { return };
    if lang == "en" || lang == "ja" {
        target.language = lang.clone();
    } else {
        eprintln!(
            "WARNING: config.toml [configui] language = \"{lang}\" is not \"en\" or \"ja\"; \
             keeping the default (\"{}\", from the Windows language settings).",
            target.language
        );
    }
}

/// Loads config.toml if present, falling back to built-in placeholder
/// defaults for anything missing entirely (no file, or a file that doesn't
/// parse as TOML at all) or individually invalid (a specific bad field).
/// Prints one status line either way so `logs/run.log` always shows which
/// source was used. Startup-only: unlike `try_reload()`, "no usable file at
/// all" is an expected, harmless state here — a fresh install/first run
/// always looks like this via the built-in placeholder keymap.
pub fn load() -> DriverConfig {
    try_reload().unwrap_or_else(DriverConfig::defaults)
}

/// v1.0.6: the same parsing/fail-open logic `load()` uses, but returns
/// `None` — instead of silently falling back to hardcoded placeholder
/// defaults — when config.toml is missing or fails to parse as TOML at all.
/// This distinction matters specifically for hot-reloading an
/// already-running driver (see `run_driver`'s ~1s mtime-poll in main.rs): a
/// transient bad state (mid-write, a typo) must never blow away a working
/// custom config just because a reload happened to land on it — the caller
/// keeps whatever config it already had and simply retries on the next
/// check, self-healing once the file is fixed. An individual bad field
/// within an otherwise-valid file still fails open per-field exactly like
/// `load()` always has (see the `apply_*` functions above) — only "no
/// coherent file to parse at all" returns `None` here.
pub fn try_reload() -> Option<DriverConfig> {
    try_reload_from(&crate::config_path())
}

// The actual implementation, taking its path as a parameter instead of
// calling crate::config_path() directly — this is what makes it
// unit-testable against a throwaway temp file (missing-file / unparseable /
// partially-invalid cases) without ever touching the real, user-editable
// config.toml that crate::config_path() always resolves to.
pub(super) fn try_reload_from(path: &std::path::Path) -> Option<DriverConfig> {
    let mut cfg = DriverConfig::defaults();

    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => {
            println!(
                "No config.toml found at {} — using built-in placeholder keymap. \
                 Run `cargo run --release -- configui` to create one.",
                path.display()
            );
            return None;
        }
    };

    let raw: RawConfig = match toml::from_str(&text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!(
                "WARNING: config.toml could not be parsed ({e}) — using built-in placeholder \
                 keymap entirely until this is fixed."
            );
            return None;
        }
    };

    if let Some(keys) = &raw.keys {
        if let Some(m) = &keys.default {
            apply_analog_map(&mut cfg.analog.layers[0], m, "keys.default");
        }
        if let Some(m) = &keys.layer1 {
            apply_analog_map(&mut cfg.analog.layers[1], m, "keys.layer1");
        }
        if let Some(m) = &keys.layer2 {
            apply_analog_map(&mut cfg.analog.layers[2], m, "keys.layer2");
        }
    }
    apply_hypershift(&mut cfg.hypershift, &raw.hypershift);
    apply_buttons(&mut cfg.dpad, &raw);
    apply_actuation(&mut cfg.actuation, &raw.actuation);
    apply_rapid_trigger(&mut cfg.rapid_trigger, &raw.rapid_trigger);
    apply_snap_tap(&mut cfg.snap_tap, &raw.snap_tap);
    apply_mouse(&mut cfg.mouse, &raw.mouse);
    apply_lighting(&mut cfg.lighting, &raw.lighting);
    apply_layer_indicator(&mut cfg.layer_indicator, &raw.layer_indicator);
    apply_configui(&mut cfg.configui, &raw.configui);

    println!("Loaded config.toml from {}.", path.display());
    Some(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    // try_reload_from() (not try_reload()/load(), which always resolve
    // crate::config_path() — the real, user-editable config.toml) is what
    // makes these three safe: each test uses its own throwaway file under
    // the OS temp dir, so there's no risk of a test corrupting the actual
    // config.toml a developer running `cargo test` locally might have.
    #[test]
    fn try_reload_from_missing_file_returns_none() {
        let path = std::env::temp_dir().join("tartarus_test_try_reload_missing.toml");
        let _ = std::fs::remove_file(&path); // ensure it doesn't exist
        assert!(try_reload_from(&path).is_none());
    }

    #[test]
    fn try_reload_from_malformed_toml_returns_none() {
        let path = std::env::temp_dir().join("tartarus_test_try_reload_malformed.toml");
        std::fs::write(&path, "this is not { valid toml [[[").unwrap();
        assert!(try_reload_from(&path).is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn try_reload_from_partially_invalid_toml_fails_open_per_field() {
        let path = std::env::temp_dir().join("tartarus_test_try_reload_partial.toml");
        // Valid TOML, but keys.default.key01 names an unrecognized key —
        // must fail open for that one field only (same as load()'s
        // existing per-field behavior), NOT return None for the whole file.
        std::fs::write(&path, "[keys.default]\nkey01 = \"NOT_A_REAL_KEY\"\n").unwrap();
        let cfg = try_reload_from(&path).expect("parseable TOML should still produce Some");
        assert_eq!(cfg.analog.layers[0][0], KeyBinding::plain(crate::TEST_KEYMAP[0])); // fell back to default for key01
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bad_rapid_trigger_and_snap_tap_entries_fall_back() {
        let path = std::env::temp_dir().join("tartarus_test_rapid_snap_bad.toml");
        std::fs::write(
            &path,
            "[rapid_trigger]\nenabled = true\ndown = 0\nup = 30\n\n[rapid_trigger.per_key]\nkey02 = { down = 200 }\n\n\
             [snap_tap]\nenabled = true\ngroups = [[\"key01\", \"key02\"], [\"key02\", \"key03\"]]\n",
        )
        .unwrap();
        let cfg = try_reload_from(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let rt = &cfg.rapid_trigger;
        assert_eq!(rt.global, RapidKey { enabled: true, down: super::super::RT_DEFAULT_DEPTH, up: 30 });
        // key02 takes what it leaves out, and a bad down, from the global one.
        assert_eq!(rt.for_key(1), rt.global);
        assert!(rt.per_key[1].is_some());
        // key02 in two groups: Snap Tap stays off.
        assert!(!cfg.snap_tap.enabled && cfg.snap_tap.groups.is_empty());
    }

    #[test]
    fn bad_mouse_values_keep_the_defaults() {
        let path = std::env::temp_dir().join("tartarus_test_mouse_bad.toml");
        std::fs::write(&path, "[mouse]\nspeed = 3\nfast = 4.0\nslow = 7.0\n").unwrap();
        let cfg = try_reload_from(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let def = MouseCursor::default();
        assert_eq!(cfg.mouse, MouseCursor { fast: 4.0, ..def });
    }

    #[test]
    fn try_reload_from_reads_modifier_combinations() {
        let path = std::env::temp_dir().join("tartarus_test_try_reload_combo.toml");
        std::fs::write(
            &path,
            "[keys.default]\nkey05 = \"LCTRL+C\"\nkey06 = \"LCTRL+LCTRL+C\"\n[keys.layer1]\nkey01 = \"lshift+f1\"\n",
        )
        .unwrap();
        let cfg = try_reload_from(&path).unwrap();
        assert_eq!(cfg.analog.layers[0][4], binding_from_name("LCTRL+C").unwrap());
        assert_eq!(cfg.analog.layers[0][5], KeyBinding::plain(crate::TEST_KEYMAP[5])); // invalid -> default
        assert_eq!(cfg.analog.layers[1][0], binding_from_name("LSHIFT+F1").unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn try_reload_from_reads_wheel_combinations() {
        let path = std::env::temp_dir().join("tartarus_test_try_reload_wheel_combo.toml");
        std::fs::write(
            &path,
            "[wheel]\nup = \"LCTRL+UP\"\ndown = \"LCTRL+\"\n[middle_click]\nkey = \"lshift+mouse_middle\"\n",
        )
        .unwrap();
        let cfg = try_reload_from(&path).unwrap();
        assert_eq!(cfg.dpad[0].wheel_up, binding_from_name("LCTRL+UP").unwrap());
        assert_eq!(cfg.dpad[0].wheel_down, KeyBinding::plain(crate::dpad::WHEEL_DOWN_TEST_KEY)); // invalid -> default
        assert_eq!(cfg.dpad[0].middle_click, binding_from_name("LSHIFT+MOUSE_MIDDLE").unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn each_layer_has_its_own_dpad_wheel_and_hyper() {
        let path = std::env::temp_dir().join(format!("tartarus_layer_buttons_test_{}.toml", std::process::id()));
        // An older config.toml: Layer 2 and Layer 3 get Layer 1's Hyper and
        // nothing on the rest.
        std::fs::write(&path, "[hypershift]\nkey = \"LAYER1_HOLD\"\n[dpad]\nleft = \"F13\"\n").unwrap();
        let cfg = try_reload_from(&path).unwrap();
        let none = KeyBinding::plain(crate::vkname::VK_NONE);
        assert_eq!(cfg.hypershift.key, [KeyBinding::plain(VK_LAYER1_HOLD); MAX_LAYERS]);
        assert_eq!(cfg.dpad[0].left, binding_from_name("F13").unwrap());
        assert_eq!(cfg.dpad[1], DpadKeymap::NONE);
        assert_eq!(cfg.dpad[2].middle_click, none);
        // v1.1.5's form.
        std::fs::write(
            &path,
            "[hypershift]\nkey = \"LAYER_NEXT\"\nlayer2 = { key = \"LCTRL+F13\" }\n\
             [dpad]\nleft = \"LEFT\"\nlayer1 = { left = \"A\", up = \"NOPE\" }\n\
             [wheel]\nlayer2 = { up = \"VOLUME_UP\", down = \"VOLUME_DOWN\" }\n\
             [middle_click]\nkey = \"MOUSE_MIDDLE\"\nlayer1 = { key = \"MEDIA_PLAY_PAUSE\" }\n",
        )
        .unwrap();
        let cfg = try_reload_from(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(cfg.hypershift.key[1], KeyBinding::plain(VK_LAYER_NEXT));
        assert_eq!(cfg.hypershift.key[2], binding_from_name("LCTRL+F13").unwrap());
        assert_eq!(cfg.dpad[1].left, binding_from_name("A").unwrap());
        assert_eq!(cfg.dpad[1].up, none); // a bad name keeps what it had
        assert_eq!(cfg.dpad[1].middle_click, binding_from_name("MEDIA_PLAY_PAUSE").unwrap());
        assert_eq!(cfg.dpad[2].wheel_up, binding_from_name("VOLUME_UP").unwrap());
        assert_eq!(cfg.dpad[2].left, none);
        assert_eq!(cfg.dpad[0].wheel_up, KeyBinding::plain(crate::dpad::WHEEL_UP_TEST_KEY));
    }

    #[test]
    fn apply_hypershift_reads_key_and_rejects_bad_names() {
        let mut hs = HypershiftConfig { key: [KeyBinding::plain(VK_LAYER1_HOLD); MAX_LAYERS] };
        apply_hypershift(&mut hs, &Some(RawHypershift { key: Some("NOT_A_KEY".to_string()), ..Default::default() }));
        assert_eq!(hs.key[0], KeyBinding::plain(VK_LAYER1_HOLD));
        apply_hypershift(&mut hs, &Some(RawHypershift { key: Some("layer2_toggle".to_string()), ..Default::default() }));
        assert_eq!(hs.key[0], binding_from_name("LAYER2_TOGGLE").unwrap());
        // `key` wins over the old fields when both are present.
        let both = RawHypershift {
            key: Some("F13".to_string()),
            mode: Some("modifier_key".to_string()),
            ..Default::default()
        };
        apply_hypershift(&mut hs, &Some(both));
        assert_eq!(hs.key[0], binding_from_name("F13").unwrap());
        // v1.1.0: a modifier combination is accepted too; a broken one isn't.
        apply_hypershift(&mut hs, &Some(RawHypershift { key: Some("lctrl+f13".to_string()), ..Default::default() }));
        assert_eq!(hs.key[0], binding_from_name("LCTRL+F13").unwrap());
        apply_hypershift(&mut hs, &Some(RawHypershift { key: Some("LCTRL+".to_string()), ..Default::default() }));
        assert_eq!(hs.key[0], binding_from_name("LCTRL+F13").unwrap());
    }

    #[test]
    fn try_reload_from_ignores_the_old_v2_pro_entries() {
        let path = std::env::temp_dir().join(format!("tartarus_v2pro_test_{}.toml", std::process::id()));
        std::fs::write(
            &path,
            "[keys.default]\nkey01 = \"F13\"\nkey27 = \"LCTRL+Z\"\n[thumb]\nmiddle = \"F13\"\nbottom = \"NOPE\"\n\
             [actuation.per_key.key21]\nt_on = 120\nt_off = 90\n",
        )
        .unwrap();
        let cfg = try_reload_from(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(cfg.analog.layers[0][0], binding_from_name("F13").unwrap());
        assert_eq!(cfg.analog.layers[0].len(), 20);
        let d = crate::config::DriverConfig::defaults().dpad[0];
        assert_eq!((cfg.dpad[0].left, cfg.dpad[0].middle_click), (d.left, d.middle_click));
    }

    #[test]
    fn try_reload_from_reads_dpad_combinations() {
        let path = std::env::temp_dir().join(format!("tartarus_dpad_combo_test_{}.toml", std::process::id()));
        std::fs::write(
            &path,
            "[dpad]\nleft = \"LCTRL+LEFT\"\nup = \"lshift+lalt+up\"\nright = \"LCTRL+\"\ndown = \"F13\"\n",
        )
        .unwrap();
        let cfg = try_reload_from(&path).unwrap();
        assert_eq!(cfg.dpad[0].left, binding_from_name("LCTRL+LEFT").unwrap());
        assert_eq!(cfg.dpad[0].up, binding_from_name("LSHIFT+LALT+UP").unwrap());
        // A broken combination keeps the built-in default.
        assert_eq!(cfg.dpad[0].right, KeyBinding::plain(crate::dpad::DPAD_ARROW_TEST_KEYMAP_RIGHT));
        assert_eq!(cfg.dpad[0].down, binding_from_name("F13").unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn pre_v1_1_hypershift_settings_convert_to_the_matching_key() {
        let raw = |mode: Option<&str>, style: Option<&str>, count: Option<u8>, modifier: Option<&str>| RawHypershift {
            key: None,
            mode: mode.map(str::to_string),
            switch_style: style.map(str::to_string),
            layer_count: count,
            modifier_key: modifier.map(str::to_string),
            ..Default::default()
        };
        assert_eq!(legacy_hypershift_key(&raw(None, None, None, None)), None);
        assert_eq!(legacy_hypershift_key(&raw(Some("layer_switch"), Some("momentary"), Some(3), None)), Some(VK_LAYER1_HOLD));
        assert_eq!(legacy_hypershift_key(&raw(Some("layer_switch"), Some("toggle"), Some(2), None)), Some(VK_LAYER1_TOGGLE));
        assert_eq!(legacy_hypershift_key(&raw(None, Some("toggle"), None, None)), Some(VK_LAYER1_TOGGLE));
        assert_eq!(legacy_hypershift_key(&raw(Some("layer_switch"), Some("toggle"), Some(3), None)), Some(VK_LAYER_NEXT));
        assert_eq!(legacy_hypershift_key(&raw(Some("bogus"), Some("bogus"), Some(9), None)), Some(VK_LAYER1_HOLD));
        assert_eq!(legacy_hypershift_key(&raw(Some("modifier_key"), None, None, Some("LCTRL"))), vk_from_name("LCTRL"));
        assert_eq!(legacy_hypershift_key(&raw(Some("modifier_key"), None, None, Some("NOPE"))), Some(VK_LMENU));
        assert_eq!(legacy_hypershift_key(&raw(Some("modifier_key"), None, None, None)), Some(VK_LMENU));
    }

    #[test]
    fn apply_actuation_rejects_invalid_pair_and_keeps_defaults() {
        let mut actuation = Actuation { t_on: crate::T_ON, t_off: crate::T_OFF, per_key: [None; NUM_KEYS] };
        let bad = Some(RawActuation { t_on: Some(50), t_off: Some(50), per_key: None });
        apply_actuation(&mut actuation, &bad);
        assert_eq!(actuation.t_on, crate::T_ON);
        assert_eq!(actuation.t_off, crate::T_OFF);

        let good = Some(RawActuation { t_on: Some(120), t_off: Some(60), per_key: None });
        apply_actuation(&mut actuation, &good);
        assert_eq!(actuation.t_on, 120);
        assert_eq!(actuation.t_off, 60);
    }

    #[test]
    fn per_key_actuation_falls_back_to_global_when_unset_or_invalid() {
        let mut actuation = Actuation { t_on: 100, t_off: 80, per_key: [None; NUM_KEYS] };

        // No override -> global pair.
        assert_eq!(actuation.for_key(4), (100, 80));

        let mut overrides = HashMap::new();
        overrides.insert("key05".to_string(), RawPerKeyActuation { t_on: Some(60), t_off: Some(30) });
        overrides.insert("key12".to_string(), RawPerKeyActuation { t_on: Some(50), t_off: Some(50) }); // invalid pair
        apply_per_key_actuation(&mut actuation, &Some(overrides));

        assert_eq!(actuation.for_key(4), (60, 30)); // key05, index 4
        assert_eq!(actuation.for_key(11), (100, 80)); // key12 rejected -> falls back to global
        assert_eq!(actuation.for_key(0), (100, 80)); // untouched key -> global
    }

    #[test]
    fn apply_lighting_leaves_none_on_bad_effect_and_applies_a_good_one() {
        let mut lighting: Option<LightingConfig> = None;
        let bad = Some(RawLighting {
            effect: Some("not_a_real_effect".to_string()),
            ..Default::default()
        });
        apply_lighting(&mut lighting, &bad);
        assert!(lighting.is_none());

        let good = Some(RawLighting {
            effect: Some("static".to_string()),
            color: Some("112233".to_string()),
            brightness: Some(200),
            ..Default::default()
        });
        apply_lighting(&mut lighting, &good);
        let applied = lighting.expect("static effect with a valid color should apply");
        assert!(matches!(applied.effect, crate::lighting::Effect::Static(_)));
        assert_eq!(applied.brightness, Some(200));
    }

    #[test]
    fn apply_layer_indicator_applies_its_values_and_ignores_the_old_color() {
        let mut indicator: Option<LayerIndicatorConfig> = None;
        let raw = |enabled: bool| RawLayerIndicator {
            enabled: Some(enabled),
            mode: None,
            layer1_color: None,
            layer2_color: None,
            default_lamps: None,
            layer1_lamps: None,
            layer2_lamps: None,
        };
        let good = Some(raw(true));
        apply_layer_indicator(&mut indicator, &good);
        let got = indicator.unwrap();
        assert_eq!(got.mode, IndicatorMode::Lamp);
        assert_eq!(got.layer_colors[0], parse_hex_color(DEFAULT_LAYER_COLORS[0]).unwrap());

        // A bad layer color falls back to its default; a good one is kept.
        let mut indicator3: Option<LayerIndicatorConfig> = None;
        let colors = Some(RawLayerIndicator {
            layer1_color: Some("nope".to_string()),
            layer2_color: Some("112233".to_string()),
            mode: Some("both".to_string()),
            default_lamps: Some(vec!["green".to_string()]),
            layer1_lamps: Some(vec!["green".to_string(), "blue".to_string()]),
            layer2_lamps: Some(vec!["purple".to_string()]),
            ..raw(true)
        });
        apply_layer_indicator(&mut indicator3, &colors);
        let got = indicator3.unwrap();
        assert_eq!(got.layer_colors[0], parse_hex_color(DEFAULT_LAYER_COLORS[0]).unwrap());
        assert_eq!(got.layer_colors[1], parse_hex_color("112233").unwrap());
        assert_eq!(got.mode, IndicatorMode::Both);
        use crate::lighting::{LAMP_BLUE, LAMP_GREEN};
        assert_eq!(got.layer_lamps, [LAMP_GREEN, LAMP_GREEN | LAMP_BLUE, DEFAULT_LAYER_LAMPS[2]]);

        // enabled = false (or absent) must never turn the indicator on, even
        // with otherwise-valid values.
        let mut indicator2: Option<LayerIndicatorConfig> = None;
        let disabled = Some(raw(false));
        apply_layer_indicator(&mut indicator2, &disabled);
        assert!(indicator2.is_none());

        // A config.toml from before still loads: its `color` is ignored.
        let old: RawLayerIndicator = toml::from_str("enabled = true\ncolor = \"purple\"").unwrap();
        let mut indicator4: Option<LayerIndicatorConfig> = None;
        apply_layer_indicator(&mut indicator4, &Some(old));
        assert_eq!(indicator4.unwrap().mode, IndicatorMode::Lamp);
    }

    #[test]
    fn apply_configui_rejects_unknown_language_and_applies_a_good_one() {
        let mut settings = ConfiguiSettings::default();
        let bad = Some(RawConfigui { language: Some("fr".to_string()), ui: None });
        apply_configui(&mut settings, &bad);
        assert_eq!(settings.language, super::super::system_language()); // unchanged, the default

        let good = Some(RawConfigui { language: Some("ja".to_string()), ui: None });
        apply_configui(&mut settings, &good);
        assert_eq!(settings.language, "ja");
    }

    #[test]
    fn configui_ui_is_new_unless_classic_is_asked_for() {
        let mut settings = ConfiguiSettings::default();
        assert_eq!(settings.ui, "new");
        apply_configui(&mut settings, &Some(RawConfigui { language: None, ui: Some("classic".to_string()) }));
        assert_eq!(settings.ui, "classic");
        apply_configui(&mut settings, &Some(RawConfigui { language: None, ui: Some("old".to_string()) }));
        assert_eq!(settings.ui, "classic"); // unknown: unchanged
    }
}
