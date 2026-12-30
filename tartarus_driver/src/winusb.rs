// D-pad / Hyper Response thumb button / wheel / wheel-click input via WinUSB.
// Since v1.1.0 this replaces the Interception kernel filter used before:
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
//
// v1.1.0, Tartarus V2 (experimental, see model.rs): the twenty keys are read
// here too and handed to the driver loop as on/off "depths" (DigitalKeys);
// the D-pad, the thumb button and the wheel work as on the Pro. v1.1.2: a
// real one sent nothing on the two interfaces first guessed, so all three
// of its interfaces are claimed and every interrupt IN endpoint they have
// (from the descriptors) is read: interfaces 0 and 1 as boot keyboards,
// 2 as the mouse. The first raw reports of each, and any of a shape this
// file doesn't expect, are logged so a real capture can show what it
// actually sends.
//
// v1.1.0, Tartarus V2 Pro (experimental, see v2pro.rs): interface 1 carries
// its keys' depths, its stick and its thumb buttons (in driver mode), handed
// on as depths, D-pad presses and thumb buttons; interface 2 (its normal
// keyboard output, which keeps typing the factory keys) is only read so
// Windows doesn't get it. Its control channel stays on HID (interface 3).

use crate::config::DpadKeymap;
use crate::vkname::KeyBinding;
use crate::model::Model;
use crate::{cfg, dpad, eprintln, hypershift, println, send_key, v2pro, vkname, NUM_KEYS};
use futures_lite::future::block_on;
use nusb::transfer::{Control, ControlType, Direction, EndpointType, Recipient, RequestBuffer};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_LBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
};

/// An interface's interrupt IN endpoint when its descriptor can't be read
/// (0x81 + interface number, as on the Tartarus Pro).
fn default_ep(interface: u8) -> u8 {
    0x80 | (interface + 1)
}

/// One interface bound to WinUSB and claimed here.
struct Claimed {
    number: u8,
    iface: nusb::Interface,
    /// Its interrupt IN endpoints: (address, max packet size).
    ins: Vec<(u8, usize)>,
}

/// The interrupt IN endpoints of `interface` (alternate setting 0) in the
/// active configuration; the Pro's numbering if it can't be read.
fn interrupt_ins(config: Option<&nusb::descriptors::Configuration>, interface: u8) -> Vec<(u8, usize)> {
    let ins: Vec<(u8, usize)> = config
        .into_iter()
        .flat_map(|c| c.interface_alt_settings())
        .filter(|alt| alt.interface_number() == interface && alt.alternate_setting() == 0)
        .flat_map(|alt| {
            alt.endpoints()
                .filter(|e| e.direction() == Direction::In && e.transfer_type() == EndpointType::Interrupt)
                .map(|e| (e.address(), e.max_packet_size()))
                .collect::<Vec<_>>()
        })
        .collect();
    if ins.is_empty() { vec![(default_ep(interface), 64)] } else { ins }
}

/// Where the setup script lives, for log messages.
pub const SETUP_HINT: &str = "run winusb\\setup-winusb.bat (as administrator) to enable it";

pub struct WinUsbDevice {
    model: Model,
    /// In the order of model.winusb_interfaces() (those that could be
    /// claimed: the first two always are).
    claimed: Vec<Claimed>,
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
    let model = crate::model::current();
    let info =
        nusb::list_devices().ok()?.find(|d| d.vendor_id() == crate::model::VID && d.product_id() == model.pid())?;
    let dev = match info.open() {
        Ok(d) => d,
        Err(e) => {
            println!("[winusb] not in use (could not open device: {e})");
            return None;
        }
    };
    if model.experimental() {
        log_layout(&info, &dev);
    }
    let config = dev.active_configuration().ok();
    let mut claimed = Vec::new();
    for (pos, &number) in model.winusb_interfaces().iter().enumerate() {
        match dev.claim_interface(number) {
            Ok(iface) => claimed.push(Claimed { number, iface, ins: interrupt_ins(config.as_ref(), number) }),
            Err(e) if pos == 0 => {
                println!("[winusb] not in use (interface {number}: {e}) — {SETUP_HINT}");
                return None;
            }
            Err(e) if pos == 1 => {
                println!("[winusb] not in use (interface {number}: {e})");
                return None;
            }
            // Set up by an older version, for fewer interfaces.
            Err(e) => println!(
                "[winusb] {} interface {number} not claimed ({e}): run the WinUSB setup again so it covers this \
                 interface too ({SETUP_HINT})",
                model.name()
            ),
        }
    }
    let numbers: Vec<String> = claimed.iter().map(|c| c.number.to_string()).collect();
    let numbers = numbers.join(" and ");
    if model == Model::Pro {
        println!("[winusb] interfaces {numbers} claimed (D-pad, thumb button, wheel, control channel)");
    } else if model == Model::V2Pro {
        println!("[winusb] {} interfaces {numbers} claimed (keys, stick, thumb buttons)", model.name());
    } else {
        println!(
            "[winusb] {} interfaces {numbers} claimed (keys, D-pad, thumb button, wheel, control channel)",
            model.name()
        );
    }
    if model.experimental() {
        for c in &claimed {
            let eps: Vec<String> = c.ins.iter().map(|(ep, size)| format!("{ep:#04x} ({size} bytes)")).collect();
            println!("[winusb]   interface {}: reading {}", c.number, eps.join(", "));
        }
    }
    Some(WinUsbDevice { model, claimed })
}

