// System tray icon for the `tray` subcommand. Runs on its own thread with
// its own hidden window and message loop (an auxiliary thread with its own
// message pump), with a real (invisible) window rather than a message-only
// one, because Shell_NotifyIconW needs an HWND
// that can receive the taskbar callback message and TrackPopupMenu needs a
// window to anchor the popup to.
//
// Double-clicking the icon opens the configui web page (v1.1.0); a right
// click shows the menu. A single left click does nothing.
//
// Menu: "設定を開く" (the default item, in bold) opens the configui web page (assumed already running —
// see run_tray_mode in main.rs, which starts it on its own thread before this
// one) in the default browser; a disabled "バージョン: vX.Y.Z" line for at-a-
// glance version info; "自動アップデート" turns automatic updates on or off
// (a check mark when on; update.rs: a check at start, at most every 6 hours;
// the GitHub page itself is linked from the settings page instead);
// "ログのフォルダーを開く" opens logs\ (run.log) in Explorer;
// "終了" sets the same SHUTDOWN_REQUESTED flag the console Ctrl handler uses,
// so the main analog-read loop exits through its normal cleanup path (force-
// releasing any held key) exactly the same way either shutdown trigger would.

use crate::{eprintln, println, SHUTDOWN_REQUESTED};
use std::sync::atomic::Ordering;
use windows::core::w;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, LoadIconW, LoadImageW, PostQuitMessage,
    RegisterClassExW, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXSMICON, SM_CYSMICON,
    SetForegroundWindow, SetMenuDefaultItem, TrackPopupMenu, TranslateMessage, HICON,
    IDI_APPLICATION, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SW_SHOWNORMAL,
    TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP, WNDCLASSEXW, WS_OVERLAPPED,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const IDM_OPEN_SETTINGS: usize = 1;
const IDM_QUIT: usize = 2;
const IDM_VERSION: usize = 3;
const IDM_AUTO_UPDATE: usize = 4;
const IDM_OPEN_LOGS: usize = 5;
const TRAY_ICON_ID: u32 = 1;
const CLASS_NAME: PCWSTR = w!("TartarusDriverTrayWindowClass");
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMESUSPEND: usize = 0x7;
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;

// The tray window, so the icon can be removed before an automatic restart
// (otherwise a stale icon lingers until the mouse passes over it).
static TRAY_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn remove_icon() {
    let raw = TRAY_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(raw as _),
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// Shows a notification from the tray icon (Windows' toast for it).
pub fn notify(title: &str, text: &str) {
    let raw = TRAY_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(raw as _),
        uID: TRAY_ICON_ID,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    for (dst, src) in nid.szInfoTitle.iter_mut().zip(title.encode_utf16().take(63)) {
        *dst = src;
    }
    for (dst, src) in nid.szInfo.iter_mut().zip(text.encode_utf16().take(255)) {
        *dst = src;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            // Pre-NIM_SETVERSION(4) behavior (which we never opt into): lParam
            // is simply the mouse event code, not packed with anything else.
            let event = lparam.0 as u32;
            if event == WM_LBUTTONDBLCLK {
                open_settings_page();
            } else if event == WM_RBUTTONUP {
                show_context_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xffff {
                IDM_OPEN_SETTINGS => open_settings_page(),
                IDM_OPEN_LOGS => open_log_folder(),
                IDM_AUTO_UPDATE => {
                    let on = !crate::update::load_state(&crate::app_root()).auto;
                    if let Err(e) = crate::update::set_auto(on) {
                        eprintln!("[tray] WARNING: {e}");
                    }
                }
                IDM_QUIT => {
                    println!("[tray] \"終了\"が選択されました。シャットダウンします。");
                    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            // Windows resets USB devices across sleep, which leaves the
            // driver's open handles dead. On resume, reconnect from scratch.
            if wparam.0 == PBT_APMRESUMEAUTOMATIC || wparam.0 == PBT_APMRESUMESUSPEND {
                println!("[tray] Windows resumed from sleep.");
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    crate::request_restart("Windows woke from sleep");
                });
            }
            LRESULT(1)
        }
        WM_DESTROY => {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn show_context_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_SETTINGS, w!("設定を開く (configui)"));
        // In bold: what double-clicking the icon does.
        let _ = SetMenuDefaultItem(menu, IDM_OPEN_SETTINGS as u32, 0);
        let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_LOGS, w!("ログのフォルダーを開く"));
        let version_label = to_wide(&format!("バージョン: v{}", crate::VERSION));
        let _ = AppendMenuW(
            menu,
            MF_STRING | MF_GRAYED | MF_DISABLED,
            IDM_VERSION,
            PCWSTR(version_label.as_ptr()),
        );
        let auto = crate::update::load_state(&crate::app_root()).auto;
        let _ = AppendMenuW(
            menu,
            MF_STRING | if auto { MF_CHECKED } else { Default::default() },
            IDM_AUTO_UPDATE,
            w!("自動アップデート (起動時に確認)"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, IDM_QUIT, w!("終了"));
        let mut point = Default::default();
        let _ = GetCursorPos(&mut point);
        // Undocumented-but-required Win32 gotcha for tray-icon popup menus:
        // without bringing the (invisible) window to the foreground first,
        // TrackPopupMenu's menu can fail to close when the user clicks
        // elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_LEFTALIGN, point.x, point.y, 0, hwnd, None);
    }
}

/// Opens logs\ (run.log, run-before-restart.log) in Explorer, made first if
/// it isn't there yet.
fn open_log_folder() {
    let dir = crate::app_root().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let path = to_wide(&dir.to_string_lossy());
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), PCWSTR(path.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

fn open_settings_page() {
    unsafe {
        // Fire-and-forget: ShellExecuteW's return value here is an HINSTANCE
        // (legacy ABI quirk), not worth inspecting — worst case the browser
        // just doesn't open, which the user notices immediately.
        let _ = ShellExecuteW(None, w!("open"), w!("http://127.0.0.1:7878/"), None, None, SW_SHOWNORMAL);
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn spawn_tray_icon_thread() {
    std::thread::spawn(|| unsafe {
        let hinstance = GetModuleHandleW(None)
            .map(|m| HINSTANCE(m.0))
            .unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            eprintln!("[tray] WARNING: failed to register tray window class; tray icon disabled.");
            return;
        }

        let hwnd = match CreateWindowExW(
            Default::default(),
            CLASS_NAME,
            w!("Tartarus Driver"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("[tray] WARNING: failed to create tray window: {e}; tray icon disabled.");
                return;
            }
        };

        TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

        // The exe's own icon (resource 1, assets/icon.rc) at the small-icon
        // size the tray uses; Windows' plain application icon if it's missing.
        let icon: HICON = LoadImageW(
            hinstance,
            PCWSTR(1 as _),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: icon,
            ..Default::default()
        };
        let tip: Vec<u16> = "Tartarus Driver\0".encode_utf16().collect();
        for (dst, src) in nid.szTip.iter_mut().zip(tip.iter()) {
            *dst = *src;
        }

        if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            eprintln!("[tray] WARNING: failed to add tray icon.");
        } else {
            println!("[tray] トレイアイコンを表示しました。右クリックでメニュー(設定を開く / 終了)。");
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}
