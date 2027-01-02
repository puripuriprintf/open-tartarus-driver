// `configui` subcommand: a local-only HTTP server (127.0.0.1 only, no
// external network exposure) serving a single-page key-remap editor. Reads
// the current config.toml (or built-in defaults if none exists) on every GET
// so the page always reflects what's actually on disk, and validates +
// overwrites config.toml wholesale on save. Usually a separate process
// invocation (`cargo run --release -- configui`), but `tray` mode also runs
// this same server on its own thread inside the main driver process (see
// run_tray_mode in main.rs) — the two are expected to run at the same time
// in that case. Either way, saving here never needs a restart to take
// effect: a running `tartarus_driver` picks up config.toml changes on its
// own within about a second (v1.0.6 hot-reload, main.rs's run_driver loop).

use crate::config::{ConfigPayload, DriverConfig};
use crate::vkname::key_names_grouped;
use crate::{eprintln, println, NUM_KEYS};
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Response, Server};

const PORT: u16 = 7878;
const ASSET_HTML: &str = include_str!("../assets/configui.html");
// The page before v1.1.0's redesign, served with [configui] ui = "classic".
const CLASSIC_HTML: &str = include_str!("../assets/configui_classic.html");

// Body of GET /api/key-options — the two categories configui.html's key
// picker offers (v1.0.5). Split at the source (vkname::key_names_grouped())
// rather than the page inferring category from name shape, so the page's
// vocabulary can never drift from what the driver actually accepts.
#[derive(Serialize)]
struct KeyOptions {
    none: Vec<String>,
    basic: Vec<String>,
    media: Vec<String>,
    mouse: Vec<String>,
    layer: Vec<String>,
    /// v1.1.0: `basic` split into the groups shown after "Keyboard" is
    /// picked (letters, digits, symbols, ...), in display order.
    keyboard: Vec<KeyboardGroup>,
}

#[derive(Serialize)]
struct KeyboardGroup {
    id: &'static str,
    keys: Vec<String>,
}

// The real payload is at most a few hundred bytes (30ish short key names as
// JSON); 64 KiB is generous headroom while still bounding memory use no
// matter what a caller claims via Content-Length or how much it actually
// sends (see read_body_capped, which caps the READ itself, not just the
// declared length).
const MAX_BODY_BYTES: u64 = 64 * 1024;

// Local-only defense in depth against a malicious webpage abusing the
// browser to POST to this server (CSRF) or DNS-rebinding a hostname to
// 127.0.0.1 to bypass same-origin checks: this server has no auth (it's a
// single-user local tool), so these are the only checks standing between
// "some other tab in your browser" and an unwanted config.toml write. A
// non-browser client (curl, a script) sends neither header, which is
// deliberately still allowed — this is not trying to authenticate the
// caller, only to block the browser-CSRF shape of attack.
fn allowed_host_or_origin(value: &str) -> bool {
    let v = value.trim().trim_end_matches('/');
    v == format!("127.0.0.1:{PORT}")
        || v == format!("localhost:{PORT}")
        || v == format!("http://127.0.0.1:{PORT}")
        || v == format!("http://localhost:{PORT}")
}

fn find_header<'a>(request: &'a tiny_http::Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

// Rejects requests whose Host or Origin header (when present) names
// something other than this server's own address — see the module doc
// comment on allowed_host_or_origin.
fn request_origin_is_trusted(request: &tiny_http::Request) -> bool {
    if let Some(host) = find_header(request, "Host") && !allowed_host_or_origin(host) {
        return false;
    }
    if let Some(origin) = find_header(request, "Origin") && !allowed_host_or_origin(origin) {
        return false;
    }
    true
}

// Reads at most MAX_BODY_BYTES+1 bytes regardless of what Content-Length
// claims, so a lying or absent Content-Length can never cause unbounded
// allocation — the cap is enforced on the actual read, not the declared
// size. Returns Err if the body is (or claims to be) too large.
fn read_body_capped(request: &mut tiny_http::Request) -> Result<String, String> {
    let mut buf = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read request body: {e}"))?;
    if buf.len() as u64 > MAX_BODY_BYTES {
        return Err(format!("request body exceeds {MAX_BODY_BYTES} byte limit"));
    }
    String::from_utf8(buf).map_err(|e| format!("request body is not valid UTF-8: {e}"))
}

