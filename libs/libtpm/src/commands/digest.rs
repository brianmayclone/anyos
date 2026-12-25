//! Digests of data and the registers that collect them.
use super::basic::register;
use super::{Call, Tpm};
use crate::codes::{alg, handle, rc, tag, Blame, Rc};
use crate::crypto::{check_hash, digest_size, hash, hmac, Hasher};
use crate::object::trim;
use crate::pcr::{Pcrs, Selection, BANKS};
use crate::public::{attr, Kind};
use crate::tpm::{Running, Slot};
use crate::wire::Put;
use alloc::vec::Vec;

/// The most data in one command.
pub(crate) const MAX_BUFFER: usize = 1024;

pub fn pcr_read(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let wanted = Selection::read(&mut call.params).param(1)?.existing();
    call.params.end()?;
    let mut found = Selection(Vec::new());
    let mut values: Vec<&[u8]> = Vec::new();
    for (bank, bits) in &wanted.0 {
        let mut given = 0;
        for index in (0..32).filter(|index| bits >> index & 1 != 0) {
            // An answer holds eight digests. The guest asks for the rest.
            if let Some(value) = tpm.pcrs.get(*bank, index).filter(|_| values.len() < 8) {
                values.push(value);
                given |= 1 << index;
            }
        }
        found.0.push((*bank, given));
    }
    call.out.u32(tpm.pcrs.changes);
    found.write(&mut call.out);
    call.out.u32(values.len() as u32);
    values.iter().for_each(|value| {
        call.out.sized(value);
    });
    Ok(())
}

fn check(call: &Call, at: usize) -> Rc<Option<usize>> {
    let index = register(call.handles[at]).handle(at as u32 + 1)?;
    match index {
        Some(index) if !Pcrs::may_extend(index, call.locality) => Err(rc::LOCALITY),
        _ => Ok(index),
    }
}

pub fn pcr_extend(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let index = check(call, 0)?;
    let count = call.params.u32().param(1)?;
    if count > 5 {
        return Err(rc::SIZE).param(1);
    }
    let mut digests = Vec::new();
    for _ in 0..count {
        let bank = call.params.u16().and_then(check_hash).param(1)?;
        digests.push((bank, call.params.bytes(digest_size(bank)).param(1)?));
    }
    call.params.end()?;
    if let Some(index) = index {
        digests.iter().for_each(|(bank, digest)| tpm.pcrs.extend(*bank, index, digest));
    }
    Ok(())
}

pub fn pcr_event(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let index = check(call, 0)?;
    let data = call.params.limited(MAX_BUFFER).param(1)?;
    call.params.end()?;
    let digests: Vec<_> = BANKS.iter().map(|bank| (*bank, hash(*bank, &[&data]))).collect();
    record(tpm, index, &digests, &mut call.out);
    Ok(())
}

fn record(tpm: &mut Tpm, index: Option<usize>, digests: &[(u16, Vec<u8>)], out: &mut Vec<u8>) {
    out.u32(digests.len() as u32);
    for (bank, digest) in digests {
        if let Some(index) = index {
            tpm.pcrs.extend(*bank, index, digest);
        }
        out.u16(*bank).raw(digest);
    }
}

pub fn pcr_reset(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let index = register(call.handles[0]).handle(1)?.ok_or(rc::VALUE).handle(1)?;
    call.params.end()?;
    tpm.pcrs.reset(index, call.locality)
}

/// A digest and the proof that this TPM calculated it. Data that starts like
/// something the TPM signs gets no proof.
fn hashed(tpm: &Tpm, alg: u16, digest: &[u8], genuine: bool, hierarchy: u32, out: &mut Vec<u8>) {
    out.sized(digest).u16(tag::HASHCHECK);
    if hierarchy == handle::NULL || !genuine {
        out.u32(handle::NULL).sized(&[]);
    } else {
        let ticket = tpm.ticket(tag::HASHCHECK, hierarchy, &[&alg.to_be_bytes(), digest]);
        out.u32(hierarchy).sized(&ticket);
    }
}

fn genuine(data: &[u8]) -> bool {
    !data.starts_with(&crate::codes::GENERATED.to_be_bytes())
}

pub fn hash_data(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(MAX_BUFFER).param(1)?;
    let alg = call.params.u16().and_then(check_hash).param(2)?;
    let hierarchy = call.params.u32().param(3)?;
    call.params.end()?;
    tpm.hierarchy(hierarchy).param(3)?;
    hashed(tpm, alg, &hash(alg, &[&data]), genuine(&data), hierarchy, &mut call.out);
    Ok(())
}

