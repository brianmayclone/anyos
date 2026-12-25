//! Creating, loading and keeping keys and sealed data.
use super::{Call, Tpm};
use crate::codes::{alg, handle, rc, tag, Blame, Rc};
use crate::crypto::{hash, hmac, Drbg};
use crate::object::{trim, unwrap, wrap, Object, Sensitive};
use crate::pcr::Selection;
use crate::public::{attr, Kind, Public, Symmetric};
use crate::state::MAX_PERSISTENT;
use crate::tpm::Slot;
use crate::wire::{sized, Put, Reader};
use alloc::vec::Vec;

/// Password and data for a new object.
fn secrets(r: &mut Reader) -> Rc<(Vec<u8>, Vec<u8>)> {
    let mut inner = Reader(r.sized()?);
    let auth = inner.limited(64)?;
    let data = inner.limited(256)?;
    inner.end()?;
    Ok((auth, data))
}

/// Records what the TPM looked like when it made an object.
fn birth(tpm: &Tpm, call: &mut Call, object: &Object, info: &[u8], registers: &Selection) {
    let alg = object.public.name_alg;
    let above = call.handles[0];
    let (parent_alg, name, qualified) = match tpm.object(above) {
        Ok(parent) => (parent.public.name_alg, parent.name.clone(), parent.qualified.clone()),
        Err(_) => (alg::NULL, above.to_be_bytes().to_vec(), above.to_be_bytes().to_vec()),
    };
    let mut data = Vec::new();
    registers.write(&mut data);
    data.sized(&tpm.pcrs.digest(alg, registers)).u8(1 << call.locality.min(4)).u16(parent_alg);
    data.sized(&name).sized(&qualified).sized(info);
    let digest = hash(alg, &[&data]);
    let ticket = tpm.ticket(tag::CREATION, object.hierarchy, &[&object.name, &digest]);
    call.out.sized(&data).sized(&digest).u16(tag::CREATION).u32(object.hierarchy).sized(&ticket);
}

/// A key that the seed of a hierarchy gives again and again.
fn primary(tpm: &Tpm, id: u32, template: &[u8], auth: &[u8], data: &[u8]) -> Rc<Object> {
    if !matches!(id, handle::OWNER | handle::ENDORSEMENT | handle::PLATFORM | handle::NULL) {
        return Err(rc::VALUE).handle(1);
    }
    let own = tpm.hierarchy(id).handle(1)?;
    let secret = hmac(alg::SHA512, &own.seed, &[b"Primary\0", &hash(alg::SHA512, &[template]), data]);
    let mut r = Reader(template);
    let public = Public::read(&mut r).param(2)?;
    r.end().param(2)?;
    Object::create(public, auth, data, id, &id.to_be_bytes(), &mut Drbg::new(secret)).param(2)
}

pub fn create_primary(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let (auth, data) = secrets(&mut call.params).param(1)?;
    let template = call.params.sized().param(2)?;
    let info = call.params.limited(64).param(3)?;
    let registers = Selection::read(&mut call.params).param(4)?.existing();
    call.params.end()?;
    let object = primary(tpm, call.handles[0], template, &auth, &data)?;
    call.out.sized(&object.public.bytes());
    birth(tpm, call, &object, &info, &registers);
    call.out.sized(&object.name);
    call.handle = tpm.keep(Slot::Object(object))?;
    Ok(())
}

/// A new object below another, with its secret half for the guest.
fn child(tpm: &mut Tpm, id: u32, public: Public, auth: &[u8], data: &[u8]) -> Rc<(Object, Vec<u8>)> {
    let mut random = Drbg::new(tpm.take(64));
    let iv = tpm.take(16);
    let parent = tpm.object(id).handle(1)?;
    if !parent.public.is_parent() {
        return Err(rc::TYPE).handle(1);
    }
    let fixed = attr::FIXED_TPM;
    // What stays in this TPM needs a parent that stays there too.
    if public.has(fixed) && !parent.public.has(fixed) {
        return Err(rc::ATTRIBUTES).param(2);
    }
    let object = Object::create(public, auth, data, parent.hierarchy, &parent.qualified, &mut random).param(2)?;
    let private = parent.seal(&object, &iv)?;
    Ok((object, private))
}

pub fn create(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let (auth, data) = secrets(&mut call.params).param(1)?;
    let public = Public::read_sized(&mut call.params).param(2)?;
    let info = call.params.limited(64).param(3)?;
    let registers = Selection::read(&mut call.params).param(4)?.existing();
    call.params.end()?;
    let (object, private) = child(tpm, call.handles[0], public, &auth, &data)?;
    call.out.sized(&private).sized(&object.public.bytes());
    birth(tpm, call, &object, &info, &registers);
    Ok(())
}