/// The keypad's USB layout, for a model whose interfaces are a guess: every
/// interface (with its class: HID 3, protocol 1 = keyboard, 2 = mouse) and
/// every endpoint. A log from a real one shows where its keys really come in.
fn log_layout(info: &nusb::DeviceInfo, dev: &nusb::Device) {
    for i in info.interfaces() {
        println!(
            "[winusb] {} interface {}: class {:#04x} subclass {:#04x} protocol {:#04x}{}",
            info.product_string().unwrap_or("keypad"),
            i.interface_number(),
            i.class(),
            i.subclass(),
            i.protocol(),
            i.interface_string().map(|s| format!(" \"{s}\"")).unwrap_or_default()
        );
    }
    match dev.active_configuration() {
        Ok(config) => {
            for alt in config.interface_alt_settings() {
                let eps: Vec<String> = alt
                    .endpoints()
                    .map(|e| format!("{:#04x} {:?} {} bytes every {}", e.address(), e.transfer_type(), e.max_packet_size(), e.interval()))
                    .collect();
                println!(
                    "[winusb]   interface {} alt {}: class {:#04x}/{:#04x}/{:#04x}, endpoints: {}",
                    alt.interface_number(),
                    alt.alternate_setting(),
                    alt.class(),
                    alt.subclass(),
                    alt.protocol(),
                    if eps.is_empty() { "none".to_string() } else { eps.join(", ") }
                );
            }
        }
        Err(e) => println!("[winusb]   (couldn't read the configuration descriptor: {e})"),
    }
}

/// How many reports came in on any endpoint (all models).
static REPORTS_IN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl WinUsbDevice {
    fn claimed(&self, number: u8) -> Option<&Claimed> {
        self.claimed.iter().find(|c| c.number == number)
    }

    /// The handle the control report goes through: its own interface if
    /// that is claimed, else the second one claimed (as before v1.1.2).
    fn control(&self) -> &nusb::Interface {
        &self.claimed(self.model.control_interface()).unwrap_or(&self.claimed[1]).iface
    }

    /// Every interrupt IN endpoint of one interface: (handle, address, size).
    fn endpoints(&self, number: u8) -> Vec<(nusb::Interface, u8, usize)> {
        self.claimed(number)
            .map(|c| c.ins.iter().map(|&(ep, size)| (c.iface.clone(), ep, size)).collect())
            .unwrap_or_default()
    }

    /// Same contract as hidapi's send_feature_report: `data[0]` is the report
    /// ID (always 0 on this device) and is not sent on the wire.
    pub fn send_feature_report(&self, data: &[u8]) -> Result<(), String> {
        let payload = data.get(1..).unwrap_or(&[]);
        self.control()
            .control_out_blocking(
                Control {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request: 0x09,  // SET_REPORT
                    value: 0x0300, // feature report, ID 0
                    index: self.model.control_interface() as u16,
                },
                payload,
                Duration::from_secs(1),
            )
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }

    /// Reads the 90-byte reply to the last command (GET_REPORT).
    pub fn get_feature_report(&self, buf: &mut [u8]) -> Result<(), String> {
        let n = self
            .control()
            .control_in_blocking(
                Control {
                    control_type: ControlType::Class,
                    recipient: Recipient::Interface,
                    request: 0x01,  // GET_REPORT
                    value: 0x0300, // feature report, ID 0
                    index: self.model.control_interface() as u16,
                },
                buf,
                Duration::from_secs(1),
            )
            .map_err(|e| format!("{e:?}"))?;
        if n < 9 { Err(format!("short reply ({n} bytes)")) } else { Ok(()) }
    }
}

/// Keys read here, for the driver loop.
pub enum KeyInput {
    /// A key of a keypad without analog keys (the Tartarus V2) going down
    /// (true) or up: its index (0 = key01) and state.
    Edge(usize, bool),
    /// Every key's depth now (the Tartarus V2 Pro).
    Depths([u8; NUM_KEYS]),
}
pub type DigitalKeys = Sender<KeyInput>;

