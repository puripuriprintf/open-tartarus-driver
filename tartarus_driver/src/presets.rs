// v1.1.0: named presets for configui (idea and layout from miko2756's fork,
// commit 6826af6).
//
// Each preset is a whole ConfigPayload saved as presets/<name>.json next to
// config.toml. config.toml stays the one file the driver runs on: applying a
// preset validates it and writes it to config.toml, and the driver reloads
// it within about a second. presets/active.txt remembers which preset that
// was, for the page's pulldown.
//
// The page's display language is not part of a preset: applying one keeps
// the language config.toml already has.

use crate::config::{ConfigPayload, DriverConfig};
use serde::Serialize;
use std::path::{Path, PathBuf};

const ACTIVE_FILE: &str = "active.txt";
const MAX_NAME_CHARS: usize = 60;
// The name of the preset made from config.toml the first time.
const FIRST_PRESET: &str = "default";

#[derive(Serialize, Debug, PartialEq)]
pub struct PresetList {
    pub active: Option<String>,
    pub presets: Vec<String>,
}

fn dir() -> PathBuf {
    crate::app_root().join("presets")
}

/// Trims the name and rejects anything that can't be a Windows file name.
pub fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim().trim_end_matches(['.', ' ']).trim();
    if n.is_empty() {
        return Err("プリセットの名前を入力してください".into());
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return Err(format!("プリセットの名前は{MAX_NAME_CHARS}文字までです"));
    }
    if n.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c)) {
        return Err("プリセットの名前に \\ / : * ? \" < > | は使えません".into());
    }
    let upper = n.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("").trim();
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    let numbered = (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && stem.as_bytes()[3].is_ascii_digit();
    if reserved.contains(&stem) || numbered {
        return Err("その名前は Windows が使うため付けられません。別の名前にしてください".into());
    }
    Ok(n.to_string())
}

fn path_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    Ok(dir.join(format!("{}.json", clean_name(name)?)))
}