// Reads the request body via read_body_capped, or sends the 400 error
// response itself (consuming `request`, since tiny_http::Request::respond
// takes it by value) and returns Err(()). Shared by /api/config and
// /api/language's POST handlers, which otherwise duplicated this exact
// reject-and-respond block for a body that's too large or not valid UTF-8.
// Takes `request` by value and hands it back alongside the body on success
// so the caller can keep using it to send its own eventual response.
fn read_body_or_reject(mut request: tiny_http::Request) -> Result<(String, tiny_http::Request), ()> {
    match read_body_capped(&mut request) {
        Ok(b) => Ok((b, request)),
        Err(e) => {
            respond_ignore_error(
                request.respond(json_response(format!("{{\"ok\":false,\"error\":{e:?}}}"), 400)),
            );
            Err(())
        }
    }
}

// Shared invalid-JSON response for both POST handlers below (identical
// `{"ok":false,"error":"invalid JSON: ..."}` / 400 shape in each).
fn respond_invalid_json(request: tiny_http::Request, e: impl std::fmt::Display) -> std::io::Result<()> {
    request.respond(json_response(
        format!("{{\"ok\":false,\"error\":{:?}}}", format!("invalid JSON: {e}")),
        400,
    ))
}

// Responds after a `ConfigPayload::validate_and_save()` call: `{"ok":true}`
// (plus an optional one-line log, since /api/config logs a save
// confirmation but /api/language doesn't) on success, or the same
// `{"ok":false,"error":...}` / 400 shape (plus an `eprintln!` tagged with
// `error_log_label`) on failure. Shared by both POST handlers below, which
// otherwise duplicated this exact shape apart from their log wording.
fn respond_after_save(
    request: tiny_http::Request,
    result: Result<(), String>,
    success_log: Option<&str>,
    error_log_label: &str,
) -> std::io::Result<()> {
    match result {
        Ok(()) => {
            if let Some(msg) = success_log {
                println!("{msg}");
            }
            request.respond(json_response("{\"ok\":true}".to_string(), 200))
        }
        Err(msg) => {
            eprintln!("configui: {error_log_label}: {msg}");
            request.respond(json_response(format!("{{\"ok\":false,\"error\":{msg:?}}}"), 400))
        }
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static header name/value is always valid ASCII")
}

fn json_response(body: String, status: u16) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
}

// ===========================================================================
// Live actuation calibration (GET/POST /api/calibration/*)
// ===========================================================================
//
// A live view of raw analog depth per key, to help pick sensible t_on/t_off
// values instead of guessing blindly. Runs as a dedicated thread, separate
// from — and possibly concurrent with — the main `tartarus_driver` process's
// own analog-read loop: Windows HID input reports are broadcast to every
// open reader, so a second handle opened here should see the same data
// without disturbing the first (unlike SendInput/writes, which would
// conflict, this is read-only). Only starts reading when the browser asks
// for it (POST .../start), not on every configui launch, since it's an
// active HID poll loop that has no reason to run otherwise.

static CALIBRATION_ACTIVE: AtomicBool = AtomicBool::new(false);
static CALIBRATION_DEPTHS: Mutex<[u8; NUM_KEYS]> = Mutex::new([0u8; NUM_KEYS]);
// The deepest value per key since the page last asked (reset by every GET
// .../live), so the page's observed max can't miss a press shorter than its
// polling interval.
static CALIBRATION_PEAKS: Mutex<[u8; NUM_KEYS]> = Mutex::new([0u8; NUM_KEYS]);

