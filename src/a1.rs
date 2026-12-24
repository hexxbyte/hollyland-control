//! Lark A1 receiver (model 6108). It speaks a different protocol from the M2,
//! in HID feature reports that the standard Windows driver carries.
//!
//! Request:  05 03 AA DD cmd len_hi len_lo payload... EF
//! Response: 05 03 BB DD cmd len_hi len_lo payload... checksum

use crate::protocol::{Heartbeat, version};
use anyhow::{Context, Result, bail};
use hidapi::{HidApi, HidDevice};
use std::thread;
use std::time::{Duration, Instant};

const VENDOR: u16 = 0x3547;
const PRODUCT: u16 = 0x0407;
/// The vendor collection that holds feature report 5.
const USAGE_PAGE: u16 = 0xff12;
const REPORT: u8 = 5;
const LEN: usize = 64;

const GET_VERSION: u8 = 13;
const GET_SN: u8 = 18;
const GET_STATUS: u8 = 31;
const STATUS_LEN: usize = 17;

/// Whether this receiver firmware has mic mute: 1.0.1.3 or later, as in the phone app.
pub fn can_mute(firmware: &str) -> bool {
    let parts: Vec<u32> = firmware.split('.').filter_map(|p| p.parse().ok()).collect();
    parts >= vec![1, 0, 1, 3]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Off, weak, medium, strong.
    Noise,
    /// 0 to 5.
    Volume,
    Channel,
    Equalizer,
    Reverb,
    Mute(u8),
    Identify,
    PowerOff,
    Light,
}

/// The settings the M2 does not have: label and choices.
pub const EXTRAS: [(Control, &str, &[&str]); 8] = [
    (Control::Channel, "Channel mode", &["Mono", "Stereo"]),
    (
        Control::Equalizer,
        "Equalizer",
        &["Low", "Bright", "Balanced"],
    ),
    (
        Control::Reverb,
        "Reverb",
        &["Off", "Small", "Medium", "Large"],
    ),
    (Control::Mute(0), "Mute mic 1", &["Off", "On"]),
    (Control::Mute(1), "Mute mic 2", &["Off", "On"]),
    (Control::Identify, "Mic identification", &["Off", "On"]),
    (
        Control::PowerOff,
        "Automatic power off",
        &["After 15 minutes", "Never"],
    ),
    (Control::Light, "Indicator light", &["Off", "On"]),
];

/// The selected choice for `control` in a status reply.
pub fn value(status: &[u8], control: Control) -> u8 {
    let s = |i: usize| status.get(i).copied().unwrap_or(0);
    match control {
        Control::Noise if s(6) == 1 => s(7) + 1,
        Control::Noise => 0,
        Control::Volume => s(8),
        Control::Channel => s(9),
        Control::Equalizer => s(12).saturating_sub(1),
        Control::Reverb if s(13) == 1 => s(14) + 1,
        Control::Reverb => 0,
        Control::Mute(mic) => s(4 + usize::from(mic)),
        Control::Identify => s(15),
        Control::PowerOff => s(10),
        // The device counts 0 as lit.
        Control::Light => u8::from(s(11) == 0),
    }
}

/// The command and payload that select `choice`.
fn setter(status: &[u8], control: Control, choice: u8) -> (u8, Vec<u8>) {
    let s = |i: usize| status.get(i).copied().unwrap_or(0);
    // Switching off keeps the stored level.
    let switched = |level: u8| match choice {
        0 => vec![0, level],
        n => vec![1, n - 1],
    };
    match control {
        Control::Noise => (19, switched(s(7))),
        Control::Volume => (3, vec![choice]),
        Control::Channel => (1, vec![choice]),
        Control::Equalizer => (7, vec![choice + 1]),
        Control::Reverb => (5, switched(s(14))),
        Control::Mute(mic) => (22, vec![mic, choice]),
        Control::Identify => (35, vec![choice]),
        Control::PowerOff => (39, vec![choice]),
        Control::Light => (33, vec![u8::from(choice == 0)]),
    }
}

/// The part of a status reply that both models share.
pub fn heartbeat(status: &[u8]) -> Heartbeat {
    let mic = |i: usize| (status[i] == 1).then_some(status[i + 2]);
    Heartbeat {
        mics: [mic(0), mic(1)],
        noise: value(status, Control::Noise),
        volume: value(status, Control::Volume),
        voice_lock: false,
    }
}

fn request(cmd: u8, payload: &[u8]) -> [u8; LEN] {
    let mut frame = [0u8; LEN];
    frame[..5].copy_from_slice(&[REPORT, 3, 0xAA, 0xDD, cmd]);
    frame[5..7].copy_from_slice(&(payload.len() as u16).to_be_bytes());
    frame[7..7 + payload.len()].copy_from_slice(payload);
    frame[7 + payload.len()] = 0xEF;
    frame
}

