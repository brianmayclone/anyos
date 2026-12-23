//! Runtime PS/2 keyboard LED exchange. Each controller service pass can
//! write at most one byte. The watchdog also drives progress without IRQs.

const SET_LEDS: u8 = 0xed;
const TIMEOUT_MS: u32 = 100;
const RETRIES: u8 = 2;

#[derive(Clone, Copy, PartialEq)]
enum Recovery {
    Idle,
    EnablePort,
    EnableReporting,
    Reply,
    Passed,
    Failed,
    Skipped,
}

pub(super) struct State {
    queued: Option<u8>,
    byte: Option<u8>,
    mask: u8,
    waiting: bool,
    retries: u8,
    since: u32,
    recovery: Recovery,
    recovery_since: u32,
    led_sent: bool,
    caps: bool,
    num: bool,
}

impl State {
    pub(super) const fn new() -> Self {
        Self {
            queued: None,
            byte: None,
            mask: 0,
            waiting: false,
            retries: 0,
            since: 0,
            recovery: Recovery::Idle,
            recovery_since: 0,
            led_sent: false,
            caps: false,
            num: false,
        }
    }

    pub(super) fn request(&mut self, caps: bool) {
        self.caps = caps;
        self.update();
    }

    pub(super) fn request_num(&mut self, num: bool) {
        self.num = num;
        self.update();
    }

    fn update(&mut self) {
        let mask = (self.caps as u8) << 2 | (self.num as u8) << 1;
        // Finish a transaction already on the wire with its original payload.
        self.queued = (self.byte.is_none() || self.mask != mask).then_some(mask);
    }

    /// Keep late ACK/RESEND out of the scan stream, even after a timeout.
    /// A mouse packet may contain any of these byte values.
    pub(super) fn reply(&mut self, status: u8, data: u8, now: u32) -> bool {
        if status & 0xe1 != 1 || !matches!(data, 0xfa | 0xfe | 0xfc | 0xfd) {
            return false;
        }
        self.expire_recovery(now);
        if self.recovery == Recovery::Reply {
            self.recovery = if data == 0xfa { Recovery::Passed } else { Recovery::Failed };
            return true;
        }
        self.expire(now);
        if self.waiting {
            self.waiting = false;
            self.since = now;
            match data {
                0xfa if self.byte == Some(SET_LEDS) => {
                    self.byte = Some(self.mask);
                    self.retries = 0;
                }
                0xfe if self.retries < RETRIES => self.retries += 1,
                _ => self.byte = None,
            }
        }
        true
    }

    fn expire(&mut self, now: u32) {
        if self.byte.is_some() && now.wrapping_sub(self.since) >= TIMEOUT_MS {
            self.byte = None;
            self.waiting = false;
        }
    }

    pub(super) fn start_recovery(&mut self, received: bool, now: u32) {
        if self.recovery != Recovery::Idle {
            return;
        }
        // A previous LED command could have a delayed ACK or an outstanding
        // parameter. Only start recovery on an unused keyboard command stream.
        self.recovery = if received || self.led_sent {
            Recovery::Skipped
        } else {
            Recovery::EnablePort
        };
        self.recovery_since = now;
    }

    pub(super) fn recovery_status(&self) -> u8 {
        match self.recovery {
            Recovery::Idle => 0,
            Recovery::EnablePort | Recovery::EnableReporting | Recovery::Reply => 1,
            Recovery::Passed => 2,
            Recovery::Failed => 3,
            Recovery::Skipped => 4,
        }
    }

    fn expire_recovery(&mut self, now: u32) {
        if self.recovery_status() == 1 && now.wrapping_sub(self.recovery_since) >= TIMEOUT_MS {
            self.recovery = Recovery::Failed;
        }
    }

    pub(super) fn poll_recovery(&mut self, status: u8, now: u32) -> Option<(u16, u8)> {
        self.expire_recovery(now);
        if status & 3 != 0 {
            return None;
        }
        match self.recovery {
            Recovery::EnablePort => {
                self.recovery = Recovery::EnableReporting;
                Some((0x64, 0xae))
            }
            Recovery::EnableReporting => {
                self.recovery = Recovery::Reply;
                Some((0x60, 0xf4))
            }
            _ => None,
        }
    }

    pub(super) fn poll(&mut self, status: u8, now: u32) -> Option<u8> {
        self.expire(now);
        // Serialize LED traffic with the recovery, including a potentially
        // delayed F4 ACK after a timeout. Failed recovery only disables LEDs.
        if matches!(self.recovery, Recovery::EnablePort | Recovery::EnableReporting | Recovery::Reply | Recovery::Failed) {
            return None;
        }
        if self.byte.is_none() {
            self.mask = self.queued.take()?;
            self.byte = Some(SET_LEDS);
            self.retries = 0;
            self.since = now;
        }
        // Never spin on IBF or write past an unread controller byte.
        if self.waiting || status & 3 != 0 {
            return None;
        }
        self.waiting = true;
        self.led_sent = true;
        self.since = now;
        self.byte
    }
}
