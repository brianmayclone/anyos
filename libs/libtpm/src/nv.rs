//! Small places for data that survive a restart, each with rules of its own.
use crate::codes::{rc, Rc};
use crate::crypto::{check_hash, digest_size, hash};
use crate::wire::{Put, Reader};
use alloc::{vec, vec::Vec};

/// Bits of the attributes.
pub(crate) mod attr {
    pub const PPWRITE: u32 = 1;
    pub const OWNERWRITE: u32 = 1 << 1;
    pub const AUTHWRITE: u32 = 1 << 2;
    pub const POLICYWRITE: u32 = 1 << 3;
    pub const POLICY_DELETE: u32 = 1 << 10;
    pub const WRITELOCKED: u32 = 1 << 11;
    pub const WRITEALL: u32 = 1 << 12;
    pub const WRITEDEFINE: u32 = 1 << 13;
    pub const WRITE_STCLEAR: u32 = 1 << 14;
    pub const GLOBALLOCK: u32 = 1 << 15;
    pub const PPREAD: u32 = 1 << 16;
    pub const OWNERREAD: u32 = 1 << 17;
    pub const AUTHREAD: u32 = 1 << 18;
    pub const POLICYREAD: u32 = 1 << 19;
    pub const NO_DA: u32 = 1 << 25;
    pub const ORDERLY: u32 = 1 << 26;
    pub const CLEAR_STCLEAR: u32 = 1 << 27;
    pub const READLOCKED: u32 = 1 << 28;
    pub const WRITTEN: u32 = 1 << 29;
    pub const PLATFORMCREATE: u32 = 1 << 30;
    pub const READ_STCLEAR: u32 = 1 << 31;
    /// Set by the TPM alone.
    pub const STATE: u32 = WRITELOCKED | READLOCKED | WRITTEN;
    pub const WRITERS: u32 = PPWRITE | OWNERWRITE | AUTHWRITE | POLICYWRITE;
    pub const READERS: u32 = PPREAD | OWNERREAD | AUTHREAD | POLICYREAD;
    pub const RESERVED: u32 = 0x01f0_0300;
}

pub(crate) const MAX_SIZE: usize = 2048;
/// What all places together may hold.
pub(crate) const MAX_TOTAL: usize = 64 * 1024;
pub(crate) const MAX_COUNT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Ordinary,
    Counter,
    Bits,
    Extend,
    PinFail,
    PinPass,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NvPublic {
    pub index: u32,
    pub name_alg: u16,
    pub attributes: u32,
    pub policy: Vec<u8>,
    pub size: u16,
}

impl NvPublic {
    pub fn read(r: &mut Reader) -> Rc<Self> {
        let index = r.u32()?;
        if index >> 24 != 1 {
            return Err(rc::VALUE);
        }
        let name_alg = check_hash(r.u16()?)?;
        let attributes = r.u32()?;
        let policy = r.limited(64)?;
        let size = r.u16()?;
        Ok(Self { index, name_alg, attributes, policy, size })
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.u32(self.index).u16(self.name_alg).u32(self.attributes);
        out.sized(&self.policy).u16(self.size);
        out
    }

    pub fn name(&self) -> Vec<u8> {
        let mut name = self.name_alg.to_be_bytes().to_vec();
        name.extend(hash(self.name_alg, &[&self.bytes()]));
        name
    }

    pub fn has(&self, bits: u32) -> bool {
        self.attributes & bits == bits
    }

    pub fn kind(&self) -> Rc<Use> {
        Ok(match self.attributes >> 4 & 15 {
            0 => Use::Ordinary,
            1 => Use::Counter,
            2 => Use::Bits,
            4 => Use::Extend,
            8 => Use::PinFail,
            9 => Use::PinPass,
            _ => return Err(rc::ATTRIBUTES),
        })
    }

