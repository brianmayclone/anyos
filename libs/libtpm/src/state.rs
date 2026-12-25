//! What a TPM remembers while the machine is off.
use crate::codes::{handle, rc, Rc};
use crate::nv::{Place, MAX_COUNT};
use crate::object::Object;
use crate::pcr::Pcrs;
use crate::wire::{Put, Reader};
use alloc::{collections::BTreeMap, vec::Vec};

const MAGIC: &[u8; 8] = b"ANYOSTPM";
const VERSION: u32 = 1;
pub(crate) const SEED: usize = 64;
pub(crate) const MAX_PERSISTENT: usize = 32;

/// One of the owners of a TPM: the owner itself, the maker or the firmware.
#[derive(Clone, Default)]
pub(crate) struct Hierarchy {
    pub seed: Vec<u8>,
    pub proof: Vec<u8>,
    pub auth: Vec<u8>,
    pub policy_alg: u16,
    pub policy: Vec<u8>,
}

impl Hierarchy {
    fn write(&self, out: &mut Vec<u8>) {
        out.sized(&self.seed).sized(&self.proof).sized(&self.auth);
        out.u16(self.policy_alg).sized(&self.policy);
    }

    fn read(r: &mut Reader) -> Rc<Self> {
        Ok(Self {
            seed: r.limited(SEED)?,
            proof: r.limited(SEED)?,
            auth: r.limited(64)?,
            policy_alg: r.u16()?,
            policy: r.limited(64)?,
        })
    }
}

/// Protection against guessing passwords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Guard {
    pub failed: u32,
    pub limit: u32,
    /// Seconds until one failed attempt is forgotten.
    pub recovery: u32,
    /// Seconds until the password of the lockout works again after a failure.
    pub lockout_recovery: u32,
    pub lockout_blocked: bool,
}

pub(crate) struct Saved {
    pub owner: Hierarchy,
    pub endorsement: Hierarchy,
    pub platform: Hierarchy,
    pub lockout: Hierarchy,
    pub guard: Guard,
    pub clear_disabled: bool,
    pub reset_count: u32,
    pub restart_count: u32,
    /// Milliseconds that this TPM has been running in all.
    pub clock: u64,
    /// The highest value of all counters that somebody deleted.
    pub counters: u64,
    pub places: BTreeMap<u32, Place>,
    pub objects: BTreeMap<u32, Object>,
    /// The registers of a machine that sleeps.
    pub sleeping: Option<Pcrs>,
}

impl Saved {
    /// A new TPM. `random` returns bytes that nobody can guess.
    pub fn new(mut random: impl FnMut(usize) -> Vec<u8>) -> Self {
        let mut own = || Hierarchy { seed: random(SEED), proof: random(SEED), ..Default::default() };
        Self {
            owner: own(),
            endorsement: own(),
            platform: own(),
            lockout: own(),
            guard: Guard { failed: 0, limit: 32, recovery: 600, lockout_recovery: 86400, lockout_blocked: false },
            clear_disabled: false,
            reset_count: 0,
            restart_count: 0,
            clock: 0,
            counters: 0,
            places: BTreeMap::new(),
            objects: BTreeMap::new(),
            sleeping: None,
        }
    }

    pub fn hierarchy(&self, id: u32) -> Rc<&Hierarchy> {
        match id {
            handle::OWNER => Ok(&self.owner),
            handle::ENDORSEMENT => Ok(&self.endorsement),
            handle::PLATFORM => Ok(&self.platform),
            handle::LOCKOUT => Ok(&self.lockout),
            _ => Err(rc::HIERARCHY),
        }
    }

