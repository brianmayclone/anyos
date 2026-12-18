// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! OpenPGP messages: signature verification and creation, encryption and
//! decryption (SEIPD v1, RSA / Ed25519 / Curve25519).

use alloc::string::String;
use alloc::vec::Vec;
use libtls::crypto::p256::{self, P256Point};
use libtls::crypto::x25519::{x25519, x25519_base};

use crate::aes;
use crate::ed25519;
use crate::hash::Hash;
use crate::inflate;
use crate::ocb;
use crate::pgp_key::*;
use crate::{Error, RandomFn};

/// Result of checking one signature.
#[derive(Clone, Debug)]
pub struct SigCheck {
    pub valid: bool,
    pub key_id: [u8; 8],
    /// User ID of the signer when the key is known.
    pub signer: Option<String>,
    pub fingerprint: Option<[u8; 20]>,
    pub created: u32,
    /// The signer's key is in the key ring.
    pub known: bool,
}

pub struct Decrypted {
    pub data: Vec<u8>,
    pub sigs: Vec<SigCheck>,
}

struct Sig {
    version: u8,
    sigtype: u8,
    algo: u8,
    hash: Hash,
    /// Bytes that are hashed after the data (v4 trailer or v3 header).
    trailer: Vec<u8>,
    left16: [u8; 2],
    mpis: Vec<Vec<u8>>,
    key_id: Option<[u8; 8]>,
    fpr: Option<[u8; 20]>,
    created: u32,
}

fn parse_sig(body: &[u8]) -> Result<Sig, Error> {
    let ver = *body.first().ok_or(Error::Format("signature"))?;
    let (sigtype, algo, hash_id, trailer, rest, key_id, fpr, created): (u8, u8, u8, Vec<u8>, &[u8], Option<[u8; 8]>, Option<[u8; 20]>, u32);
    match ver {
        4 => {
            if body.len() < 6 {
                return Err(Error::Format("signature"));
            }
            let hl = u16::from_be_bytes([body[4], body[5]]) as usize;
            let hashed_end = 6 + hl;
            let ul = u16::from_be_bytes([*body.get(hashed_end).ok_or(Error::Format("signature"))?, *body.get(hashed_end + 1).ok_or(Error::Format("signature"))?]) as usize;
            let mut t = body[..hashed_end].to_vec();
            t.extend_from_slice(&[4, 0xff]);
            t.extend_from_slice(&(hashed_end as u32).to_be_bytes());
            let (subs, _) = sig_subpackets(body).ok_or(Error::Format("signature"))?;
            let mut kid = None;
            let mut f = None;
            let mut cr = 0;
            for (ty, v) in subs {
                match (ty, v.len()) {
                    (16, 8) => kid = Some(<[u8; 8]>::try_from(v).unwrap()),
                    (33, 21) if v[0] == 4 => f = Some(<[u8; 20]>::try_from(&v[1..]).unwrap()),
                    (2, 4) => cr = u32::from_be_bytes([v[0], v[1], v[2], v[3]]),
                    _ => {}
                }
            }
            if let Some(f) = f {
                kid = Some(<[u8; 8]>::try_from(&f[12..]).unwrap());
            }
            (sigtype, algo, hash_id, trailer, rest, key_id, fpr, created) = (body[1], body[2], body[3], t, &body[hashed_end + 2 + ul..], kid, f, cr);
        }
        3 => {
            if body.len() < 19 || body[1] != 5 {
                return Err(Error::Format("signature"));
            }
            let t = body[2..7].to_vec();
            let cr = u32::from_be_bytes([body[3], body[4], body[5], body[6]]);
            let kid = <[u8; 8]>::try_from(&body[7..15]).unwrap();
            (sigtype, algo, hash_id, trailer, rest, key_id, fpr, created) = (body[2], body[15], body[16], t, &body[17..], Some(kid), None, cr);
        }
        _ => return Err(Error::Unsupported("signature version")),
    }
    let hash = Hash::from_pgp_id(hash_id).ok_or(Error::Unsupported("signature hash"))?;
    if rest.len() < 2 {
        return Err(Error::Format("signature"));
    }
    let left16 = [rest[0], rest[1]];
    let mut r = &rest[2..];
    let mut mpis = Vec::new();
    while !r.is_empty() {
        mpis.push(read_mpi(&mut r)?.to_vec());
    }
    Ok(Sig { version: ver, sigtype, algo, hash, trailer, left16, mpis, key_id, fpr, created })
}

