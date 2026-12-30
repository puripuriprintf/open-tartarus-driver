// Interactive-save path: the `configui` web page's GET/POST /api/config
// shape. Unlike load.rs's fail-open-per-field semantics, every field here is
// required and the first invalid name aborts the whole save with a specific
// error message — see the module doc comment in config/mod.rs.

use super::{build_effect, DriverConfig};
use crate::lighting::{
    lamps_from_names, lamps_to_names, parse_hex_color, Effect, IndicatorMode, LightingConfig,
    WaveDirection, DEFAULT_LAYER_COLORS, DEFAULT_LAYER_LAMPS,
};
use crate::vkname::{binding_from_name, binding_to_name};
use crate::{NUM_KEYS, PRO_KEYS};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct ConfigPayload {
    // key01.. in order: NUM_KEYS (27) entries, or as few as PRO_KEYS (20)
    // from pages and presets made before the Tartarus V2 Pro (the keys left
    // out then get their built-in defaults).
    pub keys_default: Vec<String>,
    pub keys_layer1: Vec<String>,
    pub keys_layer2: Vec<String>,
    pub hypershift_key: String, // what the Hyper button sends (any key or combination, incl. LAYER*)
    pub dpad_left: String,
    pub dpad_up: String,
    pub dpad_right: String,
    pub dpad_down: String,
    pub wheel_up: String,
    pub wheel_down: String,
    pub middle_click: String,
    // The Tartarus V2 Pro's middle and bottom thumb buttons and the stick
    // press (its stick is the D-pad above, its top thumb button Hyper).
    // Absent from older pages and presets: nothing assigned.
    #[serde(default = "none_name")]
    pub thumb_middle: String,
    #[serde(default = "none_name")]
    pub thumb_bottom: String,
    #[serde(default = "none_name")]
    pub stick_press: String,
    pub t_on: u8,
    pub t_off: u8,
    // Per-key overrides, key01.. in order, as many entries as the keys
    // above. Both None = "use the global t_on/t_off for this key"; both
    // Some = an override; exactly one Some is rejected by validate() as an
    // incomplete pair.
    pub per_key_t_on: Vec<Option<u8>>,
    pub per_key_t_off: Vec<Option<u8>>,
    pub lighting_effect: String, // "none" | "off" | "static" | "breathing" | "spectrum" | "wave" | "reactive"
    pub lighting_color: String,  // "RRGGBB" hex, relevant for static/breathing/reactive
    pub lighting_brightness: u8,
    pub lighting_wave_direction: String, // "left" | "right", relevant for wave
    pub lighting_reactive_speed: u8,     // 1-4, relevant for reactive
    pub layer_indicator_enabled: bool,
    // The Tartarus Pro: where the layer shows ("lamp" | "keys" | "both"), and
    // the colors for Layer1 / Layer2, "RRGGBB". Absent from older pages:
    // the defaults.
    #[serde(default = "default_indicator_mode")]
    pub layer_indicator_mode: String,
    #[serde(default = "default_layer1_color")]
    pub layer_indicator_layer1_color: String,
    #[serde(default = "default_layer2_color")]
    pub layer_indicator_layer2_color: String,
    // The Tartarus Pro's side lamps lit on Default / Layer1 / Layer2
    // ("orange" | "green" | "blue", any number).
    #[serde(default)]
    pub layer_indicator_default_lamps: Vec<String>,
    #[serde(default = "default_layer1_lamps")]
    pub layer_indicator_layer1_lamps: Vec<String>,
    #[serde(default = "default_layer2_lamps")]
    pub layer_indicator_layer2_lamps: Vec<String>,
    pub language: String,              // "en" | "ja" — configui's own display language
}

