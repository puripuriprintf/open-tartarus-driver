// v1.1.0: start the tray driver when the user signs in to Windows.
//
// Uses the per-user Run list (HKCU\...\CurrentVersion\Run), so no admin
// rights are needed and only this Windows account is affected. The entry
// points at tartarus_driver.exe (the tray build) next to the running exe,
// whichever of the two exes the settings page was started from.
//
// Task Manager's Startup tab can turn an entry off without removing it: it
// keeps a flag under Explorer\StartupApproved\Run. Such an entry counts as
// off here, and turning it on again clears that flag.

use serde::Serialize;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const VALUE_NAME: &str = "TartarusDriver";
const TRAY_EXE: &str = "tartarus_driver.exe";

#[derive(Serialize, Debug, PartialEq)]
pub struct Status {
    /// Starts at sign-in.
    pub enabled: bool,
    /// Registered, but for an exe in another folder (an older copy, say).
    pub elsewhere: bool,
}

/// Where the registry keys live; tests use their own.
struct Place<'a> {
    root: HKEY,
    run_key: &'a str,
    approved_key: &'a str,
    value_name: &'a str,
}

const REAL: Place<'static> = Place {
    root: HKEY_CURRENT_USER,
    run_key: RUN_KEY,
    approved_key: APPROVED_KEY,
    value_name: VALUE_NAME,
};

/// The command line written to the Run list.
fn command_line() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("exe の場所がわかりません: {e}"))?;
    let tray = exe.with_file_name(TRAY_EXE);
    if !tray.is_file() {
        return Err(format!("{} が見つかりません", tray.display()));
    }
    Ok(format!("\"{}\" tray", tray.display()))
}

pub fn status() -> Status {
    let wanted = command_line().ok();
    status_at(&REAL, wanted.as_deref())
}

pub fn set(enabled: bool) -> Result<Status, String> {
    if enabled {
        let cmd = command_line()?;
        enable_at(&REAL, &cmd)?;
        Ok(status_at(&REAL, Some(&cmd)))
    } else {
        disable_at(&REAL)?;
        Ok(status())
    }
}

fn status_at(place: &Place, wanted: Option<&str>) -> Status {
    let Some(current) = read_string(place.root, place.run_key, place.value_name) else {
        return Status { enabled: false, elsewhere: false };
    };
    if turned_off_in_task_manager(place) {
        return Status { enabled: false, elsewhere: false };
    }
    let same = wanted.is_some_and(|w| w.eq_ignore_ascii_case(&current));
    Status { enabled: true, elsewhere: !same }
}

fn enable_at(place: &Place, cmd: &str) -> Result<(), String> {
    let data: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    let err = unsafe {
        RegSetKeyValueW(
            place.root,
            &HSTRING::from(place.run_key),
            &HSTRING::from(place.value_name),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    };
    check(err, "自動起動の登録")?;
    // Undo a "disabled" from Task Manager; no flag at all means "on".
    delete_value(place.root, place.approved_key, place.value_name, "タスク マネージャーの無効設定の解除")
}

fn disable_at(place: &Place) -> Result<(), String> {
    delete_value(place.root, place.run_key, place.value_name, "自動起動の解除")?;
    delete_value(place.root, place.approved_key, place.value_name, "自動起動の解除")
}

// Task Manager writes 12 bytes; an even first byte (02) is on, odd (03) off.
fn turned_off_in_task_manager(place: &Place) -> bool {
    let mut buf = [0u8; 12];
    let mut len = buf.len() as u32;
    let err = unsafe {
        RegGetValueW(
            place.root,
            &HSTRING::from(place.approved_key),
            &HSTRING::from(place.value_name),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    err == ERROR_SUCCESS && len > 0 && buf[0] & 1 == 1
}

fn read_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let key = HSTRING::from(key);
    let name = HSTRING::from(name);
    let mut len = 0u32;
    let err = unsafe { RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, None, Some(&mut len)) };
    if err != ERROR_SUCCESS || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    let err = unsafe {
        RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    let s = String::from_utf16_lossy(&buf);
    Some(s.trim_end_matches('\0').to_string())
}

fn delete_value(root: HKEY, key: &str, name: &str, what: &str) -> Result<(), String> {
    let err = unsafe { RegDeleteKeyValueW(root, &HSTRING::from(key), &HSTRING::from(name)) };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(err, what)
}

fn check(err: WIN32_ERROR, what: &str) -> Result<(), String> {
    if err == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("{what}に失敗しました: {}", windows::core::Error::from(err.to_hresult()).message()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegDeleteTreeW, REG_BINARY};

    // Never the real Run list: a scratch key of its own.
    const TEST_ROOT: &str = r"Software\open-tartarus-driver-test-autostart";
    const PLACE: Place<'static> = Place {
        root: HKEY_CURRENT_USER,
        run_key: r"Software\open-tartarus-driver-test-autostart\Run",
        approved_key: r"Software\open-tartarus-driver-test-autostart\Approved",
        value_name: "TartarusDriver",
    };

    fn cleanup() {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(TEST_ROOT));
        }
    }

    #[test]
    fn enable_disable_and_task_manager_flag() {
        cleanup();
        let cmd = r#""C:\Apps\tartarus\tartarus_driver.exe" tray"#;
        assert_eq!(status_at(&PLACE, Some(cmd)), Status { enabled: false, elsewhere: false });

        enable_at(&PLACE, cmd).unwrap();
        assert_eq!(read_string(PLACE.root, PLACE.run_key, PLACE.value_name).as_deref(), Some(cmd));
        assert_eq!(status_at(&PLACE, Some(cmd)), Status { enabled: true, elsewhere: false });
        // Registered for another folder.
        assert_eq!(
            status_at(&PLACE, Some(r#""D:\new\tartarus_driver.exe" tray"#)),
            Status { enabled: true, elsewhere: true }
        );

        // Turned off in Task Manager: counts as off; enabling clears the flag.
        let off = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let err = unsafe {
            RegSetKeyValueW(
                PLACE.root,
                &HSTRING::from(PLACE.approved_key),
                &HSTRING::from(PLACE.value_name),
                REG_BINARY.0,
                Some(off.as_ptr().cast()),
                off.len() as u32,
            )
        };
        assert_eq!(err, ERROR_SUCCESS);
        assert!(!status_at(&PLACE, Some(cmd)).enabled);
        enable_at(&PLACE, cmd).unwrap();
        assert!(status_at(&PLACE, Some(cmd)).enabled);

        disable_at(&PLACE).unwrap();
        assert!(!status_at(&PLACE, Some(cmd)).enabled);
        // Disabling twice is fine.
        disable_at(&PLACE).unwrap();
        cleanup();
    }
}