/// Starts the D-pad/thumb and wheel reader threads (on the V2 also the keys,
/// sent to `digital`). Returns false (starting nothing) if WinUSB isn't set up.
pub fn spawn_input_threads(digital: Option<DigitalKeys>) -> bool {
    let Some(dev) = device() else {
        return false;
    };
    let model = dev.model;
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = BUTTON_EDGES.set(tx);
    if model.experimental() {
        // A guessed layout: say so in the log if nothing comes in at all.
        let numbers: Vec<String> = dev.claimed.iter().map(|c| c.number.to_string()).collect();
        let numbers = numbers.join(", ");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            if REPORTS_IN.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                println!(
                    "{} [winusb] nothing has come in on interfaces {numbers} in 30 s: if keys were pressed, the \
                     keypad sends them on another interface (see the interface list above)",
                    crate::log_time()
                );
            }
        });
    }
    std::thread::spawn(move || debounce_loop(rx));
    // The first endpoint of each of the first two interfaces, for the Pro
    // and the V2 Pro.
    let first = |pos: usize| {
        let c = &dev.claimed[pos];
        let (ep, size) = c.ins[0];
        (c.iface.clone(), ep, size)
    };
    if model == Model::Pro {
        let (keyboard, kbd_ep, kbd_size) = first(0);
        let (mouse, mouse_ep, mouse_size) = first(1);
        std::thread::spawn(move || read_loop(keyboard, kbd_ep, kbd_size, KeyboardState::default(), handle_keyboard_report));
        std::thread::spawn(move || read_loop(mouse, mouse_ep, mouse_size, MouseState::default(), handle_mouse_report));
    } else if model == Model::V2Pro {
        let (keyboard, kbd_ep, kbd_size) = first(0);
        let (mouse, mouse_ep, mouse_size) = first(1);
        let state = V2ProState {
            depths: [0; NUM_KEYS],
            stick: v2pro::Stick::default(),
            thumbs: Vec::new(),
            digital,
            unknown_ids: Vec::new(),
            raw: RawLog::new("V2 Pro input"),
        };
        std::thread::spawn(move || read_loop(mouse, mouse_ep, mouse_size, state, handle_v2pro_report));
        // Its factory keys: read only so Windows doesn't type them.
        let raw = RawLog::new("V2 Pro keyboard (dropped)");
        std::thread::spawn(move || read_loop(keyboard, kbd_ep, kbd_size, raw, |raw, report| raw.first(report)));
        let c = cfg();
        println!(
            "[winusb] Tartarus V2 Pro remap running (stick -> {}/{}/{}/{}, top thumb -> {}, middle -> {}, \
             bottom -> {}, stick press -> {})",
            vkname::binding_to_name(c.dpad.left),
            vkname::binding_to_name(c.dpad.up),
            vkname::binding_to_name(c.dpad.right),
            vkname::binding_to_name(c.dpad.down),
            vkname::binding_to_name(c.hypershift.key),
            vkname::binding_to_name(c.dpad.thumb_middle),
            vkname::binding_to_name(c.dpad.thumb_bottom),
            vkname::binding_to_name(c.dpad.stick_press),
        );
        return true;
    } else {
        // The V2: every endpoint of its interfaces 0 and 1 as a keyboard,
        // of 2 as the mouse.
        for number in [0, 1] {
            for (iface, ep, size) in dev.endpoints(number) {
                let raw = RawLog::new(format!("interface {number} (endpoint {ep:#04x})"));
                let state = DigitalKeyboardState { keys: Vec::new(), digital: digital.clone(), raw };
                std::thread::spawn(move || read_loop(iface, ep, size, state, handle_digital_keyboard_report));
            }
        }
        for (iface, ep, size) in dev.endpoints(2) {
            let state = (MouseState::default(), RawLog::new(format!("interface 2 (endpoint {ep:#04x}, mouse)")));
            std::thread::spawn(move || read_loop(iface, ep, size, state, handle_digital_mouse_report));
        }
    }
    let c = cfg();
    println!(
        "[winusb] D-pad/thumb/wheel remap running (D-pad -> {}/{}/{}/{}, wheel -> {}/{}, wheel click -> {}, \
         Hyper -> {})",
        vkname::binding_to_name(c.dpad.left),
        vkname::binding_to_name(c.dpad.up),
        vkname::binding_to_name(c.dpad.right),
        vkname::binding_to_name(c.dpad.down),
        vkname::binding_to_name(c.dpad.wheel_up),
        vkname::binding_to_name(c.dpad.wheel_down),
        vkname::binding_to_name(c.dpad.middle_click),
        vkname::binding_to_name(c.hypershift.key),
    );
    true
}