/// The algorithm and the secret of a key that signs with a hash.
pub(crate) fn hmac_key(tpm: &Tpm, id: u32, wanted: u16) -> Rc<(u16, Vec<u8>)> {
    let object = tpm.object(id).handle(1)?;
    let Kind::KeyedHash { scheme, .. } = object.public.kind else { return Err(rc::TYPE).handle(1) };
    if !object.public.has(attr::SIGN) {
        return Err(rc::KEY).handle(1);
    }
    let alg = match (scheme.hash, wanted) {
        (0, alg::NULL) => return Err(rc::VALUE).param(2),
        (0, wanted) => wanted,
        (own, wanted) if wanted == alg::NULL || wanted == own => own,
        _ => return Err(rc::VALUE).param(2),
    };
    Ok((check_hash(alg).param(2)?, object.secret()?.data.clone()))
}

pub fn hmac_data(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(MAX_BUFFER).param(1)?;
    let wanted = call.params.u16().param(2)?;
    call.params.end()?;
    let (alg, key) = hmac_key(tpm, call.handles[0], wanted)?;
    if tpm.object(call.handles[0])?.public.has(attr::RESTRICTED) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    call.out.sized(&hmac(alg, &key, &[&data]));
    Ok(())
}

pub fn hmac_start(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let auth = call.params.limited(64).param(1)?;
    let wanted = call.params.u16().param(2)?;
    call.params.end()?;
    let (alg, mut key) = hmac_key(tpm, call.handles[0], wanted)?;
    if tpm.object(call.handles[0])?.public.has(attr::RESTRICTED) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    let block = if digest_size(alg) > 32 { 128 } else { 64 };
    if key.len() > block {
        key = hash(alg, &[&key]);
    }
    key.resize(block, 0);
    let with = |mask: u8| key.iter().map(|byte| byte ^ mask).collect::<Vec<_>>();
    let mut inner = Hasher::new(alg)?;
    inner.update(&with(0x36));
    call.handle = tpm.keep(Slot::Sequence(trim(&auth), Running::Hmac(alg, inner, with(0x5c))))?;
    Ok(())
}

/// Without an algorithm, the digest is one for all banks of registers.
pub fn hash_sequence_start(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let auth = call.params.limited(64).param(1)?;
    let alg = call.params.u16().param(2)?;
    call.params.end()?;
    let running = if alg == alg::NULL {
        let all = BANKS.iter().map(|bank| Hasher::new(*bank).map(|hasher| (*bank, hasher)));
        Running::Event(all.collect::<Rc<_>>()?)
    } else {
        Running::Hash(alg, Hasher::new(alg).param(2)?)
    };
    call.handle = tpm.keep(Slot::Sequence(trim(&auth), running))?;
    Ok(())
}

fn sequence(tpm: &mut Tpm, id: u32, number: u32) -> Rc<&mut Running> {
    let known = handle::kind(id) == handle::TRANSIENT;
    match tpm.slots.get_mut((id & 0xff_ffff) as usize).filter(|_| known) {
        Some(Some(Slot::Sequence(_, running))) => Ok(running),
        _ => Err(rc::MODE).handle(number),
    }
}

fn feed(running: &mut Running, data: &[u8]) {
    match running {
        Running::Hash(_, hasher) | Running::Hmac(_, hasher, _) => hasher.update(data),
        Running::Event(all) => all.iter_mut().for_each(|(_, hasher)| hasher.update(data)),
    }
}

pub fn sequence_update(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(MAX_BUFFER).param(1)?;
    call.params.end()?;
    feed(sequence(tpm, call.handles[0], 1)?, &data);
    Ok(())
}

pub fn sequence_complete(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(MAX_BUFFER).param(1)?;
    let hierarchy = call.params.u32().param(2)?;
    call.params.end()?;
    tpm.hierarchy(hierarchy).param(2)?;
    let id = call.handles[0];
    let running = sequence(tpm, id, 1)?;
    if matches!(running, Running::Event(_)) {
        return Err(rc::MODE).handle(1);
    }
    feed(running, &data);
    match running.clone() {
        // Nobody can say any more how a long piece of data began.
        Running::Hash(alg, hasher) => {
            hashed(tpm, alg, &hasher.finish(), false, handle::NULL, &mut call.out);
        }
        Running::Hmac(alg, hasher, outer) => {
            call.out.sized(&hash(alg, &[&outer, &hasher.finish()])).u16(tag::HASHCHECK);
            call.out.u32(handle::NULL).sized(&[]);
        }
        Running::Event(_) => {}
    }
    tpm.ended.push(id);
    Ok(())
}

pub fn event_sequence_complete(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let index = check(call, 0)?;
    let data = call.params.limited(MAX_BUFFER).param(1)?;
    call.params.end()?;
    let id = call.handles[1];
    let running = sequence(tpm, id, 2)?;
    if !matches!(running, Running::Event(_)) {
        return Err(rc::MODE).handle(2);
    }
    feed(running, &data);
    if let Running::Event(all) = running.clone() {
        let digests: Vec<_> = all.into_iter().map(|(bank, hasher)| (bank, hasher.finish())).collect();
        record(tpm, index, &digests, &mut call.out);
    }
    tpm.ended.push(id);
    Ok(())
}
