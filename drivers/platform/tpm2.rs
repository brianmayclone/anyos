// SPDX-License-Identifier: MIT
//! TPM 2.0 discovery and read-only PC Client CRB and FIFO probes.
#[path = "tis.rs"]
mod tis;
pub fn start_method(table: &[u8]) -> Option<u32> {
    if table.len() < 52
        || &table[..4] != b"TPM2"
        || u32::from_le_bytes(table[4..8].try_into().ok()?) as usize != table.len()
        || table.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0
    {
        return None;
    }
    let method = u32::from_le_bytes(table[48..52].try_into().ok()?);
    (method != 0 && method != u32::MAX).then_some(method)
}

// Accept only the standard locality-zero page. Never map firmware-supplied
// addresses or honour buffers pointing outside this page.
const PAGE: u64 = 0xfed4_0000;
const DATA: usize = 0x80;

pub fn standard_crb(table: &[u8]) -> bool {
    start_method(table) == Some(7) && table[40..48] == (PAGE + 0x40).to_le_bytes()
}

pub fn standard_fifo(table: &[u8]) -> bool {
    start_method(table) == Some(6) && table[40..48] == [0; 8]
}

const LOCALITY: usize = 0;
const ACCESS: usize = 8;
const GRANT: usize = 0xc;
const INTERFACE: usize = 0x30;
const REQUEST: usize = 0x40;
const STATUS: usize = 0x44;
const START: usize = 0x4c;
const COMMAND: usize = 0x58;
const RESPONSE: usize = 0x64;

// TPM_ST_NO_SESSIONS, TPM2_GetCapability(TPM_CAP_TPM_PROPERTIES,
// TPM_PT_FAMILY_INDICATOR, 1). Beside it the driver only issues SHUTDOWN.
const QUERY: [u8; 22] = [
    0x80, 1, 0, 0, 0, 22, 0, 0, 1, 0x7a, 0, 0, 0, 6, 0, 0, 1, 0, 0, 0, 0, 1,
];
const REPLY: usize = 27;
// TPM2_Shutdown(TPM_SU_STATE), which the firmware needs for its start after
// a sleep without power.
const SHUTDOWN: [u8; 12] = [0x80, 1, 0, 0, 0, 12, 0, 0, 1, 0x45, 0, 1];
fn check_shutdown(reply: &[u8; REPLY]) -> Result<(), Error> {
    let done = reply[..10] == [0x80, 1, 0, 0, 0, 10, 0, 0, 0, 0];
    done.then_some(()).ok_or(Error::Response)
}
struct Command {
    bytes: &'static [u8],
    reply: usize,
    check: fn(&[u8; REPLY]) -> Result<(), Error>,
}
const ASK: Command = Command { bytes: &QUERY, reply: REPLY, check: check_reply };
#[cfg(any(target_os = "none", test))]
const SAVE: Command = Command { bytes: &SHUTDOWN, reply: 10, check: check_shutdown };

#[derive(Debug, PartialEq)]
enum Error {
    Interface,
    Buffer,
    Busy,
    Timeout,
    Response,
}

trait Registers {
    fn read(&self, reg: usize) -> u32;
    fn write(&mut self, reg: usize, value: u32);
    fn send(&mut self, bytes: &[u8]);
    fn response(&self) -> [u8; REPLY];
    fn ticks(&self) -> u64;
    fn timeout_ticks(&self) -> u64;

    fn wait(&self, reg: usize, mask: u32, expected: u32) -> Result<(), Error> {
        let start = self.ticks();
        let limit = self.timeout_ticks();
        for _ in 0..10_000_000 {
            if self.read(reg) & mask == expected {
                return Ok(());
            }
            if self.ticks().wrapping_sub(start) >= limit {
                break;
            }
            core::hint::spin_loop();
        }
        Err(Error::Timeout)
    }
}

fn check_reply(reply: &[u8; REPLY]) -> Result<(), Error> {
    // Exact tag, size, success code, boolean moreData, capability, one
    // property with the requested identifier and a TPM 2.0 family value.
    if reply[..10] != [0x80, 1, 0, 0, 0, 27, 0, 0, 0, 0]
        || reply[10] > 1
        || reply[11..15] != QUERY[10..14]
        || reply[15..19] != QUERY[18..22]
        || reply[19..23] != QUERY[14..18]
        || &reply[23..] != b"2.0\0"
    {
        return Err(Error::Response);
    }
    Ok(())
}

fn identify(io: &mut impl Registers) -> Result<(), Error> {
    run(io, &ASK)
}
fn run(io: &mut impl Registers, command: &Command) -> Result<(), Error> {
    // CRB active (type 1), interface version 1 and CRB capability.
    if io.read(INTERFACE) & 0x40ff != 0x4011 {
        return Err(Error::Interface);
    }
    for (reg, minimum) in [(COMMAND, QUERY.len()), (RESPONSE, REPLY)] {
        let size = io.read(reg) as usize;
        if !(minimum..=4096 - DATA).contains(&size)
            || io.read(reg + 4) != PAGE as u32 + DATA as u32
            || io.read(reg + 8) != 0
        {
            return Err(Error::Buffer);
        }
    }
    // Firmware can leave locality zero granted at ExitBootServices. Reuse
    // that grant only on an idle transport. Never seize a different locality.
    let locality = io.read(LOCALITY);
    if locality & 0x80 == 0 || io.read(START) & 1 != 0 || io.read(REQUEST) & 3 != 0 {
        return Err(Error::Busy);
    }
    let acquired = locality & 2 == 0;
    if acquired {
        io.write(ACCESS, 1);
        io.wait(LOCALITY, 0x9e, 0x82)?;
    } else if locality & 0x1c != 0 {
        return Err(Error::Busy);
    }
    if io.read(GRANT) & 3 != 1 {
        if acquired {
            io.write(ACCESS, 2);
        }
        return Err(Error::Busy);
    }
    let result = (|| {
        io.write(REQUEST, 1);
        io.wait(REQUEST, 1, 0)?;
        if io.read(STATUS) & 3 != 0 || io.read(START) & 1 != 0 {
            return Err(Error::Busy);
        }
        io.send(command.bytes);
        io.write(START, 1);
        io.wait(START, 1, 0)?;
        if io.read(STATUS) & 1 != 0 {
            return Err(Error::Response);
        }
        (command.check)(&io.response())
    })();
    let idle = if io.read(START) & 1 == 0 && io.read(REQUEST) & 1 == 0 {
        io.write(REQUEST, 2);
        io.wait(REQUEST, 2, 0)
    } else {
        Err(Error::Busy)
    };
    if acquired {
        io.write(ACCESS, 2);
    }
    result.and(idle)
}

