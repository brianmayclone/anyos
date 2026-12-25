//! Signed statements about this TPM and what it holds.
use super::{Call, Tpm};
use crate::codes::{alg, handle, rc, tag, Blame, Rc, GENERATED};
use crate::crypto::{hash, same, Drbg};
use crate::pcr::Selection;
use crate::public::{attr, Scheme};
use crate::wire::Put;
use alloc::vec::Vec;

const FIRMWARE: u64 = 1 << 48;

/// Signs `content` with the key at position `at`, or with none.
fn state(
    tpm: &mut Tpm, call: &mut Call, at: usize, kind: u16, extra: &[u8], wanted: Scheme, content: &[u8],
) -> Rc<()> {
    let mut random = Drbg::new(tpm.take(64));
    let id = call.handles[at];
    let number = at as u32 + 1;
    let key = if id == handle::NULL { None } else { Some(tpm.object(id).handle(number)?) };
    let scheme = match key {
        Some(key) if !key.public.has(attr::SIGN) => return Err(rc::KEY).handle(number),
        Some(key) => key.choose(wanted)?,
        None => Scheme::NONE,
    };
    let mut body = Vec::new();
    body.u32(GENERATED).u16(kind).sized(key.map_or(&[], |key| &key.qualified)).sized(extra);
    super::basic::clock_info(tpm, &mut body);
    body.u64(FIRMWARE).raw(content);
    call.out.sized(&body);
    match key {
        Some(key) => {
            let digest = hash(scheme.hash, &[&body]);
            let signature = super::crypt::sign_digest(key, scheme, &digest, &mut random)?;
            call.out.raw(&signature);
        }
        None => {
            call.out.u16(alg::NULL);
        }
    }
    Ok(())
}

pub fn certify(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let extra = call.params.limited(64).param(1)?;
    let scheme = Scheme::read(&mut call.params).param(2)?;
    call.params.end()?;
    let object = tpm.object(call.handles[0]).handle(1)?;
    let mut content = Vec::new();
    content.sized(&object.name).sized(&object.qualified);
    state(tpm, call, 1, tag::ATTEST_CERTIFY, &extra, scheme, &content)
}

pub fn certify_creation(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let extra = call.params.limited(64).param(1)?;
    let digest = call.params.limited(64).param(2)?;
    let scheme = Scheme::read(&mut call.params).param(3)?;
    let (kind, hierarchy) = (call.params.u16().param(4)?, call.params.u32().param(4)?);
    let proof = call.params.limited(64).param(4)?;
    call.params.end()?;
    let name = tpm.object(call.handles[1]).handle(2)?.name.clone();
    let right = tpm.ticket(tag::CREATION, hierarchy, &[&name, &digest]);
    if kind != tag::CREATION || right.is_empty() || !same(&proof, &right) {
        return Err(rc::TICKET).param(4);
    }
    let mut content = Vec::new();
    content.sized(&name).sized(&digest);
    state(tpm, call, 0, tag::ATTEST_CREATION, &extra, scheme, &content)
}

pub fn quote(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let extra = call.params.limited(64).param(1)?;
    let wanted = Scheme::read(&mut call.params).param(2)?;
    let selection = Selection::read(&mut call.params).param(3)?.existing();
    call.params.end()?;
    let scheme = match call.handles[0] {
        handle::NULL => return Err(rc::HANDLE).handle(1),
        id => tpm.object(id).handle(1)?.choose(wanted).param(2)?,
    };
    if scheme.hash == 0 {
        return Err(rc::SCHEME).param(2);
    }
    let mut content = Vec::new();
    selection.write(&mut content);
    content.sized(&tpm.pcrs.digest(scheme.hash, &selection));
    state(tpm, call, 0, tag::ATTEST_QUOTE, &extra, wanted, &content)
}

pub fn get_time(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let extra = call.params.limited(64).param(1)?;
    let scheme = Scheme::read(&mut call.params).param(2)?;
    call.params.end()?;
    if call.handles[0] != handle::ENDORSEMENT {
        return Err(rc::VALUE).handle(1);
    }
    let mut content = Vec::new();
    content.u64(tpm.time);
    super::basic::clock_info(tpm, &mut content);
    content.u64(FIRMWARE);
    state(tpm, call, 1, tag::ATTEST_TIME, &extra, scheme, &content)
}

pub fn nv_certify(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let extra = call.params.limited(64).param(1)?;
    let scheme = Scheme::read(&mut call.params).param(2)?;
    let (size, offset) = (call.params.u16().param(3)?, call.params.u16().param(4)?);
    call.params.end()?;
    if size as usize > super::digest::MAX_BUFFER {
        return Err(rc::VALUE).param(3);
    }
    let public = &tpm.place(call.handles[2]).handle(3)?.public;
    let readable = match call.handles[1] {
        handle::OWNER => public.has(crate::nv::attr::OWNERREAD),
        handle::PLATFORM => public.has(crate::nv::attr::PPREAD),
        id => id == call.handles[2],
    };
    if !readable {
        return Err(rc::NV_AUTHORIZATION);
    }
    let content = super::nv::certified(tpm, call, size as usize, offset)?;
    state(tpm, call, 0, tag::ATTEST_NV, &extra, scheme, &content)
}
