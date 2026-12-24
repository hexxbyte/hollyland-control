//! Hollyland USB command frames, reverse engineered from the HollyAudio app.
//!
//! Request:  AA DD cmd target len_hi len_lo payload... (zero padded to 64 bytes)
//! Response: BB DD cmd target len_hi len_lo payload...  (target = request + 0x40)

pub const FRAME_LEN: usize = 64;

pub const GET_VERSION: u8 = 3;
pub const SET_VOLUME: u8 = 5;
pub const SET_NOISE_LEVEL: u8 = 6;
pub const HEARTBEAT: u8 = 16;
pub const GET_SN: u8 = 21;
/// Toggles noise cancellation. The payload is always 2, for both on and off.
pub const TOGGLE_NOISE: u8 = 25;
pub const SET_VOICE_LOCK: u8 = 52;

pub const RX: u8 = 0x40;
pub const TX1: u8 = 0x41;
pub const TX2: u8 = 0x42;

pub fn request(cmd: u8, target: u8, payload: &[u8]) -> [u8; FRAME_LEN] {
    let mut frame = [0u8; FRAME_LEN];
    frame[..4].copy_from_slice(&[0xAA, 0xDD, cmd, target]);
    frame[4..6].copy_from_slice(&(payload.len() as u16).to_be_bytes());
    frame[6..6 + payload.len()].copy_from_slice(payload);
    frame
}

/// Returns the payload if `data` is the reply to `cmd` sent to `target`.
pub fn reply(data: &[u8], cmd: u8, target: u8) -> Option<&[u8]> {
    if data.len() < 6 || data[..4] != [0xBB, 0xDD, cmd, target + 0x40] {
        return None;
    }
    let len = u16::from_be_bytes([data[4], data[5]]) as usize;
    data.get(6..6 + len)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heartbeat {
    /// Battery percentage of each mic, or None if that mic is not connected.
    pub mics: [Option<u8>; 2],
    /// 0 = off, 1 = weak, 2 = strong.
    pub noise: u8,
    /// 0 to 5.
    pub volume: u8,
    pub voice_lock: bool,
}

pub fn heartbeat(p: &[u8]) -> Option<Heartbeat> {
    if p.len() < 9 {
        return None;
    }
    let mic = |online: u8, battery: u8| (online == 1).then_some(battery);
    Some(Heartbeat {
        mics: [mic(p[0], p[2]), mic(p[1], p[3])],
        noise: p[6],
        volume: p[7],
        voice_lock: p[8] == 1,
    })
}

pub fn version(p: &[u8]) -> String {
    p.iter().map(u8::to_string).collect::<Vec<_>>().join(".")
}

/// A comparable version number: the parts written one after another, as the
/// official app does (2.0.0.35 becomes 20035).
pub fn version_value(version: &str) -> Option<u32> {
    version.replace('.', "").parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_request() {
        let f = request(SET_VOLUME, RX, &[4]);
        assert_eq!(f[..7], [0xAA, 0xDD, 5, 0x40, 0, 1, 4]);
        assert!(f[7..].iter().all(|&b| b == 0));
    }

    #[test]
    fn parses_captured_heartbeat() {
        // Captured from a 6301 receiver, firmware 2.0.0.35.
        let data = [0xbb, 0xdd, 0x10, 0x80, 0, 9, 1, 0, 0x3d, 0, 0, 0, 2, 4, 0];
        let hb = heartbeat(reply(&data, HEARTBEAT, RX).unwrap()).unwrap();
        assert_eq!(hb.mics, [Some(61), None]);
        assert_eq!((hb.noise, hb.volume, hb.voice_lock), (2, 4, false));
    }

    #[test]
    fn rejects_other_replies_and_truncation() {
        let data = [0xbb, 0xdd, 3, 0x81, 0, 4, 2, 1, 0, 0x23];
        assert!(reply(&data, GET_VERSION, RX).is_none());
        assert!(reply(&data[..8], GET_VERSION, TX1).is_none());
        let v = version(reply(&data, GET_VERSION, TX1).unwrap());
        assert_eq!(v, "2.1.0.35");
        assert_eq!(version_value(&v), Some(21035));
    }
}