fn read_active(dir: &Path) -> Option<String> {
    let s = std::fs::read_to_string(dir.join(ACTIVE_FILE)).ok()?;
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn write_active(dir: &Path, name: &str) -> Result<(), String> {
    std::fs::write(dir.join(ACTIVE_FILE), name).map_err(|e| format!("使っているプリセットを記録できませんでした: {e}"))
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) {
                p.file_stem().map(|s| s.to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

fn find_name(dir: &Path, name: &str) -> Option<String> {
    let name = name.trim();
    names_in(dir).into_iter().find(|n| n.eq_ignore_ascii_case(name))
}

fn write_preset(dir: &Path, name: &str, payload: &ConfigPayload) -> Result<(), String> {
    payload.validate()?;
    std::fs::create_dir_all(dir).map_err(|e| format!("presets フォルダーを作れませんでした: {e}"))?;
    let json = serde_json::to_string_pretty(payload).map_err(|e| e.to_string())?;
    std::fs::write(path_in(dir, name)?, json).map_err(|e| format!("プリセットを保存できませんでした: {e}"))
}

fn list_in(dir: &Path, first_name: &str, current: impl FnOnce() -> ConfigPayload) -> Result<PresetList, String> {
    let mut all = names_in(dir);
    if all.is_empty() {
        // Always at least one: the settings in use now.
        write_preset(dir, first_name, &current())?;
        write_active(dir, first_name)?;
        all = names_in(dir);
    }
    let active = read_active(dir).and_then(|a| all.iter().find(|n| n.eq_ignore_ascii_case(&a)).cloned());
    Ok(PresetList { active, presets: all })
}

fn get_in(dir: &Path, name: &str) -> Result<ConfigPayload, String> {
    let text = std::fs::read_to_string(path_in(dir, name)?)
        .map_err(|_| format!("「{}」というプリセットはありません", name.trim()))?;
    // v1.1.5: one made before has no Layer 2 / Layer 3 buttons.
    serde_json::from_str(&text)
        .map(ConfigPayload::for_old_presets)
        .map_err(|e| format!("プリセットのファイルが壊れています: {e}"))
}

fn delete_in(dir: &Path, name: &str) -> Result<(), String> {
    if names_in(dir).len() <= 1 {
        return Err("最後の1つのプリセットは削除できません".into());
    }
    let Some(found) = find_name(dir, name) else {
        return Err(format!("「{}」というプリセットはありません", name.trim()));
    };
    std::fs::remove_file(path_in(dir, &found)?).map_err(|e| format!("プリセットを削除できませんでした: {e}"))
}

fn rename_in(dir: &Path, from: &str, to: &str) -> Result<(), String> {
    let to = clean_name(to)?;
    let Some(from) = find_name(dir, from) else {
        return Err(format!("「{}」というプリセットはありません", from.trim()));
    };
    if !from.eq_ignore_ascii_case(&to) && find_name(dir, &to).is_some() {
        return Err(format!("「{to}」というプリセットはもうあります"));
    }
    std::fs::rename(path_in(dir, &from)?, path_in(dir, &to)?)
        .map_err(|e| format!("プリセットの名前を変えられませんでした: {e}"))?;
    if read_active(dir).is_some_and(|a| a.eq_ignore_ascii_case(&from)) {
        write_active(dir, &to)?;
    }
    Ok(())
}

// ---- What configui calls ----

fn current_payload() -> ConfigPayload {
    let cfg: DriverConfig = crate::config::load();
    ConfigPayload::from_driver_config(&cfg)
}

/// The presets, creating the first one from config.toml when there are none.
pub fn list() -> Result<PresetList, String> {
    list_in(&dir(), FIRST_PRESET, current_payload)
}

pub fn get(name: &str) -> Result<ConfigPayload, String> {
    get_in(&dir(), name)
}

/// Saves a preset; with `activate`, also makes it the settings in use.
pub fn save(name: &str, payload: ConfigPayload, activate: bool, overwrite: bool) -> Result<String, String> {
    let dir = dir();
    let mut payload = payload;
    // The language isn't part of a preset.
    payload.language = current_payload().language;
    // Keep the spelling of an existing preset's name.
    let name = match find_name(&dir, name) {
        Some(existing) if !overwrite => return Err(format!("「{existing}」というプリセットはもうあります")),
        Some(existing) => existing,
        None => clean_name(name)?,
    };
    // The preset file first: it is checked there, before config.toml changes.
    write_preset(&dir, &name, &payload)?;
    if activate {
        payload.validate_and_save()?;
        write_active(&dir, &name)?;
    }
    Ok(name)
}

pub fn delete(name: &str) -> Result<(), String> {
    delete_in(&dir(), name)
}

pub fn rename(from: &str, to: &str) -> Result<(), String> {
    rename_in(&dir(), from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ConfigPayload {
        ConfigPayload::from_driver_config(&DriverConfig::defaults())
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tartarus-presets-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn names_are_checked() {
        assert_eq!(clean_name("  Drawing  ").unwrap(), "Drawing");
        assert_eq!(clean_name("ゲーム用").unwrap(), "ゲーム用");
        assert!(clean_name("").is_err());
        assert!(clean_name("   ").is_err());
        assert!(clean_name("a/b").is_err());
        assert!(clean_name("a:b").is_err());
        assert!(clean_name("con").is_err());
        assert!(clean_name("COM3.txt").is_err());
        assert!(clean_name("lpt1").is_err());
        assert_eq!(clean_name("Compose").unwrap(), "Compose");
        assert!(clean_name(&"x".repeat(61)).is_err());
        assert_eq!(clean_name("Game 2.").unwrap(), "Game 2");
    }

    #[test]
    fn first_list_creates_one_from_the_current_settings() {
        let d = temp_dir("first");
        let list = list_in(&d, "Default", sample).unwrap();
        assert_eq!(list, PresetList { active: Some("Default".into()), presets: vec!["Default".into()] });
        // A second call doesn't add another.
        let list = list_in(&d, "Default", || panic!("not needed")).unwrap();
        assert_eq!(list.presets.len(), 1);
        assert_eq!(get_in(&d, "default").unwrap().keys_default, sample().keys_default);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rename_and_delete() {
        let d = temp_dir("rename");
        list_in(&d, "Default", sample).unwrap();
        let mut other = sample();
        other.keys_default[0] = "LCTRL+C".into();
        write_preset(&d, "Game", &other).unwrap();
        assert_eq!(names_in(&d), vec!["Default".to_string(), "Game".to_string()]);

        // Renaming the active one moves the "active" mark with it.
        rename_in(&d, "default", "Work").unwrap();
        assert_eq!(read_active(&d).as_deref(), Some("Work"));
        assert!(rename_in(&d, "Work", "game").is_err(), "name already taken");
        // Only the case changes: allowed.
        rename_in(&d, "Game", "GAME").unwrap();
        assert_eq!(get_in(&d, "GAME").unwrap().keys_default[0], "LCTRL+C");

        delete_in(&d, "game").unwrap();
        assert_eq!(names_in(&d), vec!["Work".to_string()]);
        assert!(delete_in(&d, "Work").is_err(), "the last one stays");
        assert!(get_in(&d, "Game").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_broken_preset_is_rejected() {
        let d = temp_dir("broken");
        let mut bad = sample();
        bad.keys_default[0] = "NOT_A_KEY".into();
        assert!(write_preset(&d, "Bad", &bad).is_err());
        assert!(names_in(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
