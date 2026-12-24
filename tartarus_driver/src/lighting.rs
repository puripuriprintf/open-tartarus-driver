// LED lighting control (Razer "extended matrix" protocol, command_class
// 0x0f) over the same Interface 2 ("Razer Control Device") razer_report
// channel already used for the device-mode-3 analog-streaming unlock.
// Protocol details are from a research pass over OpenRazer's driver source
// (driver/razerchromacommon.c, razerkbd_driver.c, PR #2336/#2710) — see
// docs/research_internal.md §4 for the full write-up and citations. NOT yet confirmed against real hardware by
// us directly (unlike everything else in this driver) — this is the first
// use of command_class 0x0f in this codebase.
//
// Two things this file deliberately does NOT implement, both flagged as
// future work in the research doc:
//   - Per-key custom RGB frames (command_id 0x03): the Tartarus Pro exposes
//     its 20-ish key LEDs as a 1x21 linear matrix, but which physical key is
//     which column index is unconfirmed and needs empirical calibration
//     (light one column at a time and watch which key lights up) — the same
//     kind of hands-on verification the D-pad scancode mapping needed.
//   - Starlight and breathing-random effects: cheap to add later (same
//     command shape as what's here), just not exposed yet to keep the
//     first configui lighting panel small.
//
// Tartarus-Pro-specific protocol quirk (per the research): lighting
// commands use transaction_id 0x1f, NOT the 0x01 the existing device-mode
// unlock command uses — those are two different, independently-confirmed
// constants for two different command classes, not a typo.

use crate::{eprintln, println};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WaveDirection {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    Off,
    Static(Color),
    Breathing(Color),
    Spectrum,
    Wave(WaveDirection),
    Reactive { speed: u8, color: Color },
}

pub struct LightingConfig {
    pub effect: Effect,
    pub brightness: Option<u8>,
}

const LIGHTING_TXN: u8 = 0x1f;
const CLASS_MATRIX: u8 = 0x0f;
const CMD_SET_EFFECT: u8 = 0x02;
const CMD_SET_BRIGHTNESS: u8 = 0x04;
// VARSTORE (persistent) + BACKLIGHT_LED, per razercommon.h — every "set
// effect" / "set brightness" command starts with this same two-byte prefix.
const ARG_VARSTORE_BACKLIGHT: [u8; 2] = [0x01, 0x05];

fn effect_args(effect: &Effect) -> Vec<u8> {
    effect_args_stored(ARG_VARSTORE_BACKLIGHT[0], effect)
}

// `store`: VARSTORE (0x01, kept by the device) or NOSTORE (0x00, for the
// layer indicator, which changes the lighting at every layer switch).
fn effect_args_stored(store: u8, effect: &Effect) -> Vec<u8> {
    let mut args = vec![store, ARG_VARSTORE_BACKLIGHT[1]];
    match effect {
        Effect::Off => args.extend([0x00, 0x00, 0x00, 0x00]),
        Effect::Static(c) => args.extend([0x01, 0x00, 0x00, 0x01, c.r, c.g, c.b]),
        Effect::Breathing(c) => args.extend([0x02, 0x01, 0x00, 0x01, c.r, c.g, c.b]),
        Effect::Spectrum => args.extend([0x03, 0x00, 0x00, 0x00]),
        Effect::Wave(dir) => {
            let direction_byte = match dir {
                WaveDirection::Left => 0x01,
                WaveDirection::Right => 0x02,
            };
            args.extend([0x04, direction_byte, 0x28, 0x00]);
        }
        Effect::Reactive { speed, color } => {
            args.extend([0x05, 0x00, *speed, 0x01, color.r, color.g, color.b]);
        }
    }
    args
}

fn effect_name(effect: &Effect) -> &'static str {
    match effect {
        Effect::Off => "off",
        Effect::Static(_) => "static",
        Effect::Breathing(_) => "breathing",
        Effect::Spectrum => "spectrum",
        Effect::Wave(_) => "wave",
        Effect::Reactive { .. } => "reactive",
    }
}

