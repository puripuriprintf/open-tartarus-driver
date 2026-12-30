// v1.1.0: turning the WinUSB setup on and off from configui's Settings tab.
//
// winusb\setup-winusb.ps1 binds WinUSB to the Tartarus Pro's interfaces 0
// and 2 (see winusb.rs). While it is bound, Razer Synapse can't find the
// keypad at all, even with this driver stopped, so the settings page lets
// the user switch back and forth without hunting for the .bat files.
// (The experimental Tartarus V2 uses its interfaces 0, 1 and 2 instead; the
// scripts handle whichever keypad is plugged in.)
//
// The scripts need administrator rights: they're started through
// `Start-Process -Verb RunAs`, so Windows shows its usual UAC prompt, and
// run with a hidden window; their transcript goes to %TEMP% as before. The
// result is judged by reading the interfaces' drivers again afterwards, not
// by the scripts' exit codes.
//
// In tray mode the driver itself has interfaces 0 and 2 open, and Windows
// won't switch the driver of an interface in use until it restarts. So
// there the change is handed over: this copy restarts as
// `tray --winusb install|remove`, a copy that never opens the keypad and
// only serves the settings page while the script runs, then hands over to a
// normal copy again, which picks the new state up.

use crate::println;
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SPDRP_SERVICE, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW,
};

/// Set by tray mode: there the driver reconnects to the keypad on its own
/// after a change. Elsewhere (the `configui` subcommand) the user restarts
/// the driver.
pub(crate) static RECONNECTS_ITSELF: AtomicBool = AtomicBool::new(false);

/// The instance-id prefixes of a keypad's WinUSB interfaces (Pro: 0 and 2;
/// the experimental V2: 0, 1 and 2, see model.rs).
fn interface_prefixes(model: crate::model::Model) -> Vec<String> {
    model.winusb_interfaces().iter().map(|&i| format!("{}\\", model.hardware_id(i))).collect()
}
const ERROR_CANCELLED: i32 = 1223;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Install,
    Remove,
}

#[derive(Serialize, Clone, Debug)]
pub struct LastRun {
    pub action: Action,
    /// "ok", "cancelled" (the UAC prompt was declined), "unchanged" (the
    /// script ran but the interfaces aren't as asked: often a restart of
    /// Windows is needed) or "failed" (the script couldn't be started).
    pub outcome: &'static str,
    /// The script's last "ERROR:" line, or why it couldn't start.
    pub detail: String,
    pub log: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Status {
    /// The keypad's WinUSB interfaces (Pro: 0 and 2) are all present.
    pub connected: bool,
    /// All of them use WinUSB.
    pub installed: bool,
    /// Only some of them do (a half-finished setup).
    pub partial: bool,
    /// The winusb\ folder with the scripts is next to the exe.
    pub scripts: bool,
    pub busy: Option<Action>,
    pub last: Option<LastRun>,
    /// "auto": this driver reconnects by itself; "manual": restart it.
    pub restart: &'static str,
}

struct State {
    busy: Option<Action>,
    last: Option<LastRun>,
}

static STATE: Mutex<State> = Mutex::new(State { busy: None, last: None });

/// Set in tray mode when a change must be made by a fresh copy.
static HANDOVER: Mutex<Option<Action>> = Mutex::new(None);

impl Action {
    pub fn as_arg(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Remove => "remove",
        }
    }
    pub fn from_arg(s: &str) -> Option<Action> {
        match s {
            "install" => Some(Action::Install),
            "remove" => Some(Action::Remove),
            _ => None,
        }
    }
}

/// The change this copy should restart for, if any (tray mode).
pub(crate) fn handover() -> Option<Action> {
    *HANDOVER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Set in the copy started with `--winusb`: it only makes that one change.
static HANDING_OVER: AtomicBool = AtomicBool::new(false);

/// Shown as busy from the start in the copy that makes the change.
pub(crate) fn mark_busy(action: Action) {
    HANDING_OVER.store(true, Ordering::SeqCst);
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.busy = Some(action);
    state.last = None;
}

/// Runs the script on this thread and records the result (the copy started
/// with `--winusb`, or the `configui` subcommand in the background).
pub(crate) fn run_now(action: Action) {
    let last = run_script(action);
    println!(
        "configui: WinUSB を{}: {}{}",
        if action == Action::Install { "入れる" } else { "外す" },
        last.outcome,
        if last.detail.is_empty() { String::new() } else { format!(" ({})", last.detail) }
    );
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.busy = None;
    state.last = Some(last);
}

/// "remove:ok": the last result, handed to the next tray copy.
pub(crate) fn last_as_arg() -> Option<String> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.last.as_ref().map(|l| format!("{}:{}", l.action.as_arg(), l.outcome))
}

