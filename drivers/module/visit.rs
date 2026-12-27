//! What is kept of a visit of Remote Driver Assistance over restarts, and when
//! it is over. See `docs/remote-driver-assistance.md`.
//!
//! A computer with an open visit starts without a sign-in. So whatever is
//! unclear ends the visit: a damaged file, a clock that jumped back, a
//! restart too many.
use alloc::vec::Vec;

pub const LONGEST_S: u64 = 8 * 3600;
pub const RESTARTS: u8 = 5;
/// What the program can keep here.
pub const MOST_DATA: usize = 4096;
/// The clock of a computer may be read in another time zone after a restart.
/// More than that means that it lost the time.
const BACK_S: u64 = 15 * 3600;
const MARK: &[u8] = b"anyOS visit 1\n";
const END: &[u8] = b"end\n";
const HEAD: usize = MARK.len() + 8 + 8 + 1 + 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    /// Seconds since 1970
    begun: u64,
    /// Seconds that the computer ran since then
    pub ran: u64,
    /// Restarts that are left
    pub restarts: u8,
    pub data: Vec<u8>,
}

impl Visit {
    pub fn new(now: u64, data: Vec<u8>) -> Option<Self> {
        (data.len() <= MOST_DATA).then_some(Self { begun: now, ran: 0, restarts: RESTARTS, data })
    }

    /// The clock may be wrong and the computer may have been off, so the longer
    /// of both times counts.
    pub fn over(&self, now: u64) -> bool {
        now.saturating_add(BACK_S) < self.begun || now.saturating_sub(self.begun).max(self.ran) >= LONGEST_S
    }

    /// The computer started. False if the visit does not go on.
    pub fn started(&mut self, now: u64) -> bool {
        if self.restarts == 0 || self.over(now) {
            return false;
        }
        self.restarts -= 1;
        true
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEAD + self.data.len() + END.len());
        out.extend_from_slice(MARK);
        out.extend_from_slice(&self.begun.to_le_bytes());
        out.extend_from_slice(&self.ran.to_le_bytes());
        out.push(self.restarts);
        out.extend_from_slice(&(self.data.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.data);
        out.extend_from_slice(END);
        out
    }

    pub fn read(file: &[u8]) -> Option<Self> {
        let head = file.strip_prefix(MARK)?.get(..HEAD - MARK.len())?;
        let word = |at: usize| head[at..at + 8].try_into().ok().map(u64::from_le_bytes);
        let (begun, ran, restarts) = (word(0)?, word(8)?, head[16]);
        let long = u16::from_le_bytes([head[17], head[18]]) as usize;
        let data = file[HEAD..].strip_suffix(END)?;
        let good = data.len() == long && long <= MOST_DATA && restarts <= RESTARTS;
        good.then(|| Self { begun, ran, restarts, data: data.into() })
    }
}