pub fn create_loaded(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let (auth, data) = secrets(&mut call.params).param(1)?;
    let template = call.params.sized().param(2)?;
    call.params.end()?;
    let id = call.handles[0];
    let (object, private) = if handle::kind(id) == 0x4000_0000 {
        (primary(tpm, id, template, &auth, &data)?, Vec::new())
    } else {
        let mut r = Reader(template);
        let public = Public::read(&mut r).param(2)?;
        r.end().param(2)?;
        child(tpm, id, public, &auth, &data)?
    };
    call.out.sized(&private).sized(&object.public.bytes()).sized(&object.name);
    call.handle = tpm.keep(Slot::Object(object))?;
    Ok(())
}

pub fn load(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let private = call.params.sized().param(1)?;
    let public = Public::read_sized(&mut call.params).param(2)?;
    call.params.end()?;
    let parent = tpm.object(call.handles[0]).handle(1)?;
    if !parent.public.is_parent() {
        return Err(rc::TYPE).handle(1);
    }
    let object = parent.open(public, private).param(1)?;
    call.out.sized(&object.name);
    call.handle = tpm.keep(Slot::Object(object))?;
    Ok(())
}

pub fn load_external(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let mut inner = Reader(call.params.sized().param(1)?);
    let sensitive = match inner.0.is_empty() {
        true => None,
        false => Some(Sensitive::read(&mut inner).and_then(|s| inner.end().map(|_| s)).param(1)?),
    };
    let public = Public::read_sized(&mut call.params).param(2)?;
    let hierarchy = call.params.u32().param(3)?;
    call.params.end()?;
    tpm.hierarchy(hierarchy).param(3)?;
    // A secret from outside must not look like one of this TPM.
    let ours = attr::FIXED_TPM | attr::FIXED_PARENT | attr::RESTRICTED;
    if sensitive.is_some() && hierarchy != handle::NULL {
        return Err(rc::HIERARCHY).param(3);
    }
    if sensitive.is_some() && public.attributes & ours != 0 {
        return Err(rc::ATTRIBUTES).param(2);
    }
    let object = Object::load(public, sensitive, hierarchy, &hierarchy.to_be_bytes()).param(2)?;
    call.out.sized(&object.name);
    call.handle = tpm.keep(Slot::Object(object))?;
    Ok(())
}

pub fn read_public(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let object = tpm.object(call.handles[0]).handle(1)?;
    call.out.sized(&object.public.bytes()).sized(&object.name).sized(&object.qualified);
    Ok(())
}