/// Sends a razer_report Feature Report and logs the result: `on_success`
/// (only evaluated if the send actually succeeds) for the success line, or
/// `WARNING: failed to send {what} command: {e}` on failure. Shared by every
/// lighting-related command below (effect, brightness, profile-indicator
/// LED) so this send-then-log shape only exists once. `what` feeds directly
/// into the WARNING text, so keep it matching what USAGE.md's
/// troubleshooting table tells users to grep for (currently the "lighting
/// effect"/"lighting brightness" call sites — both start with "lighting",
/// matching USAGE.md's `WARNING: failed to send lighting ...`).
fn send_control_command(ctrl: &crate::ControlChannel, cmd: [u8; 91], what: &str, on_success: impl FnOnce() -> String) {
    match ctrl.send_feature_report(&cmd) {
        Ok(()) => match read_reply(ctrl, &cmd) {
            Ok(reply) if reply.status == STATUS_SUCCESS => println!("{} [device: {}]", on_success(), reply.describe()),
            Ok(reply) => eprintln!("WARNING: the device did not accept the {what} command: {}", reply.describe()),
            Err(e) => println!("{} [no reply read: {e}]", on_success()),
        },
        Err(e) => eprintln!("WARNING: failed to send {what} command: {e}"),
    }
}

const STATUS_SUCCESS: u8 = 0x02;

/// The device's answer to a command: the razer_report it sends back.
struct Reply {
    status: u8,
    /// The command it answers (class, id) matches the one sent.
    matches: bool,
    args: [u8; 3],
}

impl Reply {
    fn describe(&self) -> String {
        let status = match self.status {
            0x00 => "new (no answer yet)",
            0x01 => "busy",
            STATUS_SUCCESS => "success",
            0x03 => "failure",
            0x04 => "timeout",
            0x05 => "not supported",
            _ => "unknown status",
        };
        let other = if self.matches { "" } else { ", answers another command" };
        format!(
            "{status} (0x{:02x}){other}, args {:02x} {:02x} {:02x}",
            self.status, self.args[0], self.args[1], self.args[2]
        )
    }
}

/// Reads the reply to `cmd` (as built by build_razer_cmd), after the short
/// wait Razer devices need before they have it ready.
fn read_reply(ctrl: &crate::ControlChannel, cmd: &[u8; 91]) -> Result<Reply, String> {
    std::thread::sleep(std::time::Duration::from_millis(5));
    let mut buf = [0u8; 91];
    ctrl.get_feature_report(&mut buf)?;
    Ok(parse_reply(&buf, cmd))
}

// Both buffers start with the report-ID byte: status at [1], class at [7],
// command id at [8], args from [9].
fn parse_reply(buf: &[u8; 91], cmd: &[u8; 91]) -> Reply {
    Reply {
        status: buf[1],
        matches: buf[7] == cmd[7] && buf[8] == cmd[8],
        args: [buf[9], buf[10], buf[11]],
    }
}

/// Sends the configured effect (and brightness, if set) to Interface 2.
/// Called once at driver startup, right alongside the device-mode-3 unlock
/// command, using the same already-open control-device handle. Failures are
/// logged but non-fatal — a lighting command failing has no bearing on the
/// analog keys, D-pad, or Hypershift, all of which keep working normally.
pub fn apply(ctrl: &crate::ControlChannel, lighting: &LightingConfig) {
    let args = effect_args(&lighting.effect);
    let cmd = crate::build_razer_cmd(LIGHTING_TXN, CLASS_MATRIX, CMD_SET_EFFECT, &args);
    send_control_command(ctrl, cmd, "lighting effect", || {
        format!("Lighting: effect set to \"{}\".", effect_name(&lighting.effect))
    });

    if let Some(brightness) = lighting.brightness {
        let args = brightness_args(crate::model::current(), brightness);
        let cmd = crate::build_razer_cmd(LIGHTING_TXN, CLASS_MATRIX, CMD_SET_BRIGHTNESS, &args);
        send_control_command(ctrl, cmd, "lighting brightness", || format!("Lighting: brightness set to {brightness}."));
    }
}

