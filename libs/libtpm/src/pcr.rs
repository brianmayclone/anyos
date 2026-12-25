//! The registers that record what a machine started.
use crate::codes::{alg, rc, Rc};
use crate::crypto::{digest_size, hash};
use crate::wire::{Put, Reader};
use alloc::{vec, vec::Vec};

pub(crate) const COUNT: usize = 24;
pub(crate) const BANKS: [u16; 3] = [alg::SHA1, alg::SHA256, alg::SHA384];
/// The register that programs may clear, and the one for tests.
const DEBUG: usize = 16;
const APPLICATION: usize = 23;

/// Registers of one bank, a bit for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Selection(pub Vec<(u16, u32)>);

impl Selection {
    pub fn read(r: &mut Reader) -> Rc<Self> {
        let count = r.u32()?;
        if count > 4 {
            return Err(rc::SIZE);
        }
        let mut banks = Vec::new();
        for _ in 0..count {
            let bank = r.u16()?;
            if digest_size(bank) == 0 {
                return Err(rc::HASH);
            }
            let size = r.u8()? as usize;
            if size > 4 {
                return Err(rc::VALUE);
            }
            let bits = r.bytes(size)?.iter().rev().fold(0, |bits, byte| bits << 8 | *byte as u32);
            if bits >> COUNT != 0 {
                return Err(rc::VALUE);
            }
            banks.push((bank, bits));
        }
        Ok(Self(banks))
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        out.u32(self.0.len() as u32);
        for (bank, bits) in &self.0 {
            out.u16(*bank).u8(3).raw(&bits.to_le_bytes()[..3]);
        }
    }

    /// Without the registers that do not exist.
    pub fn existing(&self) -> Self {
        let keep = |(bank, bits): &(u16, u32)| (*bank, if BANKS.contains(bank) { *bits } else { 0 });
        Self(self.0.iter().map(keep).collect())
    }
}

pub(crate) struct Pcrs {
    /// One list of registers for every bank.
    values: Vec<Vec<Vec<u8>>>,
    /// Counts the changes, so that policies notice them.
    pub changes: u32,
}

impl Pcrs {
    pub fn new() -> Self {
        let start = |index: usize, size: usize| vec![if (17..=22).contains(&index) { 0xff } else { 0 }; size];
        let bank = |alg: &u16| (0..COUNT).map(|index| start(index, digest_size(*alg))).collect();
        Self { values: BANKS.iter().map(bank).collect(), changes: 0 }
    }

    pub fn get(&self, bank: u16, index: usize) -> Option<&[u8]> {
        let bank = BANKS.iter().position(|alg| *alg == bank)?;
        self.values[bank].get(index).map(Vec::as_slice)
    }

    /// Whether software at this locality may add to a register.
    pub fn may_extend(index: usize, locality: u8) -> bool {
        match index {
            0..=16 | 23 => true,
            17 | 18 => locality >= 2,
            19 => locality >= 2,
            20 => locality >= 1,
            21 | 22 => locality == 2,
            _ => false,
        }
    }

    pub fn may_reset(index: usize, locality: u8) -> bool {
        match index {
            DEBUG | APPLICATION => true,
            20..=22 => locality == 2,
            _ => false,
        }
    }

    /// Whether policies notice a change of the register.
    pub fn counts(index: usize) -> bool {
        index != DEBUG && index != APPLICATION
    }

    pub fn extend(&mut self, bank: u16, index: usize, digest: &[u8]) {
        let Some(at) = BANKS.iter().position(|alg| *alg == bank) else { return };
        if let Some(value) = self.values[at].get_mut(index) {
            *value = hash(bank, &[value, digest]);
            // Tests in these registers do not disturb a policy.
            if Self::counts(index) {
                self.changes = self.changes.wrapping_add(1);
            }
        }
    }

    pub fn reset(&mut self, index: usize, locality: u8) -> Rc<()> {
        if !Self::may_reset(index, locality) {
            return Err(rc::LOCALITY);
        }
        for bank in &mut self.values {
            bank[index].fill(0);
        }
        Ok(())
    }

    /// The digest of the selected registers in their order.
    pub fn digest(&self, alg: u16, selection: &Selection) -> Vec<u8> {
        let mut parts: Vec<&[u8]> = Vec::new();
        for (bank, bits) in &selection.0 {
            parts.extend((0..COUNT).filter(|i| bits >> i & 1 != 0).filter_map(|i| self.get(*bank, i)));
        }
        hash(alg, &parts)
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        out.u32(self.changes);
        self.values.iter().flatten().for_each(|value| {
            out.raw(value);
        });
    }

    pub fn read(r: &mut Reader) -> Rc<Self> {
        let mut pcrs = Self::new();
        pcrs.changes = r.u32()?;
        for value in pcrs.values.iter_mut().flatten() {
            *value = r.bytes(value.len())?.to_vec();
        }
        Ok(pcrs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_only_grow() {
        let mut pcrs = Pcrs::new();
        assert_eq!(pcrs.get(alg::SHA256, 0).unwrap(), [0; 32]);
        assert_eq!(pcrs.get(alg::SHA1, 17).unwrap(), [0xff; 20]);
        pcrs.extend(alg::SHA256, 7, &[1; 32]);
        assert_eq!(pcrs.get(alg::SHA256, 7).unwrap(), hash(alg::SHA256, &[&[0; 32], &[1; 32]]));
        assert_eq!((pcrs.reset(7, 0), pcrs.changes), (Err(rc::LOCALITY), 1));
        pcrs.extend(alg::SHA256, 23, &[1; 32]);
        pcrs.extend(alg::SHA512, 0, &[1; 64]);
        pcrs.extend(alg::SHA256, 99, &[1; 32]);
        assert_eq!((pcrs.reset(23, 0), pcrs.changes), (Ok(()), 1));
        let mut bytes = Vec::new();
        pcrs.write(&mut bytes);
        assert_eq!(Pcrs::read(&mut Reader(&bytes)).unwrap().values, pcrs.values);
        assert!(Pcrs::read(&mut Reader(&bytes[1..])).is_err());
    }

    #[test]
    fn selections_are_checked() {
        let good = [0, 0, 0, 1, 0, 0xb, 3, 0x81, 0, 1];
        let selection = Selection::read(&mut Reader(&good)).unwrap();
        assert_eq!(selection, Selection(vec![(alg::SHA256, 0x1_0081)]));
        let mut out = Vec::new();
        selection.write(&mut out);
        assert_eq!(out, good);
        for bad in [&[0, 0, 0, 9][..], &[0, 0, 0, 1, 0, 0xb, 9], &[0, 0, 0, 1, 0, 0xb, 4, 0, 0, 0, 1]] {
            assert!(Selection::read(&mut Reader(bad)).is_err());
        }
    }
}
