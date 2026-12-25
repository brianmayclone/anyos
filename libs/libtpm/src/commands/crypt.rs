//! Using keys: encrypting, signing and agreeing on secrets.
use super::{Call, Tpm};
use crate::codes::{alg, curve, handle, rc, tag, Blame, Rc};
use crate::crypto::{cfb, digest_size, hmac, kdfe, same, Drbg};
use crate::keys::{ecc_generate, ecc_multiply, ecc_sign, ecc_verify, rsa_encrypt, rsa_verify};
use crate::object::{unwrap, wrap, Object};
use crate::public::{attr, curve_size, Kind, Public, Scheme};
use crate::wire::{sized, Put, Reader};
use alloc::vec::Vec;

fn point(r: &mut Reader) -> Rc<(Vec<u8>, Vec<u8>)> {
    let mut inner = Reader(r.sized()?);
    let point = (inner.limited(48)?, inner.limited(48)?);
    inner.end()?;
    Ok(point)
}

fn point_bytes(point: &(Vec<u8>, Vec<u8>)) -> Vec<u8> {
    [sized(&point.0), sized(&point.1)].concat()
}

/// A new secret that only the owner of `public` can find out, and the bytes
/// to send. `label` says what it is for.
pub(crate) fn share(public: &Public, label: &str, random: &mut Drbg) -> Rc<(Vec<u8>, Vec<u8>)> {
    let alg = public.name_alg;
    let size = digest_size(alg);
    match &public.kind {
        Kind::Rsa { modulus, .. } => {
            let secret = random.take(size);
            let scheme = Scheme { alg: alg::OAEP, hash: alg };
            let label = [label.as_bytes(), &[0]].concat();
            let hidden = rsa_encrypt(modulus, scheme, &label, &secret, random)?;
            Ok((secret, hidden))
        }
        Kind::Ecc { curve, x, y, .. } => {
            let (d, own) = ecc_generate(*curve, random)?;
            let z = ecc_multiply(*curve, &d, x, y)?.0;
            Ok((kdfe(alg, &z, label, &own.0, x, size * 8), point_bytes(&own)))
        }
        _ => Err(rc::KEY),
    }
}

/// The secret that `share` sent to this key.
pub(crate) fn unshare(key: &Object, label: &str, hidden: &[u8]) -> Rc<Vec<u8>> {
    let alg = key.public.name_alg;
    let secret = key.secret()?;
    match &key.public.kind {
        Kind::Rsa { .. } => {
            let scheme = Scheme { alg: alg::OAEP, hash: alg };
            let label = [label.as_bytes(), &[0]].concat();
            let mut random = Drbg::new(hmac(alg::SHA512, &secret.data, &[hidden]));
            let plain = key.rsa()?.decrypt(scheme, &label, hidden, &mut random)?;
            if plain.len() > digest_size(alg) { Err(rc::VALUE) } else { Ok(plain) }
        }
        Kind::Ecc { curve, x, .. } => {
            let mut r = Reader(hidden);
            let (px, py) = (r.limited(48)?, r.limited(48)?);
            r.end()?;
            let z = ecc_multiply(*curve, &secret.data, &px, &py)?.0;
            Ok(kdfe(alg, &z, label, &px, x, digest_size(alg) * 8))
        }
        _ => Err(rc::KEY),
    }
}

/// Protects a secret so that only the TPM with both objects can read it.
pub fn make_credential(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let credential = call.params.limited(64).param(1)?;
    let name = call.params.limited(66).param(2)?;
    call.params.end()?;
    let mut random = Drbg::new(tpm.take(64));
    let public = &tpm.object(call.handles[0]).handle(1)?.public;
    if !public.is_parent() {
        return Err(rc::TYPE).handle(1);
    }
    if credential.len() > digest_size(public.name_alg) {
        return Err(rc::SIZE).param(1);
    }
    let (seed, hidden) = share(public, "IDENTITY", &mut random)?;
    let blob = wrap(public.name_alg, public.symmetric(), &seed, None, &name, &sized(&credential))?;
    call.out.sized(&blob).sized(&hidden);
    Ok(())
}

pub fn activate_credential(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let blob = call.params.sized().param(1)?;
    let hidden = call.params.sized().param(2)?;
    call.params.end()?;
    let name = &tpm.object(call.handles[0]).handle(1)?.name;
    let key = tpm.object(call.handles[1]).handle(2)?;
    if !key.public.is_parent() {
        return Err(rc::TYPE).handle(2);
    }
    let seed = unshare(key, "IDENTITY", hidden).param(2)?;
    let public = &key.public;
    let plain = unwrap(public.name_alg, public.symmetric(), &seed, false, name, blob).param(1)?;
    call.out.sized(Reader(&plain).sized().param(1)?);
    Ok(())
}

/// A key that may decrypt data which the guest chooses.
fn decrypts(tpm: &Tpm, id: u32) -> Rc<&Object> {
    let object = tpm.object(id).handle(1)?;
    if object.public.has(attr::RESTRICTED) || !object.public.has(attr::DECRYPT) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    Ok(object)
}

