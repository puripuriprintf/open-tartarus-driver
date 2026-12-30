// v1.1.0: the Tartarus V2 Pro (experimental, never tried on real hardware).
//
// What this is built on (read 2026-12-25), all from people who looked at a
// real one, firmware 1.2:
//   - secbird's protocol notes (docs/tartarus-v2-pro.md and
//     crates/secbird-core/src/{buttons,stick,commands}.rs at
//     github.com/Jmatt110/secbird, commit af5a7d7, from Synapse USB
//     captures).
//   - OpenRazer pull request #2980 (Razer feature reports go to interface 3
//     only; transaction 0x1F) and issue #2966 (lsusb: interface 1 HID with a
//     48-byte interrupt IN endpoint 0x82, interface 2 a boot keyboard on
//     0x83, interface 3 HID).
//   - opentartarus's README (27 keys in rows of 6, 6, 6, 5, 4; their factory
//     keys).
//
// In "driver mode" (class 0x00 command 0x04, args 03 00, as on the Pro) the
// keypad sends on interface 1:
//   - report 0x0B: 3-byte entries [input, value hi, value lo] for each input
//     away from rest (none = everything at rest). A key's input is its
//     Razer key id (the IBM PC key position number Synapse uses, KEY_IDS);
//     its value 0..65535 is how far it is pushed. The stick is inputs 0xFB
//     (x, right = positive) and 0xFC (y, up = positive), signed,
//     -32767..32767; it is only reported with the stick in 4-way/8-way
//     mode (commands 02:38 and 02:39 below).
//   - report 0x04: the thumb button held, "04 <code>" (0x01 top = Hyper, 0x67
//     middle, 0x68 bottom, 0x69 stick press), "04 00" when let go.
// Its keys still type their factory keys (on interface 2) in driver mode, so
// that interface is bound to WinUSB too and its reports are dropped.
//
// Guessed: which of the 27 key positions has which key id (the ids are
// known, their order is taken from the factory layout, row by row), that the
// value's high byte works as the 0-255 depth the thresholds use, and that a
// report 0x04 can list more than one button at once. winusb.rs logs the first
// reports and any key id not in KEY_IDS, so a real capture can correct this.

use crate::{eprintln, println, ControlChannel, NUM_KEYS};
use std::time::Duration;

pub const REPORT_INPUTS: u8 = 0x0B;
pub const REPORT_THUMBS: u8 = 0x04;
const STICK_X: u8 = 0xFB;
const STICK_Y: u8 = 0xFC;

/// The Razer key id of key01..key27: the factory layout row by row,
/// ` 1 2 3 4 5 / Tab Q W E R T / Caps A S D F G / Shift Z X C V /
/// Ctrl B I Space.
pub const KEY_IDS: [u8; 27] = [
    1, 2, 3, 4, 5, 6, // ` 1 2 3 4 5
    16, 17, 18, 19, 20, 21, // Tab Q W E R T
    30, 31, 32, 33, 34, 35, // Caps Lock A S D F G
    44, 46, 47, 48, 49, // Left Shift Z X C V
    58, 50, 24, 61, // Left Ctrl B I Space
];

/// Codes in report 0x04.
pub const THUMB_TOP: u8 = 0x01;
pub const THUMB_MIDDLE: u8 = 0x67;
pub const THUMB_BOTTOM: u8 = 0x68;
pub const STICK_PRESS: u8 = 0x69;

/// What one report 0x0B says.
#[derive(Debug, PartialEq)]
pub struct Inputs {
    /// 0-255 per key (key01 = index 0); keys not listed are at rest.
    pub depths: [u8; NUM_KEYS],
    /// (x, y), 0 = at rest.
    pub stick: (i16, i16),
    /// Input ids that are neither a known key nor the stick.
    pub unknown: Vec<u8>,
}

pub fn parse_inputs(report: &[u8]) -> Option<Inputs> {
    let (&id, entries) = report.split_first()?;
    if id != REPORT_INPUTS {
        return None;
    }
    let mut out = Inputs { depths: [0; NUM_KEYS], stick: (0, 0), unknown: Vec::new() };
    for e in entries.as_chunks::<3>().0 {
        let value = u16::from_be_bytes([e[1], e[2]]);
        match e[0] {
            0 => {} // padding
            STICK_X => out.stick.0 = value as i16,
            STICK_Y => out.stick.1 = value as i16,
            input => match KEY_IDS.iter().position(|&k| k == input) {
                Some(i) => out.depths[i] = (value >> 8) as u8,
                None => out.unknown.push(input),
            },
        }
    }
    Some(out)
}

