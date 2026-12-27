// SPDX-License-Identifier: MIT
//! Realtek RTS522A (10ec:522a) and RTS525A (10ec:525a) SD slot. Polled HAIMR and ping-pong RAM,
//! no bus mastering. The SD protocol is deliberately restricted to 3.3 V,
//! one-bit SDHC/SDXC and CMD17. This is not an SDHCI controller.
//!
//! Register references: Linux include/linux/rtsx_pci.h, rts5227.c,
//! rts5249.c, rtsx_pcr.c and rtsx_pci_sdmmc.c (v6.8), FreeBSD sys/dev/rtsx.
#[cfg(all(not(test), target_arch = "x86_64"))]
pub mod native;

/// Both chips share the registers. They differ in where these are mapped, how
/// the 3.3 V output is chosen, and in the pull resistors of the slot.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Chip {
    Rts522a,
    Rts525a,
}
impl Chip {
    pub fn of(vendor: u16, device: u16) -> Option<Self> {
        match (vendor, device) {
            (0x10ec, 0x522a) => Some(Self::Rts522a),
            (0x10ec, 0x525a) => Some(Self::Rts525a),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Rts522a => "Realtek RTS522A SD Card Reader",
            Self::Rts525a => "Realtek RTS525A SD Card Reader",
        }
    }
    /// The registers are in the first memory range of the RTS522A and in the
    /// second of the RTS525A.
    pub fn registers(self, bars: &[u32; 6]) -> Option<u64> {
        let first = self as usize;
        bar0(bars[first], bars[first + 1])
    }
}

// The HAIMR, pending and enable dwords must all fit in our one-page map.
pub fn bar0(lo: u32, hi: u32) -> Option<u64> {
    let high = match lo & 7 {
        0 => 0,
        4 => hi,
        _ => return None,
    };
    let bar = ((high as u64) << 32) | (lo & !15) as u64;
    (bar >= 4096 && bar >> 52 == 0 && bar & 4095 <= 4096 - 0x1c).then_some(bar)
}

pub trait Bus {
    fn read32(&mut self, offset: u32) -> u32;
    fn write32(&mut self, offset: u32, value: u32);
    fn delay_us(&mut self, us: u32);
}