fn canon_text(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut i = 0;
    while i < data.len() {
        match data[i] {
            b'\r' if data.get(i + 1) == Some(&b'\n') => {
                out.extend_from_slice(b"\r\n");
                i += 2;
                continue;
            }
            b'\r' | b'\n' => out.extend_from_slice(b"\r\n"),
            b => out.push(b),
        }
        i += 1;
    }
    out
}

fn digest_of(sig: &Sig, data: &[u8]) -> Vec<u8> {
    let mut v = if sig.sigtype == 0x01 { canon_text(data) } else { data.to_vec() };
    v.extend_from_slice(&sig.trailer);
    sig.hash.digest(&v)
}

fn pad_to(b: &[u8], n: usize) -> Vec<u8> {
    let mut v = alloc::vec![0u8; n.saturating_sub(b.len())];
    v.extend_from_slice(b);
    v
}

fn verify_with(key: &PubKey, sig: &Sig, digest: &[u8]) -> bool {
    if digest[..2] != sig.left16 {
        return false;
    }
    match (&key.material, sig.algo) {
        (Material::Rsa { n, e }, 1 | 3) => {
            let Some(m) = sig.mpis.first() else { return false };
            let k = crate::rsa::RsaPublic::from_be(n, e);
            k.verify(sig.hash, digest, &pad_to(m, k.size()))
        }
        (Material::Ed25519(pk), 22) => {
            if sig.mpis.len() != 2 {
                return false;
            }
            let mut s = pad_to(&sig.mpis[0], 32);
            s.extend_from_slice(&pad_to(&sig.mpis[1], 32));
            ed25519::verify(pk, digest, &s)
        }
        (Material::EcdsaP256(pt), 19) => {
            if sig.mpis.len() != 2 {
                return false;
            }
            let Some(p) = P256Point::from_uncompressed(pt) else { return false };
            let mut d = digest.to_vec();
            d.truncate(32);
            p256::ecdsa_verify(&p, &d, &sig.mpis[0], &sig.mpis[1])
        }
        _ => false,
    }
}

fn check_sig(sig: &Sig, data: &[u8], certs: &[Cert]) -> SigCheck {
    let mut out = SigCheck { valid: false, key_id: sig.key_id.unwrap_or([0; 8]), signer: None, fingerprint: sig.fpr, created: sig.created, known: false };
    let digest = digest_of(sig, data);
    for c in certs {
        let candidates = c.all_keys().filter(|k| match (&sig.key_id, &sig.fpr) {
            (_, Some(f)) => k.fpr == *f,
            (Some(id), None) => k.key_id() == *id,
            _ => true,
        });
        for k in candidates {
            out.known = true;
            out.signer = Some(c.display());
            out.fingerprint = Some(c.primary.fpr);
            if verify_with(k, sig, &digest) && !k.revoked {
                out.valid = true;
                return out;
            }
        }
    }
    out
}

/// Verify a detached signature (binary packets) over `data`.
pub fn verify_detached(sig_packets: &[u8], data: &[u8], certs: &[Cert]) -> Result<Vec<SigCheck>, Error> {
    let mut out = Vec::new();
    for p in read_packets(sig_packets)? {
        if p.tag == 2 {
            let sig = parse_sig(&p.body)?;
            if sig.version >= 3 {
                out.push(check_sig(&sig, data, certs));
            }
        }
    }
    if out.is_empty() {
        return Err(Error::Format("no signature packet"));
    }
    Ok(out)
}