/// The Tartarus V2 (experimental): OpenRazer sets its brightness on
/// ZERO_LED (0x00) rather than BACKLIGHT_LED; everything else is as the Pro's.
fn brightness_args(model: crate::model::Model, brightness: u8) -> [u8; 3] {
    let led = if model.analog() { ARG_VARSTORE_BACKLIGHT[1] } else { 0x00 };
    [ARG_VARSTORE_BACKLIGHT[0], led, brightness]
}

// ===========================================================================
// Layer indicator
// ===========================================================================
//
// Shows on the keypad which Hypershift layer is in use.
//
// Tartarus Pro, by its side lamp, its key lighting or both (`mode`):
//   - Side lamps: matrix LED 0x0B (not the class-0x03 profile LEDs OpenRazer
//     drives on sibling devices: the Pro answers "not supported" to those).
//     Found by recording Razer Synapse switching profiles (2026-12-25): it
//     sends class 0x0F command 0x02 with args 01 0B 01 00 01 01 RR GG BB,
//     a static effect. The side has 3 single-color lamps — orange, green,
//     blue — and the color's red, green and blue are how bright each one is
//     (Synapse sends FF0000, 00FF00 or 0000FF to light just one; checked on
//     real hardware). The lamps chosen for each layer (Default included)
//     light at full brightness; all go out when the driver quits.
//   - Key lighting: a static effect in the layer's color on Layer1/Layer2;
//     back on Default the configured [lighting] effect (spectrum when none).
//
// Tartarus V2 (experimental): its side LEDs, as OpenRazer drives them:
// on while a layer other than Default is in use, off on Default.

/// The Pro's side lamp, on the matrix class.
const SIDE_LAMP_LED: u8 = 0x0B;

/// Shows `layer` (0 = Default) with the layer indicator.
pub fn show_layer(
    ctrl: &crate::ControlChannel,
    lighting: Option<&LightingConfig>,
    indicator: &LayerIndicatorConfig,
    layer: usize,
) {
    if !crate::model::current().analog() {
        set_layer_indicator(ctrl, &indicator.color, layer != 0);
        return;
    }
    if indicator.mode.lamp() {
        set_side_lamps(ctrl, lamp_color(indicator, layer), layer, None);
    }
    if indicator.mode.keys() {
        let effect = layer_effect(lighting, indicator, layer);
        let shown = match &effect {
            Effect::Static(c) => hex(c),
            other => format!("\"{}\"", effect_name(other)),
        };
        send_layer_command(ctrl, &KEYS_STORE, "key lighting", &shown, layer, |store| {
            effect_args_stored(store, &effect)
        });
    }
}

/// Puts the indicator in its Default-layer state at startup or after a
/// config reload, without touching the key lighting (lighting::apply has
/// just set that). At startup the side lamps may still be lit from Synapse;
/// after a reload that leaves them out of `mode`, any this driver lit go out.
pub fn reset_layer_indicator(ctrl: &crate::ControlChannel, indicator: &LayerIndicatorConfig) {
    if !crate::model::current().analog() {
        set_layer_indicator(ctrl, &indicator.color, false);
    } else if indicator.mode.lamp() {
        set_side_lamps(ctrl, lamp_color(indicator, 0), 0, None);
    } else {
        release_side_lamps(ctrl, "not in use");
    }
}

/// Turns off the Pro's side lamps if this driver lit them: when the driver
/// quits (no layer is in use without it), or when the layer indicator is
/// turned off. Lamps the driver never lit are left as they are.
pub fn release_side_lamps(ctrl: &crate::ControlChannel, why: &str) {
    if crate::model::current().analog() && LAMP_LIT.load(Ordering::Relaxed) {
        set_side_lamps(ctrl, Color { r: 0, g: 0, b: 0 }, 0, Some(why));
    }
}