/// Takes over a result from last_as_arg() (the copy before this one).
pub(crate) fn remember(arg: &str) {
    let Some((action, outcome)) = arg.split_once(':') else { return };
    let Some(action) = Action::from_arg(action) else { return };
    let Some(outcome) = ["ok", "cancelled", "unchanged", "failed"].into_iter().find(|o| *o == outcome) else {
        return;
    };
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.last = Some(LastRun { action, outcome, detail: String::new(), log: log_for(action).display().to_string() });
}

fn scripts_dir() -> std::path::PathBuf {
    crate::app_root().join("winusb")
}

fn script_for(action: Action) -> std::path::PathBuf {
    scripts_dir().join(match action {
        Action::Install => "setup-winusb.ps1",
        Action::Remove => "remove-winusb.ps1",
    })
}

fn log_for(action: Action) -> std::path::PathBuf {
    std::env::temp_dir().join(match action {
        Action::Install => "tartarus-winusb-setup.log",
        Action::Remove => "tartarus-winusb-remove.log",
    })
}

/// The service (driver) of each of the keypad's WinUSB interfaces,
/// uppercased; None for an interface that isn't present. The keypad plugged
/// in now is asked about (the Pro if none is).
fn interface_services() -> Vec<Option<String>> {
    let prefixes = interface_prefixes(crate::model::detect().unwrap_or(crate::model::Model::Pro));
    let mut found: Vec<Option<String>> = vec![None; prefixes.len()];
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, windows::core::w!("USB"), None, DIGCF_PRESENT | DIGCF_ALLCLASSES)
        else {
            return found;
        };
        let mut index = 0;
        loop {
            let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, index, &mut data).is_err() {
                break;
            }
            index += 1;
            let mut id = [0u16; 512];
            if SetupDiGetDeviceInstanceIdW(set, &data, Some(&mut id), None).is_err() {
                continue;
            }
            let id = utf16_until_nul(&id).to_uppercase();
            let Some(slot) = prefixes.iter().position(|p| id.starts_with(p.as_str())) else {
                continue;
            };
            let mut buf = [0u8; 256];
            let service = if SetupDiGetDeviceRegistryPropertyW(set, &data, SPDRP_SERVICE, None, Some(&mut buf), None).is_ok() {
                let wide: Vec<u16> = buf.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                utf16_until_nul(&wide).to_uppercase()
            } else {
                String::new()
            };
            found[slot] = Some(service);
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    found
}

fn utf16_until_nul(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// (connected, installed, partial) from the interfaces' services: partial
/// when some but not all of them use WinUSB (a half-finished setup, or one
/// made by an older version for fewer interfaces).
fn judge(services: &[Option<String>]) -> (bool, bool, bool) {
    let connected = services.iter().all(|s| s.is_some());
    let winusb = services.iter().filter(|s| s.as_deref() == Some("WINUSB")).count();
    (connected, connected && winusb == services.len(), winusb > 0 && winusb < services.len())
}

pub fn status() -> Status {
    let (connected, installed, partial) = judge(&interface_services());
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    Status {
        connected,
        installed,
        partial,
        scripts: script_for(Action::Install).is_file() && script_for(Action::Remove).is_file(),
        busy: state.busy,
        last: state.last.clone(),
        restart: if RECONNECTS_ITSELF.load(Ordering::SeqCst) { "auto" } else { "manual" },
    }
}

/// Starts the setup or removal script in the background (UAC prompt).
/// Poll status() for the result.
pub fn start(action: Action) -> Result<Status, String> {
    if !script_for(action).is_file() {
        return Err(format!("{} が見つかりません", script_for(action).display()));
    }
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.busy.is_some() || HANDING_OVER.load(Ordering::SeqCst) || handover().is_some() {
            return Err("WinUSB の切り替えを実行中です。数秒待ってからやり直してください".into());
        }
        state.busy = Some(action);
        state.last = None;
    }
    if RECONNECTS_ITSELF.load(Ordering::SeqCst) {
        // Tray mode: a fresh copy that leaves the keypad alone makes the
        // change (see the top of this file). This copy reports busy until
        // it has gone.
        *HANDOVER.lock().unwrap_or_else(|e| e.into_inner()) = Some(action);
        crate::request_restart(match action {
            Action::Install => "turning WinUSB on",
            Action::Remove => "turning WinUSB off",
        });
        return Ok(status());
    }
    std::thread::spawn(move || run_now(action));
    Ok(status())
}