fn sign_digest(key: &SecretKey, hash: Hash, digest: &[u8]) -> Result<Vec<u8>, Error> {
    match &key.secret {
        Secret::Rsa(k) => {
            let sig = k.sign(hash, digest)?;
            Ok(mpi(&sig))
        }
        Secret::Ed25519(seed) => {
            let s = ed25519::sign(seed, digest);
            let mut v = mpi(&s[..32]);
            v.extend_from_slice(&mpi(&s[32..]));
            Ok(v)
        }
        Secret::Cv25519(_) => Err(Error::Unsupported("encryption key cannot sign")),
    }
}

fn pub_algo_id(k: &PubKey) -> u8 {
    k.algo
}

/// Create a signature packet. `text` selects canonical text mode (0x01).
pub fn sign_data(key: &SecretKey, data: &[u8], now: u32, text: bool) -> Result<Vec<u8>, Error> {
    let hash = Hash::Sha256;
    let sigtype = if text { 0x01 } else { 0x00 };
    let mut hashed = Vec::new();
    // issuer fingerprint (33)
    hashed.push(22);
    hashed.push(33);
    hashed.push(4);
    hashed.extend_from_slice(&key.public.fpr);
    // creation time (2)
    hashed.extend_from_slice(&[5, 2]);
    hashed.extend_from_slice(&now.to_be_bytes());
    let mut head = alloc::vec![4, sigtype, pub_algo_id(&key.public), hash.pgp_id()];
    head.extend_from_slice(&(hashed.len() as u16).to_be_bytes());
    head.extend_from_slice(&hashed);
    let mut input = if text { canon_text(data) } else { data.to_vec() };
    input.extend_from_slice(&head);
    input.extend_from_slice(&[4, 0xff]);
    input.extend_from_slice(&(head.len() as u32).to_be_bytes());
    let digest = hash.digest(&input);
    let mut body = head;
    let unhashed = {
        let mut u = alloc::vec![9, 16];
        u.extend_from_slice(&key.public.key_id());
        u
    };
    body.extend_from_slice(&(unhashed.len() as u16).to_be_bytes());
    body.extend_from_slice(&unhashed);
    body.extend_from_slice(&digest[..2]);
    body.extend_from_slice(&sign_digest(key, hash, &digest)?);
    Ok(packet(2, &body))
}

// ── Session keys ─────────────────────────────────────────────────────────────

fn checksum(k: &[u8]) -> u16 {
    (k.iter().map(|b| *b as u32).sum::<u32>() & 0xffff) as u16
}

fn kdf_param(point_oid: &[u8], kdf_hash: u8, kdf_cipher: u8, fpr: &[u8; 20]) -> Vec<u8> {
    let mut p = alloc::vec![point_oid.len() as u8];
    p.extend_from_slice(point_oid);
    p.extend_from_slice(&[18, 3, 1, kdf_hash, kdf_cipher]);
    p.extend_from_slice(b"Anonymous Sender    ");
    p.extend_from_slice(fpr);
    p
}

fn kdf_key(z: &[u8], hash: Hash, param: &[u8], len: usize) -> Vec<u8> {
    let mut input = alloc::vec![0, 0, 0, 1];
    input.extend_from_slice(z);
    input.extend_from_slice(param);
    let mut k = hash.digest(&input);
    k.truncate(len);
    k
}

fn cipher_key_len(id: u8) -> Option<usize> {
    match id {
        7 => Some(16),
        8 => Some(24),
        9 => Some(32),
        _ => None,
    }
}