// While depths are being measured the keypad's own input is switched off
// (v1.1.0), so pressing keys to measure them doesn't also type, click or
// switch layers. The driver may be another process (`configui` started on its
// own next to a running driver), so the flag is a named mutex that exists
// for as long as a measurement runs, as well as this process's own atomic.
const CALIBRATION_MUTEX: windows::core::PCWSTR = windows::core::w!("Local\\TartarusCalibrationActive");

/// Closes the measurement mutex when the calibration thread ends, on every
/// return path.
struct CalibrationMarker(windows::Win32::Foundation::HANDLE);

impl CalibrationMarker {
    fn create() -> Option<Self> {
        unsafe { windows::Win32::System::Threading::CreateMutexW(None, false, CALIBRATION_MUTEX).ok().map(Self) }
    }
}

impl Drop for CalibrationMarker {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// True while depths are being measured, in this process or another one. The
/// driver loop asks this about 2000 times a second, so the cross-process check
/// is only redone every 50 ms.
pub(crate) fn input_muted() -> bool {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    if CALIBRATION_ACTIVE.load(Ordering::SeqCst) {
        return true;
    }
    let Ok(mut last) = LAST.lock() else { return false };
    if let Some((at, muted)) = *last
        && at.elapsed() < Duration::from_millis(50)
    {
        return muted;
    }
    let muted = unsafe {
        use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, CALIBRATION_MUTEX) {
            Ok(h) => {
                let _ = windows::Win32::Foundation::CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    };
    *last = Some((Instant::now(), muted));
    muted
}

// Safety net in case the browser tab is closed without clicking "stop":
// the thread gives up on its own after this long rather than polling HID
// forever in the background.
const CALIBRATION_MAX_DURATION: Duration = Duration::from_secs(10 * 60);

// The page asks for the depths many times a second while it shows them. When
// it stops asking (the browser was closed or crashed, the computer slept)
// the measurement ends after this long, and the keypad's input comes back.
const CALIBRATION_POLL_TIMEOUT: Duration = Duration::from_secs(5);
static CALIBRATION_LAST_POLL: Mutex<Option<Instant>> = Mutex::new(None);

fn note_calibration_poll() {
    if let Ok(mut last) = CALIBRATION_LAST_POLL.lock() {
        *last = Some(Instant::now());
    }
}

/// Whether the page has stopped asking for the depths: no poll for longer
/// than `timeout`.
fn calibration_poll_lapsed(last_poll: Option<Instant>, now: Instant, timeout: Duration) -> bool {
    match last_poll {
        Some(at) => now.saturating_duration_since(at) > timeout,
        None => true,
    }
}

#[derive(Serialize)]
struct CalibrationLive {
    active: bool,
    depths: Vec<u8>,
    peaks: Vec<u8>,
}

// Body of POST /api/language — a lightweight sibling to /api/config so
// switching the page's display language doesn't require resubmitting (or
// re-validating) the entire keymap/lighting/etc. form, and doesn't clobber
// any of the user's still-unsaved edits in the browser: it reads the
// currently-saved config.toml fresh, overwrites just the language field, and
// writes it back through the same validated save path as the main form.
#[derive(Deserialize)]
struct LanguagePayload {
    language: String,
}

#[derive(Deserialize)]
struct AutostartPayload {
    enabled: bool,
}

// GET / POST /api/mouse: the cursor keys' speed (config.toml [mouse]), set
// on the Settings page and saved at once, apart from the keymap's Save.
#[derive(Deserialize)]
struct MousePayload {
    speed: u32,
    fast: f32,
    slow: f32,
}

fn mouse_json(m: crate::config::MouseCursor) -> String {
    use crate::config::*;
    serde_json::json!({
        "speed": m.speed, "fast": m.fast, "slow": m.slow,
        "speed_min": MOUSE_SPEED_MIN, "speed_max": MOUSE_SPEED_MAX,
        "fast_min": MOUSE_FAST_MIN, "fast_max": MOUSE_FAST_MAX,
        "slow_min": MOUSE_SLOW_MIN, "slow_max": MOUSE_SLOW_MAX,
    })
    .to_string()
}

// v1.1.0: GET /api/device.
#[derive(Serialize)]
struct DeviceInfo {
    model: Option<crate::model::Model>,
    name: Option<&'static str>,
    analog: bool,
}

impl DeviceInfo {
    fn of(model: Option<crate::model::Model>) -> Self {
        DeviceInfo {
            model,
            name: model.map(|m| m.name()),
            analog: model.is_none_or(|m| m.analog()),
        }
    }
}

// v1.1.0: body of POST /api/winusb (winusb_setup.rs).
#[derive(Deserialize)]
struct WinUsbRequest {
    enabled: bool,
}

// v1.1.0: body of POST /api/presets/{get,save,delete,rename} (presets.rs).
#[derive(Deserialize)]
struct PresetRequest {
    name: String,
    #[serde(default)]
    config: Option<ConfigPayload>,
    #[serde(default)]
    activate: bool,
    // save: replace a preset of that name (Save) rather than refuse (New / Import).
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    to: Option<String>,
}

fn preset_action(action: &str, req: PresetRequest) -> Result<serde_json::Value, String> {
    use serde_json::json;
    match action {
        "get" => {
            let config = crate::presets::get(&req.name)?;
            Ok(json!({ "ok": true, "config": config }))
        }
        "save" => {
            let config = req.config.ok_or("設定が送られていません")?;
            let name = crate::presets::save(&req.name, config, req.activate, req.overwrite)?;
            if req.activate {
                println!("configui: プリセット「{name}」を保存して使い始めました。動作中の tartarus_driver は約1秒以内に反映します。");
            }
            Ok(json!({ "ok": true, "name": name }))
        }
        "delete" => crate::presets::delete(&req.name).map(|_| json!({ "ok": true })),
        "rename" => crate::presets::rename(&req.name, req.to.as_deref().unwrap_or("")).map(|_| json!({ "ok": true })),
        _ => Err("不明な操作です".into()),
    }
}

// Uses main.rs's shared analog_device_infos() filter, but never calls
// std::process::exit on failure — that's fine for the normal driver's
// fail-fast CLI startup, but this runs inside the long-lived configui web
// server, where "Tartarus not plugged in" must fail soft (log a warning,
// leave the server itself running) rather than take the whole page down.
fn try_open_analog_devices(api: &hidapi::HidApi) -> Vec<(i32, hidapi::HidDevice)> {
    crate::analog_device_infos(api)
        .iter()
        .filter_map(|info| {
            let device = info.open_device(api).ok()?;
            let _ = device.set_blocking_mode(false);
            Some((info.interface_number(), device))
        })
        .collect()
}

fn run_calibration_thread() {
    let start = Instant::now();
    let _marker = CalibrationMarker::create();

    let api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("[calibration] WARNING: hidapi init failed: {e}");
            CALIBRATION_ACTIVE.store(false, Ordering::SeqCst);
            return;
        }
    };

