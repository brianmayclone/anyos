// SPDX-License-Identifier: MIT
//! Cryptography interface of the Windows kernel (`cng.sys`), as far as
//! drivers check and decode their firmware with it: SHA-1, SHA-2 and AES.
//! Signatures are not supported. A driver has to treat that as a failure.
use super::storport::field;
use alloc::{boxed::Box, vec::Vec};
use aes::{
    cipher::{Array, BlockCipherDecrypt, KeyInit},
    Aes128, Aes256,
};
use sha2::Digest;
use zeroize::Zeroizing;

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NOT_FOUND: u32 = 0xc000_0225;
const TOO_SMALL: u32 = 0xc000_0023;
const BAD_HANDLE: u32 = 0xc000_0008;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
    Aes,
}
impl Kind {
    fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Kind::Sha1 => crate::crypto::sha1::sha1(data).to_vec(),
            Kind::Sha256 => sha2::Sha256::digest(data).to_vec(),
            Kind::Sha384 => sha2::Sha384::digest(data).to_vec(),
            Kind::Sha512 => sha2::Sha512::digest(data).to_vec(),
            Kind::Aes => Vec::new(),
        }
    }
    fn bytes(self) -> u32 {
        match self {
            Kind::Sha1 => 20,
            Kind::Sha256 => 32,
            Kind::Sha384 => 48,
            Kind::Sha512 => 64,
            Kind::Aes => 16,
        }
    }
}
enum Object {
    Algorithm(Kind),
    Hash(Kind, Vec<u8>),
    Key(Zeroizing<Vec<u8>>),
}
const MAGIC: u64 = 0x636e_675f_616e_796f;
struct Handle(u64, Object);
fn keep(object: Object) -> u64 {
    Box::into_raw(Box::new(Handle(MAGIC, object))) as u64
}
unsafe fn object(handle: u64) -> Option<&'static mut Object> {
    let p = handle as *mut Handle;
    let valid = handle >= 0xffff_8000_0000_0000 && handle % 8 == 0 && (*p).0 == MAGIC;
    valid.then(|| &mut (*p).1)
}
unsafe extern "win64" fn close(handle: u64) -> u32 {
    if object(handle).is_none() {
        return BAD_HANDLE;
    }
    let mut old = Box::from_raw(handle as *mut Handle);
    old.0 = 0;
    OK
}
unsafe fn name(p: *const u16) -> alloc::string::String {
    let n = (0..64).find(|i| *p.add(*i) == 0).unwrap_or(0);
    alloc::string::String::from_utf16_lossy(core::slice::from_raw_parts(p, n))
}
unsafe extern "win64" fn open(out: *mut u64, id: *const u16, _provider: u64, _flags: u32) -> u32 {
    let id = name(id);
    let kind = match id.as_str() {
        "SHA1" => Kind::Sha1,
        "SHA256" => Kind::Sha256,
        "SHA384" => Kind::Sha384,
        "SHA512" => Kind::Sha512,
        "AES" => Kind::Aes,
        _ => {
            crate::serial_println!("NT driver: algorithm {} is not supported", id);
            return NOT_FOUND;
        }
    };
    out.write(keep(Object::Algorithm(kind)));
    OK
}
unsafe extern "win64" fn property(
    handle: u64,
    id: *const u16,
    out: *mut u32,
    room: u32,
    used: *mut u32,
    _flags: u32,
) -> u32 {
    let kind = match object(handle) {
        Some(Object::Algorithm(kind) | Object::Hash(kind, _)) => *kind,
        Some(Object::Key(_)) => Kind::Aes,
        None => return BAD_HANDLE,
    };
    let value = match name(id).as_str() {
        // Room that the caller offers for an object. It is not used.
        "ObjectLength" => 256,
        "HashDigestLength" if kind != Kind::Aes => kind.bytes(),
        "BlockLength" => 16,
        _ => return UNSUPPORTED,
    };
    used.write(4);
    if !out.is_null() {
        if room < 4 {
            return TOO_SMALL;
        }
        out.write(value);
    }
    OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn hash_create(
    algorithm: u64,
    out: *mut u64,
    _room: u64,
    _room_bytes: u32,
    _secret: u64,
    secret_bytes: u32,
    _flags: u32,
) -> u32 {
    match object(algorithm) {
        Some(Object::Algorithm(kind)) if *kind != Kind::Aes && secret_bytes == 0 => {
            out.write(keep(Object::Hash(*kind, Vec::new())));
            OK
        }
        Some(_) => UNSUPPORTED,
        None => BAD_HANDLE,
    }
}
unsafe extern "win64" fn hash_data(handle: u64, data: *const u8, n: u32, _flags: u32) -> u32 {
    let Some(Object::Hash(_, all)) = object(handle) else { return BAD_HANDLE };
    // Firmware files are the largest input.
    if all.len() + n as usize > 64 << 20 {
        return INVALID;
    }
    all.extend_from_slice(core::slice::from_raw_parts(data, n as usize));
    OK
}
unsafe extern "win64" fn hash_finish(handle: u64, out: *mut u8, n: u32, _flags: u32) -> u32 {
    let Some(Object::Hash(kind, all)) = object(handle) else { return BAD_HANDLE };
    let digest = kind.digest(all);
    if n as usize != digest.len() {
        return INVALID;
    }
    out.copy_from_nonoverlapping(digest.as_ptr(), digest.len());
    OK
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn key_create(
    algorithm: u64,
    out: *mut u64,
    _room: u64,
    _room_bytes: u32,
    secret: *const u8,
    n: u32,
    _flags: u32,
) -> u32 {
    if !matches!(object(algorithm), Some(Object::Algorithm(Kind::Aes))) {
        return BAD_HANDLE;
    }
    if !matches!(n, 16 | 32) {
        return UNSUPPORTED;
    }
    let secret = core::slice::from_raw_parts(secret, n as usize).to_vec();
    out.write(keep(Object::Key(Zeroizing::new(secret))));
    OK
}
/// Cipher block chaining, the default of the interface
fn decode(key: &[u8], iv: &mut [u8; 16], data: &mut [u8]) {
    let wide = <[u8; 32]>::try_from(key).ok().map(|k| Aes256::new(&Array::from(k)));
    let short = <[u8; 16]>::try_from(key).ok().map(|k| Aes128::new(&Array::from(k)));
    for chunk in data.chunks_exact_mut(16) {
        let next: [u8; 16] = chunk.try_into().unwrap();
        let mut block = Array::from(next);
        if let Some(k) = &wide {
            k.decrypt_block(&mut block);
        }
        if let Some(k) = &short {
            k.decrypt_block(&mut block);
        }
        for i in 0..16 {
            chunk[i] = block[i] ^ iv[i];
        }
        *iv = next;
    }
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn decrypt(
    handle: u64,
    input: *const u8,
    n: u32,
    padding: u64,
    iv: *mut u8,
    iv_bytes: u32,
    out: *mut u8,
    room: u32,
    used: *mut u32,
    flags: u32,
) -> u32 {
    let Some(Object::Key(key)) = object(handle) else { return BAD_HANDLE };
    if padding != 0 || flags & !1 != 0 || n % 16 != 0 {
        return UNSUPPORTED;
    }
    used.write(n);
    if out.is_null() {
        return OK;
    }
    if room < n {
        return TOO_SMALL;
    }
    let mut chain = [0u8; 16];
    if !iv.is_null() {
        if iv_bytes != 16 {
            return INVALID;
        }
        chain = field(iv, 0);
    }
    let mut data = core::slice::from_raw_parts(input, n as usize).to_vec();
    decode(key, &mut chain, &mut data);
    if flags & 1 != 0 {
        // The last block says how many bytes were added.
        let extra = usize::from(data.last().copied().unwrap_or(0));
        if !(1..=16).contains(&extra) || extra > data.len() {
            return 0xc000_003e; // STATUS_DATA_ERROR
        }
        data.truncate(data.len() - extra);
        used.write(data.len() as u32);
    }
    out.copy_from_nonoverlapping(data.as_ptr(), data.len());
    if !iv.is_null() {
        iv.copy_from_nonoverlapping(chain.as_ptr(), 16);
    }
    OK
}
extern "win64" fn unsupported() -> u32 {
    crate::serial_println!("NT driver: signature check is not supported");
    UNSUPPORTED
}
unsafe extern "win64" fn random(_engine: u64, out: *mut u8, bytes: u32, _flags: u32) -> u32 {
    if out.is_null() {
        return 0xc000_000d;
    }
    crate::crypto::random::fill_random(core::slice::from_raw_parts_mut(out, bytes as usize));
    0
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "BCryptOpenAlgorithmProvider" => open as *const () as usize,
        "BCryptCloseAlgorithmProvider" | "BCryptDestroyHash" | "BCryptDestroyKey" => {
            close as *const () as usize
        }
        "BCryptGetProperty" => property as *const () as usize,
        "BCryptCreateHash" => hash_create as *const () as usize,
        "BCryptGenRandom" => random as *const () as usize,
        "BCryptHashData" => hash_data as *const () as usize,
        "BCryptFinishHash" => hash_finish as *const () as usize,
        "BCryptGenerateSymmetricKey" => key_create as *const () as usize,
        "BCryptDecrypt" => decrypt as *const () as usize,
        "BCryptImportKeyPair" | "BCryptVerifySignature" => unsupported as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