#[cfg(target_os = "none")]
pub use native::{probe, rest};

#[cfg(target_os = "none")]
mod native {
    use super::*;
    use crate::arch::x86::pit;
    use crate::drivers::hal::{self, Driver, DriverError, DriverType};
    use crate::memory::{address::PhysAddr, virtual_mem::map_mmio};
    use alloc::boxed::Box;
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    struct Page(*mut u8);

    impl Registers for Page {
        fn read(&self, reg: usize) -> u32 {
            unsafe { self.0.add(reg).cast::<u32>().read_volatile() }
        }
        fn write(&mut self, reg: usize, value: u32) {
            unsafe { self.0.add(reg).cast::<u32>().write_volatile(value) }
        }
        fn send(&mut self, bytes: &[u8]) {
            for (i, b) in bytes.iter().enumerate() {
                unsafe { self.0.add(DATA + i).write_volatile(*b) }
            }
        }
        fn response(&self) -> [u8; REPLY] {
            core::array::from_fn(|i| unsafe { self.0.add(DATA + i).read_volatile() })
        }
        fn ticks(&self) -> u64 {
            pit::rdtsc()
        }
        fn timeout_ticks(&self) -> u64 {
            pit::tsc_hz() / 4
        }
    }

    struct FifoPage<'a>(&'a Page, u64);
    impl tis::Port for FifoPage<'_> {
        fn byte(&self, reg: usize) -> u8 {
            unsafe { self.0.0.add(reg).read_volatile() }
        }
        fn put(&mut self, reg: usize, value: u8) {
            unsafe { self.0.0.add(reg).write_volatile(value) }
        }
        fn word(&self, reg: usize) -> u32 {
            self.0.read(reg)
        }
        fn expired(&self) -> bool {
            pit::rdtsc().wrapping_sub(self.1) >= pit::tsc_hz() / 2
        }
    }

    static ONLINE: AtomicU64 = AtomicU64::new(0);
    static METHOD: AtomicU32 = AtomicU32::new(0);
    /// Let the chip save its state before it loses its power.
    pub fn rest() {
        let page = ONLINE.load(Ordering::Acquire);
        if page == 0 {
            return;
        }
        let mut io = Page(page as *mut u8);
        let result = match METHOD.load(Ordering::Relaxed) {
            6 => tis::run(&mut FifoPage(&io, pit::rdtsc()), &SAVE),
            _ => run(&mut io, &SAVE),
        };
        if let Err(e) = result {
            crate::serial_println!("[TPM2] state not saved: {:?}", e);
        }
    }

    pub fn probe(method: u32) {
        let Some(page) = map_mmio(PhysAddr::new(PAGE), 1) else {
            return;
        };
        let mut io = Page(page.as_u64() as *mut u8);
        let (transport, result) = match method {
            6 => ("FIFO", tis::identify(&mut FifoPage(&io, pit::rdtsc()))),
            7 => ("CRB", identify(&mut io)),
            _ => return,
        };
        match result {
            Ok(()) => {
                METHOD.store(method, Ordering::Relaxed);
                ONLINE.store(page.as_u64(), Ordering::Release);
                hal::register_device("/dev/tpm0", Box::new(Tpm(method)), None);
                crate::serial_println!("[TPM2] {transport} GetCapability family 2.0");
            }
            Err(e) => crate::serial_println!("[TPM2] {transport} probe failed: {:?}", e),
        }
    }

    // Only the confirmed family indicator is readable. No raw TPM transport.
    struct Tpm(u32);
    impl Driver for Tpm {
        fn name(&self) -> &str {
            if self.0 == 6 { "TPM 2.0 FIFO" } else { "TPM 2.0 CRB" }
        }
        fn driver_type(&self) -> DriverType {
            DriverType::Char
        }
        fn init(&mut self) -> Result<(), DriverError> {
            Ok(())
        }
        fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
            let bytes = b"2.0\0".get(offset..).unwrap_or_default();
            let n = bytes.len().min(buf.len());
            buf[..n].copy_from_slice(&bytes[..n]);
            Ok(n)
        }
        fn write(&self, _: usize, _: &[u8]) -> Result<usize, DriverError> {
            Err(DriverError::NotSupported)
        }
        fn ioctl(&mut self, _: u32, _: u32) -> Result<u32, DriverError> {
            Err(DriverError::NotSupported)
        }
    }
}

#[cfg(all(test, not(target_os = "none")))]
#[path = "tpm2_tests.rs"]
mod tests;