/// Unwrap the session key of one PKESK packet with `key`.
fn open_pkesk(body: &[u8], key: &SecretKey) -> Result<(u8, Vec<u8>), Error> {
    if body.len() < 12 || body[0] != 3 {
        return Err(Error::Unsupported("PKESK version"));
    }
    let algo = body[9];
    let mut r = &body[10..];
    let m: Vec<u8> = match (&key.secret, algo) {
        (Secret::Rsa(k), 1 | 2) => {
            let c = read_mpi(&mut r)?;
            k.decrypt(&pad_to(c, k.public.size())).map_err(|_| Error::NoKey)?
        }
        (Secret::Cv25519(scalar), 18) => {
            let Material::Cv25519 { kdf_hash, kdf_cipher, .. } = &key.public.material else { return Err(Error::NoKey) };
            let eph = read_mpi(&mut r)?;
            if eph.len() != 33 || eph[0] != 0x40 {
                return Err(Error::Format("ephemeral key"));
            }
            let wl = *r.first().ok_or(Error::Format("PKESK"))? as usize;
            let wrapped = r.get(1..1 + wl).ok_or(Error::Format("PKESK"))?;
            let z = x25519(scalar, eph[1..].try_into().unwrap());
            let hash = Hash::from_pgp_id(*kdf_hash).ok_or(Error::Unsupported("KDF hash"))?;
            let kl = cipher_key_len(*kdf_cipher).ok_or(Error::Unsupported("KDF cipher"))?;
            let kek = kdf_key(&z, hash, &kdf_param(&OID_CV25519, *kdf_hash, *kdf_cipher, &key.public.fpr), kl);
            let mut m = aes::key_unwrap(&kek, wrapped).ok_or(Error::NoKey)?;
            // PKCS5 padding
            let pad = *m.last().ok_or(Error::NoKey)? as usize;
            if pad == 0 || pad > 8 || pad > m.len() {
                return Err(Error::NoKey);
            }
            m.truncate(m.len() - pad);
            m
        }
        _ => return Err(Error::NoKey),
    };
    if m.len() < 4 {
        return Err(Error::NoKey);
    }
    let (sym, rest) = (m[0], &m[1..]);
    let (k, chk) = rest.split_at(rest.len() - 2);
    if checksum(k) != u16::from_be_bytes([chk[0], chk[1]]) || cipher_key_len(sym) != Some(k.len()) {
        return Err(Error::NoKey);
    }
    Ok((sym, k.to_vec()))
}

// ── Message handling ───────────────────────────────────────────────────────

/// Collect the data of an encrypted or signed message. `secrets` decrypt,
/// `certs` verify.
pub fn open_message(data: &[u8], secrets: &[SecretCert], certs: &[Cert]) -> Result<Decrypted, Error> {
    let packets = read_packets(data)?;
    let mut session: Option<(u8, Vec<u8>)> = None;
    let mut saw_pkesk = false;
    for p in &packets {
        if p.tag == 1 {
            saw_pkesk = true;
            if session.is_some() || p.body.len() < 10 {
                continue;
            }
            let kid: [u8; 8] = p.body[1..9].try_into().unwrap();
            for sc in secrets {
                let keys = sc.keys.iter().filter(|k| kid == [0; 8] || k.public.key_id() == kid);
                for k in keys {
                    if let Ok(s) = open_pkesk(&p.body, k) {
                        session = Some(s);
                    }
                }
            }
        }
        if p.tag == 3 {
            saw_pkesk = true;
        }
    }
    for p in &packets {
        match p.tag {
            18 => {
                let Some((sym, key)) = &session else {
                    return Err(if saw_pkesk { Error::NoKey } else { Error::Format("no session key") });
                };
                if p.body.first() != Some(&1) {
                    return Err(Error::Unsupported("SEIPD version"));
                }
                let _ = sym;
                let plain = aes::cfb(key, &[0u8; 16], &p.body[1..], true).ok_or(Error::Format("AES"))?;
                if plain.len() < 18 + 22 || plain[16] != plain[14] || plain[17] != plain[15] {
                    return Err(Error::BadSignature);
                }
                let (content, mdc) = plain.split_at(plain.len() - 22);
                if mdc[0] != 0xd3 || mdc[1] != 0x14 || Hash::Sha1.digest(&plain[..plain.len() - 20]) != mdc[2..] {
                    return Err(Error::BadSignature);
                }
                return read_inner(&content[18..], certs);
            }
            20 => {
                let Some((sym, key)) = &session else {
                    return Err(if saw_pkesk { Error::NoKey } else { Error::Format("no session key") });
                };
                let _ = sym;
                return read_inner(&open_aead(&p.body, key)?, certs);
            }
            9 => return Err(Error::Unsupported("encrypted data without integrity protection")),
            _ => {}
        }
    }
    // Not encrypted: maybe a signed message.
    read_inner(data, certs)
}