/// The thumb buttons held, as report 0x04 lists them; None for another
/// report.
pub fn thumb_codes(report: &[u8]) -> Option<Vec<u8>> {
    let (&id, codes) = report.split_first()?;
    (id == REPORT_THUMBS).then(|| codes.iter().copied().filter(|&c| c != 0).collect())
}

/// The presses (true) and releases one report 0x04 means against the
/// buttons held before: releases first.
pub fn thumb_edges(held: &mut Vec<u8>, now: Vec<u8>) -> Vec<(u8, bool)> {
    let mut edges: Vec<(u8, bool)> = held.iter().filter(|c| !now.contains(c)).map(|&c| (c, false)).collect();
    edges.extend(now.iter().filter(|c| !held.contains(c)).map(|&c| (c, true)));
    *held = now;
    edges
}

// The stick as four keys, like the Pro's D-pad (the same HID usages, so the
// same [dpad] settings): a direction is pressed past 40% of the way and let
// go again under 30%, so it doesn't flicker at the edge.
const STICK_PRESS_AT: i32 = 32767 * 4 / 10;
const STICK_RELEASE_AT: i32 = 32767 * 3 / 10;
pub const USAGE_RIGHT: u8 = 0x4F;
pub const USAGE_LEFT: u8 = 0x50;
pub const USAGE_DOWN: u8 = 0x51;
pub const USAGE_UP: u8 = 0x52;

#[derive(Default)]
pub struct Stick {
    /// right, left, down, up
    held: [bool; 4],
}

impl Stick {
    /// The direction edges (usage, pressed) for the stick at (x, y):
    /// releases first.
    pub fn update(&mut self, (x, y): (i16, i16)) -> Vec<(u8, bool)> {
        let (x, y) = (i32::from(x), i32::from(y));
        let pushed = [x, -x, -y, y];
        let usages = [USAGE_RIGHT, USAGE_LEFT, USAGE_DOWN, USAGE_UP];
        let mut releases = Vec::new();
        let mut presses = Vec::new();
        for i in 0..4 {
            if self.held[i] && pushed[i] < STICK_RELEASE_AT {
                self.held[i] = false;
                releases.push((usages[i], false));
            } else if !self.held[i] && pushed[i] > STICK_PRESS_AT {
                self.held[i] = true;
                presses.push((usages[i], true));
            }
        }
        releases.extend(presses);
        releases
    }
}

// ------------------------------------------------------------------ commands

const TXN: u8 = 0x1F;

/// Sends a command on interface 3 and reads its reply (the 91-byte buffer,
/// report ID first: status at [1], args from [9]).
pub(crate) fn transact(ctrl: &ControlChannel, class: u8, id: u8, args: &[u8]) -> Result<[u8; 91], String> {
    let cmd = crate::build_razer_cmd(TXN, class, id, args);
    ctrl.send_feature_report(&cmd)?;
    std::thread::sleep(Duration::from_millis(5));
    let mut buf = [0u8; 91];
    ctrl.get_feature_report(&mut buf)?;
    if buf[1] != 0x02 || buf[7] != class || buf[8] != id {
        return Err(format!("not accepted (status {:#04x})", buf[1]));
    }
    Ok(buf)
}

/// The stick settings found before driver mode was turned on, put back
/// when the driver quits.
pub struct Saved {
    report_mode: Option<u8>,
    mapping_mode: Option<u8>,
}

/// Turns on driver mode and has the stick reported (8-way mode, the
/// sequence secbird's tray uses), remembering the stick's settings.
pub fn enter_driver_mode(ctrl: &ControlChannel) -> Saved {
    // GET is the command id with bit 7 set; the mapping mode is per
    // on-board profile (1, the one in use).
    let report_mode = transact(ctrl, 0x02, 0xB8, &[0x00]).ok().map(|r| r[9]);
    let mapping_mode = transact(ctrl, 0x02, 0xB9, &[0x01, 0x00]).ok().map(|r| r[10]);
    for (what, class, id, args) in [
        ("driver mode", 0x00, 0x04, &[0x03, 0x00][..]),
        ("stick report mode", 0x02, 0x38, &[0x01][..]),
        ("stick mapping mode", 0x02, 0x39, &[0x01, 0x02][..]),
    ] {
        match transact(ctrl, class, id, args) {
            Ok(_) => println!("[v2pro] {what} set"),
            Err(e) => eprintln!("WARNING: [v2pro] couldn't set the {what}: {e}"),
        }
    }
    Saved { report_mode, mapping_mode }
}

