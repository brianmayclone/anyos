//! Commands for the places that keep data.
use super::{Call, Tpm};
use crate::codes::{handle, rc, Blame, Rc};
use crate::crypto::digest_size;
use crate::nv::{attr, NvPublic, Place, Use, MAX_COUNT, MAX_SIZE, MAX_TOTAL};
use crate::object::trim;
use crate::wire::{Put, Reader};
use alloc::vec::Vec;

pub fn define(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let auth = trim(&call.params.limited(64).param(1)?);
    let mut inner = Reader(call.params.sized().param(2)?);
    let public = NvPublic::read(&mut inner).param(2)?;
    inner.end().param(2)?;
    call.params.end()?;
    public.check().param(2)?;
    let platform = match call.handles[0] {
        handle::OWNER => false,
        handle::PLATFORM => true,
        _ => return Err(rc::VALUE).handle(1),
    };
    if public.has(attr::PLATFORMCREATE) != platform || public.has(attr::POLICY_DELETE) && !platform {
        return Err(rc::ATTRIBUTES).param(2);
    }
    if auth.len() > digest_size(public.name_alg) {
        return Err(rc::SIZE).param(1);
    }
    let places = &mut tpm.saved.places;
    if places.contains_key(&public.index) {
        return Err(rc::NV_DEFINED);
    }
    let used: usize = places.values().map(|place| place.data.len()).sum();
    if places.len() >= MAX_COUNT || used + public.size as usize > MAX_TOTAL {
        return Err(rc::NV_SPACE);
    }
    places.insert(public.index, Place::new(public, auth));
    tpm.dirty = true;
    Ok(())
}

fn remove(tpm: &mut Tpm, index: u32) {
    if let Some(place) = tpm.saved.places.remove(&index) {
        if place.public.kind() == Ok(Use::Counter) {
            let last = place.read(0, 8).ok().and_then(|bytes| bytes.try_into().ok());
            tpm.saved.counters = tpm.saved.counters.max(last.map_or(0, u64::from_be_bytes));
        }
        tpm.dirty = true;
    }
}

pub fn undefine(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let place = tpm.place(call.handles[1]).handle(2)?;
    if place.public.has(attr::POLICY_DELETE) {
        return Err(rc::ATTRIBUTES).handle(2);
    }
    let right = match call.handles[0] {
        handle::OWNER => !place.public.has(attr::PLATFORMCREATE),
        handle::PLATFORM => true,
        _ => return Err(rc::VALUE).handle(1),
    };
    if !right {
        return Err(rc::NV_AUTHORIZATION);
    }
    remove(tpm, call.handles[1]);
    Ok(())
}

pub fn undefine_special(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    if call.handles[1] != handle::PLATFORM {
        return Err(rc::VALUE).handle(2);
    }
    if !tpm.place(call.handles[0]).handle(1)?.public.has(attr::POLICY_DELETE) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    remove(tpm, call.handles[0]);
    Ok(())
}

pub fn read_public(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let public = &tpm.place(call.handles[0]).handle(1)?.public;
    call.out.sized(&public.bytes()).sized(&public.name());
    Ok(())
}

/// Whether the first handle may use the place in the second one.
fn allowed(tpm: &Tpm, call: &Call, writes: bool) -> Rc<()> {
    let public = &tpm.place(call.handles[1]).handle(2)?.public;
    let bit = match call.handles[0] {
        handle::OWNER if writes => attr::OWNERWRITE,
        handle::OWNER => attr::OWNERREAD,
        handle::PLATFORM if writes => attr::PPWRITE,
        handle::PLATFORM => attr::PPREAD,
        id if id == call.handles[1] => match (call.by_policy, writes) {
            (true, true) => attr::POLICYWRITE,
            (true, false) => attr::POLICYREAD,
            (false, true) => attr::AUTHWRITE,
            (false, false) => attr::AUTHREAD,
        },
        _ => 1 << 9,
    };
    if public.has(bit) { Ok(()) } else { Err(rc::NV_AUTHORIZATION) }
}

pub(crate) fn may_read(tpm: &Tpm, call: &Call) -> Rc<()> {
    allowed(tpm, call, false)
}

/// The place that a command changes.
fn change<'a>(tpm: &'a mut Tpm, call: &Call) -> Rc<&'a mut Place> {
    allowed(tpm, call, true)?;
    tpm.dirty = true;
    tpm.saved.places.get_mut(&call.handles[1]).ok_or(rc::HANDLE).handle(2)
}

pub fn read(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let size = call.params.u16().param(1)? as usize;
    let offset = call.params.u16().param(2)? as usize;
    call.params.end()?;
    may_read(tpm, call)?;
    if size > super::digest::MAX_BUFFER {
        return Err(rc::VALUE).param(1);
    }
    call.out.sized(tpm.place(call.handles[1])?.read(offset, size)?);
    Ok(())
}

pub fn write(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(MAX_SIZE).param(1)?;
    let offset = call.params.u16().param(2)? as usize;
    call.params.end()?;
    change(tpm, call)?.write(offset, &data)
}

pub fn increment(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let highest = tpm.saved.counters;
    let value = change(tpm, call)?.increment(highest)?;
    tpm.saved.counters = highest.max(value);
    Ok(())
}

pub fn extend(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(MAX_SIZE).param(1)?;
    call.params.end()?;
    change(tpm, call)?.extend(&data)
}

pub fn set_bits(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let bits = call.params.u64().param(1)?;
    call.params.end()?;
    change(tpm, call)?.set_bits(bits)
}

pub fn write_lock(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let public = &mut change(tpm, call)?.public;
    if public.attributes & (attr::WRITEDEFINE | attr::WRITE_STCLEAR) == 0 {
        return Err(rc::ATTRIBUTES).handle(2);
    }
    public.attributes |= attr::WRITELOCKED;
    Ok(())
}

pub fn global_write_lock(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    if !matches!(call.handles[0], handle::OWNER | handle::PLATFORM) {
        return Err(rc::VALUE).handle(1);
    }
    for place in tpm.saved.places.values_mut().filter(|place| place.public.has(attr::GLOBALLOCK)) {
        place.public.attributes |= attr::WRITELOCKED;
    }
    tpm.dirty = true;
    Ok(())
}

pub fn read_lock(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    may_read(tpm, call)?;
    let place = tpm.saved.places.get_mut(&call.handles[1]).ok_or(rc::HANDLE).handle(2)?;
    if !place.public.has(attr::READ_STCLEAR) {
        return Err(rc::ATTRIBUTES).handle(2);
    }
    place.public.attributes |= attr::READLOCKED;
    tpm.dirty = true;
    Ok(())
}

pub fn change_auth(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let auth = trim(&call.params.limited(64).param(1)?);
    call.params.end()?;
    let place = tpm.saved.places.get_mut(&call.handles[0]).ok_or(rc::HANDLE).handle(1)?;
    if auth.len() > digest_size(place.public.name_alg) {
        return Err(rc::SIZE).param(1);
    }
    place.auth = auth;
    tpm.dirty = true;
    Ok(())
}

/// The part of a place that a signature confirms.
pub(crate) fn certified(tpm: &Tpm, call: &Call, size: usize, offset: u16) -> Rc<Vec<u8>> {
    let place = tpm.place(call.handles[2]).handle(3)?;
    let mut out = Vec::new();
    out.sized(&place.public.name()).u16(offset).sized(place.read(offset as usize, size)?);
    Ok(out)
}
