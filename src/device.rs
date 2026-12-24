//! USB link to the receiver. All transfers happen on one worker thread.

use crate::a1;
use crate::protocol::{self as p, Heartbeat};
use anyhow::{Context, Result, anyhow, bail};
use nusb::transfer::{Buffer, In, Interrupt, Out};
use nusb::{Endpoint, MaybeFuture};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const VENDOR: u16 = 0x3547;
/// Lark M2 receivers (model 6301): mobile and camera, two hardware generations.
const PRODUCTS: [u16; 4] = [7, 8, 32, 33];
const CAMERA_PRODUCTS: [u16; 2] = [8, 33];
/// First firmware on which the official app offers volume lock and noise on/off.
const NEW_FIRMWARE: u32 = 20031;
const POLL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy)]
pub enum Command {
    /// 0 = off, 1 = weak, 2 = strong.
    Noise(u8),
    /// 0 to 5.
    Volume(u8),
    VoiceLock(bool),
    /// A choice on the A1, whose settings differ from the M2's.
    A1(a1::Control, u8),
}

#[derive(Debug, Clone, Default)]
pub struct Unit {
    pub version: Option<String>,
    pub serial: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub connected: bool,
    /// Why the receiver could not be opened, if it could not.
    pub problem: Option<String>,
    pub heartbeat: Option<Heartbeat>,
    /// Receiver, mic 1, mic 2.
    pub units: [Unit; 3],
    pub has_voice_lock: bool,
    pub has_noise_switch: bool,
    /// The A1's status reply, if the receiver is an A1.
    pub a1: Option<Vec<u8>>,
    /// Commands finished, so the window knows when its choices are confirmed.
    pub done: u64,
    /// Latest command failure, with a counter so repeats are announced too.
    pub error: (u64, String),
}

pub struct Device {
    pub state: Arc<Mutex<Snapshot>>,
    commands: Sender<Command>,
    sent: std::cell::Cell<u64>,
}

impl Device {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let (commands, rx) = channel();
        let shared = state.clone();
        thread::spawn(move || worker(&shared, &rx));
        Device {
            state,
            commands,
            sent: 0.into(),
        }
    }

    pub fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            self.sent.set(self.sent.get() + 1);
        }
    }

    pub fn sent(&self) -> u64 {
        self.sent.get()
    }
}

/// Whichever receiver is plugged in.
enum Link {
    M2(M2),
    A1(a1::Link),
}

impl Link {
    fn open() -> Result<Option<Link>> {
        let m2 = M2::open();
        if let Ok(Some(link)) = m2 {
            return Ok(Some(Link::M2(link)));
        }
        match a1::Link::open()? {
            Some(link) => Ok(Some(Link::A1(link))),
            None => m2.map(|_| None),
        }
    }

    fn poll(&mut self, state: &Mutex<Snapshot>) -> Result<()> {
        match self {
            Link::M2(link) => link.poll(state),
            Link::A1(link) => poll_a1(link, state),
        }
    }

    fn run(&mut self, command: Command) -> Result<()> {
        match (self, command) {
            (Link::A1(link), Command::A1(control, choice)) => link.set(control, choice),
            (Link::M2(link), command) => link.run(command),
            _ => bail!("the receiver was changed; try again"),
        }
    }
}

fn poll_a1(link: &a1::Link, state: &Mutex<Snapshot>) -> Result<()> {
    let status = link.status()?;
    let hb = a1::heartbeat(&status);
    let (old, mut units) = {
        let s = state.lock().unwrap();
        (s.heartbeat, s.units.clone())
    };
    for (i, unit) in units.iter_mut().enumerate() {
        let online = i == 0 || hb.mics[i - 1].is_some();
        let was_online = old.is_some_and(|h| i == 0 || h.mics[i - 1].is_some());
        if !online {
            *unit = Unit::default();
        } else if !was_online || unit.version.is_none() {
            let (version, serial) = link.unit(i as u8);
            *unit = Unit { version, serial };
        }
    }

    let mut s = state.lock().unwrap();
    s.connected = true;
    s.problem = None;
    s.heartbeat = Some(hb);
    s.units = units;
    s.has_noise_switch = true;
    s.has_voice_lock = false;
    s.a1 = Some(status);
    Ok(())
}

struct M2 {
    output: Endpoint<Interrupt, Out>,
    input: Endpoint<Interrupt, In>,
    product: u16,
}

impl M2 {
    fn open() -> Result<Option<M2>> {
        let Some(info) = nusb::list_devices()
            .wait()?
            .find(|d| d.vendor_id() == VENDOR && PRODUCTS.contains(&d.product_id()))
        else {
            return Ok(None);
        };
        let device = info.open().wait().context("cannot open the receiver")?;
        let interface = device.claim_interface(0).wait().context(
            "cannot claim the receiver's control interface. It needs the WinUSB driver \
             (see README), and only one program can use it at a time",
        )?;
        Ok(Some(M2 {
            output: interface.endpoint(0x03)?,
            input: interface.endpoint(0x82)?,
            product: info.product_id(),
        }))
    }