// Decomposes an Option<LightingConfig> into the flat string/number fields
// ConfigPayload needs. Fields irrelevant to the current effect (e.g. color
// when the effect is "spectrum") are filled with harmless placeholders
// purely so the web page has *something* to prefill those inputs with.
fn lighting_to_payload_fields(lighting: &Option<LightingConfig>) -> (String, String, u8, String, u8) {
    const PLACEHOLDER_COLOR: &str = "FFFFFF";
    const PLACEHOLDER_DIRECTION: &str = "left";
    const PLACEHOLDER_SPEED: u8 = 2;
    let brightness = lighting.as_ref().and_then(|l| l.brightness).unwrap_or(255);
    let Some(l) = lighting else {
        return ("none".to_string(), PLACEHOLDER_COLOR.to_string(), brightness, PLACEHOLDER_DIRECTION.to_string(), PLACEHOLDER_SPEED);
    };
    match &l.effect {
        Effect::Off => ("off".to_string(), PLACEHOLDER_COLOR.to_string(), brightness, PLACEHOLDER_DIRECTION.to_string(), PLACEHOLDER_SPEED),
        Effect::Static(c) => ("static".to_string(), crate::lighting::color_to_hex(c), brightness, PLACEHOLDER_DIRECTION.to_string(), PLACEHOLDER_SPEED),
        Effect::Breathing(c) => ("breathing".to_string(), crate::lighting::color_to_hex(c), brightness, PLACEHOLDER_DIRECTION.to_string(), PLACEHOLDER_SPEED),
        Effect::Spectrum => ("spectrum".to_string(), PLACEHOLDER_COLOR.to_string(), brightness, PLACEHOLDER_DIRECTION.to_string(), PLACEHOLDER_SPEED),
        Effect::Wave(dir) => {
            let dir_str = match dir { WaveDirection::Left => "left", WaveDirection::Right => "right" };
            ("wave".to_string(), PLACEHOLDER_COLOR.to_string(), brightness, dir_str.to_string(), PLACEHOLDER_SPEED)
        }
        Effect::Reactive { speed, color } => ("reactive".to_string(), crate::lighting::color_to_hex(color), brightness, PLACEHOLDER_DIRECTION.to_string(), *speed),
    }
}

impl ConfigPayload {
    pub fn from_driver_config(cfg: &DriverConfig) -> Self {
        let (lighting_effect, lighting_color, lighting_brightness, lighting_wave_direction, lighting_reactive_speed) =
            lighting_to_payload_fields(&cfg.lighting);
        ConfigPayload {
            keys_default: cfg.analog.layers[0].iter().map(|b| binding_to_name(*b)).collect(),
            keys_layer1: cfg.analog.layers[1].iter().map(|b| binding_to_name(*b)).collect(),
            keys_layer2: cfg.analog.layers[2].iter().map(|b| binding_to_name(*b)).collect(),
            hypershift_key: binding_to_name(cfg.hypershift.key),
            dpad_left: binding_to_name(cfg.dpad.left),
            dpad_up: binding_to_name(cfg.dpad.up),
            dpad_right: binding_to_name(cfg.dpad.right),
            dpad_down: binding_to_name(cfg.dpad.down),
            wheel_up: binding_to_name(cfg.dpad.wheel_up),
            wheel_down: binding_to_name(cfg.dpad.wheel_down),
            middle_click: binding_to_name(cfg.dpad.middle_click),
            thumb_middle: binding_to_name(cfg.dpad.thumb_middle),
            thumb_bottom: binding_to_name(cfg.dpad.thumb_bottom),
            stick_press: binding_to_name(cfg.dpad.stick_press),
            t_on: cfg.actuation.t_on,
            t_off: cfg.actuation.t_off,
            per_key_t_on: cfg.actuation.per_key.iter().map(|p| p.map(|(on, _)| on)).collect(),
            per_key_t_off: cfg.actuation.per_key.iter().map(|p| p.map(|(_, off)| off)).collect(),
            lighting_effect,
            lighting_color,
            lighting_brightness,
            lighting_wave_direction,
            lighting_reactive_speed,
            layer_indicator_enabled: cfg.layer_indicator.is_some(),
            layer_indicator_mode: cfg
                .layer_indicator
                .as_ref()
                .map_or(IndicatorMode::Lamp, |l| l.mode)
                .name()
                .to_string(),
            layer_indicator_layer1_color: layer_color_hex(cfg, 0),
            layer_indicator_layer2_color: layer_color_hex(cfg, 1),
            layer_indicator_default_lamps: layer_lamp_names(cfg, 0),
            layer_indicator_layer1_lamps: layer_lamp_names(cfg, 1),
            layer_indicator_layer2_lamps: layer_lamp_names(cfg, 2),
            language: cfg.configui.language.clone(),
        }
    }

