//! Starting sessions, and moving sessions and objects out of the TPM and back.
use super::{Call, Tpm};
use crate::codes::{alg, handle, rc, Blame, Rc};
use crate::crypto::{cfb, check_hash, digest_size, hmac, kdfa, same};
use crate::object::Object;
use crate::public::Symmetric;
use crate::session::{Session, MAX_ACTIVE, MAX_LOADED};
use crate::tpm::Slot;
use crate::wire::{sized, Put, Reader};
use alloc::{vec, vec::Vec};

/// Digests in progress stay here while the guest keeps their handle.
const MAX_PARKED: usize = 32;

pub fn start_session(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let caller = call.params.limited(64).param(1)?;
    let salt = call.params.sized().param(2)?;
    let kind = call.params.u8().param(3)?;
    let symmetric = Symmetric::read(&mut call.params).param(4)?;
    let alg = call.params.u16().and_then(check_hash).param(5)?;
    call.params.end()?;
    if caller.len() < 16 || caller.len() > digest_size(alg) {
        return Err(rc::SIZE).param(1);
    }
    if !matches!(kind, 0 | 1 | 3) {
        return Err(rc::VALUE).param(3);
    }
    let (key, bind) = (call.handles[0], call.handles[1]);
    let salt = match (key, salt.is_empty()) {
        (handle::NULL, true) => Vec::new(),
        (handle::NULL, false) => return Err(rc::VALUE).param(2),
        _ => {
            let object = tpm.object(key).handle(1)?;
            if !object.public.has(crate::public::attr::DECRYPT) {
                return Err(rc::ATTRIBUTES).handle(1);
            }
            super::crypt::unshare(object, "SECRET", salt).param(2)?
        }
    };
    let mut bound = Vec::new();
    let mut secret = Vec::new();
    if bind != handle::NULL {
        let entity = tpm.entity(bind, super::Role::User).handle(2)?;
        // The password of a bound entity goes into the key, but a policy
        // still has to prove everything else.
        if kind == 0 {
            bound = Session::bind_value(&entity.name, &entity.auth);
        }
        secret = entity.auth;
    }
    secret.extend_from_slice(&salt);
    if tpm.sessions.len() >= MAX_LOADED {
        return Err(rc::SESSION_MEMORY);
    }
    if tpm.sessions.len() + tpm.stored.len() >= MAX_ACTIVE {
        return Err(rc::SESSION_HANDLES);
    }
    let nonce = tpm.take(caller.len());
    let bits = digest_size(alg) * 8;
    let unkeyed = key == handle::NULL && bind == handle::NULL;
    let session = Session {
        policy: (kind != 0).then(Default::default),
        trial: kind == 3,
        hash: alg,
        symmetric,
        key: if unkeyed { Vec::new() } else { kdfa(alg, &secret, "ATH", &nonce, &caller, bits) },
        nonce: nonce.clone(),
        bound,
        started: tpm.time,
    };
    let number = free_number(tpm);
    let id = number | if kind == 0 { handle::HMAC } else { handle::POLICY };
    let session = {
        let mut session = session;
        session.restart();
        session
    };
    tpm.sessions.insert(id, session);
    call.out.sized(&nonce);
    call.handle = id;
    Ok(())
}

fn free_number(tpm: &Tpm) -> u32 {
    let taken = |number: &u32| {
        let mut all = tpm.sessions.keys().chain(tpm.stored.keys());
        all.any(|id| id & 0xff_ffff == *number)
    };
    (0..MAX_ACTIVE as u32).find(|number| !taken(number)).unwrap_or(0)
}

pub fn flush(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let id = call.params.u32().param(1)?;
    call.params.end()?;
    let removed = match handle::kind(id) {
        handle::TRANSIENT => {
            let slot = tpm.slots.get_mut((id & 0xff_ffff) as usize);
            slot.and_then(Option::take).is_some()
        }
        handle::HMAC | handle::POLICY => {
            // A guest may name a stored session by either kind.
            let both = [id & 0xff_ffff | handle::HMAC, id & 0xff_ffff | handle::POLICY];
            both.iter().any(|id| tpm.sessions.remove(id).is_some() | tpm.stored.remove(id).is_some())
        }
        _ => false,
    };
    if removed { Ok(()) } else { Err(rc::HANDLE).param(1) }
}

