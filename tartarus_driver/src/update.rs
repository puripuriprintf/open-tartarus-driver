// v1.1.0: automatic updates for the tray driver (tartarus_driver.exe).
//
// When the tray driver starts, it asks GitHub for the latest release, at most
// once every CHECK_COOLDOWN (restarts after sleep or a WinUSB switch don't
// ask again). It reads the version from where github.com/<repo>/releases/latest
// redirects to, not from the GitHub API, so the API's hourly limit for
// unsigned-in callers never comes into it. A newer release is installed
// without asking:
//   1. its zip (tartarus_driver-vX.Y.Z-windows-x64.zip) is downloaded and
//      unpacked into update\new\;
//   2. the files it is about to replace are copied to update\backup\ (one
//      version back, with its version in version.txt);
//   3. the new files are put in place (a running exe can't be overwritten,
//      but it can be renamed: it becomes <name>.old, deleted next start);
//   4. the driver restarts, and the new copy says so in a tray notification.
// config.toml, presets\, logs\ and update\ are never touched.
//
// The settings page's "Check now" asks GitHub at once (no cooldown) and
// installs a newer release the same way (the tray driver only).
//
// The settings page (Settings tab) can put the backup back: the same steps
// from update\backup\, after which that newer version is skipped until an
// even newer one comes out.
//
// curl.exe and tar.exe come with Windows 10 (1803) and later; they do the
// download and the unpacking, so the driver itself needs no HTTP or zip code.
// Builds run from a cargo target folder never update themselves.

use crate::{eprintln, println};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const REPO_URL: &str = "https://github.com/puripuriprintf/open-tartarus-driver";

/// How long after a check the next start doesn't check again.
pub const CHECK_COOLDOWN: Duration = Duration::from_secs(6 * 60 * 60);

/// Left alone by an update or a rollback: the user's own files.
const KEEP: [&str; 4] = ["config.toml", "presets", "logs", "update"];

/// Set by the tray driver: only it can restart itself after an update or a
/// rollback (a `configui` started on its own can't).
pub static IN_TRAY: AtomicBool = AtomicBool::new(false);

/// Set once new files are in place: the tray driver restarts as soon as it
/// can (lib.rs), also while it is still waiting for the keypad.
pub static RESTART_FOR_UPDATE: AtomicBool = AtomicBool::new(false);

/// A check (at start or from the settings page) or an install is running.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Why the last install from "Check now" failed, for the settings page.
static LAST_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// update\state.json.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct State {
    /// Automatic updates on (the default) or off (the tray menu, or the
    /// settings page).
    #[serde(default = "yes")]
    pub auto: bool,
    /// When GitHub was last asked (seconds since 1970).
    #[serde(default)]
    pub last_check: Option<u64>,
    /// A version rolled back from: not installed again.
    #[serde(default)]
    pub skip: Option<String>,
    /// Set by an update or a rollback, for the next start's notification:
    /// (what happened, the version now in place).
    #[serde(default)]
    pub notice: Option<(String, String)>,
}

fn yes() -> bool {
    true
}

fn update_dir(root: &Path) -> PathBuf {
    root.join("update")
}

fn state_path(root: &Path) -> PathBuf {
    update_dir(root).join("state.json")
}

fn backup_dir(root: &Path) -> PathBuf {
    update_dir(root).join("backup")
}

pub fn load_state(root: &Path) -> State {
    std::fs::read_to_string(state_path(root))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(State { auto: true, ..Default::default() })
}

pub fn save_state(root: &Path, state: &State) -> Result<(), String> {
    std::fs::create_dir_all(update_dir(root)).map_err(|e| format!("couldn't make the update folder: {e}"))?;
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    std::fs::write(state_path(root), json).map_err(|e| format!("couldn't write update\\state.json: {e}"))
}

pub fn set_auto(on: bool) -> Result<(), String> {
    let root = crate::app_root();
    let mut state = load_state(&root);
    state.auto = on;
    save_state(&root, &state)?;
    println!("[update] Automatic updates turned {}.", if on { "on" } else { "off" });
    Ok(())
}