const HAIMR: u32 = 0x10;
const BIPR: u32 = 0x14;
const BIER: u32 = 0x18;
const PRESENT: u32 = 1 << 16;
const WP: u32 = 1 << 19;
const CHANGE: u32 = 1 << 25;
const OVERCURRENT: u32 = (1 << 22) | (1 << 23);
const PP: u16 = 0xfa00;
const CFG: u16 = 0xfda0;
const CMD: u16 = 0xfda9;
const TRANSFER: u16 = 0xfdb3;
const R1_ERRORS: u32 = 0xfff9_e008;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Error {
    Gone,
    Changed,
    Power,
    Timeout,
    Register,
    Protocol,
    Unsupported,
    Range,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Media {
    pub sectors: u64,
    pub generation: u64,
    pub write_protected: bool,
}

pub struct Reader<B> {
    bus: B,
    chip: Chip,
    current: Option<Media>,
    generation: u64,
    // A card with a protocol or electrical fault stays off until removed.
    fault: Option<Error>,
    powered: bool,
}

impl<B: Bus> Reader<B> {
    pub fn new(bus: B, chip: Chip) -> Self {
        Self {
            bus,
            chip,
            current: None,
            generation: 0,
            fault: None,
            powered: false,
        }
    }
    fn status(&mut self) -> Result<u32, Error> {
        match self.bus.read32(BIPR) {
            u32::MAX => Err(Error::Gone),
            s => Ok(s),
        }
    }
    fn check(&mut self) -> Result<u32, Error> {
        let s = self.status()?;
        if s & OVERCURRENT != 0 {
            return Err(Error::Power);
        }
        if s & (PRESENT | CHANGE) != PRESENT {
            return Err(Error::Changed);
        }
        Ok(s)
    }
    // With interrupts masked, the SD-specific latch may be visible before
    // the PCI summary. Sample both before publishing a card or sector.
    fn verify_media(&mut self) -> Result<u32, Error> {
        self.check()?;
        if self.get(0xfd6e)? & 6 != 0 {
            return Err(Error::Power);
        }
        self.check()
    }
    fn reg(&mut self, addr: u16, write: Option<(u8, u8)>) -> Result<u8, Error> {
        let op = write.map_or(0, |(mask, data)| {
            (1 << 30) | ((mask as u32) << 8) | data as u32
        });
        self.bus
            .write32(HAIMR, (1 << 31) | ((addr as u32 & 0x3fff) << 16) | op);
        for _ in 0..256 {
            let v = self.bus.read32(HAIMR);
            if v == u32::MAX {
                return Err(Error::Gone);
            }
            if v >> 31 == 0 {
                if write.is_some_and(|(_, data)| v as u8 != data) {
                    return Err(Error::Register);
                }
                return Ok(v as u8);
            }
            self.bus.delay_us(1);
        }
        Err(Error::Timeout)
    }
    fn set(&mut self, addr: u16, mask: u8, value: u8) -> Result<(), Error> {
        self.reg(addr, Some((mask, value))).map(|_| ())
    }
    fn get(&mut self, addr: u16) -> Result<u8, Error> {
        self.reg(addr, None)
    }

    pub fn initialize(&mut self) -> Result<(), Error> {
        self.status()?;
        self.bus.write32(BIER, 0);
        self.set(0xfc00, 1, 0)?; // SSC on
        self.bus.delay_us(200);
        self.set(0xfe60, 3, 0)?; // host awake
        self.set(0xfe5b, 0x1e, 0x10)?;
        self.off()?;
        self.set(0xfc11, 0xff, 0x50)?;
        self.set(0xfc12, 0xff, 0x12)?;
        self.status().map(|_| ())
    }

    /// Take the power off the card.
    pub fn rest(&mut self) {
        let _ = self.off();
    }

    fn off(&mut self) -> Result<(), Error> {
        self.current = None;
        // Continue through power-gate shutdown even if stopping SD failed.
        let mut result = Ok(());
        for (addr, mask, data) in [
            (0xfd54, 0x44, 0x44),
            (0xfd55, 4, 0),
            (0xfd69, 4, 0),
            (0xfd50, 3, 3),
            (0xfe75, 6, 0),
            (0xfd61, 0xff, 0x55),
            (0xfd62, 0xff, 0xd5),
        ]
        .into_iter()
        .chain((self.chip == Chip::Rts525a).then_some([(0xfd60, 0xff, 0x66), (0xfd63, 0xff, 0x55)]).into_iter().flatten())
        {
            if let Err(e) = self.set(addr, mask, data) {
                if e == Error::Gone {
                    return Err(e);
                }
                result = Err(e)
            }
        }
        if result.is_ok() {
            self.powered = false
        }
        result
    }

    fn clock(&mut self, initial: bool) -> Result<(), Error> {
        // Identification: (118+2) MHz / 4 / 128. Data: (158+2) MHz / 8.
        let (divider, n, cfg) = if initial {
            (0x37, 118, 0x80)
        } else {
            (0x49, 158, 0)
        };
        self.set(CFG, 0xcf, cfg)?;
        self.set(0xfc02, 1, 1)?;
        self.set(0xfc2e, 0xff, 0x24)?;
        self.set(0xfc03, 0xff, divider)?;
        self.set(0xfc11, 0x80, 0)?;
        self.set(0xfc12, 7, 0)?;
        self.set(0xfc0f, 0xff, n)?;
        self.set(0xfc11, 0x80, 0x80)?;
        self.bus.delay_us(200);
        self.set(0xfc02, 1, 0)?;
        self.set(0xfda8, 0xff, 0)?;
        self.set(0xfda7, 8, 0)
    }

    fn power_up(&mut self) -> Result<(), Error> {
        self.check()?;
        // Choose the 3.3 V output before connecting the card rail.
        match self.chip {
            Chip::Rts522a => self.output_522a()?,
            Chip::Rts525a => {
                self.set(0xff73, 7, 7)?; // card supply
                self.set(0xff71, 7, 7)?; // signal lines
            }
        }
        self.set(0xfda6, 0x80, 0)?; // pad voltage 3.3 V, never enter UHS
        self.set(0xfd5c, 7, 2)?;
        self.set(0xfd52, 15, 4)?;
        self.clock(true)?;
        self.set(0xfd69, 4, 4)?;
        if self.chip == Chip::Rts525a {
            self.set(0xfd60, 0xff, 0x66)?;
            self.set(0xfd63, 0xff, 0xaa)?;
        }
        self.set(0xfd61, 0xff, 0xaa)?;
        self.set(0xfd62, 0xff, 0xe9)?;
        self.set(0xfc00, 2, 0)?;
        self.set(0xfd6a, 0x0f, 0x0c)?; // detect and latch faults, BIER stays masked
        self.check()?;
        self.powered = true;
        self.set(0xfd50, 3, 1)?;
        self.set(0xfe75, 6, 2)?;
        for _ in 0..20 {
            self.bus.delay_us(1000);
            self.check()?;
            if self.get(0xfd6e)? & 6 != 0 {
                return Err(Error::Power);
            }
        }
        self.set(0xfd50, 3, 0)?;
        self.set(0xfe75, 6, 6)?;
        self.bus.delay_us(1000);
        self.check()?;
        self.set(0xfd55, 4, 4)?;
        self.set(0xfda5, 0xc0, 0x80)?;
        self.bus.delay_us(1000);
        self.set(0xfda5, 0xc0, 0)
    }

    fn output_522a(&mut self) -> Result<(), Error> {
        for (addr, value) in [(0xfe3d, 0xe4), (0xfe3e, 0x57), (0xfe3f, 8), (0xfe3c, 0x81)] {
            self.set(addr, 0xff, value)?;
        }
        let mut ready = false;
        for _ in 0..100 {
            if self.get(0xfe3c)? & 0x80 == 0 {
                ready = true;
                break;
            }
            self.bus.delay_us(10)
        }
        ready.then_some(()).ok_or(Error::Timeout)
    }

    fn command(&mut self, index: u8, arg: u32) -> Result<[u8; 16], Error> {
        self.check()?;
        if self.get(0xfd6e)? & 6 != 0 {
            return Err(Error::Power);
        }
        let response = match index {
            0 => 4,
            2 | 9 => 2,
            7 => 9,
            41 => 5,
            _ => 1,
        };
        self.set(CMD, 0xff, 0x40 | index)?;
        for (i, b) in arg.to_be_bytes().into_iter().enumerate() {
            self.set(CMD + 1 + i as u16, 0xff, b)?;
        }
        if index == 17 {
            for (i, b) in [0, 2, 1, 0].into_iter().enumerate() {
                self.set(0xfdaf + i as u16, 0xff, b)?;
            }
        }
        self.set(CFG + 1, 0xff, response)?;
        self.set(0xfd5b, 1, 1)?;
        let (mode, done) = if index == 17 {
            (0x8c, 0x40)
        } else {
            (0x88, 0x60)
        };
        self.set(TRANSFER, 0xff, mode)?;
        for _ in 0..5000 {
            self.check()?;
            let transfer = self.get(TRANSFER)?;
            if transfer & 0x10 != 0 {
                return Err(Error::Protocol);
            }
            if transfer & done != done {
                self.bus.delay_us(20);
                continue;
            }
            let mut r = [0u8; 16];
            if index == 0 {
                return Ok(r);
            }
            let errors = if index == 41 {
                0
            } else if index == 17 {
                0xc2
            } else {
                0x80
            };
            if self.get(0xfda3)? & errors != 0 || self.get(0xfda4)? & 1 != 0 {
                return Err(Error::Protocol);
            }
            let (base, len) = if response == 2 { (PP, 16) } else { (CMD, 5) };
            if self.get(base)? & 0xc0 != 0 {
                return Err(Error::Protocol);
            }
            for i in 1..len {
                r[i - 1] = self.get(base + i as u16)?;
            }
            self.check()?;
            return Ok(r);
        }
        Err(Error::Timeout)
    }
    fn short(&mut self, index: u8, arg: u32) -> Result<u32, Error> {
        let r = self.command(index, arg)?;
        Ok(u32::from_be_bytes([r[0], r[1], r[2], r[3]]))
    }
    fn identify(&mut self) -> Result<u64, Error> {
        self.power_up()?;
        self.command(0, 0)?;
        if self.short(8, 0x1aa)? & 0xfff != 0x1aa {
            return Err(Error::Unsupported);
        }
        let mut ready = false;
        for _ in 0..100 {
            let app = self.short(55, 0)?;
            if app & (R1_ERRORS | 0x20) != 0x20 {
                return Err(Error::Protocol);
            }
            let ocr = self.short(41, 0x40ff8000)?;
            if ocr >> 31 != 0 {
                if ocr & (1 << 30) == 0 || ocr & 0x00ff8000 == 0 {
                    return Err(Error::Unsupported);
                }
                ready = true;
                break;
            }
            self.bus.delay_us(10000);
        }
        if !ready {
            return Err(Error::Timeout);
        }
        self.command(2, 0)?;
        let r6 = self.short(3, 0)?;
        let rca = r6 & 0xffff0000;
        if rca == 0 || r6 & 0xe000 != 0 {
            return Err(Error::Protocol);
        }
        let csd = self.command(9, rca)?;
        if csd[0] >> 6 != 1 || csd[5] & 15 != 9 {
            return Err(Error::Unsupported);
        }
        let size = u32::from_be_bytes([0, csd[7] & 0x3f, csd[8], csd[9]]);
        if self.short(7, rca)? & R1_ERRORS != 0 {
            return Err(Error::Protocol);
        }
        let status = self.short(13, rca)?;
        if status & (R1_ERRORS | 0x1f00) != 0x900 {
            return Err(Error::Protocol);
        }
        self.clock(false)?;
        Ok((size as u64 + 1) * 1024)
    }

    fn fault(&mut self, e: Error) -> Error {
        self.current = None;
        if e != Error::Changed {
            self.fault = Some(e);
        }
        if e != Error::Gone {
            if let Err(err) = self.off() {
                self.fault = Some(err);
                return err;
            }
        }
        e
    }

    pub fn poll(&mut self) -> Result<Option<Media>, Error> {
        let s = self.status().map_err(|e| self.fault(e))?;
        if s & CHANGE != 0 || s & PRESENT == 0 {
            if self.powered {
                self.off()?;
            }
            self.current = None;
            if s & CHANGE != 0 {
                self.bus.write32(BIPR, CHANGE);
            }
            if s & PRESENT == 0 {
                // Only clear latched faults with the rail off and slot empty.
                if s & OVERCURRENT != 0 || self.fault == Some(Error::Power) {
                    self.set(0xfd6a, 3, 3)?;
                    self.bus.delay_us(100);
                    self.set(0xfd6a, 3, 0)?;
                    self.bus.write32(BIPR, s & OVERCURRENT);
                }
                self.fault = None;
                return Ok(None);
            }
            if self.fault != Some(Error::Power) {
                self.fault = None;
            }
            // Let the owner retire the previous attachment before powering up.
            return Err(Error::Changed);
        }
        if let Some(e) = self.fault {
            return Err(e);
        }
        if s & OVERCURRENT != 0 {
            return Err(self.fault(Error::Power));
        }
        if let Some(media) = self.current {
            self.verify_media().map_err(|e| self.fault(e))?;
            return Ok(Some(media));
        }
        self.bus.delay_us(100000);
        let sectors = self.identify().map_err(|e| self.fault(e))?;
        let flags = self.verify_media().map_err(|e| self.fault(e))?;
        self.generation = self.generation.wrapping_add(1);
        let media = Media {
            generation: self.generation,
            sectors,
            write_protected: flags & WP != 0,
        };
        self.current = Some(media);
        Ok(self.current)
    }

    pub fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), Error> {
        let media = self.current.ok_or(Error::Changed)?;
        if buf.is_empty()
            || buf.len() % 512 != 0
            || lba
                .checked_add((buf.len() / 512) as u64)
                .is_none_or(|end| end > media.sectors)
        {
            return Err(Error::Range);
        }
        for (i, chunk) in buf.chunks_exact_mut(512).enumerate() {
            let result = (|| {
                if self.short(17, (lba + i as u64) as u32)? & R1_ERRORS != 0 {
                    return Err(Error::Protocol);
                }
                for (j, b) in chunk.iter_mut().enumerate() {
                    if j % 32 == 0 {
                        self.check()?;
                    }
                    *b = self.get(PP + j as u16)?;
                }
                self.verify_media()?;
                Ok(())
            })();
            if let Err(e) = result {
                buf.fill(0);
                return Err(self.fault(e));
            }
        }
        Ok(())
    }
}