    /// Validates every name, failing loud on the FIRST bad one (unlike
    /// load()'s fail-open-per-field: this backs an interactive save the user
    /// is watching in the browser, so surfacing the mistake immediately
    /// beats silently keeping an old value). Pure — no disk I/O — so it's
    /// safe to call from tests.
    pub fn validate(&self) -> Result<(), String> {
        let counts = PRO_KEYS..=NUM_KEYS;
        for (name, keys) in
            [("keys_default", &self.keys_default), ("keys_layer1", &self.keys_layer1), ("keys_layer2", &self.keys_layer2)]
        {
            if !counts.contains(&keys.len()) {
                return Err(format!("{name} には{PRO_KEYS}〜{NUM_KEYS}件必要です"));
            }
        }

        // Analog keys may also be a modifier combination ("LCTRL+C").
        for (section, keys) in [
            ("default", &self.keys_default),
            ("layer1", &self.keys_layer1),
            ("layer2", &self.keys_layer2),
        ] {
            for (i, name) in keys.iter().enumerate() {
                if binding_from_name(name).is_none() {
                    return Err(format!(
                        "keys.{section}.key{:02}: \"{name}\" は認識できないキー名・組み合わせです",
                        i + 1
                    ));
                }
            }
        }
        // Hyper, the D-pad and the wheel, like the analog keys, may be a
        // combination ("LCTRL+UP").
        for (label, name) in [
            ("hypershift.key", &self.hypershift_key),
            ("dpad.left", &self.dpad_left),
            ("dpad.up", &self.dpad_up),
            ("dpad.right", &self.dpad_right),
            ("dpad.down", &self.dpad_down),
            ("wheel.up", &self.wheel_up),
            ("wheel.down", &self.wheel_down),
            ("middle_click.key", &self.middle_click),
            ("thumb.middle", &self.thumb_middle),
            ("thumb.bottom", &self.thumb_bottom),
            ("thumb.stick_press", &self.stick_press),
        ] {
            if binding_from_name(name).is_none() {
                return Err(format!("{label}: \"{name}\" は認識できないキー名・組み合わせです"));
            }
        }
        if self.t_off >= self.t_on {
            return Err(format!(
                "感度: 「離したと判定する深さ」({}) は「押したと判定する深さ」({}) より小さくしてください",
                self.t_off, self.t_on
            ));
        }
        let per_key = self.per_key_t_on.len();
        if !counts.contains(&per_key) || self.per_key_t_off.len() != per_key {
            return Err(format!("per_key_t_on/per_key_t_off には同じ数({PRO_KEYS}〜{NUM_KEYS}件)が必要です"));
        }
        for i in 0..per_key {
            let label = format!("key{:02} の感度", i + 1);
            match (self.per_key_t_on[i], self.per_key_t_off[i]) {
                (None, None) => {}
                (Some(on), Some(off)) if off < on => {}
                (Some(on), Some(off)) => {
                    return Err(format!("{label}: 「離したと判定する深さ」({off}) は「押したと判定する深さ」({on}) より小さくしてください"));
                }
                _ => return Err(format!("{label}: 「押したと判定する深さ」と「離したと判定する深さ」は、両方入れるか両方とも空にしてください")),
            }
        }
        if self.lighting_effect != "none" {
            build_effect(
                &self.lighting_effect,
                &self.lighting_color,
                &self.lighting_wave_direction,
                self.lighting_reactive_speed,
            )
            .map_err(|e| format!("lighting: {e}"))?;
        }
        if self.layer_indicator_enabled && IndicatorMode::from_name(&self.layer_indicator_mode).is_none() {
            return Err(format!(
                "layer_indicator.mode: \"{}\" は認識できません(lamp/keys/bothのいずれか)",
                self.layer_indicator_mode
            ));
        }
        if self.layer_indicator_enabled {
            for (n, c) in [(1, &self.layer_indicator_layer1_color), (2, &self.layer_indicator_layer2_color)] {
                if parse_hex_color(c).is_none() {
                    return Err(format!("layer_indicator.layer{n}_color: \"{c}\" は RRGGBB形式の16進数カラーコードではありません"));
                }
            }
        }
        if self.layer_indicator_enabled {
            for (n, lamps) in [
                ("default", &self.layer_indicator_default_lamps),
                ("layer1", &self.layer_indicator_layer1_lamps),
                ("layer2", &self.layer_indicator_layer2_lamps),
            ] {
                if let Err(bad) = lamps_from_names(lamps) {
                    return Err(format!(
                        "layer_indicator.{n}_lamps: \"{bad}\" は認識できないランプです(orange/green/blueのいずれか)"
                    ));
                }
            }
        }
        if self.language != "en" && self.language != "ja" {
            return Err(format!(
                "configui.language: \"{}\" は \"en\" または \"ja\" である必要があります",
                self.language
            ));
        }
        Ok(())
    }

