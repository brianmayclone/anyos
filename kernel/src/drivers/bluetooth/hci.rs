//! Classic Bluetooth HCI over USB. Endpoints identify the packet type, so
//! unlike H4 there is no packet indicator byte before a command or event.

use super::{BdAddr, BtDevice};
#[path = "../../../../drivers/usb/bluetooth/ssp.rs"]
pub(super) mod ssp;

pub const HCI_INQUIRY: u16 = 0x0401;
pub const HCI_INQUIRY_CANCEL: u16 = 0x0402;
pub const HCI_RESET: u16 = 0x0C03;
pub const HCI_READ_BD_ADDR: u16 = 0x1009;

const READ_FEATURES: u16 = 0x1003;
const SET_EVENT_MASK: u16 = 0x0c01;
const WRITE_INQUIRY_MODE: u16 = 0x0c45;

// Keep the public status at ReadingAddress until configuration finishes.
#[derive(Clone, Copy)]
enum Setup {
    Address,
    Features,
    Mask,
    Mode,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum InquiryMode {
    Standard,
    Rssi,
    Extended,
}

impl InquiryMode {
    fn from_features(features: &[u8]) -> Self {
        if features[3] & 0x40 == 0 {
            Self::Standard
        } else if features[6] & 1 != 0 {
            Self::Extended
        } else {
            Self::Rssi
        }
    }

    fn mask_command(self) -> &'static [u8] {
        // BR/EDR base events, plus bits 33 (RSSI) and 46 (extended result).
        match self {
            Self::Standard => &[1, 12, 8, 0xff, 0xff, 0xfb, 0xff, 0, 0, 0, 0],
            Self::Rssi => &[1, 12, 8, 0xff, 0xff, 0xfb, 0xff, 2, 0, 0, 0],
            Self::Extended => &[1, 12, 8, 0xff, 0xff, 0xfb, 0xff, 2, 0x40, 0, 0],
        }
    }
}

const EVT_INQUIRY_COMPLETE: u8 = 0x01;
const EVT_INQUIRY_RESULT: u8 = 0x02;
const EVT_COMMAND_COMPLETE: u8 = 0x0E;
const EVT_COMMAND_STATUS: u8 = 0x0F;
const EVT_HARDWARE_ERROR: u8 = 0x10;
const EVT_INQUIRY_RESULT_WITH_RSSI: u8 = 0x22;
const EVT_EXTENDED_INQUIRY_RESULT: u8 = 0x2F;

/// Stable values for the read-only Bus/IOCTL_BT_STATUS interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum State {
    Detached = 0,
    Resetting = 1,
    ReadingAddress = 2,
    Ready = 3,
    StartingInquiry = 4,
    Inquiring = 5,
    Cancelling = 6,
    Failed = 7,
    InquiryFailed = 8,
}

pub(super) struct Controller {
    pub state: State,
    pub addr: Option<BdAddr>,
    pub session: Option<ssp::Session>,
    setup: Setup,
    mode: InquiryMode,
    credit: bool,
    sent: bool,
    since: u32,
    // At most an event header plus 255 parameter bytes.
    event: [u8; 257],
    used: usize,
    fragment_since: u32,
}

impl Controller {
    pub fn new(now: u32) -> Self {
        Self {
            state: State::Resetting,
            addr: None,
            session: None,
            setup: Setup::Address,
            mode: InquiryMode::Standard,
            credit: true,
            sent: false,
            since: now,
            event: [0; 257],
            used: 0,
            fragment_since: now,
        }
    }

    fn transition(&mut self, state: State, now: u32) {
        self.state = state;
        self.sent = false;
        self.since = now;
    }

    fn ready(&mut self, now: u32) {
        self.transition(State::Ready, now);
        if let Some(_addr) = self.addr {
            crate::serial_println!("[BT] HCI ready, address {}", _addr);
        }
    }

    pub fn pair(&mut self, owner: u32, peer: BdAddr, now: u32, allow_unverified: bool) -> bool {
        if self.state != State::Ready
            || self.session.is_some()
            || self.addr == Some(peer)
            || peer.is_zero()
            || peer.0 == [255; 6]
        {
            return false;
        }
        let mut session = ssp::Session::new(owner, peer, now, allow_unverified);
        session.inquiry_mode = self.mode;
        self.session = Some(session);
        true
    }

    pub fn inquiry(&mut self, cancel: bool, now: u32) -> bool {
        if self.session.is_some() {
            return false;
        }
        match (cancel, self.state) {
            (false, State::Ready | State::InquiryFailed) => {
                super::clear_discovered();
                self.transition(State::StartingInquiry, now);
            }
            (true, State::Inquiring) => self.transition(State::Cancelling, now),
            _ => return false,
        }
        true
    }

