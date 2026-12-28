//! What is kept of a visit of Remote Driver Assistance over restarts, and when
//! it is over. See `docs/remote-driver-assistance.md`.
//!
//! A computer with an open visit starts without a sign-in. So whatever is
//! unclear ends the visit: a damaged file, a clock that jumped back, a
//! restart too many.
use alloc::vec::Vec;

pub const LONGEST_S: u64 = 8 * 3600;
/// Restarts in a row without a connection to the developer.
pub const RESTARTS: u8 = 5;
/// Starts in the whole visit that nobody asked for, after a crash or without
/// power. Otherwise a driver that crashes soon after each connection could go on
/// for hours.
pub const CRASHES: u8 = 10;
/// The visit itself restarts the computer.
const PLANNED: u8 = 0x80;
/// What the program can keep here.
pub const MOST_DATA: usize = 4096;
/// The clock of a computer may be read in another time zone after a restart.
/// More than that means that it lost the time.
const BACK_S: u64 = 15 * 3600;
const MARK: &[u8] = b"anyOS visit 3\n";
const END: &[u8] = b"end\n";
const HEAD: usize = MARK.len() + 8 + 8 + 1 + 1 + 1 + 2;
/// Drivers for graphics that one start of a visit can test, as files in
/// /System/Drivers/modules. Not amdgpu: before the visit is read, the kernel has
/// already looked at the video part of AMD cards, which the start menu prevents.
pub const GRAPHICS: [&str; 1] = ["i915"];
/// It has started and the developer was not reached since.
const TESTED: u8 = 0x80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    /// Seconds since 1970
    begun: u64,
    /// Seconds that the computer ran since then
    pub ran: u64,
    /// Restarts that are left
    pub restarts: u8,
    /// 1 + place in GRAPHICS for the next start, or 0
    graphics: u8,
    /// Until now, and PLANNED
    crashes: u8,
    pub data: Vec<u8>,
}

impl Visit {
    pub fn new(now: u64, data: Vec<u8>) -> Option<Self> {
        (data.len() <= MOST_DATA).then_some(Self { begun: now, ran: 0, restarts: RESTARTS, graphics: 0, crashes: 0, data })
    }

    /// The clock may be wrong and the computer may have been off, so the longer
    /// of both times counts.
    pub fn over(&self, now: u64) -> bool {
        now.saturating_add(BACK_S) < self.begun || now.saturating_sub(self.begun).max(self.ran) >= LONGEST_S
    }

    /// The computer started. False if the visit does not go on.
    pub fn started(&mut self, now: u64) -> bool {
        let planned = self.crashes & PLANNED != 0;
        self.crashes = (self.crashes & !PLANNED) + !planned as u8;
        if self.restarts == 0 || self.crashes >= CRASHES || self.over(now) {
            return false;
        }
        self.restarts -= 1;
        true
    }

    /// The visit is about to restart the computer.
    pub fn planned(&mut self) {
        self.crashes |= PLANNED;
    }

    /// The next start tests this driver. False if there is none of that name.
    pub fn test(&mut self, name: &str) -> bool {
        let at = GRAPHICS.iter().position(|&g| g == name);
        self.graphics = at.map_or(self.graphics, |at| 1 + at as u8);
        at.is_some()
    }

    /// The driver that this start has to test, and the one with which the last
    /// start did not get far enough. A driver is never tested twice by itself.
    pub fn tests(&mut self) -> (Option<&'static str>, Option<&'static str>) {
        let name = |n: u8| GRAPHICS.get(usize::from(n).wrapping_sub(1)).copied();
        let (now, before) = (name(self.graphics), name(self.graphics ^ TESTED));
        self.graphics = if now.is_some() { self.graphics | TESTED } else { 0 };
        (now, before)
    }

    /// The developer is there again. False if that changes nothing.
    pub fn connected(&mut self) -> bool {
        let tested = self.graphics & TESTED != 0;
        if tested {
            self.graphics = 0;
        }
        core::mem::replace(&mut self.restarts, RESTARTS) != RESTARTS || tested
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEAD + self.data.len() + END.len());
        out.extend_from_slice(MARK);
        out.extend_from_slice(&self.begun.to_le_bytes());
        out.extend_from_slice(&self.ran.to_le_bytes());
        out.push(self.restarts);
        out.push(self.graphics);
        out.push(self.crashes);
        out.extend_from_slice(&(self.data.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.data);
        out.extend_from_slice(END);
        out
    }

    pub fn read(file: &[u8]) -> Option<Self> {
        let head = file.strip_prefix(MARK)?.get(..HEAD - MARK.len())?;
        let word = |at: usize| head[at..at + 8].try_into().ok().map(u64::from_le_bytes);
        let (begun, ran, restarts) = (word(0)?, word(8)?, head[16]);
        let (graphics, crashes) = (head[17], head[18]);
        let long = u16::from_le_bytes([head[19], head[20]]) as usize;
        let data = file[HEAD..].strip_suffix(END)?;
        let good = data.len() == long && long <= MOST_DATA && restarts <= RESTARTS && usize::from(graphics & !TESTED) <= GRAPHICS.len()
            && crashes & !PLANNED <= CRASHES;
        good.then(|| Self { begun, ran, restarts, graphics, crashes, data: data.into() })
    }
}
