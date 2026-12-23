// D-pad / Hyper Response thumb button / wheel / wheel-click input via WinUSB.
// Since v2.0.0 this replaces the Interception kernel filter used before:
// kernel-level anti-cheat flags Interception. (Ported from miko2756's fork of
// open-tartarus-driver, commit 27d31f2.)
//
// winusb\setup-winusb.ps1 binds Microsoft's inbox WinUSB driver to two of the
// Tartarus Pro's USB interfaces, so Windows no longer treats them as a
// keyboard and a mouse:
//   interface 0 (EP 0x81): boot keyboard, 8-byte reports with no report ID:
//       [modifiers, reserved, key1..key6]. The D-pad sends arrow usages
//       0x4F-0x52; the Hyper Response thumb button sends Left Alt (bit 0x04).
//   interface 2 (EP 0x83): mouse, 8-byte reports with no report ID:
//       [buttons, vendor, vendor, wheel (i8), x lo, x hi, y lo, y hi].
//       The same interface carries Razer's 90-byte feature report (the
//       control channel used for the analog unlock and lighting), reached
//       here with class SET_REPORT control transfers.
// Because the OS never sees these as input devices, nothing has to be
// suppressed: this module reads the raw reports and sends exactly what
// config.toml asks for. No third-party kernel driver is involved.
// Interface 1 (analog keys) stays on the normal HID driver.
//
// Without WinUSB set up, nothing here runs: the D-pad, the thumb button and
// the wheel keep their normal Windows behavior (arrows, Alt, scrolling).

use crate::config::DpadKeymap;
use crate::{cfg, dpad, eprintln, hypershift, println, send_key, vkname};
use futures_lite::future::block_on;
use nusb::transfer::{Control, ControlType, Recipient, RequestBuffer};
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_LBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
};

const VID: u16 = 0x1532;
const PID: u16 = 0x0244;
const KEYBOARD_EP: u8 = 0x81;
const MOUSE_EP: u8 = 0x83;
const CONTROL_INTERFACE: u16 = 2;

/// Where the setup script lives, for log messages.
pub const SETUP_HINT: &str = "run winusb\\setup-winusb.bat (as administrator) to enable it";

pub struct WinUsbDevice {
    keyboard: nusb::Interface,
    mouse: nusb::Interface,
}

static DEVICE: OnceLock<Option<WinUsbDevice>> = OnceLock::new();

/// The process-wide WinUSB handles, opened on first use. None when the
/// interfaces aren't bound to WinUSB (or another process already claimed
/// them), in which case the control channel falls back to HID and the
/// D-pad/thumb/wheel keep their normal Windows behavior.
pub fn device() -> Option<&'static WinUsbDevice> {
    DEVICE.get_or_init(open).as_ref()
}

fn open() -> Option<WinUsbDevice> {
    let info = nusb::list_devices().ok()?.find(|d| d.vendor_id() == VID && d.product_id() == PID)?;
    let dev = match info.open() {
        Ok(d) => d,
        Err(e) => {
            println!("[winusb] not in use (could not open device: {e})");
            return None;
        }
    };
    let keyboard = match dev.claim_interface(0) {
        Ok(i) => i,
        Err(e) => {
            println!("[winusb] not in use (interface 0: {e}) — {SETUP_HINT}");
            return None;
        }
    };
    let mouse = match dev.claim_interface(2) {
        Ok(i) => i,
        Err(e) => {
            println!("[winusb] not in use (interface 2: {e})");
            return None;
        }
    };
    println!("[winusb] interfaces 0 and 2 claimed (D-pad, thumb button, wheel, control channel)");
    Some(WinUsbDevice { keyboard, mouse })
}

impl WinUsbDevice {
    /// Same contract as hidapi's send_feature_report: `data[0]` is the report
    /// ID (always 0 on this device) and is not sent on the wire.
    pub fn send_feature_report(&self, data: &[u8]) -> Result<(), String> {
        let payload = data.get(1..).unwrap_or(&[]);
        self.mouse
            .control_out_blocking(
                Control {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request: 0x09,  // SET_REPORT
                    value: 0x0300, // feature report, ID 0
                    index: CONTROL_INTERFACE,
                },
                payload,
                Duration::from_secs(1),
            )
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }
}

/// Starts the D-pad/thumb and wheel reader threads. Returns false (starting
/// nothing) if WinUSB isn't set up.
pub fn spawn_input_threads() -> bool {
    let Some(dev) = device() else {
        return false;
    };
    let keyboard = dev.keyboard.clone();
    let mouse = dev.mouse.clone();
    std::thread::spawn(move || read_loop(keyboard, KEYBOARD_EP, KeyboardState::default(), handle_keyboard_report));
    std::thread::spawn(move || read_loop(mouse, MOUSE_EP, MouseState::default(), handle_mouse_report));
    let c = cfg();
    println!(
        "[winusb] D-pad/thumb/wheel remap running (D-pad -> {}/{}/{}/{}, wheel -> {}/{}, wheel click -> {}, \
         Hyper -> {})",
        vkname::vk_to_name(c.dpad.left),
        vkname::vk_to_name(c.dpad.up),
        vkname::vk_to_name(c.dpad.right),
        vkname::vk_to_name(c.dpad.down),
        vkname::vk_to_name(c.dpad.wheel_up),
        vkname::vk_to_name(c.dpad.wheel_down),
        vkname::vk_to_name(c.dpad.middle_click),
        vkname::vk_to_name(c.hypershift.key),
    );
    true
}