    pub fn command(&mut self) -> Option<&[u8]> {
        if self.sent || !self.credit {
            return None;
        }
        if let Some(session) = self.session.as_mut() {
            return session.command().inspect(|_| self.credit = false);
        }
        let bytes: &[u8] = match self.state {
            State::Resetting => &[0x03, 0x0C, 0],
            State::ReadingAddress => match self.setup {
                Setup::Address => &[0x09, 0x10, 0],
                Setup::Features => &[0x03, 0x10, 0],
                Setup::Mask => self.mode.mask_command(),
                Setup::Mode if self.mode == InquiryMode::Extended => &[0x45, 0x0c, 1, 2],
                Setup::Mode => &[0x45, 0x0c, 1, 1],
            },
            // GIAC, 8 * 1.28 s, unlimited responses.
            State::StartingInquiry => &[0x01, 0x04, 5, 0x33, 0x8B, 0x9E, 8, 0],
            State::Cancelling => &[0x02, 0x04, 0],
            _ => return None,
        };
        self.sent = true;
        self.credit = false;
        Some(bytes)
    }

    pub fn expired(&self, now: u32, hz: u32) -> bool {
        let seconds = match self.state {
            State::Inquiring => 15,
            State::Ready | State::Detached | State::Failed | State::InquiryFailed => 0,
            _ => 3,
        };
        (seconds > 0 && now.wrapping_sub(self.since) >= seconds * hz)
            || (self.used > 0 && now.wrapping_sub(self.fragment_since) >= 2 * hz)
    }