/// Reads `ep` one packet at a time: `size` is its max packet size. (v1.1.2
/// asked for 64 bytes on the V2's 8-byte endpoints, so WinUSB only completed
/// a read once 8 reports had come in, joined into one; v1.1.3 asks for one
/// packet, and still hands a longer completion on packet by packet.)
fn read_loop<S>(iface: nusb::Interface, ep: u8, size: usize, mut state: S, handle: fn(&mut S, &[u8])) {
    let mut queue = iface.interrupt_in_queue(ep);
    for _ in 0..4 {
        queue.submit(RequestBuffer::new(size));
    }
    let mut consecutive_errors = 0u32;
    loop {
        let completion = block_on(queue.next_complete());
        match completion.status {
            Ok(()) => {
                consecutive_errors = 0;
                REPORTS_IN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                for report in packets(&completion.data, size) {
                    handle(&mut state, report);
                }
            }
            Err(e) => {
                consecutive_errors += 1;
                if consecutive_errors == 1 {
                    eprintln!("[winusb] read error on endpoint {ep:#04x}: {e:?}");
                }
                if consecutive_errors > 50 {
                    eprintln!("[winusb] endpoint {ep:#04x} keeps failing (sleep/wake or unplugged)");
                    crate::request_restart("the D-pad/wheel connection was lost");
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        queue.submit(RequestBuffer::reuse(completion.data, size));
    }
}

/// A completion split into its packets (one, normally).
fn packets(data: &[u8], size: usize) -> std::slice::Chunks<'_, u8> {
    data.chunks(size.max(1))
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
fn dpad_key_for_usage(usage: u8, dpad: &DpadKeymap) -> Option<KeyBinding> {
    match usage {
        0x4F => Some(dpad.right),
        0x50 => Some(dpad.left),
        0x51 => Some(dpad.down),
        0x52 => Some(dpad.up),
        _ => None,
    }
}

/// The configured key for a Tartarus V2 Pro thumb button.
fn thumb_key_for_code(code: u8, dpad: &DpadKeymap) -> Option<KeyBinding> {
    match code {
        v2pro::THUMB_MIDDLE => Some(dpad.thumb_middle),
        v2pro::THUMB_BOTTOM => Some(dpad.thumb_bottom),
        v2pro::STICK_PRESS => Some(dpad.stick_press),
        _ => None,
    }
}

fn handle_keyboard_report(state: &mut KeyboardState, report: &[u8]) {
    for edge in keyboard_edges(state, report) {
        match edge {
            KeyboardEdge::Hyper(pressed) => button_edge(Button::Hyper, pressed),
            KeyboardEdge::Key(usage, pressed) if (0x4F..=0x52).contains(&usage) => {
                button_edge(Button::Dpad(usage), pressed)
            }
            KeyboardEdge::Key(usage, _) => {
                println!("[winusb] unexpected key usage {usage:#04x} on interface 0 (ignored)")
            }
        }
    }
}

// ------------------------------------------- keyboard without analog keys
//
// The Tartarus V2 (experimental, see model.rs). Every key is taken to type
// what it types out of the box, so it is found by that: key01..key20 = 1 2
// 3 4 5 / Tab Q W E R / Caps Lock A S D F / Left Shift Z X C / Space — the
// same keys Synapse names the Pro's after — the D-pad = the arrows and the
// thumb button = Left Alt. A keypad whose keys were rebound in its own memory
// (by Synapse) can't be read this way.

/// HID usage -> key index (0 = key01). Modifiers are usages 0xE0-0xE7.
const DIGITAL_KEY_USAGES: [u8; 20] = [
    0x1E, 0x1F, 0x20, 0x21, 0x22, // 1 2 3 4 5
    0x2B, 0x14, 0x1A, 0x08, 0x15, // Tab Q W E R
    0x39, 0x04, 0x16, 0x07, 0x09, // Caps Lock A S D F
    0xE1, 0x1D, 0x1B, 0x06, // Left Shift Z X C
    0x2C, // Space (key20, the thumb key)
];
const USAGE_LEFT_ALT: u8 = 0xE2;
const USAGE_RIGHT_ALT: u8 = 0xE6;

struct DigitalKeyboardState {
    /// Usages held, modifiers included (0xE0 + bit).
    keys: Vec<u8>,
    digital: Option<DigitalKeys>,
    raw: RawLog,
}

#[derive(Debug, PartialEq)]
enum DigitalEdge {
    /// key01.. (index 0..) pressed (true) / released.
    Key(usize, bool),
    Hyper(bool),
    /// A D-pad arrow usage (0x4F-0x52).
    Dpad(u8, bool),
    /// A usage this keypad isn't expected to send.
    Other(u8, bool),
}

/// The 8-byte boot-keyboard part of a report, or None for a report of
/// another shape. A 9-byte report starting with report ID 1 is taken as the
/// same with an ID in front.
fn boot_keyboard_part(report: &[u8]) -> Option<&[u8]> {
    match report.len() {
        8 => Some(report),
        9 if report[0] == 0x01 => Some(&report[1..]),
        _ => None,
    }
}

/// The usages one boot-keyboard report holds, modifiers as 0xE0 + bit; None
/// for a rollover-error report (keep the previous state).
fn usages_held(report: &[u8]) -> Option<Vec<u8>> {
    if report[2..8].contains(&0x01) {
        return None;
    }
    let mut held: Vec<u8> = (0..8u8).filter(|b| report[0] & (1 << b) != 0).map(|b| 0xE0 + b).collect();
    held.extend(report[2..8].iter().copied().filter(|&k| k != 0));
    Some(held)
}

fn digital_edge(usage: u8, pressed: bool) -> DigitalEdge {
    if let Some(i) = DIGITAL_KEY_USAGES.iter().position(|&u| u == usage) {
        DigitalEdge::Key(i, pressed)
    } else if usage == USAGE_LEFT_ALT || usage == USAGE_RIGHT_ALT {
        DigitalEdge::Hyper(pressed)
    } else if (0x4F..=0x52).contains(&usage) {
        DigitalEdge::Dpad(usage, pressed)
    } else {
        DigitalEdge::Other(usage, pressed)
    }
}

/// Releases before presses, as for the Pro's D-pad.
fn digital_edges(keys: &mut Vec<u8>, report: &[u8]) -> Vec<DigitalEdge> {
    let Some(held) = usages_held(report) else { return Vec::new() };
    let mut edges: Vec<DigitalEdge> =
        keys.iter().filter(|k| !held.contains(k)).map(|&k| digital_edge(k, false)).collect();
    edges.extend(held.iter().filter(|k| !keys.contains(k)).map(|&k| digital_edge(k, true)));
    *keys = held;
    edges
}

fn handle_digital_keyboard_report(state: &mut DigitalKeyboardState, report: &[u8]) {
    let Some(boot) = boot_keyboard_part(report) else {
        state.raw.unexpected(report);
        return;
    };
    state.raw.first(report);
    for edge in digital_edges(&mut state.keys, boot) {
        match edge {
            DigitalEdge::Key(i, pressed) => {
                if let Some(tx) = &state.digital {
                    let _ = tx.send(KeyInput::Edge(i, pressed));
                }
            }
            DigitalEdge::Hyper(pressed) => button_edge(Button::Hyper, pressed),
            DigitalEdge::Dpad(usage, pressed) => button_edge(Button::Dpad(usage), pressed),
            DigitalEdge::Other(usage, pressed) => println!(
                "{} [winusb] unexpected key usage {usage:#04x} {} on {} (ignored)",
                crate::log_time(),
                if pressed { "down" } else { "up" },
                state.raw.what
            ),
        }
    }
}

// ------------------------------------------------------------ Tartarus V2 Pro

struct V2ProState {
    /// The depths last handed on.
    depths: [u8; NUM_KEYS],
    stick: v2pro::Stick,
    /// Thumb button codes held.
    thumbs: Vec<u8>,
    digital: Option<DigitalKeys>,
    /// Input ids already logged as unknown.
    unknown_ids: Vec<u8>,
    raw: RawLog,
}

fn handle_v2pro_report(state: &mut V2ProState, report: &[u8]) {
    state.raw.first(report);
    if let Some(inputs) = v2pro::parse_inputs(report) {
        for id in inputs.unknown {
            if !state.unknown_ids.contains(&id) {
                state.unknown_ids.push(id);
                println!(
                    "{} [winusb] V2 Pro: input id {id:#04x} is not a known key (ignored); report: {}",
                    crate::log_time(),
                    hex(report)
                );
            }
        }
        if inputs.depths != state.depths {
            state.depths = inputs.depths;
            if let Some(tx) = &state.digital {
                let _ = tx.send(KeyInput::Depths(inputs.depths));
            }
        }
        for (usage, pressed) in state.stick.update(inputs.stick) {
            button_edge(Button::Dpad(usage), pressed);
        }
    } else if let Some(codes) = v2pro::thumb_codes(report) {
        for (code, pressed) in v2pro::thumb_edges(&mut state.thumbs, codes) {
            let b = if code == v2pro::THUMB_TOP { Button::Hyper } else { Button::Thumb(code) };
            button_edge(b, pressed);
        }
    } else {
        state.raw.unexpected(report);
    }
}

fn handle_digital_mouse_report(state: &mut (MouseState, RawLog), report: &[u8]) {
    if report.len() != 8 {
        state.1.unexpected(report);
        return;
    }
    state.1.first(report);
    handle_mouse_report(&mut state.0, report);
}

/// Logs a keypad's raw reports while its format is a guess: the first few,
/// and up to a limit of any shape the parser doesn't expect.
struct RawLog {
    what: String,
    first: u32,
    unexpected: u32,
}

impl RawLog {
    const FIRST: u32 = 20;
    const UNEXPECTED: u32 = 100;

    fn new(what: impl Into<String>) -> Self {
        RawLog { what: what.into(), first: 0, unexpected: 0 }
    }

    fn first(&mut self, report: &[u8]) {
        if self.first < Self::FIRST {
            self.first += 1;
            println!("{} [winusb] raw {} report: {}", crate::log_time(), self.what, hex(report));
        }
    }

    fn unexpected(&mut self, report: &[u8]) {
        if self.unexpected < Self::UNEXPECTED {
            self.unexpected += 1;
            println!(
                "{} [winusb] {} report of an unexpected shape ({} bytes, ignored): {}",
                crate::log_time(),
                self.what,
                report.len(),
                hex(report)
            );
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------- mouse

#[derive(Default)]
struct MouseState {
    buttons: u8,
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
            MouseEdge::Button(2, pressed) => button_edge(Button::Middle, pressed),
            // Windows no longer sees this interface as a mouse, so pass any
            // other button on as itself.
            // While key depths are being measured nothing is pressed (a
            // release still goes out, for a button held since before).
            MouseEdge::Button(_, true) if crate::configui::input_muted() => {}
            MouseEdge::Button(bit, pressed) => {
                let vk = match bit {
                    0 => VK_LBUTTON,
                    1 => VK_RBUTTON,
                    3 => VK_XBUTTON1,
                    _ => VK_XBUTTON2,
                };
                send_key(vk, !pressed);
            }
            MouseEdge::Wheel(_) if crate::configui::input_muted() => {}
            MouseEdge::Wheel(notches) => {
                let mapped = if notches > 0 { dpad.wheel_up } else { dpad.wheel_down };
                // One key tap (down + up) per wheel notch.
                // (with its modifiers around it, if it has any).
                for _ in 0..notches.unsigned_abs() {
                    crate::press_binding(mapped);
                    crate::release_binding(mapped);
                }
                println!("{} [winusb] wheel {notches:+} -> {}", crate::log_time(), vkname::binding_to_name(mapped));
            }
        }
    }
}

// ------------------------------------------------------- release debouncing
//
// The D-pad's switches chatter when let go: confirmed on real hardware
// (2026-12-23), one release came in as UP/DOWN pairs for ~0.4 s, each
// re-press 2-6 ms after the release before it — far faster than anyone can
// press — so a single press typed the key several times. (A normal keyboard's
// firmware or HID stack filters this; reading the interface directly through
// WinUSB, nothing did.) So a release only counts once the button has stayed
// up for RELEASE_DEBOUNCE; a press arriving sooner is the same press still
// going. Presses are never delayed. The D-pad, Hyper and the wheel click all
// go through this; wheel notches don't.

const RELEASE_DEBOUNCE: Duration = Duration::from_millis(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Button {
    /// A D-pad arrow usage (0x4F-0x52).
    Dpad(u8),
    /// The Hyper Response thumb button.
    Hyper,
    /// The wheel click.
    Middle,
    /// A Tartarus V2 Pro thumb button other than the top one, by its code
    /// in report 0x04 (v2pro.rs).
    Thumb(u8),
}

#[derive(Default)]
struct Debounce {
    down: Vec<Button>,
    /// Releases not yet final, with the time they become final.
    pending: Vec<(Button, Instant)>,
}

#[derive(Debug, PartialEq)]
enum PressOutcome {
    /// A new press: send it.
    Fresh,
    /// Chatter: the button was released less than RELEASE_DEBOUNCE ago, so
    /// it is still the same press (nothing is sent).
    Bounce,
    /// Already down (no release in between): nothing to do.
    AlreadyDown,
}

impl Debounce {
    fn press(&mut self, b: Button) -> PressOutcome {
        if let Some(i) = self.pending.iter().position(|(p, _)| *p == b) {
            self.pending.remove(i);
            return PressOutcome::Bounce;
        }
        if self.down.contains(&b) {
            return PressOutcome::AlreadyDown;
        }
        self.down.push(b);
        PressOutcome::Fresh
    }

    fn release(&mut self, b: Button, now: Instant) {
        if self.down.contains(&b) && !self.pending.iter().any(|(p, _)| *p == b) {
            self.pending.push((b, now + RELEASE_DEBOUNCE));
        }
    }

    /// Releases that became final by `now`, in the order they happened.
    fn expired(&mut self, now: Instant) -> Vec<Button> {
        let mut done = Vec::new();
        self.pending.retain(|&(b, at)| {
            if at <= now {
                done.push(b);
                false
            } else {
                true
            }
        });
        self.down.retain(|b| !done.contains(b));
        done
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.pending.iter().map(|&(_, at)| at).min()
    }
}

static BUTTON_EDGES: OnceLock<Sender<(Button, bool)>> = OnceLock::new();

fn button_edge(b: Button, pressed: bool) {
    if let Some(tx) = BUTTON_EDGES.get() {
        let _ = tx.send((b, pressed));
    }
}

// Runs for the process lifetime on its own thread, so a pending release can
// become final while no new report arrives.
fn debounce_loop(rx: Receiver<(Button, bool)>) {
    let mut debounce = Debounce::default();
    // The key each button's press sent, so its release lifts that same key
    // even if config.toml changed in between.
    let mut sent: HashMap<Button, KeyBinding> = HashMap::new();
    loop {
        let next = match debounce.next_deadline() {
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok((b, true)) => match debounce.press(b) {
                PressOutcome::Fresh => emit(b, true, &mut sent),
                PressOutcome::Bounce => {
                    println!("{} [winusb] {} chatter ignored", crate::log_time(), button_name(b))
                }
                PressOutcome::AlreadyDown => {}
            },
            Ok((b, false)) => debounce.release(b, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        for b in debounce.expired(Instant::now()) {
            emit(b, false, &mut sent);
        }
    }
}

fn button_name(b: Button) -> String {
    match b {
        Button::Dpad(usage) => format!("D-pad {usage:#04x}"),
        Button::Hyper => "Hyper Response".to_string(),
        Button::Middle => "wheel click".to_string(),
        Button::Thumb(v2pro::THUMB_MIDDLE) => "middle thumb button".to_string(),
        Button::Thumb(v2pro::THUMB_BOTTOM) => "bottom thumb button".to_string(),
        Button::Thumb(v2pro::STICK_PRESS) => "stick press".to_string(),
        Button::Thumb(code) => format!("thumb button {code:#04x}"),
    }
}

fn emit(b: Button, pressed: bool, sent: &mut HashMap<Button, KeyBinding>) {
    // v1.1.0: while configui measures key depths, presses do nothing. A
    // release still lifts whatever its press sent before the measuring began.
    if pressed && crate::configui::input_muted() {
        println!("{} [winusb] {} ignored (key depths are being measured)", crate::log_time(), button_name(b));
        return;
    }
    if b == Button::Hyper {
        // Remembered like the other buttons, so a release whose press was
        // ignored is ignored too.
        let binding = if pressed {
            let binding = cfg().hypershift.key;
            sent.insert(b, binding);
            binding
        } else {
            let Some(binding) = sent.remove(&b) else { return };
            binding
        };
        hypershift::on_trigger_edge(binding, pressed);
        return;
    }
    let binding = if pressed {
        let c = cfg();
        let mapped = match b {
            Button::Dpad(usage) => dpad_key_for_usage(usage, &c.dpad),
            Button::Thumb(code) => thumb_key_for_code(code, &c.dpad),
            _ => Some(c.dpad.middle_click),
        };
        let Some(binding) = mapped else {
            println!("{} [winusb] {} DOWN (nothing assigned to it)", crate::log_time(), button_name(b));
            return;
        };
        sent.insert(b, binding);
        binding
    } else {
        let Some(binding) = sent.remove(&b) else { return };
        binding
    };
    println!(
        "{} [winusb] {} {} -> {}",
        crate::log_time(),
        button_name(b),
        if pressed { "DOWN" } else { "UP  " },
        vkname::binding_to_name(binding)
    );
    dpad::dpad_send_test_key(binding, !pressed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpad_usages_map_to_the_configured_keys() {
        let dpad = crate::config::DriverConfig::defaults().dpad;
        assert_eq!(dpad_key_for_usage(0x50, &dpad), Some(KeyBinding::plain(dpad::DPAD_ARROW_TEST_KEYMAP_LEFT)));
        assert_eq!(dpad_key_for_usage(0x52, &dpad), Some(KeyBinding::plain(dpad::DPAD_ARROW_TEST_KEYMAP_UP)));
        assert_eq!(dpad_key_for_usage(0x4F, &dpad), Some(KeyBinding::plain(dpad::DPAD_ARROW_TEST_KEYMAP_RIGHT)));
        assert_eq!(dpad_key_for_usage(0x51, &dpad), Some(KeyBinding::plain(dpad::DPAD_ARROW_TEST_KEYMAP_DOWN)));
        assert_eq!(dpad_key_for_usage(0x04, &dpad), None); // 'A': not a D-pad usage
    }

    #[test]
    fn v2pro_thumb_buttons_map_to_their_settings() {
        let mut dpad = crate::config::DriverConfig::defaults().dpad;
        dpad.thumb_bottom = KeyBinding::plain(windows::Win32::UI::Input::KeyboardAndMouse::VK_F13);
        assert_eq!(thumb_key_for_code(v2pro::THUMB_BOTTOM, &dpad), Some(dpad.thumb_bottom));
        assert_eq!(thumb_key_for_code(v2pro::STICK_PRESS, &dpad), Some(KeyBinding::plain(vkname::VK_NONE)));
        assert_eq!(thumb_key_for_code(0x42, &dpad), None);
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
    fn digital_keypad_reports_become_key_hyper_and_dpad_edges() {
        let mut keys = Vec::new();
        // key01 ('1') and key16 (Left Shift) down.
        assert_eq!(
            digital_edges(&mut keys, &[0x02, 0, 0x1E, 0, 0, 0, 0, 0]),
            vec![DigitalEdge::Key(15, true), DigitalEdge::Key(0, true)]
        );
        // key01 up, thumb (Left Alt) and key20 (Space) down, D-pad up.
        assert_eq!(
            digital_edges(&mut keys, &[0x06, 0, 0x2C, 0x52, 0, 0, 0, 0]),
            vec![
                DigitalEdge::Key(0, false),
                DigitalEdge::Hyper(true),
                DigitalEdge::Key(19, true),
                DigitalEdge::Dpad(0x52, true)
            ]
        );
        // A rollover error changes nothing; an unknown usage is reported.
        assert_eq!(digital_edges(&mut keys, &[0, 0, 1, 1, 1, 1, 1, 1]), vec![]);
        assert_eq!(
            digital_edges(&mut keys, &[0, 0, 0x28, 0, 0, 0, 0, 0]),
            vec![
                DigitalEdge::Key(15, false),
                DigitalEdge::Hyper(false),
                DigitalEdge::Key(19, false),
                DigitalEdge::Dpad(0x52, false),
                DigitalEdge::Other(0x28, true)
            ]
        );
    }

    #[test]
    fn every_digital_key_has_its_own_usage() {
        for (i, u) in DIGITAL_KEY_USAGES.iter().enumerate() {
            assert!(!DIGITAL_KEY_USAGES[..i].contains(u));
            assert!(matches!(digital_edge(*u, true), DigitalEdge::Key(j, true) if j == i));
        }
    }

    #[test]
    fn boot_keyboard_reports_are_found_with_or_without_a_report_id() {
        let r = [0x02, 0, 0x1E, 0, 0, 0, 0, 0];
        assert_eq!(boot_keyboard_part(&r), Some(&r[..]));
        let with_id = [0x01, 0x02, 0, 0x1E, 0, 0, 0, 0, 0];
        assert_eq!(boot_keyboard_part(&with_id), Some(&r[..]));
        assert_eq!(boot_keyboard_part(&[0x04; 16]), None);
        assert_eq!(hex(&[0x0A, 0xFF]), "0A FF");
    }

    #[test]
    fn joined_reports_are_split_into_packets() {
        // From a real Tartarus V2 (v1.1.2, a 64-byte read on its 8-byte
        // endpoint): Space down, up, down, Space + Caps, ...
        let data = [
            0x00, 0x00, 0x2C, 0, 0, 0, 0, 0, //
            0x00, 0x00, 0x00, 0, 0, 0, 0, 0, //
            0x00, 0x00, 0x2C, 0, 0, 0, 0, 0, //
            0x00, 0x00, 0x2C, 0x39, 0, 0, 0, 0,
        ];
        let reports: Vec<&[u8]> = packets(&data, 8).collect();
        assert_eq!(reports.len(), 4);
        assert!(reports.iter().all(|r| boot_keyboard_part(r).is_some()));
        let mut keys = Vec::new();
        let edges: Vec<DigitalEdge> = reports.iter().flat_map(|r| digital_edges(&mut keys, r)).collect();
        assert_eq!(
            edges,
            [
                DigitalEdge::Key(19, true),
                DigitalEdge::Key(19, false),
                DigitalEdge::Key(19, true),
                DigitalEdge::Key(10, true)
            ]
        );
        assert_eq!(packets(&data[..8], 8).count(), 1);
    }

    #[test]
    fn endpoints_follow_the_interface_without_a_descriptor() {
        assert_eq!(default_ep(0), 0x81);
        assert_eq!(default_ep(2), 0x83);
        assert_eq!(interrupt_ins(None, 1), [(0x82, 64)]);
    }

    #[test]
    fn release_chatter_is_one_press() {
        // The real sequence from run.log (2026-12-23): one release that
        // bounced, re-presses 2-6 ms after each release.
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let up = Button::Dpad(0x52);
        let mut d = Debounce::default();
        assert_eq!(d.press(up), PressOutcome::Fresh);
        d.release(up, ms(173));
        assert_eq!(d.expired(ms(175)), vec![]);
        assert_eq!(d.press(up), PressOutcome::Bounce); // 2 ms later: chatter
        d.release(up, ms(177));
        assert_eq!(d.press(up), PressOutcome::Bounce);
        d.release(up, ms(181));
        assert_eq!(d.next_deadline(), Some(ms(181) + RELEASE_DEBOUNCE));
        assert_eq!(d.expired(ms(200)), vec![]);
        assert_eq!(d.expired(ms(211)), vec![up]); // stayed up 30 ms: released
        // A real second press later is a new press.
        assert_eq!(d.press(up), PressOutcome::Fresh);
        assert_eq!(d.press(up), PressOutcome::AlreadyDown);
    }

    #[test]
    fn rolling_between_directions_releases_the_old_one_after_the_wait() {
        let t0 = Instant::now();
        let (up, right) = (Button::Dpad(0x52), Button::Dpad(0x4F));
        let mut d = Debounce::default();
        d.press(up);
        d.release(up, t0);
        assert_eq!(d.press(right), PressOutcome::Fresh); // not delayed
        assert_eq!(d.expired(t0 + RELEASE_DEBOUNCE), vec![up]);
        // A release of something never pressed does nothing.
        d.release(Button::Middle, t0);
        assert_eq!(d.next_deadline(), None);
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