// Whether the side lamps are lit by this driver.
static LAMP_LIT: AtomicBool = AtomicBool::new(false);

fn set_side_lamps(ctrl: &crate::ControlChannel, color: Color, layer: usize, why: Option<&str>) {
    let shown = match why {
        Some(why) => format!("off ({why})"),
        None => hex(&color),
    };
    send_layer_command(ctrl, &LAMP_STORE, "side lamp", &shown, layer, |store| side_lamp_args(store, &color).to_vec());
    LAMP_LIT.store(color != Color { r: 0, g: 0, b: 0 }, Ordering::Relaxed);
}

fn hex(c: &Color) -> String {
    format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// The side lamps' "color" for `layer`: full red/green/blue for each of the
/// orange/green/blue lamps chosen for it.
fn lamp_color(indicator: &LayerIndicatorConfig, layer: usize) -> Color {
    let lamps = indicator.layer_lamps[layer.min(2)];
    let on = |bit: u8| if lamps & bit != 0 { 0xFF } else { 0x00 };
    Color { r: on(LAMP_ORANGE), g: on(LAMP_GREEN), b: on(LAMP_BLUE) }
}

/// The Pro's side lamps, as bits of `layer_lamps`.
pub const LAMP_ORANGE: u8 = 1;
pub const LAMP_GREEN: u8 = 2;
pub const LAMP_BLUE: u8 = 4;
const LAMP_NAMES: [(u8, &str); 3] = [(LAMP_ORANGE, "orange"), (LAMP_GREEN, "green"), (LAMP_BLUE, "blue")];

/// The default lamps for Default, Layer1 and Layer2.
pub const DEFAULT_LAYER_LAMPS: [u8; 3] = [0, LAMP_ORANGE, LAMP_BLUE];

/// `["orange", "blue"]` -> bits. Err names the first unknown lamp.
pub fn lamps_from_names<S: AsRef<str>>(names: &[S]) -> Result<u8, String> {
    let mut bits = 0;
    for name in names {
        let name = name.as_ref();
        match LAMP_NAMES.iter().find(|(_, n)| *n == name) {
            Some((bit, _)) => bits |= bit,
            None => return Err(name.to_string()),
        }
    }
    Ok(bits)
}

pub fn lamps_to_names(bits: u8) -> Vec<String> {
    LAMP_NAMES.iter().filter(|(bit, _)| bits & bit != 0).map(|(_, n)| n.to_string()).collect()
}

/// What Synapse sends to light the side lamp, with `store` in front.
fn side_lamp_args(store: u8, c: &Color) -> [u8; 9] {
    [store, SIDE_LAMP_LED, 0x01, 0x00, 0x01, 0x01, c.r, c.g, c.b]
}

/// The key lighting that shows `layer` on the Tartarus Pro.
fn layer_effect(lighting: Option<&LightingConfig>, indicator: &LayerIndicatorConfig, layer: usize) -> Effect {
    match layer {
        0 => lighting.map_or(Effect::Spectrum, |l| l.effect),
        n => Effect::Static(indicator.layer_colors[n.min(2) - 1]),
    }
}

// Which store the device takes the layer indicator's commands with, for the
// side lamp and the key lighting: 0 = not known yet, 1 = NOSTORE,
// 2 = VARSTORE. NOSTORE spares the device's memory a write at every layer
// switch; VARSTORE is the fallback if the device refuses it.
static LAMP_STORE: AtomicU8 = AtomicU8::new(0);
static KEYS_STORE: AtomicU8 = AtomicU8::new(0);

fn send_layer_command(
    ctrl: &crate::ControlChannel,
    store_cell: &AtomicU8,
    what: &str,
    shown: &str,
    layer: usize,
    args: impl Fn(u8) -> Vec<u8>,
) {
    const NOSTORE: u8 = 0x00;
    let varstore = ARG_VARSTORE_BACKLIGHT[0];
    let stores: &[(u8, u8)] = match store_cell.load(Ordering::Relaxed) {
        1 => &[(NOSTORE, 1)],
        2 => &[(varstore, 2)],
        _ => &[(NOSTORE, 1), (varstore, 2)],
    };
    for (i, &(store, known)) in stores.iter().enumerate() {
        let cmd = crate::build_razer_cmd(LIGHTING_TXN, CLASS_MATRIX, CMD_SET_EFFECT, &args(store));
        if let Err(e) = ctrl.send_feature_report(&cmd) {
            eprintln!("WARNING: failed to send layer indicator {what} command: {e}");
            return;
        }
        match read_reply(ctrl, &cmd) {
            Ok(reply) if reply.status != STATUS_SUCCESS => {
                if i + 1 < stores.len() {
                    continue;
                }
                eprintln!("WARNING: the device did not accept the layer indicator {what}: {}", reply.describe());
                return;
            }
            Ok(reply) => println!("Layer indicator: {what} {shown} (layer {layer}) [device: {}]", reply.describe()),
            Err(e) => println!("Layer indicator: {what} {shown} (layer {layer}) [no reply read: {e}]"),
        }
        store_cell.store(known, Ordering::Relaxed);
        return;
    }
}

// The V2's side LEDs (command_class 0x03, "standard LED").
const LAYER_INDICATOR_TXN: u8 = 0x1f;
const CLASS_STANDARD_LED: u8 = 0x03;
const CMD_SET_LED_STATE: u8 = 0x00;
// NOSTORE (not VARSTORE): this toggles on every Hypershift press/release, so
// deliberately volatile — writing to the device's persistent storage that
// often would be pointless wear with no benefit (the LED only needs to
// reflect live state, never survive a power cycle on its own).
const ARG_NOSTORE: u8 = 0x00;

pub enum ProfileLedColor {
    Red,
    Green,
    Blue,
}

impl ProfileLedColor {
    fn led_id(&self) -> u8 {
        match self {
            ProfileLedColor::Red => 0x0C,
            ProfileLedColor::Green => 0x0D,
            ProfileLedColor::Blue => 0x0E,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            ProfileLedColor::Red => "red",
            ProfileLedColor::Green => "green",
            ProfileLedColor::Blue => "blue",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "red" => Some(ProfileLedColor::Red),
            "green" => Some(ProfileLedColor::Green),
            "blue" => Some(ProfileLedColor::Blue),
            _ => None,
        }
    }
}

pub struct LayerIndicatorConfig {
    /// The Tartarus V2's side LED.
    pub color: ProfileLedColor,
    /// The Tartarus Pro: where the layer shows.
    pub mode: IndicatorMode,
    /// The Tartarus Pro's key lighting while Layer1 / Layer2 is in use.
    pub layer_colors: [Color; 2],
    /// The Tartarus Pro's side lamps lit on Default / Layer1 / Layer2
    /// (LAMP_* bits).
    pub layer_lamps: [u8; 3],
}

/// Where the Tartarus Pro shows the layer: `mode` in [layer_indicator].
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum IndicatorMode {
    Lamp,
    Keys,
    Both,
}

impl IndicatorMode {
    pub fn name(self) -> &'static str {
        match self {
            IndicatorMode::Lamp => "lamp",
            IndicatorMode::Keys => "keys",
            IndicatorMode::Both => "both",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "lamp" => Some(IndicatorMode::Lamp),
            "keys" => Some(IndicatorMode::Keys),
            "both" => Some(IndicatorMode::Both),
            _ => None,
        }
    }

    fn lamp(self) -> bool {
        self != IndicatorMode::Keys
    }

    fn keys(self) -> bool {
        self != IndicatorMode::Lamp
    }
}