/// Puts the stick settings back and the keypad in its normal mode.
pub fn leave_driver_mode(ctrl: &ControlChannel, saved: &Saved) {
    for (what, class, id, args) in [
        ("stick report mode", 0x02, 0x38, vec![saved.report_mode.unwrap_or(0x00)]),
        ("stick mapping mode", 0x02, 0x39, vec![0x01, saved.mapping_mode.unwrap_or(0x00)]),
        ("normal mode", 0x00, 0x04, vec![0x00, 0x00]),
    ] {
        if let Err(e) = transact(ctrl, class, id, &args) {
            eprintln!("WARNING: [v2pro] couldn't put back the {what}: {e}");
        }
    }
    println!("[v2pro] back in normal mode");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_its_own_id() {
        for (i, id) in KEY_IDS.iter().enumerate() {
            assert!(!KEY_IDS[..i].contains(id));
            assert!(*id != STICK_X && *id != STICK_Y && *id != 0);
        }
    }

    #[test]
    fn input_reports_give_depths_and_the_stick() {
        // secbird's anchors: key 6 is id 06, S (key15) is 0x20, V (key23) 0x31.
        let r = parse_inputs(&[0x0B, 0x06, 0xFF, 0xFF, 0x20, 0x40, 0x00, 0x31, 0x00, 0x80, 0, 0, 0]).unwrap();
        assert_eq!(r.depths[5], 0xFF);
        assert_eq!(r.depths[14], 0x40);
        assert_eq!(r.depths[22], 0x00);
        assert_eq!(r.depths.iter().filter(|&&d| d != 0).count(), 2);
        assert_eq!(r.stick, (0, 0));
        // secbird's stick test vector.
        let r = parse_inputs(&[0x0B, 0xFB, 0xFB, 0x3E, 0xFC, 0x07, 0xB1]).unwrap();
        assert_eq!(r.stick, (-1218, 1969));
        // An id that isn't a key is reported; nothing at all = all at rest.
        assert_eq!(parse_inputs(&[0x0B, 0x99, 0x10, 0x00]).unwrap().unknown, vec![0x99]);
        assert_eq!(parse_inputs(&[0x0B]).unwrap().depths, [0; NUM_KEYS]);
        assert_eq!(parse_inputs(&[0x04, 0x01]), None);
    }

    #[test]
    fn thumb_reports_become_edges() {
        let mut held = Vec::new();
        assert_eq!(thumb_codes(&[0x0B, 1]), None);
        assert_eq!(thumb_edges(&mut held, thumb_codes(&[0x04, THUMB_TOP, 0, 0]).unwrap()), vec![(THUMB_TOP, true)]);
        assert_eq!(
            thumb_edges(&mut held, thumb_codes(&[0x04, THUMB_MIDDLE]).unwrap()),
            vec![(THUMB_TOP, false), (THUMB_MIDDLE, true)]
        );
        assert_eq!(thumb_edges(&mut held, thumb_codes(&[0x04, 0x00]).unwrap()), vec![(THUMB_MIDDLE, false)]);
        assert_eq!(thumb_edges(&mut held, vec![]), vec![]);
    }

    #[test]
    fn the_stick_presses_past_40_percent_and_lets_go_under_30() {
        let mut s = Stick::default();
        assert_eq!(s.update((12000, 0)), vec![]); // 37%: not yet
        assert_eq!(s.update((14000, 0)), vec![(USAGE_RIGHT, true)]);
        assert_eq!(s.update((11000, 0)), vec![]); // 34%: still held
        assert_eq!(s.update((9000, 20000)), vec![(USAGE_RIGHT, false), (USAGE_UP, true)]);
        assert_eq!(s.update((-32767, -32767)), vec![(USAGE_UP, false), (USAGE_LEFT, true), (USAGE_DOWN, true)]);
        assert_eq!(s.update((0, 0)), vec![(USAGE_LEFT, false), (USAGE_DOWN, false)]);
    }
}