pub fn unseal(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let object = tpm.object(call.handles[0]).handle(1)?;
    if !matches!(object.public.kind, Kind::KeyedHash { .. }) {
        return Err(rc::TYPE).handle(1);
    }
    if object.public.attributes & (attr::SIGN | attr::DECRYPT | attr::RESTRICTED) != 0 {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    call.out.sized(&object.secret()?.data);
    Ok(())
}

pub fn change_auth(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let auth = trim(&call.params.limited(64).param(1)?);
    call.params.end()?;
    let iv = tpm.take(16);
    let parent = tpm.object(call.handles[1]).handle(2)?;
    let mut object = tpm.object(call.handles[0]).handle(1)?.clone();
    let expected = crate::object::qualified(object.public.name_alg, &parent.qualified, &object.name);
    if !parent.public.is_parent() || expected != object.qualified {
        return Err(rc::TYPE).handle(2);
    }
    if auth.len() > crate::crypto::digest_size(object.public.name_alg) {
        return Err(rc::SIZE).param(1);
    }
    if let Some(secret) = &mut object.sensitive {
        secret.auth = auth;
    }
    call.out.sized(&parent.seal(&object, &iv)?);
    Ok(())
}

/// Keeps an object in the TPM for good, or removes it from there.
pub fn evict_control(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let id = call.params.u32().param(1)?;
    call.params.end()?;
    let (owner, source) = (call.handles[0], call.handles[1]);
    if !matches!(owner, handle::OWNER | handle::PLATFORM) {
        return Err(rc::VALUE).handle(1);
    }
    if handle::kind(id) != handle::PERSISTENT {
        return Err(rc::VALUE).param(1);
    }
    let object = tpm.object(source).handle(2)?;
    let platform = object.hierarchy == handle::PLATFORM;
    if handle::kind(source) == handle::PERSISTENT {
        if source != id {
            return Err(rc::HANDLE).handle(2);
        }
        if platform && owner != handle::PLATFORM {
            return Err(rc::HIERARCHY).handle(1);
        }
        tpm.saved.objects.remove(&id);
    } else {
        if object.hierarchy == handle::NULL || platform != (owner == handle::PLATFORM) {
            return Err(rc::HIERARCHY).handle(1);
        }
        if object.sensitive.is_none() || object.public.has(attr::ST_CLEAR) {
            return Err(rc::ATTRIBUTES).handle(2);
        }
        if (id >= handle::PERSISTENT_PLATFORM) != platform {
            return Err(rc::RANGE).param(1);
        }
        if tpm.saved.objects.contains_key(&id) {
            return Err(rc::NV_DEFINED);
        }
        if tpm.saved.objects.len() >= MAX_PERSISTENT {
            return Err(rc::NV_SPACE);
        }
        let object = object.clone();
        tpm.saved.objects.insert(id, object);
    }
    tpm.dirty = true;
    Ok(())
}

/// Protects an object for another parent.
pub fn duplicate(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let given = call.params.limited(32).param(1)?;
    let symmetric = Symmetric::read(&mut call.params).param(2)?;
    call.params.end()?;
    let mut random = Drbg::new(tpm.take(64));
    let object = tpm.object(call.handles[0]).handle(1)?;
    if object.public.has(attr::FIXED_PARENT) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    let target = call.handles[1];
    let parent = if target == handle::NULL { None } else { Some(tpm.object(target).handle(2)?) };
    if parent.is_some_and(|parent| !parent.public.is_parent()) {
        return Err(rc::TYPE).handle(2);
    }
    if object.public.has(attr::ENCRYPTED_DUPLICATION) && (symmetric.bits == 0 || parent.is_none()) {
        return Err(rc::HIERARCHY).handle(2);
    }
    let mut key = Vec::new();
    let mut body = sized(&object.secret()?.bytes());
    if symmetric.bits != 0 {
        key = if given.is_empty() { random.take(symmetric.bytes()) } else { given.clone() };
        if key.len() != symmetric.bytes() {
            return Err(rc::SIZE).param(1);
        }
        let sum = hash(object.public.name_alg, &[&body, &object.name]);
        body = [sized(&sum), body].concat();
        crate::crypto::cfb(true, &key, &[0; 16], &mut body)?;
    }
    let mut secret = Vec::new();
    if let Some(parent) = parent {
        let (seed, hidden) = super::crypt::share(&parent.public, "DUPLICATE", &mut random)?;
        body = wrap(parent.public.name_alg, parent.public.symmetric(), &seed, None, &object.name, &body)?;
        secret = hidden;
    }
    call.out.sized(if given.is_empty() { &key } else { &[] }).sized(&body).sized(&secret);
    Ok(())
}

pub fn import(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let key = call.params.limited(32).param(1)?;
    let public = Public::read_sized(&mut call.params).param(2)?;
    let mut body = call.params.sized().param(3)?.to_vec();
    let secret = call.params.sized().param(4)?;
    let symmetric = Symmetric::read(&mut call.params).param(5)?;
    call.params.end()?;
    let iv = tpm.take(16);
    let parent = tpm.object(call.handles[0]).handle(1)?;
    if !parent.public.is_parent() {
        return Err(rc::TYPE).handle(1);
    }
    if public.attributes & (attr::FIXED_TPM | attr::FIXED_PARENT) != 0 {
        return Err(rc::ATTRIBUTES).param(2);
    }
    let name = public.name();
    if !secret.is_empty() {
        let seed = super::crypt::unshare(parent, "DUPLICATE", secret).param(4)?;
        let own = &parent.public;
        body = unwrap(own.name_alg, own.symmetric(), &seed, false, &name, &body).param(3)?;
    }
    if symmetric.bits != 0 {
        if key.len() != symmetric.bytes() {
            return Err(rc::SIZE).param(1);
        }
        crate::crypto::cfb(false, &key, &[0; 16], &mut body)?;
        let mut r = Reader(&body);
        let sum = r.sized().param(3)?;
        if !crate::crypto::same(sum, &hash(public.name_alg, &[r.0, &name])) {
            return Err(rc::INTEGRITY).param(3);
        }
        body = r.0.to_vec();
    }
    let mut outer = Reader(&body);
    let mut inner = Reader(outer.sized().param(3)?);
    let sensitive = Sensitive::read(&mut inner).param(3)?;
    let object = Object::load(public, Some(sensitive), parent.hierarchy, &parent.qualified).param(3)?;
    call.out.sized(&parent.seal(&object, &iv)?);
    Ok(())
}