fn label(r: &mut Reader) -> Rc<Vec<u8>> {
    let label = r.limited(64)?;
    if label.last().is_some_and(|last| *last != 0) { Err(rc::VALUE) } else { Ok(label) }
}

pub fn encrypt_rsa(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(crate::public::MAX_RSA).param(1)?;
    let wanted = Scheme::read(&mut call.params).param(2)?;
    let label = label(&mut call.params).param(3)?;
    call.params.end()?;
    let mut random = Drbg::new(tpm.take(64));
    let object = tpm.object(call.handles[0]).handle(1)?;
    let Kind::Rsa { modulus, .. } = &object.public.kind else { return Err(rc::KEY).handle(1) };
    if !object.public.has(attr::DECRYPT) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    let scheme = object.choose(wanted).param(2)?;
    call.out.sized(&rsa_encrypt(modulus, scheme, &label, &data, &mut random).param(1)?);
    Ok(())
}

pub fn decrypt_rsa(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(crate::public::MAX_RSA).param(1)?;
    let wanted = Scheme::read(&mut call.params).param(2)?;
    let label = label(&mut call.params).param(3)?;
    call.params.end()?;
    let mut random = Drbg::new(tpm.take(64));
    let object = decrypts(tpm, call.handles[0])?;
    let scheme = object.choose(wanted).param(2)?;
    let plain = object.rsa().handle(1)?.decrypt(scheme, &label, &data, &mut random).param(1)?;
    call.out.sized(&plain);
    Ok(())
}

pub fn ecdh_keygen(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    call.params.end()?;
    let mut random = Drbg::new(tpm.take(64));
    let object = tpm.object(call.handles[0]).handle(1)?;
    let Kind::Ecc { curve, x, y, .. } = &object.public.kind else { return Err(rc::KEY).handle(1) };
    let (d, own) = ecc_generate(*curve, &mut random)?;
    let z = ecc_multiply(*curve, &d, x, y)?;
    call.out.sized(&point_bytes(&z)).sized(&point_bytes(&own));
    Ok(())
}

pub fn ecdh_zgen(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let (x, y) = point(&mut call.params).param(1)?;
    call.params.end()?;
    let object = decrypts(tpm, call.handles[0])?;
    let Kind::Ecc { curve, .. } = object.public.kind else { return Err(rc::KEY).handle(1) };
    let z = ecc_multiply(curve, &object.secret()?.data, &x, &y).param(1)?;
    call.out.sized(&point_bytes(&z));
    Ok(())
}

/// Prime, a, b, generator, order and cofactor.
const P256: [&str; 6] = [
    "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
    "ffffffff00000001000000000000000000000000fffffffffffffffffffffffc",
    "5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b",
    "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
];
const P384: [&str; 6] = [
    "fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000ffffffff",
    "fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000fffffffc",
    "b3312fa7e23ee7e4988e056be3f82d19181d9c6efe8141120314088f5013875ac656398d8a2ed19d2a85c8edd3ec2aef",
    "aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab7",
    "3617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f",
    "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
];

pub fn ecc_parameters(_: &mut Tpm, call: &mut Call) -> Rc<()> {
    let id = call.params.u16().param(1)?;
    call.params.end()?;
    let bits = curve_size(id).param(1)? as u16 * 8;
    let numbers = if id == curve::P256 { &P256 } else { &P384 };
    call.out.u16(id).u16(bits).u16(alg::NULL).u16(alg::NULL);
    for number in numbers {
        let digit = |at: usize| (number.as_bytes()[at] as char).to_digit(16).unwrap_or(0) as u8;
        let bytes: Vec<u8> = (0..number.len() / 2).map(|i| digit(2 * i) << 4 | digit(2 * i + 1)).collect();
        call.out.sized(&bytes);
    }
    call.out.sized(&[1]);
    Ok(())
}

/// Whether this TPM knows the kind of key that a guest describes.
pub fn test_parms(_: &mut Tpm, call: &mut Call) -> Rc<()> {
    let kind = call.params.u16().param(1)?;
    // The same bytes as in the public half, only without the rest.
    let mut whole = Vec::new();
    whole.u16(kind).u16(alg::SHA256).u32(0).u16(0).raw(call.params.0).u32(0);
    Public::read(&mut Reader(&whole)).param(1)?;
    Ok(())
}

/// Signs a digest with any kind of key and returns the whole signature.
pub(crate) fn sign_digest(key: &Object, scheme: Scheme, digest: &[u8], random: &mut Drbg) -> Rc<Vec<u8>> {
    if digest.len() != digest_size(scheme.hash) {
        return Err(rc::SIZE);
    }
    let mut out = Vec::new();
    out.u16(scheme.alg).u16(scheme.hash);
    match &key.public.kind {
        Kind::Rsa { .. } => {
            out.sized(&key.rsa()?.sign(scheme, digest, random)?);
        }
        Kind::Ecc { curve, .. } if scheme.alg == alg::ECDSA => {
            let (r, s) = ecc_sign(*curve, &key.secret()?.data, digest)?;
            out.sized(&r).sized(&s);
        }
        Kind::KeyedHash { .. } if scheme.alg == alg::HMAC => {
            out.raw(&hmac(scheme.hash, &key.secret()?.data, &[digest]));
        }
        _ => return Err(rc::SCHEME),
    }
    Ok(out)
}