/// Returns the payload if `data` is a reply to `cmd`.
fn reply(data: &[u8], cmd: u8) -> Option<&[u8]> {
    if data.len() < 7 || data[..5] != [REPORT, 3, 0xBB, 0xDD, cmd] {
        return None;
    }
    let len = u16::from_be_bytes([data[5], data[6]]) as usize;
    data.get(7..7 + len)
}

pub struct Link {
    device: HidDevice,
}

impl Link {
    pub fn open() -> Result<Option<Link>> {
        let api = HidApi::new()?;
        let Some(info) = api.device_list().find(|d| {
            d.vendor_id() == VENDOR && d.product_id() == PRODUCT && d.usage_page() == USAGE_PAGE
        }) else {
            return Ok(None);
        };
        let device = info
            .open_device(&api)
            .context("cannot open the A1 receiver")?;
        Ok(Some(Link { device }))
    }

    /// Sends a command and waits for the reply that `accept` recognizes.
    fn ask(&self, cmd: u8, payload: &[u8], accept: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>> {
        self.device
            .send_feature_report(&request(cmd, payload))
            .context("USB write failed")?;
        let deadline = Instant::now() + Duration::from_millis(600);
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(30));
            let mut data = [0u8; LEN];
            data[0] = REPORT;
            let n = self
                .device
                .get_feature_report(&mut data)
                .context("USB read failed")?;
            // Until the answer is ready the report holds an older one.
            if let Some(found) = reply(&data[..n], cmd)
                && accept(found)
            {
                return Ok(found.to_vec());
            }
        }
        bail!("the receiver did not answer command {cmd}")
    }

    pub fn status(&self) -> Result<Vec<u8>> {
        self.ask(GET_STATUS, &[], |p| p.len() >= STATUS_LEN)
    }

    /// Firmware version and serial number. 0 = receiver, 1 and 2 = mics.
    pub fn unit(&self, unit: u8) -> (Option<String>, Option<String>) {
        let ours = |p: &[u8]| p.first() == Some(&unit);
        let found = self.ask(GET_VERSION, &[unit], |p| ours(p) || p == [0xff]);
        let version = found.ok().filter(|p| p.len() > 1).map(|p| version(&p[1..]));
        let serial = self.ask(GET_SN, &[unit], ours).ok().map(|p| {
            String::from_utf8_lossy(&p[1..])
                .trim_end_matches('\0')
                .to_string()
        });
        (version, serial)
    }

    pub fn set(&self, control: Control, choice: u8) -> Result<()> {
        let (cmd, payload) = setter(&self.status()?, control, choice);
        let answer = self.ask(cmd, &payload, |p| !p.is_empty())?;
        if answer[0] != 0 {
            bail!("the receiver refused the change");
        }
        // The new value can take a moment to show up in the status.
        for _ in 0..10 {
            if value(&self.status()?, control) == choice {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        bail!("the receiver did not apply the change")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from an A1 receiver, firmware 1.0.3.5: mic 1 only.
    const CAPTURE: [u8; 25] = [
        5, 3, 0xbb, 0xdd, 31, 0, 17, 1, 0, 0x63, 0, 0, 0, 0, 2, 4, 0, 0, 0, 3, 0, 2, 0, 0, 0x0d,
    ];

    #[test]
    fn mute_needs_new_enough_firmware() {
        assert!(can_mute("1.0.3.5"));
        assert!(can_mute("1.0.1.3"));
        assert!(!can_mute("1.0.1.2"));
    }

    #[test]
    fn builds_request() {
        let f = request(19, &[1, 2]);
        assert_eq!(f[..10], [5, 3, 0xAA, 0xDD, 19, 0, 2, 1, 2, 0xEF]);
    }

    #[test]
    fn parses_captured_status() {
        let status = reply(&CAPTURE, GET_STATUS).unwrap();
        let hb = heartbeat(status);
        assert_eq!(hb.mics, [Some(99), None]);
        assert_eq!((hb.noise, hb.volume), (0, 4));
        let extras: Vec<u8> = EXTRAS.iter().map(|e| value(status, e.0)).collect();
        assert_eq!(extras, [0, 2, 0, 0, 0, 0, 0, 1]);
        assert!(reply(&CAPTURE, GET_SN).is_none());
    }

    #[test]
    fn switching_off_keeps_the_level() {
        let status = reply(&CAPTURE, GET_STATUS).unwrap();
        assert_eq!(setter(status, Control::Noise, 0), (19, vec![0, 2]));
        assert_eq!(setter(status, Control::Noise, 1), (19, vec![1, 0]));
        assert_eq!(setter(status, Control::Reverb, 3), (5, vec![1, 2]));
    }
}