/// The default key lighting colors for Layer1 and Layer2 ("RRGGBB").
pub const DEFAULT_LAYER_COLORS: [&str; 2] = ["FF6000", "00A0FF"];

/// Sends a set-LED-state command for one profile indicator LED. Called from
/// the main analog loop on every Hypershift active/inactive transition (see
/// run_driver in main.rs), using the same already-open Interface 2 handle as
/// the startup unlock/effect commands. Failures are logged but non-fatal —
/// exactly like the main lighting effect, this has no bearing on analog
/// keys, D-pad, or Hypershift itself continuing to work correctly.
pub fn set_layer_indicator(ctrl: &crate::ControlChannel, color: &ProfileLedColor, on: bool) {
    let (txn, args) = layer_indicator_command(crate::model::current(), color, on);
    let cmd = crate::build_razer_cmd(txn, CLASS_STANDARD_LED, CMD_SET_LED_STATE, &args);
    send_control_command(ctrl, cmd, "layer indicator LED", || {
        format!(
            "Layer indicator: {} LED {}.",
            color.name(),
            if on { "on (a layer other than the default)" } else { "off (Default layer)" }
        )
    });
}

/// (transaction id, args) of the set-LED-state command. The Tartarus V2
/// (experimental) gets exactly what OpenRazer sends it — VARSTORE with
/// transaction 0xFF, as for the original Tartarus and the Orbweaver.
fn layer_indicator_command(model: crate::model::Model, color: &ProfileLedColor, on: bool) -> (u8, [u8; 3]) {
    if model.analog() {
        (LAYER_INDICATOR_TXN, [ARG_NOSTORE, color.led_id(), on as u8])
    } else {
        (0xFF, [ARG_VARSTORE_BACKLIGHT[0], color.led_id(), on as u8])
    }
}

