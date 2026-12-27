//! What can be asked of the tester's computer, and the answers. There is
//! nothing else: no command line, no files, no screen and no free text for
//! the person in front of it.

use alloc::{string::String, vec::Vec};

/// Bus, slot and function.
pub type At = [u8; 3];

/// A sentence that the app has in its own language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Phase {
    Looking,
    Reading,
    Writing,
    Building,
    Trying,
    Works,
    WorksNot,
    Restarting,
    Waiting,
    Finished,
}
impl Phase {
    pub const ALL: [Self; 10] = [
        Self::Looking,
        Self::Reading,
        Self::Writing,
        Self::Building,
        Self::Trying,
        Self::Works,
        Self::WorksNot,
        Self::Restarting,
        Self::Waiting,
        Self::Finished,
    ];
}

/// ACPI tables that may be read. Others can hold the product key of the
/// computer (MSDM, SLIC) or its serial number.
pub const TABLES: [[u8; 4]; 7] = [*b"DSDT", *b"SSDT", *b"FACP", *b"APIC", *b"MCFG", *b"DMAR", *b"IVRS"];

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Request {
    Devices,
    /// PCI configuration space.
    Config(At),
    /// The n-th table with this signature.
    Table([u8; 4], u8),
    /// Kernel messages behind this position.
    Log(u64),
    Load { permit: Vec<u8>, signature: Vec<u8>, driver: Vec<u8> },
    Status,
    /// The driver with this name.
    Unload(String),
    Restart,
    /// Restarts and tests this driver for graphics in that one start.
    Graphics(String),
    /// About the device with this number in the list, if any.
    Say(Phase, Option<u16>),
    End,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Device {
    pub at: At,
    pub vendor: u16,
    pub device: u16,
    pub subsystem: [u16; 2],
    /// Class, subclass, interface and revision.
    pub class: [u8; 4],
    /// The driver of anyOS that holds it, or nothing.
    pub holder: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// First message of every connection.
    Hello {
        version: String,
        kernel: String,
        /// Number of the visit in the kernel. None as long as it is closed.
        visit: Option<[u8; 16]>,
        /// The driver that was being tried when the computer stopped.
        crashed: Option<String>,
    },
    Devices { pci: Vec<Device>, usb: Vec<String> },
    Bytes(Vec<u8>),
    /// The text, and the position behind it.
    Log(u64, String),
    /// One line for each driver, and what they printed.
    Status { state: String, why: String, printed: String },
    Done,
    /// It was not done, and why.
    Refused(String),
    End,
}

/// The message makes no sense. The connection ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Broken;

struct Writer(Vec<u8>);
impl Writer {
    fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.extend((bytes.len() as u32).to_le_bytes());
        self.raw(bytes)
    }
    fn raw(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.extend(bytes);
        self
    }
    fn maybe(&mut self, bytes: Option<&[u8]>) -> &mut Self {
        match bytes {
            None => self.raw(&[0]),
            Some(b) => self.raw(&[1]).bytes(b),
        }
    }
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Broken> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Broken)?;
        self.0 = rest;
        Ok(*head)
    }
    fn byte(&mut self) -> Result<u8, Broken> {
        Ok(self.array::<1>()?[0])
    }
    fn short(&mut self) -> Result<u16, Broken> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn bytes(&mut self) -> Result<&'a [u8], Broken> {
        let n = u32::from_le_bytes(self.array()?) as usize;
        let (head, rest) = self.0.split_at_checked(n).ok_or(Broken)?;
        self.0 = rest;
        Ok(head)
    }
    fn text(&mut self) -> Result<String, Broken> {
        core::str::from_utf8(self.bytes()?).map(String::from).map_err(|_| Broken)
    }
    fn maybe<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Broken>) -> Result<Option<T>, Broken> {
        match self.byte()? {
            0 => Ok(None),
            1 => read(self).map(Some),
            _ => Err(Broken),
        }
    }
    /// Grows only with what is really there.
    fn list<T>(&mut self, read: impl Fn(&mut Self) -> Result<T, Broken>) -> Result<Vec<T>, Broken> {
        let mut out = Vec::new();
        for _ in 0..self.short()? {
            out.push(read(self)?);
        }
        Ok(out)
    }
    fn all<T>(self, value: T) -> Result<T, Broken> {
        if self.0.is_empty() { Ok(value) } else { Err(Broken) }
    }
}