fn run_script(action: Action) -> LastRun {
    let log = log_for(action);
    let _ = std::fs::remove_file(&log);
    let mut last = LastRun { action, outcome: "failed", detail: String::new(), log: log.display().to_string() };

    let command = elevated_command(&script_for(action), &log);
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encode_command(&command)])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let output = match output {
        Ok(o) => o,
        Err(e) => {
            last.detail = format!("powershell.exe を起動できませんでした: {e}");
            return last;
        }
    };
    if output.status.code() == Some(ERROR_CANCELLED) {
        last.outcome = "cancelled";
        return last;
    }
    // Windows may take a moment to finish setting the interfaces up.
    let want_installed = action == Action::Install;
    let mut reached = false;
    for _ in 0..10 {
        let (_, installed, partial) = judge(&interface_services());
        reached = if want_installed { installed } else { !installed && !partial };
        if reached {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if reached {
        last.outcome = "ok";
    } else {
        last.outcome = "unchanged";
        last.detail = last_error_line(&log).unwrap_or_else(|| String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    last
}

/// PowerShell that runs `script` elevated with a hidden window, waits for it
/// and exits with its exit code, or 1223 if the UAC prompt was declined.
fn elevated_command(script: &std::path::Path, log: &std::path::Path) -> String {
    // Single-quoted PowerShell literal; Windows paths never contain '"'.
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let args = format!(
        "-NoProfile -ExecutionPolicy Bypass -File \"{}\" -LogPath \"{}\"",
        script.display(),
        log.display()
    );
    format!(
        "try {{ $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -WindowStyle Hidden -PassThru -Wait \
         -ArgumentList {args}; exit $p.ExitCode }} catch {{ $e = $_.Exception; while ($e) {{ \
         if ($e -is [ComponentModel.Win32Exception] -and $e.NativeErrorCode -eq {ERROR_CANCELLED}) {{ exit {ERROR_CANCELLED} }}; \
         $e = $e.InnerException }}; [Console]::Error.WriteLine(\"$_\"); exit 2 }}",
        args = quote(&args)
    )
}

/// -EncodedCommand's form: base64 of the UTF-16LE text.
fn encode_command(command: &str) -> String {
    let bytes: Vec<u8> = command.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    base64(&bytes)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The script's last "ERROR: ..." line from its transcript, if any.
fn last_error_line(log: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(log).ok()?;
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let wide: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&wide)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    text.lines().rev().find(|l| l.contains("ERROR:")).map(|l| l.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_command("a"), "YQA=");
    }

    #[test]
    fn a_result_survives_the_handover() {
        assert_eq!(Action::from_arg(Action::Remove.as_arg()), Some(Action::Remove));
        assert_eq!(Action::from_arg("x"), None);
        remember("remove:cancelled");
        assert_eq!(last_as_arg().as_deref(), Some("remove:cancelled"));
        remember("install:bogus"); // ignored
        assert_eq!(last_as_arg().as_deref(), Some("remove:cancelled"));
        remember("install:ok");
        assert_eq!(last_as_arg().as_deref(), Some("install:ok"));
    }

    #[test]
    fn each_model_has_its_own_interfaces() {
        use crate::model::Model;
        assert_eq!(
            interface_prefixes(Model::Pro),
            ["USB\\VID_1532&PID_0244&MI_00\\".to_string(), "USB\\VID_1532&PID_0244&MI_02\\".to_string()]
        );
        assert_eq!(
            interface_prefixes(Model::V2),
            [
                "USB\\VID_1532&PID_022B&MI_00\\".to_string(),
                "USB\\VID_1532&PID_022B&MI_01\\".to_string(),
                "USB\\VID_1532&PID_022B&MI_02\\".to_string()
            ]
        );
    }

    #[test]
    fn interfaces_are_judged_together() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(judge(&[None, None]), (false, false, false));
        assert_eq!(judge(&[s("WINUSB"), s("WINUSB")]), (true, true, false));
        assert_eq!(judge(&[s("HIDUSB"), s("HIDUSB")]), (true, false, false));
        assert_eq!(judge(&[s("WINUSB"), s("HIDUSB")]), (true, false, true));
        assert_eq!(judge(&[s("WINUSB"), None]), (false, false, true));
        // The V2's three: set up by an older version for two of them.
        assert_eq!(judge(&[s("WINUSB"), s("WINUSB"), s("HIDUSB")]), (true, false, true));
        assert_eq!(judge(&[s("WINUSB"), s("WINUSB"), s("WINUSB")]), (true, true, false));
    }

    #[test]
    fn paths_with_quotes_and_spaces_survive() {
        let cmd = elevated_command(std::path::Path::new("C:\\it's here\\setup.ps1"), std::path::Path::new("C:\\t\\a.log"));
        assert!(cmd.contains("-ArgumentList '-NoProfile -ExecutionPolicy Bypass -File \"C:\\it''s here\\setup.ps1\" -LogPath \"C:\\t\\a.log\"'"));
    }

    /// Reads this PC's keypad (read-only): `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_this_pcs_interfaces() {
        std::println!("{:?}", interface_services());
        std::println!("{:?}", status());
    }

    #[test]
    fn the_last_error_line_is_found() {
        let dir = std::env::temp_dir().join(format!("tartarus-winusb-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("t.log");
        std::fs::write(&log, "start\r\nERROR: first\r\nmore\r\nERROR: pnputil failed (5)\r\nend\r\n").unwrap();
        assert_eq!(last_error_line(&log).as_deref(), Some("ERROR: pnputil failed (5)"));
        std::fs::write(&log, "nothing wrong\r\n").unwrap();
        assert_eq!(last_error_line(&log), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