    /// validate()s, then overwrites config.toml wholesale on success.
    pub fn validate_and_save(&self) -> Result<(), String> {
        self.validate()?;
        // [configui] ui is set by hand in config.toml only (the pages never
        // send it, and presets must not switch it): keep what's there.
        let ui = super::load::try_reload().map_or_else(|| "new".to_string(), |c| c.configui.ui);
        std::fs::write(crate::config_path(), self.to_toml_with_ui(&ui))
            .map_err(|e| format!("config.tomlへの書き込みに失敗しました: {e}"))
    }

    #[cfg(test)]
    fn to_toml_string(&self) -> String {
        self.to_toml_with_ui("new")
    }

    fn to_toml_with_ui(&self, ui: &str) -> String {
        use std::fmt::Write as _;
        // Key names may be the symbols " and \ (v1.1.0), so they're written
        // as escaped TOML strings.
        let q = |name: &str| format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""));
        let mut s = String::from("# tartarus_driver key remap config — generated by `configui`\n\n[keys.default]\n");
        for (i, name) in self.keys_default.iter().enumerate() {
            writeln!(s, "key{:02} = {}", i + 1, q(name)).unwrap();
        }
        s.push_str("\n[keys.layer1]\n");
        for (i, name) in self.keys_layer1.iter().enumerate() {
            writeln!(s, "key{:02} = {}", i + 1, q(name)).unwrap();
        }
        s.push_str("\n[keys.layer2]\n");
        for (i, name) in self.keys_layer2.iter().enumerate() {
            writeln!(s, "key{:02} = {}", i + 1, q(name)).unwrap();
        }
        write!(s, "\n[hypershift]\nkey = {}\n", q(&self.hypershift_key)).unwrap();
        write!(
            s,
            "\n[dpad]\nleft = {}\nup = {}\nright = {}\ndown = {}\n",
            q(&self.dpad_left),
            q(&self.dpad_up),
            q(&self.dpad_right),
            q(&self.dpad_down)
        )
        .unwrap();
        write!(s, "\n[wheel]\nup = {}\ndown = {}\n", q(&self.wheel_up), q(&self.wheel_down)).unwrap();
        write!(s, "\n[middle_click]\nkey = {}\n", q(&self.middle_click)).unwrap();
        write!(
            s,
            "\n[thumb]\nmiddle = {}\nbottom = {}\nstick_press = {}\n",
            q(&self.thumb_middle),
            q(&self.thumb_bottom),
            q(&self.stick_press)
        )
        .unwrap();
        write!(s, "\n[actuation]\nt_on = {}\nt_off = {}\n", self.t_on, self.t_off).unwrap();
        let overrides: Vec<(usize, u8, u8)> = (0..self.per_key_t_on.len().min(self.per_key_t_off.len()))
            .filter_map(|i| match (self.per_key_t_on[i], self.per_key_t_off[i]) {
                (Some(on), Some(off)) => Some((i, on, off)),
                _ => None,
            })
            .collect();
        if !overrides.is_empty() {
            s.push_str("\n[actuation.per_key]\n");
            for (i, on, off) in overrides {
                writeln!(s, "key{:02} = {{ t_on = {on}, t_off = {off} }}", i + 1).unwrap();
            }
        }
        write!(
            s,
            "\n[lighting]\neffect = \"{}\"\ncolor = \"{}\"\nbrightness = {}\nwave_direction = \"{}\"\nreactive_speed = {}\n",
            self.lighting_effect, self.lighting_color, self.lighting_brightness, self.lighting_wave_direction, self.lighting_reactive_speed
        )
        .unwrap();
        write!(
            s,
            "\n[layer_indicator]\nenabled = {}\nmode = \"{}\"\nlayer1_color = \"{}\"\nlayer2_color = \"{}\"\ndefault_lamps = {}\nlayer1_lamps = {}\nlayer2_lamps = {}\n",
            self.layer_indicator_enabled,
            self.layer_indicator_mode,
            self.layer_indicator_layer1_color,
            self.layer_indicator_layer2_color,
            toml_list(&self.layer_indicator_default_lamps),
            toml_list(&self.layer_indicator_layer1_lamps),
            toml_list(&self.layer_indicator_layer2_lamps)
        )
        .unwrap();
        write!(s, "\n[configui]\nlanguage = \"{}\"\nui = \"{ui}\"\n", self.language).unwrap();
        s
    }
}