    pub fn hierarchy_mut(&mut self, id: u32) -> Rc<&mut Hierarchy> {
        match id {
            handle::OWNER => Ok(&mut self.owner),
            handle::ENDORSEMENT => Ok(&mut self.endorsement),
            handle::PLATFORM => Ok(&mut self.platform),
            handle::LOCKOUT => Ok(&mut self.lockout),
            _ => Err(rc::HIERARCHY),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4096);
        out.raw(MAGIC).u32(VERSION);
        for hierarchy in [&self.owner, &self.endorsement, &self.platform, &self.lockout] {
            hierarchy.write(&mut out);
        }
        let guard = &self.guard;
        out.u32(guard.failed).u32(guard.limit).u32(guard.recovery).u32(guard.lockout_recovery);
        out.u8(guard.lockout_blocked as u8).u8(self.clear_disabled as u8);
        out.u32(self.reset_count).u32(self.restart_count).u64(self.clock).u64(self.counters);
        out.u32(self.places.len() as u32);
        self.places.values().for_each(|place| place.save(&mut out));
        out.u32(self.objects.len() as u32);
        for (id, object) in &self.objects {
            out.u32(*id);
            object.write(&mut out);
        }
        out.u8(self.sleeping.is_some() as u8);
        if let Some(pcrs) = &self.sleeping {
            pcrs.write(&mut out);
        }
        out
    }

    pub fn read(data: &[u8]) -> Rc<Self> {
        let r = &mut Reader(data);
        if r.array()? != *MAGIC || r.u32()? != VERSION {
            return Err(rc::TAG);
        }
        let mut saved = Self::new(|_| Vec::new());
        for id in [handle::OWNER, handle::ENDORSEMENT, handle::PLATFORM, handle::LOCKOUT] {
            let hierarchy = Hierarchy::read(r)?;
            if hierarchy.seed.len() != SEED || hierarchy.proof.len() != SEED {
                return Err(rc::SIZE);
            }
            *saved.hierarchy_mut(id)? = hierarchy;
        }
        saved.guard = Guard {
            failed: r.u32()?,
            limit: r.u32()?,
            recovery: r.u32()?,
            lockout_recovery: r.u32()?,
            lockout_blocked: r.flag()?,
        };
        saved.clear_disabled = r.flag()?;
        (saved.reset_count, saved.restart_count) = (r.u32()?, r.u32()?);
        (saved.clock, saved.counters) = (r.u64()?, r.u64()?);
        let count = r.u32()? as usize;
        if count > MAX_COUNT {
            return Err(rc::SIZE);
        }
        for _ in 0..count {
            let place = Place::load(r)?;
            saved.places.insert(place.public.index, place);
        }
        let count = r.u32()? as usize;
        if count > MAX_PERSISTENT {
            return Err(rc::SIZE);
        }
        for _ in 0..count {
            let id = r.u32()?;
            if handle::kind(id) != handle::PERSISTENT {
                return Err(rc::HANDLE);
            }
            saved.objects.insert(id, Object::read(r)?);
        }
        if r.flag()? {
            saved.sleeping = Some(Pcrs::read(r)?);
        }
        r.end()?;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Drbg;
    use crate::object::tests::{ecc, storage};

    #[test]
    fn a_tpm_comes_back_after_a_restart() {
        let mut random = Drbg::new(b"state".to_vec());
        let mut saved = Saved::new(|count| random.take(count));
        saved.owner.auth = b"owner".to_vec();
        saved.guard.failed = 3;
        saved.clock = 1 << 40;
        let place = Place::new(crate::nv::tests::place(0, 0, 20), b"x".to_vec());
        saved.places.insert(place.public.index, place);
        let root = Object::create(storage(ecc(128)), b"pw", b"", handle::OWNER, &[], &mut random).unwrap();
        saved.objects.insert(0x8100_0001, root);
        saved.sleeping = Some(Pcrs::new());

        let bytes = saved.bytes();
        let back = Saved::read(&bytes).unwrap();
        assert_eq!(back.bytes(), bytes);
        assert_eq!(back.owner.seed, saved.owner.seed);
        assert_ne!(back.owner.seed, back.platform.seed);
        for len in 0..bytes.len() {
            assert!(Saved::read(&bytes[..len]).is_err());
        }
    }
}