fn read_loop<S>(iface: nusb::Interface, ep: u8, mut state: S, handle: fn(&mut S, &[u8])) {
    let mut queue = iface.interrupt_in_queue(ep);
    for _ in 0..4 {
        queue.submit(RequestBuffer::new(8));
    }
    let mut consecutive_errors = 0u32;
    loop {
        let completion = block_on(queue.next_complete());
        match completion.status {
            Ok(()) => {
                consecutive_errors = 0;
                handle(&mut state, &completion.data);
            }
            Err(e) => {
                consecutive_errors += 1;
                if consecutive_errors == 1 {
                    eprintln!("[winusb] read error on endpoint {ep:#04x}: {e:?}");
                }
                if consecutive_errors > 50 {
                    eprintln!(
                        "[winusb] endpoint {ep:#04x} keeps failing (keypad unplugged?) — restart \
                         tartarus_driver after reconnecting it"
                    );
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        queue.submit(RequestBuffer::reuse(completion.data, 8));
    }
}

// ---------------------------------------------------------------- keyboard

#[derive(Default)]
struct KeyboardState {
    alt_down: bool,
    keys: Vec<u8>,
}

#[derive(Debug, PartialEq)]
enum KeyboardEdge {
    /// Hyper Response thumb button pressed (true) / released.
    Hyper(bool),
    /// A key usage (D-pad arrows) pressed (true) / released.
    Key(u8, bool),
}

const ALT_BITS: u8 = 0x04 | 0x40; // Left Alt | Right Alt

/// The edges one boot-keyboard report means against the previous state:
/// releases before presses, so a D-pad roll from one direction to the next
/// never holds both.
fn keyboard_edges(state: &mut KeyboardState, report: &[u8]) -> Vec<KeyboardEdge> {
    let mut edges = Vec::new();
    if report.len() < 8 {
        return edges;
    }
    let alt_now = report[0] & ALT_BITS != 0;
    if alt_now != state.alt_down {
        state.alt_down = alt_now;
        edges.push(KeyboardEdge::Hyper(alt_now));
    }
    // 0x01 = keyboard rollover error: keep the previous key state.
    if report[2..8].contains(&0x01) {
        return edges;
    }
    let keys_now: Vec<u8> = report[2..8].iter().copied().filter(|&k| k != 0).collect();
    for &k in &state.keys {
        if !keys_now.contains(&k) {
            edges.push(KeyboardEdge::Key(k, false));
        }
    }
    for &k in &keys_now {
        if !state.keys.contains(&k) {
            edges.push(KeyboardEdge::Key(k, true));
        }
    }
    state.keys = keys_now;
    edges
}

/// The configured key for a D-pad arrow usage.
fn dpad_key_for_usage(usage: u8, dpad: &DpadKeymap) -> Option<VIRTUAL_KEY> {
    match usage {
        0x4F => Some(dpad.right),
        0x50 => Some(dpad.left),
        0x51 => Some(dpad.down),
        0x52 => Some(dpad.up),
        _ => None,
    }
}

fn handle_keyboard_report(state: &mut KeyboardState, report: &[u8]) {
    let dpad = &cfg().dpad;
    for edge in keyboard_edges(state, report) {
        match edge {
            KeyboardEdge::Hyper(pressed) => hypershift::on_trigger_edge(pressed),
            KeyboardEdge::Key(usage, pressed) => match dpad_key_for_usage(usage, dpad) {
                Some(vk) => {
                    println!(
                        "[winusb] D-pad {usage:#04x} {} -> {}",
                        if pressed { "DOWN" } else { "UP  " },
                        vkname::vk_to_name(vk)
                    );
                    dpad::dpad_send_test_key(vk, !pressed);
                }
                None => println!("[winusb] unexpected key usage {usage:#04x} on interface 0 (ignored)"),
            },
        }
    }
}

// ------------------------------------------------------------------- mouse

#[derive(Default)]
struct MouseState {
    buttons: u8,
    middle_sent: Option<VIRTUAL_KEY>,
}

#[derive(Debug, PartialEq)]
enum MouseEdge {
    /// Button bit (0 = left, 1 = right, 2 = middle/wheel click, 3/4 = side)
    /// pressed (true) / released.
    Button(u8, bool),
    /// Wheel notches, positive = up.
    Wheel(i8),
}

fn mouse_edges(state: &mut MouseState, report: &[u8]) -> Vec<MouseEdge> {
    let mut edges = Vec::new();
    if report.len() < 4 {
        return edges;
    }
    let buttons = report[0] & 0x1F;
    let changed = buttons ^ state.buttons;
    for bit in 0..5u8 {
        let mask = 1 << bit;
        if changed & mask != 0 {
            edges.push(MouseEdge::Button(bit, buttons & mask != 0));
        }
    }
    state.buttons = buttons;
    let wheel = report[3] as i8;
    if wheel != 0 {
        edges.push(MouseEdge::Wheel(wheel));
    }
    edges
}

fn handle_mouse_report(state: &mut MouseState, report: &[u8]) {
    let dpad = &cfg().dpad;
    for edge in mouse_edges(state, report) {
        match edge {
            MouseEdge::Button(2, pressed) => middle_edge(state, pressed, dpad),
            // Windows no longer sees this interface as a mouse, so pass any
            // other button on as itself.
            MouseEdge::Button(bit, pressed) => {
                let vk = match bit {
                    0 => VK_LBUTTON,
                    1 => VK_RBUTTON,
                    3 => VK_XBUTTON1,
                    _ => VK_XBUTTON2,
                };
                send_key(vk, !pressed);
            }
            MouseEdge::Wheel(notches) => {
                let mapped = if notches > 0 { dpad.wheel_up } else { dpad.wheel_down };
                // One key tap (down + up) per wheel notch.
                for _ in 0..notches.unsigned_abs() {
                    send_key(mapped, false);
                    send_key(mapped, true);
                }
                println!("[winusb] wheel {notches:+} -> {}", vkname::vk_to_name(mapped));
            }
        }
    }
}

fn middle_edge(state: &mut MouseState, pressed: bool, dpad: &DpadKeymap) {
    if pressed {
        let mapped = dpad.middle_click;
        dpad::dpad_send_test_key(mapped, false);
        state.middle_sent = Some(mapped);
        println!("[winusb] wheel click DOWN -> {}", vkname::vk_to_name(mapped));
    } else if let Some(vk) = state.middle_sent.take() {
        // Release the key it was pressed with, even if config changed since.
        dpad::dpad_send_test_key(vk, true);
        println!("[winusb] wheel click UP   -> {}", vkname::vk_to_name(vk));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpad_usages_map_to_the_configured_keys() {
        let dpad = crate::config::DriverConfig::defaults().dpad;
        assert_eq!(dpad_key_for_usage(0x50, &dpad), Some(dpad::DPAD_ARROW_TEST_KEYMAP_LEFT));
        assert_eq!(dpad_key_for_usage(0x52, &dpad), Some(dpad::DPAD_ARROW_TEST_KEYMAP_UP));
        assert_eq!(dpad_key_for_usage(0x4F, &dpad), Some(dpad::DPAD_ARROW_TEST_KEYMAP_RIGHT));
        assert_eq!(dpad_key_for_usage(0x51, &dpad), Some(dpad::DPAD_ARROW_TEST_KEYMAP_DOWN));
        assert_eq!(dpad_key_for_usage(0x04, &dpad), None); // 'A': not a D-pad usage
    }

    #[test]
    fn keyboard_reports_become_hyper_and_key_edges() {
        let mut s = KeyboardState::default();
        // Hyper (Left Alt) down, then up/right held together.
        assert_eq!(keyboard_edges(&mut s, &[0x04, 0, 0, 0, 0, 0, 0, 0]), vec![KeyboardEdge::Hyper(true)]);
        assert_eq!(
            keyboard_edges(&mut s, &[0x04, 0, 0x52, 0x4F, 0, 0, 0, 0]),
            vec![KeyboardEdge::Key(0x52, true), KeyboardEdge::Key(0x4F, true)]
        );
        // Roll to right only and release Hyper: releases come first.
        assert_eq!(
            keyboard_edges(&mut s, &[0, 0, 0x4F, 0, 0, 0, 0, 0]),
            vec![KeyboardEdge::Hyper(false), KeyboardEdge::Key(0x52, false)]
        );
        // A rollover error report changes nothing.
        assert_eq!(keyboard_edges(&mut s, &[0, 0, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01]), vec![]);
        assert_eq!(keyboard_edges(&mut s, &[0; 8]), vec![KeyboardEdge::Key(0x4F, false)]);
        // Short reports are ignored.
        assert_eq!(keyboard_edges(&mut s, &[0x04, 0]), vec![]);
    }

    #[test]
    fn mouse_reports_become_button_and_wheel_edges() {
        let mut s = MouseState::default();
        assert_eq!(mouse_edges(&mut s, &[0x04, 0, 0, 0]), vec![MouseEdge::Button(2, true)]);
        assert_eq!(mouse_edges(&mut s, &[0x04, 0, 0, 1]), vec![MouseEdge::Wheel(1)]);
        assert_eq!(
            mouse_edges(&mut s, &[0x00, 0, 0, 0xFF]),
            vec![MouseEdge::Button(2, false), MouseEdge::Wheel(-1)]
        );
        assert_eq!(mouse_edges(&mut s, &[0x00, 0, 0, 0]), vec![]);
    }
}