/// Parses a 6-hex-digit "RRGGBB" string (case-insensitive, no leading '#').
pub fn parse_hex_color(s: &str) -> Option<Color> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color { r, g, b })
}

pub fn color_to_hex(c: &Color) -> String {
    format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_color_round_trips() {
        let c = parse_hex_color("Ff6A00").unwrap();
        assert_eq!((c.r, c.g, c.b), (0xff, 0x6a, 0x00));
        assert_eq!(color_to_hex(&c), "FF6A00");
    }

    #[test]
    fn hex_color_rejects_malformed_input() {
        assert!(parse_hex_color("FF6A0").is_none()); // too short
        assert!(parse_hex_color("FF6A00FF").is_none()); // too long
        assert!(parse_hex_color("GGGGGG").is_none()); // not hex
    }

    #[test]
    fn profile_led_color_name_round_trips() {
        for name in ["red", "green", "blue"] {
            let color = ProfileLedColor::from_name(name).unwrap();
            assert_eq!(color.name(), name);
        }
        assert!(ProfileLedColor::from_name("purple").is_none());
    }

    #[test]
    fn the_v2_gets_its_own_brightness_and_indicator_commands() {
        use crate::model::Model;
        assert_eq!(brightness_args(Model::Pro, 200), [0x01, 0x05, 200]);
        assert_eq!(brightness_args(Model::V2, 200), [0x01, 0x00, 200]);
        assert_eq!(layer_indicator_command(Model::Pro, &ProfileLedColor::Red, true), (0x1f, [0x00, 0x0C, 1]));
        assert_eq!(layer_indicator_command(Model::V2, &ProfileLedColor::Blue, false), (0xFF, [0x01, 0x0E, 0]));
    }

    #[test]
    fn each_layer_has_its_own_key_lighting() {
        let indicator = LayerIndicatorConfig {
            color: ProfileLedColor::Green,
            mode: IndicatorMode::Both,
            layer_colors: [Color { r: 1, g: 2, b: 3 }, Color { r: 4, g: 5, b: 6 }],
            layer_lamps: [0, LAMP_ORANGE, LAMP_GREEN | LAMP_BLUE],
        };
        assert_eq!(lamp_color(&indicator, 0), Color { r: 0, g: 0, b: 0 });
        let with_default = LayerIndicatorConfig { layer_lamps: [LAMP_GREEN, 0, 0], ..indicator };
        assert_eq!(lamp_color(&with_default, 0), Color { r: 0, g: 0xFF, b: 0 });
        let indicator = LayerIndicatorConfig { layer_lamps: [0, LAMP_ORANGE, LAMP_GREEN | LAMP_BLUE], ..with_default };
        assert_eq!(lamp_color(&indicator, 1), Color { r: 0xFF, g: 0, b: 0 });
        assert_eq!(lamp_color(&indicator, 2), Color { r: 0, g: 0xFF, b: 0xFF });
        assert_eq!(lamps_from_names(&["blue", "orange"]), Ok(LAMP_ORANGE | LAMP_BLUE));
        assert_eq!(lamps_from_names::<&str>(&[]), Ok(0));
        assert_eq!(lamps_from_names(&["red"]), Err("red".to_string()));
        assert_eq!(lamps_to_names(LAMP_GREEN | LAMP_BLUE), vec!["green", "blue"]);
        // Exactly what Synapse sent for green (VARSTORE), recorded 2026-12-25.
        assert_eq!(
            side_lamp_args(0x01, &Color { r: 0, g: 0xFF, b: 0 }),
            [0x01, 0x0B, 0x01, 0x00, 0x01, 0x01, 0x00, 0xFF, 0x00]
        );
        for m in [IndicatorMode::Lamp, IndicatorMode::Keys, IndicatorMode::Both] {
            assert_eq!(IndicatorMode::from_name(m.name()), Some(m));
        }
        assert!(IndicatorMode::Lamp.lamp() && !IndicatorMode::Lamp.keys());
        assert!(!IndicatorMode::Keys.lamp() && IndicatorMode::Keys.keys());
        let lighting = LightingConfig { effect: Effect::Wave(WaveDirection::Left), brightness: None };
        assert_eq!(layer_effect(Some(&lighting), &indicator, 0), Effect::Wave(WaveDirection::Left));
        assert_eq!(layer_effect(None, &indicator, 0), Effect::Spectrum);
        assert_eq!(layer_effect(None, &indicator, 1), Effect::Static(Color { r: 1, g: 2, b: 3 }));
        assert_eq!(layer_effect(None, &indicator, 2), Effect::Static(Color { r: 4, g: 5, b: 6 }));
        assert_eq!(effect_args_stored(0x00, &Effect::Spectrum), vec![0x00, 0x05, 0x03, 0x00, 0x00, 0x00]);
        for c in DEFAULT_LAYER_COLORS {
            assert!(parse_hex_color(c).is_some());
        }
    }

    #[test]
    fn a_reply_is_read_and_described() {
        let cmd = crate::build_razer_cmd(0x1f, CLASS_STANDARD_LED, 0x80, &[0x01, 0x0E, 0x00]);
        let mut buf = cmd;
        buf[1] = 0x05;
        buf[11] = 0x01;
        let reply = parse_reply(&buf, &cmd);
        assert_eq!(reply.status, 0x05);
        assert!(reply.matches);
        assert_eq!(reply.describe(), "not supported (0x05), args 01 0e 01");
        buf[8] = 0x00;
        assert!(parse_reply(&buf, &cmd).describe().contains("answers another command"));
    }

    #[test]
    fn effect_args_match_researched_data_sizes() {
        // data_size in the wire format is just args.len() (build_razer_cmd
        // sets it from the slice length), so this doubles as a check that
        // each effect produces the byte count the research doc recorded.
        assert_eq!(effect_args(&Effect::Off).len(), 6);
        assert_eq!(effect_args(&Effect::Static(Color { r: 1, g: 2, b: 3 })).len(), 9);
        assert_eq!(effect_args(&Effect::Breathing(Color { r: 1, g: 2, b: 3 })).len(), 9);
        assert_eq!(effect_args(&Effect::Spectrum).len(), 6);
        assert_eq!(effect_args(&Effect::Wave(WaveDirection::Left)).len(), 6);
        assert_eq!(
            effect_args(&Effect::Reactive { speed: 2, color: Color { r: 1, g: 2, b: 3 } }).len(),
            9
        );
    }
}