    // One USB packet can contain part of an event or several complete events.
    // Never dispatch a partial event, including a split two-byte header.
    pub fn receive(&mut self, packet: &[u8], now: u32) -> Result<(), &'static str> {
        for &byte in packet {
            if self.used == 0 {
                self.fragment_since = now;
            }
            self.event[self.used] = byte;
            self.used += 1;
            if self.used >= 2 && self.used == 2 + self.event[1] as usize {
                let len = self.used;
                self.used = 0;
                let result = self.dispatch(len, now);
                if self.event[0]==0x18 {self.event[..len].fill(0)}
                result?;
            }
        }
        Ok(())
    }

    fn dispatch(&mut self, len: usize, now: u32) -> Result<(), &'static str> {
        let event = self.event[0];
        let params = &self.event[2..len];
        if !matches!(
            event,
            EVT_COMMAND_COMPLETE | EVT_COMMAND_STATUS | EVT_HARDWARE_ERROR
        ) {
            if let Some(session) = self.session.as_mut() {
                session.event(event, params, now);
                self.event[..len].fill(0);
                return Ok(());
            }
        }
        match event {
            EVT_COMMAND_COMPLETE | EVT_COMMAND_STATUS => {
                let complete = event == EVT_COMMAND_COMPLETE;
                if params.len() < if complete { 3 } else { 4 } {
                    return Err("short HCI response");
                }
                let pos = if complete { 1 } else { 2 };
                self.credit = params[pos - 1] != 0;
                let opcode = u16::from_le_bytes([params[pos], params[pos + 1]]);
                if let Some(session) = self.session.as_mut() {
                    session.response(opcode, complete, params, now);
                    return Ok(());
                }
                // Opcode 0 is a credit update only. Other unsolicited replies
                // must not advance initialization or complete a queued command.
                if !self.sent || opcode == 0 {
                    return Ok(());
                }
                let expected = match self.state {
                    State::Resetting => HCI_RESET,
                    State::ReadingAddress => match self.setup {
                        Setup::Address => HCI_READ_BD_ADDR,
                        Setup::Features => READ_FEATURES,
                        Setup::Mask => SET_EVENT_MASK,
                        Setup::Mode => WRITE_INQUIRY_MODE,
                    },
                    State::StartingInquiry => HCI_INQUIRY,
                    State::Cancelling => HCI_INQUIRY_CANCEL,
                    _ => return Ok(()),
                };
                if opcode != expected {
                    return Ok(());
                }
                let status = if complete {
                    *params.get(3).ok_or("missing HCI status")?
                } else {
                    params[0]
                };
                if status != 0 {
                    // Older controllers may reject optional discovery settings.
                    // Reset left standard inquiry enabled. Never treat a malformed
                    // reply, a disallowed command or a failed feature read as ready.
                    if complete && params.len() == 4
                        && matches!(opcode, SET_EVENT_MASK | WRITE_INQUIRY_MODE)
                        && matches!(status, 0x01 | 0x11 | 0x12)
                    {
                        self.mode = InquiryMode::Standard;
                        self.ready(now);
                        return Ok(());
                    }
                    if self.state == State::StartingInquiry {
                        self.transition(State::InquiryFailed, now);
                        return Ok(());
                    }
                    return Err("HCI command rejected");
                }
                match (opcode, complete) {
                    (HCI_RESET, true) => self.transition(State::ReadingAddress, now),
                    (HCI_READ_BD_ADDR, true) => {
                        if params.len() != 10 {
                            return Err("invalid HCI address response");
                        }
                        let mut addr = BdAddr::default();
                        addr.0.copy_from_slice(&params[4..]);
                        if addr.is_zero() || addr.0 == [0xff; 6] {
                            return Err("invalid HCI address");
                        }
                        self.addr = Some(addr);
                        self.setup = Setup::Features;
                        self.transition(State::ReadingAddress, now);
                    }
                    (READ_FEATURES, true) => {
                        if params.len() != 12 {
                            return Err("invalid HCI features response");
                        }
                        let features = &params[4..];
                        if features[4] & 0x20 != 0 {
                            return Err("controller does not support Classic Bluetooth");
                        }
                        self.mode = InquiryMode::from_features(features);
                        self.setup = Setup::Mask;
                        self.transition(State::ReadingAddress, now);
                    }
                    (SET_EVENT_MASK | WRITE_INQUIRY_MODE, true) => {
                        if params.len() != 4 {
                            return Err("invalid HCI configuration response");
                        }
                        // Reset already selected standard mode on legacy controllers.
                        if opcode == SET_EVENT_MASK && self.mode != InquiryMode::Standard {
                            self.setup = Setup::Mode;
                            self.transition(State::ReadingAddress, now);
                        } else {
                            self.ready(now);
                        }
                    }
                    (HCI_INQUIRY, false) => self.transition(State::Inquiring, now),
                    (HCI_INQUIRY_CANCEL, true) => self.transition(State::Ready, now),
                    _ => {}
                }
            }
            EVT_HARDWARE_ERROR => return Err("HCI hardware error"),
            EVT_INQUIRY_COMPLETE if self.state == State::Inquiring && params.len() == 1 => {
                self.transition(
                    if params[0] == 0 {
                        State::Ready
                    } else {
                        State::InquiryFailed
                    },
                    now,
                );
            }
            EVT_INQUIRY_RESULT | EVT_INQUIRY_RESULT_WITH_RSSI if self.state == State::Inquiring => {
                inquiry_results(params, event == EVT_INQUIRY_RESULT_WITH_RSSI);
            }
            EVT_EXTENDED_INQUIRY_RESULT
                if self.state == State::Inquiring && params.len() == 255 && params[0] == 1 =>
            {
                record(
                    &params[1..7],
                    &params[9..12],
                    params[14] as i8,
                    &params[15..],
                );
            }
            _ => {}
        }
        Ok(())
    }
}

fn inquiry_results(params: &[u8], rssi: bool) {
    let Some((&count, data)) = params.split_first() else {
        return;
    };
    let count = count as usize;
    // Older RSSI events retain the extra page-scan-mode byte.
    let stride = if rssi && data.len() == 15 * count { 15 } else { 14 };
    if count == 0 || data.len() != stride * count {
        return;
    }
    for entry in data.chunks_exact(stride) {
        let cod = if rssi && stride == 14 { 8 } else { 9 };
        record(
            &entry[..6],
            &entry[cod..cod + 3],
            if rssi { entry[stride - 1] as i8 } else { 0 },
            &[],
        );
    }
}

fn record(address: &[u8], class: &[u8], rssi: i8, mut eir: &[u8]) {
    let mut device = BtDevice {
        addr: BdAddr::default(),
        class_of_device: u32::from_le_bytes([class[0], class[1], class[2], 0]),
        rssi,
        name: [0; 248],
        name_len: 0,
    };
    device.addr.0.copy_from_slice(address);
    if device.addr.is_zero() {
        return;
    }
    while let Some((&len, rest)) = eir.split_first() {
        let len = len as usize;
        if len == 0 || len > rest.len() {
            break;
        }
        if matches!(rest[0], 0x08 | 0x09) && len > 1 {
            let name = &rest[1..len];
            device.name[..name.len()].copy_from_slice(name);
            device.name_len = name.len() as u8;
            if rest[0] == 0x09 {
                break;
            }
        }
        eir = &rest[len..];
    }
    super::add_discovered(device);
}