fn none_name() -> String {
    "NONE".to_string()
}

fn default_indicator_mode() -> String {
    IndicatorMode::Lamp.name().to_string()
}

fn default_layer1_color() -> String {
    DEFAULT_LAYER_COLORS[0].to_string()
}

fn default_layer2_color() -> String {
    DEFAULT_LAYER_COLORS[1].to_string()
}

fn default_layer1_lamps() -> Vec<String> {
    lamps_to_names(DEFAULT_LAYER_LAMPS[1])
}

fn default_layer2_lamps() -> Vec<String> {
    lamps_to_names(DEFAULT_LAYER_LAMPS[2])
}

fn layer_lamp_names(cfg: &DriverConfig, i: usize) -> Vec<String> {
    lamps_to_names(cfg.layer_indicator.as_ref().map_or(DEFAULT_LAYER_LAMPS[i], |l| l.layer_lamps[i]))
}

// ["orange", "blue"] as a TOML array (names are validated, plain words).
fn toml_list(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    format!("[{}]", quoted.join(", "))
}

fn layer_color_hex(cfg: &DriverConfig, i: usize) -> String {
    match &cfg.layer_indicator {
        Some(l) => {
            let c = l.layer_colors[i];
            format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b)
        }
        None => DEFAULT_LAYER_COLORS[i].to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypershift_defaults_and_payload_round_trip() {
        let cfg = DriverConfig::defaults();
        assert_eq!(cfg.hypershift.key, crate::vkname::KeyBinding::plain(crate::vkname::VK_LAYER1_HOLD));
        let payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.hypershift_key, "LAYER1_HOLD");
        assert!(payload.validate().is_ok());
        assert!(payload.to_toml_string().contains("[hypershift]\nkey = \"LAYER1_HOLD\"\n"));
    }

    #[test]
    fn payload_validates_the_hypershift_key() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.hypershift_key = "NOT_A_KEY".to_string();
        assert!(payload.validate().unwrap_err().contains("hypershift.key"));
        for ok in ["LALT", "LAYER_NEXT", "MOUSE_BACK", "VOLUME_UP", "NONE"] {
            payload.hypershift_key = ok.to_string();
            assert!(payload.validate().is_ok(), "{ok}");
        }
        // v1.1.0: a combination too, but never modifiers on a layer switch.
        payload.hypershift_key = "LCTRL+C".to_string();
        assert!(payload.validate().is_ok());
        payload.hypershift_key = "LCTRL+LAYER1_HOLD".to_string();
        assert!(payload.validate().unwrap_err().contains("hypershift.key"));
    }

    #[test]
    fn layer_keys_are_accepted_everywhere_but_without_modifiers() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.keys_default[0] = "LAYER2_HOLD".to_string();
        payload.dpad_up = "LAYER1_TOGGLE".to_string();
        payload.wheel_down = "LAYER_NEXT".to_string();
        assert!(payload.validate().is_ok());
        payload.keys_default[0] = "LSHIFT+LAYER2_HOLD".to_string();
        assert!(payload.validate().unwrap_err().contains("keys.default.key01"));
    }

    #[test]
    fn keys_layer2_round_trips_and_is_validated() {
        let cfg = DriverConfig::defaults();
        assert_eq!(cfg.analog.layers[2], crate::LAYER2_TEST_KEYMAP.map(crate::vkname::KeyBinding::plain));
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.keys_layer2.len(), NUM_KEYS);

        payload.keys_layer2[0] = "NOT_A_KEY".to_string();
        let err = payload.validate().unwrap_err();
        assert!(err.contains("keys.layer2.key01"));

        payload.keys_layer2 = payload.keys_layer2.iter().map(|_| "Z".to_string()).collect();
        let toml_text = payload.to_toml_string();
        assert!(toml_text.contains("[keys.layer2]"));
        assert!(toml_text.contains("key01 = \"Z\""));
    }

    #[test]
    fn analog_keys_accept_modifier_combinations() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.keys_default[4] = "LCTRL+C".to_string();
        assert!(payload.validate().is_ok());
        assert!(payload.to_toml_string().contains("key05 = \"LCTRL+C\""));

        payload.keys_layer1[2] = "LCTRL+".to_string();
        let err = payload.validate().unwrap_err();
        assert!(err.contains("keys.layer1.key03"));
    }

    #[test]
    fn dpad_and_hyper_accept_modifier_combinations() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.dpad_left = "LCTRL+C".to_string();
        payload.dpad_up = "LSHIFT+LALT+UP".to_string();
        payload.hypershift_key = "LCTRL+F13".to_string();
        assert!(payload.validate().is_ok());
        let toml_text = payload.to_toml_string();
        assert!(toml_text.contains("left = \"LCTRL+C\""));
        assert!(toml_text.contains("up = \"LSHIFT+LALT+UP\""));
        assert!(toml_text.contains("[hypershift]\nkey = \"LCTRL+F13\"\n"));

        payload.dpad_down = "LCTRL+".to_string();
        assert!(payload.validate().unwrap_err().contains("dpad.down"));
        payload.dpad_down = "DOWN".to_string();
        payload.hypershift_key = "LCTRL+LCTRL+F13".to_string();
        assert!(payload.validate().unwrap_err().contains("hypershift.key"));
    }

    #[test]
    fn wheel_accepts_modifier_combinations() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.wheel_up = "LCTRL+UP".to_string();
        payload.wheel_down = "LCTRL+DOWN".to_string();
        payload.middle_click = "LSHIFT+LALT+MOUSE_MIDDLE".to_string();
        assert!(payload.validate().is_ok());
        let toml_text = payload.to_toml_string();
        assert!(toml_text.contains("up = \"LCTRL+UP\""));
        assert!(toml_text.contains("key = \"LSHIFT+LALT+MOUSE_MIDDLE\""));

        payload.wheel_down = "LCTRL+".to_string();
        assert!(payload.validate().unwrap_err().contains("wheel.down"));
    }

    #[test]
    fn payload_round_trips_through_defaults() {
        let cfg = DriverConfig::defaults();
        let payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.keys_default.len(), NUM_KEYS);
        assert_eq!(payload.keys_default[0], "1"); // TEST_KEYMAP key01 -> '1'
        assert_eq!(payload.dpad_left, "K");
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn payloads_with_20_or_27_keys_and_the_thumb_buttons() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.per_key_t_on.len(), NUM_KEYS);
        payload.keys_default[26] = "LCTRL+Z".to_string();
        payload.thumb_middle = "F13".to_string();
        payload.stick_press = "LSHIFT+SPACE".to_string();
        assert!(payload.validate().is_ok());
        let toml_text = payload.to_toml_string();
        assert!(toml_text.contains("key27 = \"LCTRL+Z\"\n"));
        assert!(toml_text.contains("[thumb]\nmiddle = \"F13\"\nbottom = \"NONE\"\nstick_press = \"LSHIFT+SPACE\"\n"));

        // From a page or a preset made before the V2 Pro: 20 keys, no thumb
        // buttons.
        let mut json = serde_json::to_value(&payload).unwrap();
        for f in ["keys_default", "keys_layer1", "keys_layer2", "per_key_t_on", "per_key_t_off"] {
            json[f].as_array_mut().unwrap().truncate(PRO_KEYS);
        }
        for f in ["thumb_middle", "thumb_bottom", "stick_press"] {
            json.as_object_mut().unwrap().remove(f);
        }
        let old: ConfigPayload = serde_json::from_value(json).unwrap();
        assert_eq!(old.thumb_middle, "NONE");
        assert!(old.validate().is_ok());
        assert!(!old.to_toml_string().contains("key21"));

        let mut bad = ConfigPayload::from_driver_config(&cfg);
        bad.keys_layer1.truncate(19);
        assert!(bad.validate().unwrap_err().contains("keys_layer1"));
        let mut bad = ConfigPayload::from_driver_config(&cfg);
        bad.per_key_t_off.truncate(20);
        assert!(bad.validate().unwrap_err().contains("per_key"));
        let mut bad = ConfigPayload::from_driver_config(&cfg);
        bad.thumb_bottom = "NOPE".to_string();
        assert!(bad.validate().unwrap_err().contains("thumb.bottom"));
    }

    #[test]
    fn invalid_name_is_rejected_with_a_specific_message() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.dpad_left = "NOT_A_KEY".to_string();
        let err = payload.validate().unwrap_err();
        assert!(err.contains("dpad.left"));
    }

    #[test]
    fn actuation_defaults_and_payload_round_trip() {
        let cfg = DriverConfig::defaults();
        assert_eq!(cfg.actuation.t_on, crate::T_ON);
        assert_eq!(cfg.actuation.t_off, crate::T_OFF);
        let payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.t_on, crate::T_ON);
        assert_eq!(payload.t_off, crate::T_OFF);
    }

    #[test]
    fn t_off_must_be_less_than_t_on() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.t_on = 50;
        payload.t_off = 50;
        let err = payload.validate().unwrap_err();
        assert!(err.contains("感度"));
        assert!(!err.contains("t_on") && !err.contains("t_off"));

        payload.t_off = 49;
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn payload_per_key_pair_must_be_complete_or_absent() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.per_key_t_on[4] = Some(60);
        // t_off left None: an incomplete pair.
        let err = payload.validate().unwrap_err();
        assert!(err.contains("key05"));

        payload.per_key_t_off[4] = Some(30);
        assert!(payload.validate().is_ok());

        payload.per_key_t_off[4] = Some(90); // now off > on
        assert!(payload.validate().is_err());
    }

    #[test]
    fn symbols_are_written_as_valid_toml() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.keys_default[0] = "\"".into();
        payload.keys_default[1] = "\\".into();
        payload.keys_default[2] = "LCTRL+@".into();
        payload.keys_default[3] = "LSHIFT+PLUS".into();
        payload.dpad_up = "{".into();
        assert!(payload.validate().is_ok());
        let parsed: toml::Value = toml::from_str(&payload.to_toml_string()).expect("valid TOML");
        let keys = &parsed["keys"]["default"];
        assert_eq!(keys["key01"].as_str(), Some("\""));
        assert_eq!(keys["key02"].as_str(), Some("\\"));
        assert_eq!(keys["key03"].as_str(), Some("LCTRL+@"));
        assert_eq!(keys["key04"].as_str(), Some("LSHIFT+PLUS"));
        assert_eq!(parsed["dpad"]["up"].as_str(), Some("{"));
    }

    #[test]
    fn to_toml_string_only_writes_overridden_keys() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.per_key_t_on[4] = Some(60);
        payload.per_key_t_off[4] = Some(30);
        let toml_text = payload.to_toml_string();
        assert!(toml_text.contains("[actuation.per_key]"));
        assert!(toml_text.contains("key05 = { t_on = 60, t_off = 30 }"));
        assert!(!toml_text.contains("key01 = { t_on"));
    }

    #[test]
    fn lighting_defaults_to_none_and_round_trips_as_the_none_sentinel() {
        let cfg = DriverConfig::defaults();
        assert!(cfg.lighting.is_none());
        let payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.lighting_effect, "none");
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn lighting_static_requires_a_valid_color() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.lighting_effect = "static".to_string();
        payload.lighting_color = "NOTHEX".to_string();
        let err = payload.validate().unwrap_err();
        assert!(err.contains("lighting"));

        payload.lighting_color = "FF6A00".to_string();
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn lighting_reactive_speed_must_be_in_range() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.lighting_effect = "reactive".to_string();
        payload.lighting_color = "00FF00".to_string();
        payload.lighting_reactive_speed = 9;
        assert!(payload.validate().is_err());
        payload.lighting_reactive_speed = 4;
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn layer_indicator_defaults_to_disabled_and_round_trips() {
        let cfg = DriverConfig::defaults();
        assert!(cfg.layer_indicator.is_none());
        let payload = ConfigPayload::from_driver_config(&cfg);
        assert!(!payload.layer_indicator_enabled);
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn payload_checks_the_layer_indicator_only_when_enabled() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.layer_indicator_enabled = true;
        assert!(payload.validate().is_ok());
        assert!(!payload.to_toml_string().contains("\ncolor = \"green\""));

        payload.layer_indicator_layer2_color = "12345".to_string();
        assert!(payload.validate().is_err());
        payload.layer_indicator_layer2_color = "123456".to_string();
        assert!(payload.validate().is_ok());
        assert!(payload.to_toml_string().contains("layer2_color = \"123456\""));
        assert_eq!(payload.layer_indicator_mode, "lamp");
        payload.layer_indicator_mode = "side".to_string();
        assert!(payload.validate().is_err());
        payload.layer_indicator_mode = "both".to_string();
        assert!(payload.validate().is_ok());
        assert!(payload.to_toml_string().contains("mode = \"both\""));
        assert_eq!(payload.layer_indicator_layer1_lamps, vec!["orange"]);
        payload.layer_indicator_layer2_lamps = vec!["green".to_string(), "blue".to_string()];
        assert!(payload.to_toml_string().contains("layer2_lamps = [\"green\", \"blue\"]"));
        payload.layer_indicator_layer1_lamps = vec![];
        assert!(payload.validate().is_ok());
        assert!(payload.to_toml_string().contains("layer1_lamps = []"));
        payload.layer_indicator_layer1_lamps = vec!["red".to_string()];
        assert!(payload.validate().is_err());
        payload.layer_indicator_layer1_lamps = vec![];
        assert!(payload.layer_indicator_default_lamps.is_empty());
        payload.layer_indicator_default_lamps = vec!["green".to_string()];
        assert!(payload.validate().is_ok());
        assert!(payload.to_toml_string().contains("default_lamps = [\"green\"]"));
    }

    #[test]
    fn configui_language_defaults_to_english_and_round_trips() {
        let cfg = DriverConfig::defaults();
        assert_eq!(cfg.configui.language, "en");
        let payload = ConfigPayload::from_driver_config(&cfg);
        assert_eq!(payload.language, "en");
        assert!(payload.validate().is_ok());
    }

    #[test]
    fn payload_rejects_unrecognized_language() {
        let cfg = DriverConfig::defaults();
        let mut payload = ConfigPayload::from_driver_config(&cfg);
        payload.language = "fr".to_string();
        assert!(payload.validate().is_err());

        payload.language = "ja".to_string();
        assert!(payload.validate().is_ok());
    }
}