impl Request {
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer(Vec::new());
        match self {
            Self::Devices => w.raw(&[1]),
            Self::Config(at) => w.raw(&[2]).raw(at),
            Self::Table(name, n) => w.raw(&[3]).raw(name).raw(&[*n]),
            Self::Log(from) => w.raw(&[4]).raw(&from.to_le_bytes()),
            Self::Load { permit, signature, driver } => w.raw(&[5]).bytes(permit).bytes(signature).bytes(driver),
            Self::Status => w.raw(&[6]),
            Self::Unload(name) => w.raw(&[7]).bytes(name.as_bytes()),
            Self::Restart => w.raw(&[8]),
            Self::Say(phase, device) => {
                w.raw(&[9, *phase as u8]);
                match device {
                    None => w.raw(&[0]),
                    Some(d) => w.raw(&[1]).raw(&d.to_le_bytes()),
                }
            }
            Self::End => w.raw(&[10]),
            Self::Graphics(name) => w.raw(&[11]).bytes(name.as_bytes()),
        };
        w.0
    }

    pub fn read(message: &[u8]) -> Result<Self, Broken> {
        let mut r = Reader(message);
        let out = match r.byte()? {
            1 => Self::Devices,
            2 => Self::Config(r.array()?),
            3 => {
                let name = r.array()?;
                if !TABLES.contains(&name) {
                    return Err(Broken);
                }
                Self::Table(name, r.byte()?)
            }
            4 => Self::Log(u64::from_le_bytes(r.array()?)),
            5 => Self::Load { permit: r.bytes()?.into(), signature: r.bytes()?.into(), driver: r.bytes()?.into() },
            6 => Self::Status,
            7 => Self::Unload(r.text()?),
            8 => Self::Restart,
            9 => {
                let phase = *Phase::ALL.get(r.byte()? as usize).ok_or(Broken)?;
                Self::Say(phase, r.maybe(Reader::short)?)
            }
            10 => Self::End,
            11 => Self::Graphics(r.text()?),
            _ => return Err(Broken),
        };
        r.all(out)
    }
}

impl Answer {
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer(Vec::new());
        match self {
            Self::Hello { version, kernel, visit, crashed } => w
                .raw(&[1])
                .bytes(version.as_bytes())
                .bytes(kernel.as_bytes())
                .maybe(visit.as_ref().map(|v| &v[..]))
                .maybe(crashed.as_ref().map(|c| c.as_bytes())),
            Self::Devices { pci, usb } => {
                w.raw(&[2]).raw(&(pci.len() as u16).to_le_bytes());
                for d in pci.iter().take(u16::MAX as usize) {
                    w.raw(&d.at);
                    for id in [d.vendor, d.device, d.subsystem[0], d.subsystem[1]] {
                        w.raw(&id.to_le_bytes());
                    }
                    w.raw(&d.class).bytes(d.holder.as_bytes());
                }
                w.raw(&(usb.len() as u16).to_le_bytes());
                for name in usb.iter().take(u16::MAX as usize) {
                    w.bytes(name.as_bytes());
                }
                &mut w
            }
            Self::Bytes(b) => w.raw(&[3]).bytes(b),
            Self::Log(next, text) => w.raw(&[4]).raw(&next.to_le_bytes()).bytes(text.as_bytes()),
            Self::Status { state, why, printed } => {
                w.raw(&[5]).bytes(state.as_bytes()).bytes(why.as_bytes()).bytes(printed.as_bytes())
            }
            Self::Done => w.raw(&[6]),
            Self::Refused(why) => w.raw(&[7]).bytes(why.as_bytes()),
            Self::End => w.raw(&[8]),
        };
        w.0
    }

    pub fn read(message: &[u8]) -> Result<Self, Broken> {
        let mut r = Reader(message);
        let out = match r.byte()? {
            1 => Self::Hello {
                version: r.text()?,
                kernel: r.text()?,
                visit: r.maybe(|r| r.bytes()?.try_into().map_err(|_| Broken))?,
                crashed: r.maybe(Reader::text)?,
            },
            2 => {
                let pci = r.list(|r| {
                    Ok(Device {
                        at: r.array()?,
                        vendor: r.short()?,
                        device: r.short()?,
                        subsystem: [r.short()?, r.short()?],
                        class: r.array()?,
                        holder: r.text()?,
                    })
                })?;
                Self::Devices { pci, usb: r.list(Reader::text)? }
            }
            3 => Self::Bytes(r.bytes()?.into()),
            4 => Self::Log(u64::from_le_bytes(r.array()?), r.text()?),
            5 => Self::Status { state: r.text()?, why: r.text()?, printed: r.text()? },
            6 => Self::Done,
            7 => Self::Refused(r.text()?),
            8 => Self::End,
            _ => return Err(Broken),
        };
        r.all(out)
    }
}