fn read_inner(data: &[u8], certs: &[Cert]) -> Result<Decrypted, Error> {
    let mut packets = read_packets(data)?;
    // Unwrap compression.
    let mut guard = 0;
    while packets.len() == 1 && packets[0].tag == 8 && guard < 4 {
        let body = &packets[0].body;
        let plain = match body.first() {
            Some(0) => body[1..].to_vec(),
            Some(1) => inflate::inflate(&body[1..]).ok_or(Error::Format("compressed data"))?,
            Some(2) => inflate::zlib(&body[1..]).ok_or(Error::Format("compressed data"))?,
            _ => return Err(Error::Unsupported("compression algorithm")),
        };
        packets = read_packets(&plain)?;
        guard += 1;
    }
    let lit = packets.iter().find(|p| p.tag == 11).ok_or(Error::Format("no literal data"))?;
    if lit.body.len() < 2 {
        return Err(Error::Format("literal data"));
    }
    let nl = lit.body[1] as usize;
    let content = lit.body.get(2 + nl + 4..).ok_or(Error::Format("literal data"))?.to_vec();
    let mut sigs = Vec::new();
    for p in packets.iter().filter(|p| p.tag == 2) {
        if let Ok(sig) = parse_sig(&p.body) {
            sigs.push(check_sig(&sig, &content, certs));
        }
    }
    Ok(Decrypted { data: content, sigs })
}

/// Encrypt (and optionally sign) `data` for the recipients. Result: binary
/// packets, to be armored by the caller.
pub fn encrypt(data: &[u8], recipients: &[&Cert], signer: Option<&SecretKey>, now: u32, rng: RandomFn) -> Result<Vec<u8>, Error> {
    let mut inner = Vec::new();
    let mut lit = alloc::vec![b'b', 0];
    lit.extend_from_slice(&[0, 0, 0, 0]);
    lit.extend_from_slice(data);
    if let Some(sk) = signer {
        let mut ops = alloc::vec![3, 0, Hash::Sha256.pgp_id(), sk.public.algo];
        ops.extend_from_slice(&sk.public.key_id());
        ops.push(1);
        inner.extend_from_slice(&packet(4, &ops));
        inner.extend_from_slice(&packet(11, &lit));
        inner.extend_from_slice(&sign_data(sk, data, now, false)?);
    } else {
        inner.extend_from_slice(&packet(11, &lit));
    }

    let mut key = [0u8; 32];
    rng(&mut key);
    let mut out = Vec::new();
    for c in recipients {
        let k = c.encryption_key(now).ok_or(Error::NoKey)?;
        out.extend_from_slice(&packet(1, &make_pkesk(k, &key, rng)?));
    }
    // SEIPD v1: prefix, data, MDC.
    let mut plain = alloc::vec![0u8; 18];
    rng(&mut plain[..16]);
    plain[16] = plain[14];
    plain[17] = plain[15];
    plain.extend_from_slice(&inner);
    plain.extend_from_slice(&[0xd3, 0x14]);
    let mdc = Hash::Sha1.digest(&plain);
    plain.extend_from_slice(&mdc);
    let enc = aes::cfb(&key, &[0u8; 16], &plain, false).ok_or(Error::Format("AES"))?;
    let mut body = alloc::vec![1u8];
    body.extend_from_slice(&enc);
    out.extend_from_slice(&packet(18, &body));
    Ok(out)
}

