// v1.1.0: which keypad is plugged in — the Tartarus Pro or the Tartarus V2
// (v1.1.4: tried on a real one). The Tartarus V2 Pro was supported as an
// experiment in v1.1.0-v1.1.3; v1.1.4 dropped it.
//
// What the V2 support is built on (OpenRazer's driver, razerkbd_driver.c /
// razercommon.h, read 2026-12-25):
//   - PID 0x022B ("USB_DEVICE_ID_RAZER_TARTARUS_V2").
//   - Lighting: the same group as the Tartarus Pro in every matrix-effect
//     function (class 0x0F, VARSTORE + BACKLIGHT_LED, transaction 0x1F), so
//     lighting.rs sends it the very same commands.
//   - Its profile LEDs (red/green/blue) are class 0x03 set-LED-state with
//     VARSTORE, transaction 0xFF. Not used here: the layer indicator takes
//     the V2 to have the Pro's side lamps (matrix LED 0x0B), untested.
//   - The control report goes to report index (wIndex) 1, not the Pro's 2:
//     taken here as USB interface 1.
//   - Keys are digital (no analog depth), and arrive as an ordinary keyboard.
// Guessed: interface 0 is a boot keyboard carrying all keys, the D-pad and
// the thumb button (sending what they type out of the box, as the Pro's
// Synapse names say: key01 = 1 ... key20 = Space, thumb = Left Alt).
// v1.1.2: a real one's device list showed three interfaces, 2 being its
// mouse (the wheel), and with 0 and 1 on WinUSB nothing came in when keys
// were pressed. So all three are now read through WinUSB, and winusb.rs
// logs the layout and the first raw reports of each so a real capture can
// show where the keys really are.

use serde::Serialize;
use std::sync::atomic::{AtomicU8, Ordering};

pub const VID: u16 = 0x1532;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Pro,
    V2,
}

impl Model {
    /// Preferred first when both are plugged in.
    pub const ALL: [Model; 2] = [Model::Pro, Model::V2];

    pub fn pid(self) -> u16 {
        match self {
            Model::Pro => 0x0244,
            Model::V2 => 0x022B,
        }
    }

    pub fn from_pid(pid: u16) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.pid() == pid)
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::Pro => "Tartarus Pro",
            Model::V2 => "Tartarus V2",
        }
    }

    /// Analog keys (depth per key) rather than plain on/off keys.
    pub fn analog(self) -> bool {
        self != Model::V2
    }

    /// The interfaces bound to WinUSB. On the Pro the boot keyboard and the
    /// mouse (which also carries the control channel); on the V2 all three
    /// (v1.1.2: where its keys come in isn't known yet, so every one is read
    /// and logged, see winusb.rs).
    pub fn winusb_interfaces(self) -> &'static [u8] {
        match self {
            Model::Pro => &[0, 2],
            Model::V2 => &[0, 1, 2],
        }
    }

    /// The interface Razer's 90-byte control report goes to.
    pub fn control_interface(self) -> u8 {
        match self {
            Model::V2 => 1, // OpenRazer's report index (see the top)
            Model::Pro => 2,
        }
    }

    /// Windows' hardware id of one of its interfaces, e.g.
    /// `USB\VID_1532&PID_0244&MI_02`.
    pub fn hardware_id(self, interface: u8) -> String {
        format!("USB\\VID_{VID:04X}&PID_{:04X}&MI_{interface:02}", self.pid())
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The keypad plugged in now (read from the USB device list, so it works
/// whichever driver its interfaces use). The Pro wins if both are.
pub fn detect() -> Option<Model> {
    let pids: Vec<u16> = nusb::list_devices().ok()?.filter(|d| d.vendor_id() == VID).map(|d| d.product_id()).collect();
    pick(&pids)
}

fn pick(pids: &[u16]) -> Option<Model> {
    let found: Vec<Model> = pids.iter().filter_map(|&p| Model::from_pid(p)).collect();
    Model::ALL.into_iter().find(|m| found.contains(m))
}

/// The keypad this driver is running for (the Pro until set).
pub fn current() -> Model {
    match CURRENT.load(Ordering::SeqCst) {
        2 => Model::V2,
        _ => Model::Pro,
    }
}

pub fn set_current(m: Model) {
    CURRENT.store(
        match m {
            Model::Pro => 1,
            Model::V2 => 2,
        },
        Ordering::SeqCst,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_found_by_pid_and_the_pro_wins() {
        assert_eq!(Model::from_pid(0x0244), Some(Model::Pro));
        assert_eq!(Model::from_pid(0x022B), Some(Model::V2));
        assert_eq!(Model::from_pid(0x0217), None); // BlackWidow X Ultimate, not a Tartarus
        assert_eq!(pick(&[0x0084, 0x022B]), Some(Model::V2));
        assert_eq!(pick(&[0x022B, 0x0244]), Some(Model::Pro));
        assert_eq!(pick(&[0x0084]), None);
        assert_eq!(Model::from_pid(0x02EB), None); // the Tartarus V2 Pro: dropped in v1.1.4
        assert_eq!(pick(&[0x02EB, 0x022B]), Some(Model::V2));
        assert!(Model::Pro.analog() && !Model::V2.analog());
    }

    #[test]
    fn interfaces_and_hardware_ids() {
        assert_eq!(Model::Pro.control_interface(), 2);
        assert_eq!(Model::V2.control_interface(), 1);
        assert_eq!(Model::Pro.hardware_id(2), "USB\\VID_1532&PID_0244&MI_02");
        assert_eq!(Model::V2.hardware_id(0), "USB\\VID_1532&PID_022B&MI_00");
        assert_eq!(Model::V2.winusb_interfaces(), [0, 1, 2]);
    }
}