/// Encrypts or decrypts a copy with a key that ends with this start.
fn protect(tpm: &Tpm, encrypt: bool, number: u64, id: u32, data: &mut [u8]) -> Rc<()> {
    let label = (number.to_be_bytes(), id.to_be_bytes());
    let both = kdfa(alg::SHA256, &tpm.null.proof, "CONTEXT", &label.0, &label.1, 384);
    cfb(encrypt, &both[..32], &both[32..], data)
}

fn seal(tpm: &Tpm, number: u64, id: u32, data: &[u8]) -> Vec<u8> {
    hmac(alg::SHA256, &tpm.null.proof, &[&number.to_be_bytes(), &id.to_be_bytes(), data])
}

pub fn save(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let id = call.handles[0];
    tpm.contexts += 1;
    let number = tpm.contexts;
    let mut data = Vec::new();
    let mut hierarchy = handle::NULL;
    let saved = match handle::kind(id) {
        handle::TRANSIENT => match tpm.slot(id).ok_or(rc::REFERENCE_H0)?.clone() {
            Slot::Object(object) => {
                data.u8(0);
                object.write(&mut data);
                hierarchy = object.hierarchy;
                handle::TRANSIENT
            }
            sequence => {
                if tpm.parked.len() >= MAX_PARKED {
                    tpm.parked.remove(0);
                }
                tpm.parked.push((number, sequence));
                data.u8(1).u64(number);
                handle::TRANSIENT
            }
        },
        handle::HMAC | handle::POLICY => {
            let session = tpm.sessions.remove(&id).ok_or(rc::REFERENCE_H0)?;
            session.write(&mut data);
            tpm.stored.insert(id, number);
            id
        }
        _ => return Err(rc::VALUE).handle(1),
    };
    protect(tpm, true, number, saved, &mut data)?;
    let blob = [sized(&seal(tpm, number, saved, &data)), data].concat();
    call.out.u64(number).u32(saved).u32(hierarchy).sized(&blob);
    Ok(())
}

pub fn load(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let number = call.params.u64().param(1)?;
    let saved = call.params.u32().param(1)?;
    call.params.u32().param(1)?;
    let mut blob = Reader(call.params.sized().param(1)?);
    call.params.end()?;
    let sum = blob.sized().param(1)?;
    if !same(sum, &seal(tpm, number, saved, blob.0)) {
        return Err(rc::INTEGRITY).param(1);
    }
    let mut data = blob.0.to_vec();
    protect(tpm, false, number, saved, &mut data)?;
    let mut r = Reader(&data);
    if handle::kind(saved) == handle::TRANSIENT {
        let slot = if r.flag()? {
            let number = r.u64()?;
            let known = tpm.parked.iter().find(|(parked, _)| *parked == number);
            known.ok_or(rc::HANDLE).param(1)?.1.clone()
        } else {
            Slot::Object(Object::read(&mut r).param(1)?)
        };
        call.handle = tpm.keep(slot)?;
        return Ok(());
    }
    // Only the last copy of a session counts, and only once.
    if tpm.stored.get(&saved) != Some(&number) {
        return Err(rc::HANDLE).param(1);
    }
    if tpm.sessions.len() >= MAX_LOADED {
        return Err(rc::SESSION_MEMORY);
    }
    let session = Session::read(&mut r)?;
    tpm.stored.remove(&saved);
    tpm.sessions.insert(saved, session);
    call.handle = saved;
    Ok(())
}

/// Bytes for the start of a policy.
pub(crate) fn empty(alg: u16) -> Vec<u8> {
    vec![0; digest_size(alg)]
}
