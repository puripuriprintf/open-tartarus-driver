// `emulate` subcommand: a hardware-free debug harness for the analog-key
// hysteresis + keymap + SendInput + Hyper Shift layer-switch logic
// (`process_key_depths`/`force_keyup_on_layer_change` in main.rs).
// Lets that logic — and config.toml's keymap/actuation settings — be
// exercised and watched end-to-end from a terminal without the physical
// Tartarus Pro plugged in at all. Purely additive: never touches HID,
// WinUSB, or the Razer control device (no unlock command, no
// lighting, no D-pad), so it can't need or interfere with any of that.
//
// Not a tick-based loop: real hardware resends every key's depth on every
// report even when nothing changed, but process_key_depths() only reacts to
// a value actually crossing t_on/t_off (see its `pressed_vk[i].is_none()`
// guard), so unchanged depths are inert. That means this can just react to
// one command at a time rather than re-polling a shared array continuously
// — simpler, and behaviorally identical for what this tool is for.

use crate::vkname::binding_to_name;
use crate::{config, eprintln, println, NUM_KEYS};
use std::io::BufRead;
use std::sync::atomic::Ordering;
use std::time::Instant;

fn print_help() {
    println!("Commands (Enter to run, Ctrl+C or \"quit\" to exit):");
    println!("  <N>          tap key N (1-{NUM_KEYS}): DOWN then UP");
    println!("  <N> down     hold key N down until \"<N> up\"");
    println!("  <N> up       release key N");
    println!("  <N> <0-255>  set key N's raw depth directly (test exact t_on/t_off thresholds)");
    println!("  hyper        tap the Hyper Response button: press then release");
    println!("  hyper down   hold the Hyper Response button down until \"hyper up\"");
    println!("  hyper up     release the Hyper Response button");
    println!("  help         show this again");
    println!("  quit         exit");
}

fn parse_key_index(s: &str) -> Option<usize> {
    let n: usize = s.parse().ok()?;
    (1..=NUM_KEYS).contains(&n).then(|| n - 1)
}

fn report_key_state(idx: usize, pressed_vk: &crate::keypad::KeyPad) {
    match pressed_vk[idx] {
        Some(b) => println!("[emulate] key{:02} is now DOWN -> sends \"{}\"", idx + 1, binding_to_name(b)),
        None => println!("[emulate] key{:02} is now up", idx + 1),
    }
}

// One Hyper Response press/release edge: sends the button's assigned key
// through hypershift::on_trigger_edge, exactly like the real driver.
fn fire_hyper_edge(pressed: bool) {
    // v1.1.5: the key of the layer in use (as winusb.rs does).
    crate::hypershift::on_trigger_edge(crate::cfg().hypershift.key[crate::hypershift::current_layer()], pressed);
}

// Runs one line of input, then — ONLY if that moved the active layer back to
// Default (from any other layer), whether through the Hyper button or an
// analog key assigned a layer switch — force-releases every key still
// logically held (force_keyup_on_layer_change), mirroring what run_driver's
// loop does every iteration (main.rs). Not on every transition: a key already
// held when another layer engages (Default -> Layer1) is meant to keep
// sending whatever it was pressed with for the rest of that hold — see
// force_keyup_on_layer_change's call site in main.rs for why. Returns false
// when the emulator should exit.
fn handle_command(
    line: &str,
    depths: &mut [u8; NUM_KEYS],
    pressed_vk: &mut crate::keypad::KeyPad,
    start: Instant,
) -> bool {
    let before = crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst);
    let keep_running = run_command(line, depths, pressed_vk, start);
    let after = crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst);
    if before != 0 && after == 0 {
        crate::force_keyup_on_layer_change(pressed_vk, start, false);
    }
    keep_running
}