    // Best-effort device-mode-3 unlock, in case the main driver isn't
    // already running and nothing else has sent it this session. Harmless
    // to resend if it has (idempotent, confirmed on real hardware).
    if let Some(ctrl) = crate::open_razer_control_device(&api) {
        let cmd = crate::build_razer_cmd(0x01, 0x00, 0x04, &[0x03, 0x00]);
        let _ = ctrl.send_feature_report(&cmd);
    }

    let devices = try_open_analog_devices(&api);
    if devices.is_empty() {
        eprintln!("[calibration] WARNING: Tartarus Pro not found, or no interfaces could be opened.");
        CALIBRATION_ACTIVE.store(false, Ordering::SeqCst);
        return;
    }

    println!(
        "[calibration] Started — press keys on the Tartarus Pro to see live depth values \
         (the keypad's own input is off until this stops)."
    );
    let mut buf = [0u8; 64];
    while CALIBRATION_ACTIVE.load(Ordering::SeqCst) && start.elapsed() < CALIBRATION_MAX_DURATION {
        let last_poll = CALIBRATION_LAST_POLL.lock().map(|l| *l).unwrap_or(None);
        if calibration_poll_lapsed(last_poll, Instant::now(), CALIBRATION_POLL_TIMEOUT) {
            println!("[calibration] The page stopped asking for the depths; ending the measurement.");
            break;
        }
        for (_interface, device) in &devices {
            if let Ok(len) = device.read(&mut buf)
                && len > NUM_KEYS
                && buf[0] == crate::ANALOG_REPORT_ID
                && let Ok(mut depths) = CALIBRATION_DEPTHS.lock()
            {
                depths.copy_from_slice(&buf[1..1 + NUM_KEYS]);
                if let Ok(mut peaks) = CALIBRATION_PEAKS.lock() {
                    for (peak, &d) in peaks.iter_mut().zip(depths.iter()) {
                        *peak = (*peak).max(d);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    CALIBRATION_ACTIVE.store(false, Ordering::SeqCst);
    println!("[calibration] Stopped.");
}

pub fn run_configui_server() {
    // After an automatic reconnect (tray mode) the previous copy may still be
    // letting go of the port for a moment, so try a few times.
    let mut attempt = 0;
    let bound = loop {
        match Server::http(("127.0.0.1", PORT)) {
            Ok(s) => break Ok(s),
            Err(_) if attempt < 10 => {
                attempt += 1;
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => break Err(e),
        }
    };
    let server = match bound {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "configui: 127.0.0.1:{PORT} でローカルサーバーを起動できませんでした: {e} \
                 (他のプロセスがこのポートを使用中の可能性があります)"
            );
            return;
        }
    };
    println!("configui: ブラウザで http://127.0.0.1:{PORT}/ を開いてください (終了はCtrl+C)");

    for request in server.incoming_requests() {
        handle_request(request);
    }
}

fn handle_request(request: tiny_http::Request) {
    if !request_origin_is_trusted(&request) {
        eprintln!(
            "configui: 信頼できないHost/Originからのリクエストを拒否しました \
             (Host={:?}, Origin={:?})",
            find_header(&request, "Host"),
            find_header(&request, "Origin")
        );
        respond_ignore_error(
            request.respond(Response::from_string("Forbidden: untrusted Host/Origin").with_status_code(403)),
        );
        return;
    }

    let method = request.method().clone();
    let url = request.url().to_string();

    let result = match (method, url.as_str()) {
        (Method::Get, "/") => {
            let html = if crate::cfg().configui.ui == "classic" { CLASSIC_HTML } else { ASSET_HTML };
            let lang = crate::config::load().configui.language;
            request.respond(
                Response::from_string(page_in_language(html, &lang))
                    .with_header(header("Content-Type", "text/html; charset=utf-8")),
            )
        }
        (Method::Get, "/api/key-options") => {
            let g = key_names_grouped();
            let keyboard =
                crate::vkname::keyboard_groups().into_iter().map(|(id, keys)| KeyboardGroup { id, keys }).collect();
            let json = serde_json::to_string(&KeyOptions {
                none: g.none,
                basic: g.basic,
                media: g.media,
                mouse: g.mouse,
                layer: g.layer,
                keyboard,
            })
                .unwrap_or_else(|_| "{\"none\":[],\"basic\":[],\"media\":[],\"mouse\":[],\"layer\":[]}".to_string());
            request.respond(json_response(json, 200))
        }
        (Method::Post, "/api/calibration/start") => {
            note_calibration_poll();
            if CALIBRATION_ACTIVE.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                std::thread::spawn(run_calibration_thread);
            }
            request.respond(json_response("{\"ok\":true}".to_string(), 200))
        }
        (Method::Post, "/api/calibration/stop") => {
            CALIBRATION_ACTIVE.store(false, Ordering::SeqCst);
            request.respond(json_response("{\"ok\":true}".to_string(), 200))
        }
        (Method::Get, "/api/calibration/live") => {
            note_calibration_poll();
            let depths = CALIBRATION_DEPTHS.lock().map(|d| *d).unwrap_or([0; NUM_KEYS]);
            // Hand out the peaks since the last poll and start over from the
            // current depths.
            let peaks = CALIBRATION_PEAKS.lock().map(|mut p| std::mem::replace(&mut *p, depths)).unwrap_or(depths);
            let live = CalibrationLive {
                active: CALIBRATION_ACTIVE.load(Ordering::SeqCst),
                depths: depths.to_vec(),
                peaks: peaks.to_vec(),
            };
            let json = serde_json::to_string(&live)
                .unwrap_or_else(|_| "{\"active\":false,\"depths\":[],\"peaks\":[]}".to_string());
            request.respond(json_response(json, 200))
        }
        // v1.1.0: "Press to set" through a keyboard hook (keycapture.rs).
        (Method::Post, "/api/capture/start") => {
            crate::keycapture::start();
            request.respond(json_response("{\"ok\":true}".to_string(), 200))
        }
        (Method::Post, "/api/capture/stop") => {
            crate::keycapture::stop();
            request.respond(json_response("{\"ok\":true}".to_string(), 200))
        }
        (Method::Get, "/api/capture/state") => {
            let json = serde_json::to_string(&crate::keycapture::poll())
                .unwrap_or_else(|_| "{\"active\":false,\"down\":[],\"order\":[],\"unsupported\":null}".to_string());
            request.respond(json_response(json, 200))
        }
        // v1.1.0: start at Windows sign-in (autostart.rs). Changed at once,
        // not with Save: it lives in the registry, not in config.toml.
        // v1.1.0: automatic updates and the previous version (update.rs).
        (Method::Get, "/api/update") => {
            let json = serde_json::to_string(&crate::update::status()).unwrap_or_else(|_| "{}".to_string());
            request.respond(json_response(json, 200))
        }
        (Method::Post, "/api/update/auto") => {
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<AutostartPayload>(&body) {
                Ok(p) => match crate::update::set_auto(p.enabled) {
                    Ok(()) => request.respond(json_response(
                        serde_json::to_string(&crate::update::status()).unwrap_or_else(|_| "{}".to_string()),
                        200,
                    )),
                    Err(e) => {
                        eprintln!("configui: {e}");
                        request.respond(json_response(serde_json::json!({ "error": e }).to_string(), 500))
                    }
                },
                Err(e) => respond_invalid_json(request, e),
            }
        }
        (Method::Post, "/api/update/check") => {
            let json = serde_json::to_string(&crate::update::check_now()).unwrap_or_else(|_| "{}".to_string());
            request.respond(json_response(json, 200))
        }
        (Method::Post, "/api/update/rollback") => match crate::update::rollback() {
            Ok(version) => request.respond(json_response(serde_json::json!({ "version": version }).to_string(), 200)),
            Err(e) => {
                eprintln!("configui: {e}");
                request.respond(json_response(serde_json::json!({ "error": e }).to_string(), 409))
            }
        },
        (Method::Get, "/api/mouse") => {
            let cfg: DriverConfig = crate::config::load();
            request.respond(json_response(mouse_json(cfg.mouse), 200))
        }
        (Method::Post, "/api/mouse") => {
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<MousePayload>(&body) {
                Ok(p) => {
                    let m = crate::config::MouseCursor { speed: p.speed, fast: p.fast, slow: p.slow };
                    match crate::config::save_mouse(m) {
                        Ok(()) => request.respond(json_response(mouse_json(m), 200)),
                        Err(e) => {
                            eprintln!("configui: {e}");
                            request.respond(json_response(serde_json::json!({ "error": e }).to_string(), 400))
                        }
                    }
                }
                Err(e) => respond_invalid_json(request, e),
            }
        }
        (Method::Get, "/api/autostart") => {
            let json = serde_json::to_string(&crate::autostart::status())
                .unwrap_or_else(|_| "{\"enabled\":false,\"elsewhere\":false}".to_string());
            request.respond(json_response(json, 200))
        }
        (Method::Post, "/api/autostart") => {
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<AutostartPayload>(&body) {
                Ok(p) => match crate::autostart::set(p.enabled) {
                    Ok(status) => {
                        println!("configui: Windows 起動時の自動開始を{}にしました", if status.enabled { "オン" } else { "オフ" });
                        let json = serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string());
                        request.respond(json_response(json, 200))
                    }
                    Err(e) => {
                        eprintln!("configui: {e}");
                        request.respond(json_response(format!("{{\"error\":{:?}}}", e), 500))
                    }
                },
                Err(e) => respond_invalid_json(request, e),
            }
        }
        // v1.1.0: WinUSB on/off (winusb_setup.rs). Runs the setup/removal
        // script elevated in the background; the page polls GET for the result.
        (Method::Get, "/api/winusb") => {
            let json = serde_json::to_string(&crate::winusb_setup::status()).unwrap_or_else(|_| "{}".to_string());
            request.respond(json_response(json, 200))
        }
        (Method::Post, "/api/winusb") => {
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<WinUsbRequest>(&body) {
                Ok(p) => {
                    let action =
                        if p.enabled { crate::winusb_setup::Action::Install } else { crate::winusb_setup::Action::Remove };
                    match crate::winusb_setup::start(action) {
                        Ok(status) => request.respond(json_response(
                            serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string()),
                            200,
                        )),
                        Err(e) => {
                            eprintln!("configui: {e}");
                            request.respond(json_response(serde_json::json!({ "error": e }).to_string(), 409))
                        }
                    }
                }
                Err(e) => respond_invalid_json(request, e),
            }
        }
        (Method::Get, "/api/presets") => match crate::presets::list() {
            Ok(list) => request.respond(json_response(serde_json::to_string(&list).unwrap_or_else(|_| "{}".into()), 200)),
            Err(e) => {
                eprintln!("configui: {e}");
                request.respond(json_response(serde_json::json!({ "ok": false, "error": e }).to_string(), 500))
            }
        },
        (Method::Post, path) if path.starts_with("/api/presets/") => {
            let action = path["/api/presets/".len()..].to_string();
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<PresetRequest>(&body) {
                Ok(req) => match preset_action(&action, req) {
                    Ok(v) => request.respond(json_response(v.to_string(), 200)),
                    Err(e) => {
                        eprintln!("configui: プリセット: {e}");
                        request.respond(json_response(serde_json::json!({ "ok": false, "error": e }).to_string(), 400))
                    }
                },
                Err(e) => respond_invalid_json(request, e),
            }
        }
        (Method::Get, "/api/version") => {
            // The pid tells the page a restarted driver apart (same version).
            let json = serde_json::json!({ "version": crate::VERSION, "pid": std::process::id() });
            request.respond(json_response(json.to_string(), 200))
        }
        // v1.1.4: the Settings tab's "Restart" button (tray driver only).
        (Method::Get, "/api/restart") => {
            let available = crate::update::IN_TRAY.load(std::sync::atomic::Ordering::SeqCst);
            request.respond(json_response(serde_json::json!({ "available": available }).to_string(), 200))
        }
        (Method::Post, "/api/restart") => match crate::restart_from_settings() {
            Ok(()) => request.respond(json_response(serde_json::json!({ "ok": true }).to_string(), 200)),
            Err(e) => {
                eprintln!("configui: {e}");
                request.respond(json_response(serde_json::json!({ "error": e }).to_string(), 409))
            }
        },
        // v1.1.0: which keypad is plugged in, so the page can fit itself to
        // it (null when none is).
        (Method::Get, "/api/device") => {
            let json = serde_json::to_string(&DeviceInfo::of(crate::model::detect()))
                .unwrap_or_else(|_| "{\"model\":null}".to_string());
            request.respond(json_response(json, 200))
        }
        (Method::Get, "/api/config") => {
            let cfg: DriverConfig = crate::config::load();
            let payload = ConfigPayload::from_driver_config(&cfg);
            match serde_json::to_string(&payload) {
                Ok(json) => request.respond(json_response(json, 200)),
                Err(e) => request.respond(json_response(format!("{{\"error\":{:?}}}", e.to_string()), 500)),
            }
        }
        (Method::Post, "/api/config") => {
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<ConfigPayload>(&body) {
                Ok(payload) => respond_after_save(
                    request,
                    payload.validate_and_save(),
                    Some(
                        "configui: config.toml を更新しました。動作中の tartarus_driver は約1秒以内に自動で新しい割り当てを反映します。",
                    ),
                    "保存エラー",
                ),
                Err(e) => respond_invalid_json(request, e),
            }
        }
        (Method::Post, "/api/language") => {
            let Ok((body, request)) = read_body_or_reject(request) else { return };
            match serde_json::from_str::<LanguagePayload>(&body) {
                Ok(lang) => {
                    let cfg: DriverConfig = crate::config::load();
                    let mut payload = ConfigPayload::from_driver_config(&cfg);
                    payload.language = lang.language;
                    respond_after_save(request, payload.validate_and_save(), None, "言語設定の保存エラー")
                }
                Err(e) => respond_invalid_json(request, e),
            }
        }
        _ => request.respond(Response::from_string("Not Found").with_status_code(404)),
    };
    respond_ignore_error(result);
}

// v1.1.4: the page as served says the language chosen in config.toml in its
// <html lang>, not always "en". The page switches its text by script once
// it has loaded, but browsers decide whether to offer a translation from the
// page as it first arrives (Firefox goes by <html lang>; translate="no" is
// only honored by Chrome), so a Japanese page marked "en" got the offer.
fn page_in_language(html: &str, lang: &str) -> String {
    if lang == "ja" {
        html.replacen("<html lang=\"en\"", "<html lang=\"ja\"", 1)
    } else {
        html.to_string()
    }
}

// The HTTP client disconnecting mid-response is not something this local
// single-user tool needs to handle specially; log and move on to the next
// request rather than crashing the server loop.
fn respond_ignore_error(result: std::io::Result<()>) {
    if let Err(e) = result {
        eprintln!("configui: レスポンス送信に失敗しました(クライアント切断など): {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_is_served_in_the_configured_language() {
        for html in [ASSET_HTML, CLASSIC_HTML] {
            assert!(html.contains("<html lang=\"en\""));
            let ja = page_in_language(html, "ja");
            assert!(ja.contains("<html lang=\"ja\""));
            assert!(!ja.contains("<html lang=\"en\""));
            assert_eq!(page_in_language(html, "en"), html);
        }
    }

    #[test]
    fn device_info_tells_the_page_what_is_plugged_in() {
        let v2 = serde_json::to_value(DeviceInfo::of(Some(crate::model::Model::V2))).unwrap();
        assert_eq!(v2, serde_json::json!({"model": "v2", "name": "Tartarus V2", "analog": false}));
        let pro = serde_json::to_value(DeviceInfo::of(Some(crate::model::Model::Pro))).unwrap();
        assert_eq!(pro, serde_json::json!({"model": "pro", "name": "Tartarus Pro", "analog": true}));
        let none = serde_json::to_value(DeviceInfo::of(None)).unwrap();
        assert_eq!(none, serde_json::json!({"model": null, "name": null, "analog": true}));
    }

    #[test]
    fn the_measurement_ends_once_the_page_stops_asking() {
        let now = Instant::now();
        let timeout = Duration::from_secs(5);
        assert!(!calibration_poll_lapsed(Some(now), now, timeout));
        assert!(!calibration_poll_lapsed(Some(now), now + Duration::from_secs(5), timeout));
        assert!(calibration_poll_lapsed(Some(now), now + Duration::from_millis(5001), timeout));
        assert!(calibration_poll_lapsed(None, now, timeout));
    }

    #[test]
    fn input_is_muted_while_the_measurement_marker_exists() {
        // Seen through the named mutex, as a driver in another process would.
        assert!(!input_muted());
        let marker = CalibrationMarker::create().expect("create the marker");
        std::thread::sleep(Duration::from_millis(60));
        assert!(input_muted());
        drop(marker);
        std::thread::sleep(Duration::from_millis(60));
        assert!(!input_muted());
    }
}