    /// Whether a new place may have these rules.
    pub fn check(&self) -> Rc<()> {
        let any = |bits| self.attributes & bits != 0;
        if any(attr::RESERVED | attr::STATE) || !any(attr::WRITERS) || !any(attr::READERS) {
            return Err(rc::ATTRIBUTES);
        }
        if any(attr::CLEAR_STCLEAR) && self.kind()? == Use::Counter {
            return Err(rc::ATTRIBUTES);
        }
        if !self.policy.is_empty() && self.policy.len() != digest_size(self.name_alg) {
            return Err(rc::SIZE);
        }
        let fits = match self.kind()? {
            Use::Ordinary => self.size as usize <= MAX_SIZE,
            Use::Counter | Use::Bits => self.size == 8,
            Use::Extend => self.size as usize == digest_size(self.name_alg),
            Use::PinFail if !self.has(attr::NO_DA) => return Err(rc::ATTRIBUTES),
            Use::PinFail | Use::PinPass => {
                if any(attr::AUTHWRITE) {
                    return Err(rc::ATTRIBUTES);
                }
                self.size == 8
            }
        };
        if fits { Ok(()) } else { Err(rc::SIZE) }
    }
}

#[derive(Clone)]
pub(crate) struct Place {
    pub public: NvPublic,
    pub auth: Vec<u8>,
    pub data: Vec<u8>,
}

impl Place {
    pub fn new(public: NvPublic, auth: Vec<u8>) -> Self {
        let empty = if public.kind() == Ok(Use::Extend) { 0 } else { 0xff };
        let data = vec![empty; public.size as usize];
        Self { public, auth, data }
    }

    fn written(&self) -> bool {
        self.public.has(attr::WRITTEN)
    }

    /// The number in a counter, in a set of bits or before the first write.
    fn number(&self) -> u64 {
        match self.data[..].try_into() {
            Ok(bytes) if self.written() => u64::from_be_bytes(bytes),
            _ => 0,
        }
    }

    pub fn may_write(&self) -> Rc<()> {
        if self.public.has(attr::WRITELOCKED) { Err(rc::NV_LOCKED) } else { Ok(()) }
    }

    pub fn may_read(&self) -> Rc<()> {
        if self.public.has(attr::READLOCKED) {
            return Err(rc::NV_LOCKED);
        }
        if self.written() { Ok(()) } else { Err(rc::NV_UNINITIALIZED) }
    }

    pub fn read(&self, offset: usize, size: usize) -> Rc<&[u8]> {
        self.may_read()?;
        let end = offset.checked_add(size).ok_or(rc::NV_RANGE)?;
        self.data.get(offset..end).ok_or(rc::NV_RANGE)
    }

    fn done(&mut self) {
        self.public.attributes |= attr::WRITTEN;
    }

    pub fn write(&mut self, offset: usize, data: &[u8]) -> Rc<()> {
        self.may_write()?;
        if !matches!(self.public.kind()?, Use::Ordinary | Use::PinFail | Use::PinPass) {
            return Err(rc::ATTRIBUTES);
        }
        let end = offset.checked_add(data.len()).ok_or(rc::NV_RANGE)?;
        if end > self.data.len() || self.public.has(attr::WRITEALL) && data.len() != self.data.len() {
            return Err(rc::NV_RANGE);
        }
        self.data[offset..end].copy_from_slice(data);
        self.done();
        Ok(())
    }

    /// A new counter starts above every counter that ever existed.
    pub fn increment(&mut self, highest: u64) -> Rc<u64> {
        self.may_write()?;
        if self.public.kind()? != Use::Counter {
            return Err(rc::ATTRIBUTES);
        }
        let value = if self.written() { self.number() } else { highest } + 1;
        self.data = value.to_be_bytes().to_vec();
        self.done();
        Ok(value)
    }

    pub fn set_bits(&mut self, bits: u64) -> Rc<()> {
        self.may_write()?;
        if self.public.kind()? != Use::Bits {
            return Err(rc::ATTRIBUTES);
        }
        self.data = (self.number() | bits).to_be_bytes().to_vec();
        self.done();
        Ok(())
    }

    pub fn extend(&mut self, data: &[u8]) -> Rc<()> {
        self.may_write()?;
        if self.public.kind()? != Use::Extend {
            return Err(rc::ATTRIBUTES);
        }
        self.data = hash(self.public.name_alg, &[&self.data, data]);
        self.done();
        Ok(())
    }

    /// Failed and allowed attempts of a place that holds a PIN.
    pub fn pin(&self) -> (u32, u32) {
        let number = self.number();
        ((number >> 32) as u32, number as u32)
    }