fn run_command(
    line: &str,
    depths: &mut [u8; NUM_KEYS],
    pressed_vk: &mut crate::keypad::KeyPad,
    start: Instant,
) -> bool {
    let line = line.trim();
    let mut parts = line.split_whitespace();
    let Some(first) = parts.next() else { return true };

    match first {
        "quit" | "exit" => return false,
        "help" => {
            print_help();
            return true;
        }
        "hyper" => {
            match parts.next() {
                None => {
                    fire_hyper_edge(true);
                    fire_hyper_edge(false);
                }
                Some("down") => fire_hyper_edge(true),
                Some("up") => fire_hyper_edge(false),
                Some(other) => println!(
                    "[emulate] unrecognized \"hyper {other}\" (expected \"down\", \"up\", or nothing for a tap)"
                ),
            }
            return true;
        }
        _ => {}
    }

    let Some(idx) = parse_key_index(first) else {
        println!("[emulate] unrecognized command: \"{line}\" (type \"help\" for the list)");
        return true;
    };
    let layer = crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst) as usize;

    // Every branch below is "set key idx's depth, then run it through the
    // same processing the real driver loop uses" — a tap is just that pair
    // called twice (255 then 0).
    let mut set_depth = |v: u8| {
        depths[idx] = v;
        crate::process_key_depths(depths, layer, pressed_vk, start);
    };
    match parts.next() {
        None => {
            set_depth(255);
            set_depth(0);
        }
        Some("down") => set_depth(255),
        Some("up") => set_depth(0),
        Some(other) => match other.parse::<u16>() {
            Ok(v) if v <= 255 => set_depth(v as u8),
            _ => {
                println!("[emulate] depth must be 0-255 (got \"{other}\")");
                return true;
            }
        },
    }
    report_key_state(idx, pressed_vk);
    true
}

