//! Who owns the TPM, their passwords, and the protection against guessing.
use super::{Call, Tpm};
use crate::codes::{alg, handle, rc, Blame, Rc};
use crate::crypto::{check_hash, digest_size};
use crate::nv::attr;
use crate::object::trim;
use crate::state::{Hierarchy, SEED};
use crate::tpm::Slot;

/// Removes everything volatile and persistent of one hierarchy.
fn forget(tpm: &mut Tpm, hierarchy: u32) {
    for slot in &mut tpm.slots {
        if matches!(slot, Some(Slot::Object(object)) if object.hierarchy == hierarchy) {
            *slot = None;
        }
    }
}

pub fn control(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let id = call.params.u32().param(1)?;
    let on = call.params.flag().param(2)?;
    call.params.end()?;
    let at = match id {
        handle::PLATFORM => 0,
        handle::OWNER => 1,
        handle::ENDORSEMENT => 2,
        handle::PLATFORM_NV => 3,
        _ => return Err(rc::VALUE).param(1),
    };
    // Everybody may give up their own part. The rest needs the firmware.
    let own = call.handles[0] == id && !on;
    if call.handles[0] != handle::PLATFORM && !own || id == handle::PLATFORM && on {
        return Err(rc::AUTH_TYPE);
    }
    tpm.enabled[at] = on;
    if !on && at < 3 {
        forget(tpm, id);
    }
    Ok(())
}

pub fn change_auth(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let auth = trim(&call.params.limited(64).param(1)?);
    call.params.end()?;
    tpm.saved.hierarchy_mut(call.handles[0]).handle(1)?.auth = auth;
    tpm.dirty = true;
    Ok(())
}

pub fn set_policy(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let policy = call.params.limited(64).param(1)?;
    let alg = call.params.u16().param(2)?;
    call.params.end()?;
    if alg != alg::NULL {
        check_hash(alg).param(2)?;
    }
    if policy.len() != digest_size(alg) {
        return Err(rc::SIZE).param(1);
    }
    let own = tpm.saved.hierarchy_mut(call.handles[0]).handle(1)?;
    (own.policy, own.policy_alg) = (policy, alg);
    tpm.dirty = true;
    Ok(())
}

fn renewed(tpm: &mut Tpm, keep_seed: bool, id: u32) -> Rc<()> {
    let (seed, proof) = (tpm.take(SEED), tpm.take(SEED));
    let own = tpm.saved.hierarchy_mut(id)?;
    let seed = if keep_seed { core::mem::take(&mut own.seed) } else { seed };
    *own = Hierarchy { seed, proof, policy_alg: alg::NULL, ..Default::default() };
    Ok(())
}

pub fn clear(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    if !matches!(call.handles[0], handle::LOCKOUT | handle::PLATFORM) {
        return Err(rc::VALUE).handle(1);
    }
    if tpm.saved.clear_disabled {
        return Err(rc::DISABLED);
    }
    for id in [handle::OWNER, handle::ENDORSEMENT] {
        forget(tpm, id);
        tpm.saved.objects.retain(|_, object| object.hierarchy != id);
    }
    tpm.saved.places.retain(|_, place| place.public.has(attr::PLATFORMCREATE));
    renewed(tpm, false, handle::OWNER)?;
    renewed(tpm, true, handle::ENDORSEMENT)?;
    renewed(tpm, true, handle::LOCKOUT)?;
    (tpm.enabled[1], tpm.enabled[2]) = (true, true);
    let saved = &mut tpm.saved;
    (saved.guard.failed, saved.guard.lockout_blocked) = (0, false);
    (saved.clock, saved.reset_count, saved.restart_count) = (0, 0, 0);
    tpm.dirty = true;
    Ok(())
}

pub fn clear_control(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let disable = call.params.flag().param(1)?;
    call.params.end()?;
    match call.handles[0] {
        handle::PLATFORM => {}
        // The owner can only forbid it.
        handle::LOCKOUT if disable => {}
        handle::LOCKOUT => return Err(rc::AUTH_FAIL).handle(1),
        _ => return Err(rc::VALUE).handle(1),
    }
    tpm.saved.clear_disabled = disable;
    tpm.dirty = true;
    Ok(())
}

/// New keys for the maker or the firmware. The old ones never come back.
fn change_seed(tpm: &mut Tpm, call: &mut Call, id: u32) -> Rc<()> {
    call.params.end()?;
    if call.handles[0] != handle::PLATFORM {
        return Err(rc::VALUE).handle(1);
    }
    forget(tpm, id);
    tpm.saved.objects.retain(|_, object| object.hierarchy != id);
    renewed(tpm, false, id)?;
    tpm.dirty = true;
    Ok(())
}

pub fn change_eps(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    change_seed(tpm, call, handle::ENDORSEMENT)
}

pub fn change_pps(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    change_seed(tpm, call, handle::PLATFORM)
}

fn needs_lockout(call: &Call) -> Rc<()> {
    if call.handles[0] == handle::LOCKOUT { Ok(()) } else { Err(rc::VALUE).handle(1) }
}

pub fn reset_guard(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    needs_lockout(call)?;
    tpm.saved.guard.failed = 0;
    tpm.dirty = true;
    Ok(())
}

pub fn set_guard(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let limit = call.params.u32().param(1)?;
    let recovery = call.params.u32().param(2)?;
    let lockout_recovery = call.params.u32().param(3)?;
    call.params.end()?;
    needs_lockout(call)?;
    let guard = &mut tpm.saved.guard;
    (guard.limit, guard.recovery, guard.lockout_recovery) = (limit, recovery, lockout_recovery);
    tpm.dirty = true;
    Ok(())
}

/// The clock can only be moved forward.
pub fn set_clock(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let clock = call.params.u64().param(1)?;
    call.params.end()?;
    if !matches!(call.handles[0], handle::OWNER | handle::PLATFORM) {
        return Err(rc::VALUE).handle(1);
    }
    if clock < tpm.saved.clock || clock >> 48 == 0xffff {
        return Err(rc::VALUE).param(1);
    }
    tpm.saved.clock = clock;
    tpm.dirty = true;
    Ok(())
}