    pub fn set_pin_count(&mut self, count: u32) {
        let limit = self.pin().1;
        self.data = ((count as u64) << 32 | limit as u64).to_be_bytes().to_vec();
    }

    /// Locks that only last until the next start.
    pub fn restart(&mut self) {
        let public = &mut self.public;
        if public.has(attr::CLEAR_STCLEAR) {
            public.attributes &= !attr::WRITTEN;
        }
        public.attributes &= !attr::READLOCKED;
        if !public.has(attr::WRITEDEFINE) || !public.has(attr::WRITTEN) {
            public.attributes &= !attr::WRITELOCKED;
        }
    }

    pub fn save(&self, out: &mut Vec<u8>) {
        out.raw(&self.public.bytes()).sized(&self.auth).sized(&self.data);
    }

    pub fn load(r: &mut Reader) -> Rc<Self> {
        let public = NvPublic::read(r)?;
        public.kind()?;
        let place = Self { auth: r.limited(64)?, data: r.limited(MAX_SIZE)?, public };
        if place.data.len() != place.public.size as usize {
            return Err(rc::SIZE);
        }
        Ok(place)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::codes::alg;

    pub fn place(kind: u32, extra: u32, size: u16) -> NvPublic {
        let attributes = kind << 4 | attr::OWNERWRITE | attr::OWNERREAD | extra;
        NvPublic { index: 0x0150_0001, name_alg: alg::SHA256, attributes, policy: vec![], size }
    }

    #[test]
    fn ordinary_places_check_their_borders() {
        let mut nv = Place::new(place(0, attr::WRITEDEFINE, 8), vec![]);
        assert_eq!(nv.read(0, 8), Err(rc::NV_UNINITIALIZED));
        nv.write(2, b"abc").unwrap();
        assert_eq!(nv.read(0, 8).unwrap(), b"\xff\xffabc\xff\xff\xff");
        assert_eq!(nv.write(6, b"abc"), Err(rc::NV_RANGE));
        assert_eq!(nv.read(usize::MAX, 2), Err(rc::NV_RANGE));
        nv.public.attributes |= attr::WRITELOCKED | attr::READLOCKED;
        assert_eq!((nv.write(0, b"x"), nv.may_read()), (Err(rc::NV_LOCKED), Err(rc::NV_LOCKED)));
        nv.restart();
        assert_eq!((nv.write(0, b"x"), nv.may_read()), (Err(rc::NV_LOCKED), Ok(())));
        let mut bytes = Vec::new();
        nv.save(&mut bytes);
        let back = Place::load(&mut Reader(&bytes)).unwrap();
        assert_eq!((back.public, back.data), (nv.public, nv.data));
    }

    #[test]
    fn counters_never_go_back() {
        let mut nv = Place::new(place(1, 0, 8), vec![]);
        assert_eq!((nv.increment(41), nv.increment(0)), (Ok(42), Ok(43)));
        assert_eq!(nv.write(0, &[0; 8]), Err(rc::ATTRIBUTES));
        let mut bits = Place::new(place(2, 0, 8), vec![]);
        bits.set_bits(5).unwrap();
        bits.set_bits(2).unwrap();
        assert_eq!(bits.read(7, 1).unwrap(), [7]);
        let mut list = Place::new(place(4, 0, 32), vec![]);
        list.extend(b"x").unwrap();
        assert_eq!(list.read(0, 32).unwrap(), hash(alg::SHA256, &[&[0; 32], b"x"]));
    }

    #[test]
    fn senseless_rules_are_refused() {
        assert_eq!(place(0, 0, 8).check(), Ok(()));
        assert_eq!(place(1, 0, 9).check(), Err(rc::SIZE));
        assert_eq!(place(3, 0, 8).check(), Err(rc::ATTRIBUTES));
        assert_eq!(place(0, attr::WRITTEN, 8).check(), Err(rc::ATTRIBUTES));
        assert_eq!(place(0, 0, MAX_SIZE as u16 + 1).check(), Err(rc::SIZE));
        assert_eq!(place(8, 0, 8).check(), Err(rc::ATTRIBUTES));
        let mut nobody = place(0, 0, 8);
        nobody.attributes = 0;
        assert_eq!(nobody.check(), Err(rc::ATTRIBUTES));
    }
}