pub fn run_emulator() {
    crate::set_cfg(config::load());

    println!("tartarus_driver emulate mode — no HID device, no WinUSB, no hardware needed.");
    print_help();

    let start = Instant::now();
    let mut depths = [0u8; NUM_KEYS];
    let mut pressed_vk = crate::keypad::KeyPad::new();

    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[emulate] stdin read error: {e}");
                break;
            }
        };
        if !handle_command(&line, &mut depths, &mut pressed_vk, start) {
            break;
        }
    }

    for i in 0..NUM_KEYS {
        if let Some(b) = pressed_vk.forget(i) {
            crate::release_binding(b);
        }
    }
    println!("[emulate] Done.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vkname::KeyBinding;

    #[test]
    fn parse_key_index_accepts_1_to_num_keys_only() {
        assert_eq!(parse_key_index("1"), Some(0));
        assert_eq!(parse_key_index("20"), Some(19));
        assert_eq!(parse_key_index("0"), None);
        assert_eq!(parse_key_index("21"), None);
        assert_eq!(parse_key_index("abc"), None);
    }

    // Exercises handle_command's stateful commands (tap/down/up/explicit
    // depth/hyper) AND layer-switch keys on the analog keys in one test,
    // sequentially, rather than splitting into several independent #[test]s:
    // CONFIG and hypershift's layer state (CURRENT_LAYER) are process-wide
    // statics shared with the rest of the crate, and cargo test runs tests in
    // parallel by default, so multiple tests touching the same shared mutable
    // state could race against each other. Nothing else in the crate's test
    // suite touches either, so this one test owning all of it is safe. (The
    // layer-switch rules themselves are tested on a local
    // hypershift::LayerState in hypershift.rs.)
    #[test]
    fn handle_command_dispatches_tap_hold_depth_and_hyper() {
        // Hyper = LAYER1_HOLD here (the default is LAYER_NEXT since v1.1.4):
        // the checks below are about a held layer.
        let mut hold = crate::config::DriverConfig::defaults();
        hold.hypershift.key = [KeyBinding::plain(crate::vkname::VK_LAYER1_HOLD); crate::MAX_LAYERS];
        crate::set_cfg(hold);
        let start = Instant::now();
        let mut depths = [0u8; NUM_KEYS];
        let mut pressed_vk = crate::keypad::KeyPad::new();

        // Unrecognized/empty input doesn't panic and keeps the loop running.
        assert!(handle_command("bogus", &mut depths, &mut pressed_vk, start));
        assert!(handle_command("", &mut depths, &mut pressed_vk, start));

        // A bare tap presses then releases within the same call.
        assert!(handle_command("5", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_none());

        // "down" holds; "up" releases it.
        assert!(handle_command("5 down", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_some());
        assert!(handle_command("5 up", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_none());

        // An explicit depth crossing t_on presses; below t_off releases.
        assert!(handle_command("5 250", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_some());
        assert!(handle_command("5 0", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_none());

        // Out-of-range depth is rejected without touching state.
        assert!(handle_command("5 300", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_none());

        // "hyper down"/"hyper up" drive CURRENT_LAYER (Hyper = LAYER1_HOLD,
        // set above), and force-release held keys on the change
        // back to Default only (docs/DESIGN.md §6② step 3).
        crate::hypershift::reset_layers();
        assert!(handle_command("hyper down", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 1);
        assert!(handle_command("5 down", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[4].is_some());
        assert!(handle_command("hyper up", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 0);
        assert!(pressed_vk[4].is_none());

        // Regression check: a key already held under Default when Hyper
        // Shift engages must NOT be force-released on that press edge — it
        // keeps sending its Default-layer VK for the rest of the hold
        // (TEST_KEYMAP key05 -> '4'), only getting force-released when the
        // layer returns to Default. An earlier v1.0.5 build force-released
        // on every transition (including this one), which sent both the
        // Default AND Layer1 key back-to-back the instant Hyper Shift
        // engaged (reported as "1 and 6 both get typed" against a real
        // config where key01 was "1"/layer1 "6").
        crate::hypershift::reset_layers();
        assert!(handle_command("5 down", &mut depths, &mut pressed_vk, start));
        let vk_while_default = pressed_vk[4];
        assert!(vk_while_default.is_some());
        assert!(handle_command("hyper down", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 1);
        // Still holding the SAME vk it was pressed with (Default's), not
        // force-released and not re-pressed under Layer1's mapping.
        assert_eq!(pressed_vk[4], vk_while_default);
        assert!(handle_command("hyper up", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 0);
        assert!(pressed_vk[4].is_none()); // NOW force-released, on the return to Default
        assert!(handle_command("5 up", &mut depths, &mut pressed_vk, start)); // physical release, no-op

        // A bare "hyper" tap presses then releases: momentary ends back on
        // Default (0).
        assert!(handle_command("hyper", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 0);

        // v1.1.0: an analog key assigned a layer switch. key01 toggles
        // Layer1 (on both layers, so it can switch back).
        let mut cfg = crate::config::DriverConfig::defaults();
        let toggle = KeyBinding::plain(crate::vkname::VK_LAYER1_TOGGLE);
        cfg.analog.layers[0][0] = toggle;
        cfg.analog.layers[1][0] = toggle;
        crate::set_cfg(cfg);
        crate::hypershift::reset_layers();
        assert!(handle_command("1 down", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 1);
        assert!(handle_command("1 up", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 1); // release is inert
        assert!(handle_command("5 down", &mut depths, &mut pressed_vk, start)); // Layer1's key05
        assert_eq!(pressed_vk[4], Some(KeyBinding::plain(crate::LAYER1_TEST_KEYMAP[4])));
        // Pressing key01 again returns to Default: key05 is force-released,
        // but key01 itself stays held (releasing it would re-press it on the
        // next report and switch straight back to Layer1).
        assert!(handle_command("1 down", &mut depths, &mut pressed_vk, start));
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 0);
        assert!(pressed_vk[4].is_none());
        assert_eq!(pressed_vk[0], Some(toggle));
        assert!(handle_command("1 up", &mut depths, &mut pressed_vk, start));
        assert!(pressed_vk[0].is_none());
        assert_eq!(crate::hypershift::CURRENT_LAYER.load(Ordering::SeqCst), 0);
        assert!(handle_command("5 up", &mut depths, &mut pressed_vk, start));
        crate::set_cfg(crate::config::DriverConfig::defaults());

        // Leave CURRENT_LAYER at a known value (0) for any test run after
        // this one in the same process.
        crate::hypershift::reset_layers();

        // "quit"/"exit" signal the emulator to stop.
        assert!(!handle_command("quit", &mut depths, &mut pressed_vk, start));
        assert!(!handle_command("exit", &mut depths, &mut pressed_vk, start));
    }
}
