//! Starting, stopping, tests, random numbers and the clock.
use super::{Call, Tpm};
use crate::codes::{alg, handle, rc, Blame, Rc};
use crate::crypto::{hash, Drbg};
use crate::pcr::Pcrs;
use crate::wire::Put;
use alloc::vec::Vec;

const CLEAR: u16 = 0;
const STATE: u16 = 1;

pub fn startup(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let kind = call.params.u16().param(1)?;
    call.params.end()?;
    if tpm.started {
        return Err(rc::INITIALIZE);
    }
    let sleeping = tpm.saved.sleeping.take();
    match (kind, sleeping) {
        (CLEAR, _) => {
            tpm.pcrs = Pcrs::new();
            tpm.saved.reset_count = tpm.saved.reset_count.wrapping_add(1);
            tpm.saved.restart_count = 0;
            tpm.saved.places.values_mut().for_each(|place| place.restart());
        }
        (STATE, Some(pcrs)) => {
            tpm.pcrs = pcrs;
            tpm.saved.restart_count = tpm.saved.restart_count.wrapping_add(1);
        }
        _ => return Err(rc::VALUE).param(1),
    }
    tpm.saved.platform.auth.clear();
    tpm.saved.platform.policy.clear();
    tpm.saved.platform.policy_alg = alg::NULL;
    tpm.started = true;
    tpm.dirty = true;
    Ok(())
}

pub fn shutdown(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let kind = call.params.u16().param(1)?;
    call.params.end()?;
    tpm.saved.sleeping = match kind {
        CLEAR => None,
        STATE => {
            let mut bytes = Vec::new();
            tpm.pcrs.write(&mut bytes);
            Some(Pcrs::read(&mut crate::wire::Reader(&bytes))?)
        }
        _ => return Err(rc::VALUE).param(1),
    };
    tpm.dirty = true;
    Ok(())
}

/// The tests ran when somebody built this library.
pub fn self_test(_: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.flag().param(1)?;
    call.params.end()
}

pub fn incremental_self_test(_: &mut Tpm, call: &mut Call) -> Rc<()> {
    let count = call.params.u32().param(1)?;
    for _ in 0..count {
        call.params.u16().param(1)?;
    }
    call.out.u32(0);
    call.params.end()
}

pub fn get_test_result(_: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.out.sized(&[]).u32(0);
    call.params.end()
}

pub fn get_random(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let count = call.params.u16().param(1)?;
    call.params.end()?;
    let bytes = tpm.take(count.min(64) as usize);
    call.out.sized(&bytes);
    Ok(())
}

pub fn stir_random(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(128).param(1)?;
    call.params.end()?;
    let old = tpm.take(64);
    tpm.random = Drbg::new(hash(alg::SHA512, &[&old, &data]));
    Ok(())
}

/// Time, clock and the numbers of starts, as other commands report them too.
pub(crate) fn clock_info(tpm: &Tpm, out: &mut Vec<u8>) {
    out.u64(tpm.saved.clock).u32(tpm.saved.reset_count).u32(tpm.saved.restart_count).u8(1);
}

pub fn read_clock(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    call.out.u64(tpm.time);
    clock_info(tpm, &mut call.out);
    Ok(())
}

/// Register or nothing.
pub(crate) fn register(id: u32) -> Rc<Option<usize>> {
    match id {
        handle::NULL => Ok(None),
        id if id < crate::pcr::COUNT as u32 => Ok(Some(id as usize)),
        _ => Err(rc::VALUE),
    }
}