    /// Sends a command and waits for the matching reply.
    fn ask(&mut self, cmd: u8, target: u8, payload: &[u8]) -> Result<Vec<u8>> {
        let frame = p::request(cmd, target, payload).to_vec();
        self.output
            .transfer_blocking(Buffer::from(frame), Duration::from_secs(1))
            .into_result()
            .context("USB write failed")?;
        let deadline = Instant::now() + Duration::from_millis(600);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let done = self
                .input
                .transfer_blocking(Buffer::new(p::FRAME_LEN), left);
            match done.into_result() {
                Ok(data) => {
                    if let Some(payload) = p::reply(&data, cmd, target) {
                        return Ok(payload.to_vec());
                    }
                }
                Err(nusb::transfer::TransferError::Cancelled) => break,
                Err(e) => return Err(anyhow!("USB read failed: {e}")),
            }
        }
        bail!("the receiver did not answer command {cmd}")
    }

    fn heartbeat(&mut self) -> Result<Heartbeat> {
        let reply = self.ask(p::HEARTBEAT, p::RX, &[])?;
        p::heartbeat(&reply).context("unexpected status reply")
    }

    fn unit(&mut self, target: u8) -> Unit {
        let version = self.ask(p::GET_VERSION, target, &[]).ok();
        let serial = self.ask(p::GET_SN, target, &[]).ok();
        Unit {
            version: version
                .filter(|v| v.iter().any(|&b| b != 0))
                .map(|v| p::version(&v)),
            serial: serial.filter(|s| s.iter().any(|&b| b != 0)).map(|s| {
                String::from_utf8_lossy(&s)
                    .trim_end_matches('\0')
                    .to_string()
            }),
        }
    }

    fn poll(&mut self, state: &Mutex<Snapshot>) -> Result<()> {
        let hb = self.heartbeat()?;
        let (old, mut units) = {
            let s = state.lock().unwrap();
            (s.heartbeat, s.units.clone())
        };
        // Versions and serials only change when something is (re)connected.
        let old_mics = old.map(|h| h.mics.map(|m| m.is_some()));
        if old.is_none() || units[0].version.is_none() {
            units[0] = self.unit(p::RX);
        }
        for (i, target) in [p::TX1, p::TX2].into_iter().enumerate() {
            if hb.mics[i].is_none() {
                units[i + 1] = Unit::default();
            } else if old_mics.is_none_or(|m| !m[i]) || units[i + 1].version.is_none() {
                units[i + 1] = self.unit(target);
            }
        }
        let firmware = units[0].version.as_deref().and_then(p::version_value);
        let new = firmware.is_some_and(|v| v >= NEW_FIRMWARE);

        let mut s = state.lock().unwrap();
        s.connected = true;
        s.problem = None;
        s.heartbeat = Some(hb);
        s.units = units;
        s.has_noise_switch = new;
        s.has_voice_lock = new && CAMERA_PRODUCTS.contains(&self.product);
        Ok(())
    }

    fn run(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Noise(level) => {
                let on = self.heartbeat()?.noise != 0;
                if on != (level != 0) {
                    self.ask(p::TOGGLE_NOISE, p::RX, &[2])?;
                }
                if level != 0 {
                    self.ask(p::SET_NOISE_LEVEL, p::RX, &[level])?;
                }
                if self.heartbeat()?.noise != level {
                    bail!("the receiver did not change noise cancellation");
                }
            }
            Command::Volume(level) => {
                self.ask(p::SET_VOLUME, p::RX, &[level])?;
                if self.heartbeat()?.volume != level {
                    bail!("the receiver did not change the volume");
                }
            }
            Command::VoiceLock(on) => {
                self.ask(p::SET_VOICE_LOCK, p::RX, &[u8::from(on)])?;
                if self.heartbeat()?.voice_lock != on {
                    bail!("the receiver did not change the volume lock");
                }
            }
            Command::A1(..) => bail!("the receiver was changed; try again"),
        }
        Ok(())
    }
}

fn disconnected(state: &Mutex<Snapshot>, problem: Option<String>) {
    let mut s = state.lock().unwrap();
    *s = Snapshot {
        problem,
        done: s.done,
        error: s.error.clone(),
        ..Snapshot::default()
    };
}

fn worker(state: &Mutex<Snapshot>, commands: &Receiver<Command>) {
    let mut link: Option<Link> = None;
    loop {
        if link.is_none() {
            match Link::open() {
                Ok(found) => {
                    link = found;
                    if link.is_none() {
                        disconnected(state, None);
                    }
                }
                Err(e) => disconnected(state, Some(format!("{e:#}"))),
            }
        }
        if let Some(l) = &mut link
            && let Err(e) = l.poll(state)
        {
            disconnected(state, Some(format!("{e:#}")));
            link = None;
        }
        match commands.recv_timeout(POLL) {
            Ok(command) => {
                let result = match &mut link {
                    Some(l) => l.run(command).and_then(|()| l.poll(state)),
                    None => Err(anyhow!("the receiver is not connected")),
                };
                let mut s = state.lock().unwrap();
                s.done += 1;
                if let Err(e) = result {
                    s.error = (s.error.0 + 1, format!("{e:#}"));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