/// The version kept in update\backup\, if there is one.
pub fn backup_version(root: &Path) -> Option<String> {
    let dir = backup_dir(root);
    if !dir.join("tartarus_driver.exe").is_file() {
        return None;
    }
    std::fs::read_to_string(dir.join("version.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// "v1.2.3" or "1.2.3" -> (1, 2, 3).
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches('v');
    let mut parts = s.split('.');
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    let z = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((x, y, z))
}

/// The release tag from where /releases/latest redirects to: ".../tag/v1.2.3"
/// -> "v1.2.3". With no release yet it goes to ".../releases" instead: None.
pub fn tag_from_redirect(url: &str) -> Option<String> {
    let tag = url.trim().split("/releases/tag/").nth(1)?;
    let tag = tag.split(['?', '#', '/']).next()?;
    parse_version(tag).map(|_| tag.to_string())
}

/// Whether `latest` should be installed over `current`.
pub fn is_newer(latest: &str, current: &str, skip: Option<&str>) -> bool {
    let (Some(l), Some(c)) = (parse_version(latest), parse_version(current)) else { return false };
    if skip.and_then(parse_version) == Some(l) {
        return false;
    }
    l > c
}

/// Whether the cooldown since the last check has passed.
pub fn check_due(last_check: Option<u64>, now: u64) -> bool {
    match last_check {
        None => true,
        // A clock set back: check, rather than wait for it to catch up.
        Some(t) if t > now => true,
        Some(t) => now - t >= CHECK_COOLDOWN.as_secs(),
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn system32(exe: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join(exe)
}

/// Runs curl.exe or tar.exe without a window; its output on success.
fn run_tool(exe: &str, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(system32(exe))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("couldn't run {exe}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{exe} failed ({}): {}", out.status, err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The latest release's tag, or None when the repo has no release yet.
fn latest_tag() -> Result<Option<String>, String> {
    let url = format!("{REPO_URL}/releases/latest");
    let out = run_tool(
        "curl.exe",
        &["-sS", "--max-time", "20", "-o", "NUL", "-w", "%{redirect_url}", &url].map(std::ffi::OsStr::new),
    )?;
    Ok(tag_from_redirect(&out))
}

fn asset_name(tag: &str) -> String {
    format!("tartarus_driver-{tag}-windows-x64.zip")
}

fn download_and_unpack(root: &Path, tag: &str) -> Result<PathBuf, String> {
    let dir = update_dir(root);
    let zip = dir.join(asset_name(tag));
    let new = dir.join("new");
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make the update folder: {e}"))?;
    let url = format!("{REPO_URL}/releases/download/{tag}/{}", asset_name(tag));
    run_tool(
        "curl.exe",
        &[
            "-fsSL".as_ref(),
            "--max-time".as_ref(),
            "300".as_ref(),
            "--retry".as_ref(),
            "2".as_ref(),
            "-o".as_ref(),
            zip.as_os_str(),
            url.as_ref(),
        ],
    )?;
    if new.exists() {
        std::fs::remove_dir_all(&new).map_err(|e| format!("couldn't clear update\\new: {e}"))?;
    }
    std::fs::create_dir_all(&new).map_err(|e| format!("couldn't make update\\new: {e}"))?;
    run_tool("tar.exe", &["-xf".as_ref(), zip.as_os_str(), "-C".as_ref(), new.as_os_str()])?;
    let _ = std::fs::remove_file(&zip);
    if !new.join("tartarus_driver.exe").is_file() {
        return Err(format!("{} has no tartarus_driver.exe at its top", asset_name(tag)));
    }
    Ok(new)
}

/// The top-level files and folders of `src` that an update or a rollback
/// puts in place.
fn items(src: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(src).map_err(|e| format!("couldn't read {}: {e}", src.display()))? {
        let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
        if KEEP.iter().any(|k| k.eq_ignore_ascii_case(&name)) || name == "version.txt" || name.ends_with(".old") {
            continue;
        }
        out.push(name);
    }
    out.sort();
    Ok(out)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        put_file(from, to)
    }
}

/// Copies one file over `to`. A file in use (the running exe) is renamed out
/// of the way first: Windows lets a running exe be renamed, not overwritten.
fn put_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::copy(from, to) {
        Ok(_) => Ok(()),
        Err(first) if to.exists() => {
            let mut old = to.as_os_str().to_owned();
            old.push(".old");
            let old = PathBuf::from(old);
            let _ = std::fs::remove_file(&old);
            std::fs::rename(to, &old).map_err(|_| first)?;
            std::fs::copy(from, to).map(|_| ())
        }
        Err(e) => Err(e),
    }
}

/// Puts the files of `src` in `root`, after copying what they replace to
/// `backup` (when given; emptied first, then `version` noted in it).
fn install_from(src: &Path, root: &Path, backup: Option<(&Path, &str)>) -> Result<(), String> {
    let names = items(src)?;
    if !names.iter().any(|n| n == "tartarus_driver.exe") {
        return Err(format!("{} has no tartarus_driver.exe", src.display()));
    }
    if let Some((dir, version)) = backup {
        if dir.exists() {
            std::fs::remove_dir_all(dir).map_err(|e| format!("couldn't clear the backup: {e}"))?;
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make the backup folder: {e}"))?;
        for name in &names {
            let current = root.join(name);
            if current.exists() {
                copy_tree(&current, &dir.join(name)).map_err(|e| format!("couldn't back up {name}: {e}"))?;
            }
        }
        std::fs::write(dir.join("version.txt"), version).map_err(|e| format!("couldn't write the backup's version: {e}"))?;
    }
    for name in &names {
        copy_tree(&src.join(name), &root.join(name)).map_err(|e| format!("couldn't put {name} in place: {e}"))?;
    }
    Ok(())
}

/// Deletes the <name>.old files an update left (their exe was still running).
fn remove_old_files(root: &Path) {
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if dir == root && KEEP.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if name.ends_with(".old") {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// A build run from a cargo target folder (development): never updated.
fn is_dev_build() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|p| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")))
}

/// Called once by the tray driver when it starts: shows the notice of an
/// update or a rollback just made, then checks for a newer release in the
/// background (when due) and installs it.
pub fn on_tray_start() {
    IN_TRAY.store(true, Ordering::SeqCst);
    std::thread::spawn(|| {
        let root = crate::app_root();
        remove_old_files(&root);
        let mut state = load_state(&root);
        if let Some((what, version)) = state.notice.take() {
            let _ = save_state(&root, &state);
            // Let the tray icon appear first.
            std::thread::sleep(Duration::from_secs(3));
            let text = match what.as_str() {
                "rollback" => format!("v{version} に戻しました。"),
                _ => format!("v{version} にアップデートしました。"),
            };
            crate::tray::notify("Tartarus Driver", &text);
        }
        if is_dev_build() {
            return;
        }
        if !state.auto {
            println!("[update] Automatic updates are off.");
            return;
        }
        let now = now_secs();
        if !check_due(state.last_check, now) {
            return;
        }
        if BUSY.swap(true, Ordering::SeqCst) {
            return;
        }
        // Noted before asking, so a failure also waits out the cooldown.
        state.last_check = Some(now);
        let _ = save_state(&root, &state);
        match find_newer(&state) {
            Ok(Found::Newer(tag)) => install_and_restart(&root, &tag),
            Ok(_) => {}
            Err(e) => eprintln!("[update] WARNING: couldn't check for updates: {e}"),
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// What GitHub's latest release is to this copy.
#[derive(Debug, PartialEq)]
enum Found {
    NoRelease,
    UpToDate(String),
    /// Newer, but gone back from with "Go back to it": not installed.
    Skipped(String),
    Newer(String),
}

fn find_newer(state: &State) -> Result<Found, String> {
    let current = crate::VERSION;
    let Some(tag) = latest_tag()? else {
        println!("[update] No release on GitHub yet.");
        return Ok(Found::NoRelease);
    };
    if is_newer(&tag, current, None) && !is_newer(&tag, current, state.skip.as_deref()) {
        println!("[update] {tag} is out, but it was gone back from: not installed.");
        return Ok(Found::Skipped(tag));
    }
    if !is_newer(&tag, current, None) {
        println!("[update] Up to date (v{current}; latest {tag}).");
        return Ok(Found::UpToDate(tag));
    }
    Ok(Found::Newer(tag))
}

/// Installs `tag`, then restarts the tray driver; on failure the reason is
/// logged and kept for the settings page.
fn install_and_restart(root: &Path, tag: &str) {
    match install(root, tag) {
        Ok(()) => {
            println!("[update] {tag} is in place; restarting.");
            RESTART_FOR_UPDATE.store(true, Ordering::SeqCst);
            crate::request_restart("updated");
        }
        Err(e) => {
            eprintln!("[update] WARNING: the update didn't finish: {e}");
            *LAST_ERROR.lock().unwrap_or_else(|p| p.into_inner()) = Some(e);
        }
    }
}

fn install(root: &Path, tag: &str) -> Result<(), String> {
    let current = crate::VERSION;
    println!("[update] {tag} is out (this is v{current}); downloading it.");
    let new = download_and_unpack(root, tag)?;
    install_from(&new, root, Some((&backup_dir(root), current)))?;
    let _ = std::fs::remove_dir_all(&new);
    let mut state = load_state(root);
    state.notice = Some(("update".to_string(), tag.trim_start_matches('v').to_string()));
    save_state(root, &state)
}

/// POST /api/update/check: the answer of "Check now".
#[derive(Serialize, Debug, PartialEq)]
pub struct CheckResult {
    /// "none" (no release yet), "up_to_date", "skipped", "installing"
    /// (found and being put in place: the driver restarts), "available"
    /// (found, but this copy can't install it: `reason` "not_tray" / "dev"),
    /// "busy" (a check is already running) or "error".
    pub result: &'static str,
    pub latest: Option<String>,
    pub reason: Option<&'static str>,
    pub error: Option<String>,
}

fn answer(result: &'static str, latest: Option<String>) -> CheckResult {
    CheckResult { result, latest: latest.map(|t| t.trim_start_matches('v').to_string()), reason: None, error: None }
}

/// "Check now" on the settings page: asks GitHub at once (no cooldown).
/// A newer release is installed in the background (the tray driver only),
/// and the driver restarts when it is in place.
pub fn check_now() -> CheckResult {
    if BUSY.swap(true, Ordering::SeqCst) {
        return answer("busy", None);
    }
    *LAST_ERROR.lock().unwrap_or_else(|p| p.into_inner()) = None;
    let root = crate::app_root();
    let mut state = load_state(&root);
    state.last_check = Some(now_secs());
    let _ = save_state(&root, &state);
    let found = find_newer(&state);
    let reason = if is_dev_build() {
        Some("dev")
    } else if !IN_TRAY.load(Ordering::SeqCst) {
        Some("not_tray")
    } else {
        None
    };
    let result = match found {
        Err(e) => {
            eprintln!("[update] WARNING: couldn't check for updates: {e}");
            CheckResult { error: Some(e), ..answer("error", None) }
        }
        Ok(Found::NoRelease) => answer("none", None),
        Ok(Found::UpToDate(tag)) => answer("up_to_date", Some(tag)),
        Ok(Found::Skipped(tag)) => answer("skipped", Some(tag)),
        Ok(Found::Newer(tag)) if reason.is_some() => CheckResult { reason, ..answer("available", Some(tag)) },
        Ok(Found::Newer(tag)) => {
            let shown = tag.clone();
            std::thread::spawn(move || {
                install_and_restart(&crate::app_root(), &tag);
                BUSY.store(false, Ordering::SeqCst);
            });
            return answer("installing", Some(shown));
        }
    };
    BUSY.store(false, Ordering::SeqCst);
    result
}

/// Puts the version kept in update\backup\ back (settings page), then
/// restarts the tray driver. The version rolled back from is skipped from
/// then on.
pub fn rollback() -> Result<String, String> {
    if !IN_TRAY.load(Ordering::SeqCst) {
        return Err("only the tray driver (tartarus_driver.exe) can go back to the previous version".to_string());
    }
    let root = crate::app_root();
    let version = backup_version(&root).ok_or_else(|| "there is no previous version kept".to_string())?;
    let backup = backup_dir(&root);
    install_from(&backup, &root, None)?;
    std::fs::remove_dir_all(&backup).map_err(|e| format!("couldn't clear the backup: {e}"))?;
    let mut state = load_state(&root);
    state.skip = Some(crate::VERSION.to_string());
    state.notice = Some(("rollback".to_string(), version.clone()));
    save_state(&root, &state)?;
    println!("[update] Went back to v{version} (v{} is skipped from now on); restarting.", crate::VERSION);
    RESTART_FOR_UPDATE.store(true, Ordering::SeqCst);
    // Leave the settings page a moment to read the answer.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(500));
        crate::request_restart("went back to the previous version");
    });
    Ok(version)
}

/// GET /api/update.
#[derive(Serialize)]
pub struct Status {
    pub version: &'static str,
    pub auto: bool,
    pub last_check: Option<u64>,
    pub backup: Option<String>,
    pub can_rollback: bool,
    pub repo_url: &'static str,
    /// A check or an install is running.
    pub busy: bool,
    /// Why the last install from "Check now" failed.
    pub error: Option<String>,
}

pub fn status() -> Status {
    let root = crate::app_root();
    let state = load_state(&root);
    let backup = backup_version(&root);
    Status {
        version: crate::VERSION,
        auto: state.auto,
        last_check: state.last_check,
        can_rollback: backup.is_some() && IN_TRAY.load(Ordering::SeqCst),
        backup,
        repo_url: REPO_URL,
        busy: BUSY.load(Ordering::SeqCst),
        error: LAST_ERROR.lock().unwrap_or_else(|p| p.into_inner()).clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_tags_are_read() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.10.0"), Some((1, 10, 0)));
        assert_eq!(parse_version("v1.2"), None);
        assert_eq!(parse_version("v1.2.3.4"), None);
        assert_eq!(parse_version("v1.2.x"), None);
        assert_eq!(
            tag_from_redirect("https://github.com/puripuriprintf/open-tartarus-driver/releases/tag/v1.2.0"),
            Some("v1.2.0".to_string())
        );
        // No release yet: GitHub sends /releases/latest to the list.
        assert_eq!(tag_from_redirect("https://github.com/puripuriprintf/open-tartarus-driver/releases"), None);
        assert_eq!(tag_from_redirect(""), None);
        assert_eq!(tag_from_redirect("https://github.com/x/y/releases/tag/nightly"), None);
    }

    #[test]
    fn only_a_newer_version_not_skipped_is_installed() {
        assert!(is_newer("v1.2.0", "1.1.0", None));
        assert!(is_newer("v1.10.0", "1.9.9", None));
        assert!(!is_newer("v1.1.0", "1.1.0", None));
        assert!(!is_newer("v1.0.7", "1.1.0", None));
        assert!(!is_newer("v1.2.0", "1.1.0", Some("1.2.0")));
        assert!(is_newer("v1.2.1", "1.1.0", Some("1.2.0")));
    }

    #[test]
    fn the_cooldown_is_kept() {
        let hour = 60 * 60;
        assert!(check_due(None, 100 * hour));
        assert!(!check_due(Some(100 * hour), 100 * hour + 5 * hour));
        assert!(check_due(Some(100 * hour), 100 * hour + 6 * hour));
        assert!(check_due(Some(200 * hour), 100 * hour));
    }

    #[test]
    fn state_defaults_to_automatic_updates() {
        let dir = test_dir("state");
        assert_eq!(load_state(&dir), State { auto: true, ..Default::default() });
        let state = State { auto: false, last_check: Some(5), skip: Some("1.2.0".into()), notice: None };
        save_state(&dir, &state).unwrap();
        assert_eq!(load_state(&dir), state);
        std::fs::write(state_path(&dir), "{}").unwrap();
        assert!(load_state(&dir).auto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tartarus_update_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn an_update_keeps_the_users_files_and_can_be_rolled_back() {
        let root = test_dir("install");
        write(&root.join("tartarus_driver.exe"), "old exe");
        write(&root.join("USAGE.md"), "old usage");
        write(&root.join("winusb/setup.ps1"), "old setup");
        write(&root.join("config.toml"), "mine");
        write(&root.join("presets/a.toml"), "my preset");
        let new = root.join("update/new");
        write(&new.join("tartarus_driver.exe"), "new exe");
        write(&new.join("USAGE.md"), "new usage");
        write(&new.join("LICENSE"), "license");
        write(&new.join("winusb/setup.ps1"), "new setup");
        write(&new.join("config.toml"), "theirs");

        install_from(&new, &root, Some((&backup_dir(&root), "1.1.0"))).unwrap();
        assert_eq!(read(&root.join("tartarus_driver.exe")), "new exe");
        assert_eq!(read(&root.join("winusb/setup.ps1")), "new setup");
        assert_eq!(read(&root.join("LICENSE")), "license");
        assert_eq!(read(&root.join("config.toml")), "mine");
        assert_eq!(read(&root.join("presets/a.toml")), "my preset");
        assert_eq!(backup_version(&root), Some("1.1.0".to_string()));
        assert_eq!(read(&backup_dir(&root).join("USAGE.md")), "old usage");
        // LICENSE wasn't there before: nothing of it in the backup.
        assert!(!backup_dir(&root).join("LICENSE").exists());

        install_from(&backup_dir(&root), &root, None).unwrap();
        assert_eq!(read(&root.join("tartarus_driver.exe")), "old exe");
        assert_eq!(read(&root.join("winusb/setup.ps1")), "old setup");
        assert_eq!(read(&root.join("config.toml")), "mine");
        assert!(!root.join("version.txt").exists());

        write(&root.join("tartarus_driver.exe.old"), "x");
        write(&root.join("winusb/a.ps1.old"), "x");
        write(&root.join("presets/b.old"), "kept");
        remove_old_files(&root);
        assert!(!root.join("tartarus_driver.exe.old").exists());
        assert!(!root.join("winusb/a.ps1.old").exists());
        assert!(root.join("presets/b.old").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_without_the_driver_is_not_installed() {
        let root = test_dir("bad");
        let src = root.join("src");
        write(&src.join("README.md"), "x");
        assert!(install_from(&src, &root, None).is_err());
        assert!(!root.join("README.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