fn make_pkesk(k: &PubKey, session: &[u8; 32], rng: RandomFn) -> Result<Vec<u8>, Error> {
    let mut m = alloc::vec![9u8];
    m.extend_from_slice(session);
    m.extend_from_slice(&checksum(session).to_be_bytes());
    let mut body = alloc::vec![3u8];
    body.extend_from_slice(&k.key_id());
    match &k.material {
        Material::Rsa { n, e } => {
            body.push(1);
            let ct = crate::rsa::RsaPublic::from_be(n, e).encrypt(&m, rng)?;
            body.extend_from_slice(&mpi(&ct));
        }
        Material::Cv25519 { point, kdf_hash, kdf_cipher } => {
            body.push(18);
            let mut e = [0u8; 32];
            rng(&mut e);
            let eph = x25519_base(&e);
            let z = x25519(&e, point);
            let hash = Hash::from_pgp_id(*kdf_hash).ok_or(Error::Unsupported("KDF hash"))?;
            let kl = cipher_key_len(*kdf_cipher).ok_or(Error::Unsupported("KDF cipher"))?;
            let kek = kdf_key(&z, hash, &kdf_param(&OID_CV25519, *kdf_hash, *kdf_cipher, &k.fpr), kl);
            let pad = 8 - m.len() % 8;
            m.extend(core::iter::repeat(pad as u8).take(pad));
            let wrapped = aes::key_wrap(&kek, &m).ok_or(Error::Format("key wrap"))?;
            let mut pt = alloc::vec![0x40u8];
            pt.extend_from_slice(&eph);
            body.extend_from_slice(&mpi(&pt));
            body.push(wrapped.len() as u8);
            body.extend_from_slice(&wrapped);
        }
        _ => return Err(Error::Unsupported("recipient key type")),
    }
    Ok(body)
}

/// AEAD encrypted data packet (tag 20, OCB), chunked as in GnuPG 2.4.
fn open_aead(body: &[u8], key: &[u8]) -> Result<Vec<u8>, Error> {
    if body.len() < 4 || body[0] != 1 {
        return Err(Error::Unsupported("AEAD packet version"));
    }
    let (cipher, aead, cb) = (body[1], body[2], body[3]);
    if aead != 2 || !matches!(cipher, 7 | 8 | 9) {
        return Err(Error::Unsupported("AEAD mode (only OCB)"));
    }
    if cb > 16 {
        return Err(Error::Format("AEAD chunk size"));
    }
    let chunk = 1usize << (cb as usize + 6);
    let iv = body.get(4..19).ok_or(Error::Format("AEAD packet"))?;
    let data = &body[19..];
    if data.len() < 32 {
        return Err(Error::Format("AEAD packet"));
    }
    let (chunks, final_tag) = data.split_at(data.len() - 16);
    let mut out = Vec::new();
    let mut index = 0u64;
    let head = [0xd4, 1, cipher, aead, cb];
    for c in chunks.chunks(chunk + 16) {
        let mut nonce = iv.to_vec();
        for (i, b) in index.to_be_bytes().iter().enumerate() {
            nonce[7 + i] ^= b;
        }
        let mut aad = head.to_vec();
        aad.extend_from_slice(&index.to_be_bytes());
        out.extend_from_slice(&ocb::decrypt(key, &nonce, &aad, c).ok_or(Error::BadSignature)?);
        index += 1;
    }
    // Final tag authenticates the number of chunks and the total length.
    let mut nonce = iv.to_vec();
    for (i, b) in index.to_be_bytes().iter().enumerate() {
        nonce[7 + i] ^= b;
    }
    let mut aad = head.to_vec();
    aad.extend_from_slice(&index.to_be_bytes());
    aad.extend_from_slice(&(out.len() as u64).to_be_bytes());
    ocb::decrypt(key, &nonce, &aad, final_tag).ok_or(Error::BadSignature)?;
    Ok(out)
}