pub fn sign(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let digest = call.params.limited(64).param(1)?;
    let wanted = Scheme::read(&mut call.params).param(2)?;
    let (kind, hierarchy) = (call.params.u16().param(3)?, call.params.u32().param(3)?);
    let proof = call.params.limited(64).param(3)?;
    call.params.end()?;
    let mut random = Drbg::new(tpm.take(64));
    let key = tpm.object(call.handles[0]).handle(1)?;
    if !key.public.has(attr::SIGN) {
        return Err(rc::KEY).handle(1);
    }
    let scheme = key.choose(wanted).param(2)?;
    if kind != tag::HASHCHECK {
        return Err(rc::TAG).param(3);
    }
    // Such a key only signs what this TPM hashed itself.
    if key.public.has(attr::RESTRICTED) || !proof.is_empty() {
        let right = tpm.ticket(tag::HASHCHECK, hierarchy, &[&scheme.hash.to_be_bytes(), &digest]);
        if hierarchy == handle::NULL || !same(&proof, &right) {
            return Err(rc::TICKET).param(3);
        }
    }
    let signature = sign_digest(key, scheme, &digest, &mut random).param(2)?;
    call.out.raw(&signature);
    Ok(())
}

pub(crate) fn verify(key: &Object, digest: &[u8], r: &mut Reader) -> Rc<()> {
    let scheme = Scheme { alg: r.u16()?, hash: r.u16()? };
    match &key.public.kind {
        Kind::Rsa { modulus, .. } => rsa_verify(modulus, scheme, digest, r.sized()?),
        Kind::Ecc { curve, x, y, .. } if scheme.alg == alg::ECDSA => {
            let (a, b) = (r.limited(48)?, r.limited(48)?);
            ecc_verify(*curve, x, y, digest, &a, &b)
        }
        Kind::KeyedHash { .. } if scheme.alg == alg::HMAC => {
            let given = r.bytes(digest_size(scheme.hash))?;
            let right = hmac(scheme.hash, &key.secret()?.data, &[digest]);
            if !right.is_empty() && same(given, &right) { Ok(()) } else { Err(rc::SIGNATURE) }
        }
        _ => Err(rc::SCHEME),
    }
}

pub fn verify_signature(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let digest = call.params.limited(64).param(1)?;
    let key = tpm.object(call.handles[0]).handle(1)?;
    if !key.public.has(attr::SIGN) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    verify(key, &digest, &mut call.params).param(2)?;
    call.params.end()?;
    let hierarchy = key.hierarchy;
    call.out.u16(tag::VERIFIED);
    if hierarchy == handle::NULL {
        call.out.u32(handle::NULL).sized(&[]);
    } else {
        call.out.u32(hierarchy).sized(&tpm.ticket(tag::VERIFIED, hierarchy, &[&digest, &key.name]));
    }
    Ok(())
}

fn cipher(tpm: &mut Tpm, call: &mut Call, decrypt: bool, mode: u16, iv: &[u8], data: &[u8]) -> Rc<()> {
    let object = tpm.object(call.handles[0]).handle(1)?;
    if !matches!(object.public.kind, Kind::Cipher { .. }) {
        return Err(rc::KEY).handle(1);
    }
    if !object.public.has(if decrypt { attr::DECRYPT } else { attr::SIGN }) {
        return Err(rc::ATTRIBUTES).handle(1);
    }
    if !matches!(mode, alg::NULL | alg::CFB) {
        return Err(rc::MODE).param(2);
    }
    if iv.len() != 16 {
        return Err(rc::SIZE).param(3);
    }
    let mut out = data.to_vec();
    cfb(!decrypt, &object.secret()?.data, iv, &mut out)?;
    // The next piece continues with the last block that was encrypted.
    let hidden = if decrypt { data } else { &out };
    let mut next = iv.to_vec();
    next.extend_from_slice(hidden);
    let next = next.split_off(next.len() - 16);
    call.out.sized(&out).sized(&next);
    Ok(())
}

pub fn encrypt_decrypt(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let decrypt = call.params.flag().param(1)?;
    let mode = call.params.u16().param(2)?;
    let iv = call.params.limited(16).param(3)?;
    let data = call.params.limited(super::digest::MAX_BUFFER).param(4)?;
    call.params.end()?;
    cipher(tpm, call, decrypt, mode, &iv, &data)
}

pub fn encrypt_decrypt2(tpm: &mut Tpm, call: &mut Call) -> Rc<()> {
    let data = call.params.limited(super::digest::MAX_BUFFER).param(1)?;
    let decrypt = call.params.flag().param(2)?;
    let mode = call.params.u16().param(3)?;
    let iv = call.params.limited(16).param(4)?;
    call.params.end()?;
    cipher(tpm, call, decrypt, mode, &iv, &data)
}
