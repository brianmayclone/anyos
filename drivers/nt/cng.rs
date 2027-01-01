// SPDX-License-Identifier: MIT
//! Cryptography interface of the Windows kernel (`cng.sys`), as far as
//! drivers check and decode firmware with SHA-1, SHA-2, AES-CBC and PBKDF2.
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
enum Chain {
    Cbc,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
    Aes(Chain),
    Pbkdf2,
}
impl Kind {
    fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Kind::Sha1 => crate::crypto::sha1::sha1(data).to_vec(),
            Kind::Sha256 => sha2::Sha256::digest(data).to_vec(),
            Kind::Sha384 => sha2::Sha384::digest(data).to_vec(),
            Kind::Sha512 => sha2::Sha512::digest(data).to_vec(),
            Kind::Aes(_) | Kind::Pbkdf2 => Vec::new(),
        }
    }
    fn bytes(self) -> u32 {
        match self {
            Kind::Sha1 => 20,
            Kind::Sha256 => 32,
            Kind::Sha384 => 48,
            Kind::Sha512 => 64,
            Kind::Aes(_) | Kind::Pbkdf2 => 0,
        }
    }
}
enum Object {
    Algorithm(Kind),
    Hash(Kind, Vec<u8>),
    Key(Kind, Zeroizing<Vec<u8>>),
}
const MAGIC: u64 = 0x636e_675f_616e_796f;
struct Handle(u64, Object);
fn keep(object: Object) -> u64 {
    Box::into_raw(Box::new(Handle(MAGIC, object))) as u64
}
unsafe fn object(handle: u64) -> Option<&'static mut Object> {
    let p = handle as *mut Handle;
    // A native host test owns its handles in the lower half.
    let floor = if cfg!(all(test, target_os = "linux")) { 0x10000 } else { 0xffff_8000_0000_0000 };
    let valid = handle >= floor && handle % 8 == 0 && (*p).0 == MAGIC;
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
    if id.is_null() || out.is_null() { return INVALID; }
    let id = name(id);
    let kind = match id.as_str() {
        "SHA1" => Kind::Sha1,
        "SHA256" => Kind::Sha256,
        "SHA384" => Kind::Sha384,
        "SHA512" => Kind::Sha512,
        "AES" => Kind::Aes(Chain::Cbc),
        "PBKDF2" => Kind::Pbkdf2,
        _ => {
            crate::serial_println!("NT driver: algorithm {} is not supported", id);
            return NOT_FOUND;
        }
    };
    out.write(keep(Object::Algorithm(kind)));
    OK
}
const CBC: &str = "ChainingModeCBC";

unsafe extern "win64" fn set_property(
    handle: u64,
    id: *const u16,
    input: *const u16,
    _bytes: u32,
    flags: u32,
) -> u32 {
    let Some(obj) = object(handle) else { return BAD_HANDLE };
    if id.is_null() || input.is_null() || flags != 0 {
        return INVALID;
    }
    let (Object::Algorithm(Kind::Aes(chain)) | Object::Key(Kind::Aes(chain), _)) = obj else {
        return UNSUPPORTED;
    };
    // BCryptSetProperty defines ChainingMode as a terminated UTF-16
    // string independent of cbInput. Do not accept another mode as CBC.
    if name(id) != "ChainingMode" || name(input) != CBC {
        return UNSUPPORTED;
    }
    *chain = Chain::Cbc;
    OK
}

unsafe extern "win64" fn property(
    handle: u64,
    id: *const u16,
    out: *mut u8,
    room: u32,
    used: *mut u32,
    flags: u32,
) -> u32 {
    let kind = match object(handle) {
        Some(Object::Algorithm(kind) | Object::Hash(kind, _) | Object::Key(kind, _)) => *kind,
        None => return BAD_HANDLE,
    };
    if id.is_null() || used.is_null() || flags != 0 {
        return INVALID;
    }
    let value: u32 = match name(id).as_str() {
        "ChainingMode" if kind == Kind::Aes(Chain::Cbc) => {
            let bytes = (CBC.len() + 1) as u32 * 2;
            used.write(bytes);
            if !out.is_null() {
                if room < bytes {
                    return TOO_SMALL;
                }
                for (i, c) in CBC.encode_utf16().chain(core::iter::once(0)).enumerate() {
                    out.cast::<u16>().add(i).write_unaligned(c);
                }
            }
            return OK;
        }
        // Room that the caller offers for an object. It is not used.
        "ObjectLength" => 256,
        "HashDigestLength" if kind.bytes() != 0 => kind.bytes(),
        "BlockLength" if matches!(kind, Kind::Aes(_)) => 16,
        _ => return UNSUPPORTED,
    };
    used.write(4);
    if !out.is_null() {
        if room < 4 {
            return TOO_SMALL;
        }
        out.cast::<u32>().write_unaligned(value);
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
        Some(Object::Algorithm(kind)) if kind.bytes() != 0 && secret_bytes == 0 => {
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
    flags: u32,
) -> u32 {
    let Some(Object::Algorithm(kind)) = object(algorithm) else { return BAD_HANDLE };
    if out.is_null() || secret.is_null() || flags != 0 {
        return INVALID;
    }
    match kind {
        Kind::Aes(_) if matches!(n, 16 | 32) => {}
        Kind::Pbkdf2 if n <= 128 => {}
        _ => return UNSUPPORTED,
    }
    let secret = core::slice::from_raw_parts(secret, n as usize).to_vec();
    out.write(keep(Object::Key(*kind, Zeroizing::new(secret))));
    OK
}

#[repr(C)]
struct Buffer {
    bytes: u32,
    kind: u32,
    data: *const u8,
}
#[repr(C)]
struct Parameters {
    version: u32,
    count: u32,
    buffers: *const Buffer,
}

// Microsoft Primitive provider parameters for BCryptKeyDerivation.
// https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcryptkeyderivation
unsafe extern "win64" fn derive(
    handle: u64,
    parameters: *const Parameters,
    out: *mut u8,
    bytes: u32,
    used: *mut u32,
    flags: u32,
) -> u32 {
    let Some(Object::Key(kind, secret)) = object(handle) else { return BAD_HANDLE };
    if *kind != Kind::Pbkdf2 {
        return UNSUPPORTED;
    }
    if parameters.is_null() || out.is_null() || used.is_null() || bytes == 0 || flags != 0 {
        return INVALID;
    }
    // The existing kernel PBKDF2 function derives a single SHA-256 block.
    if bytes > 32 {
        return UNSUPPORTED;
    }
    let params = parameters.read_unaligned();
    if params.version != 0 || params.buffers.is_null() || !(2..=3).contains(&params.count) {
        return INVALID;
    }
    let mut sha256 = false;
    let mut salt = None;
    let mut rounds = None;
    for i in 0..params.count as usize {
        let b = params.buffers.add(i).read_unaligned();
        if b.data.is_null() {
            return INVALID;
        }
        match b.kind {
            0 if !sha256 => { // KDF_HASH_ALGORITHM
                if b.bytes < 2 || b.bytes % 2 != 0 || b.bytes > 128 ||
                    b.data.add(b.bytes as usize - 2).cast::<u16>().read_unaligned() != 0 {
                    return INVALID;
                }
                if b.bytes != 14 || !("SHA256".encode_utf16().enumerate().all(|(i, c)| {
                    b.data.cast::<u16>().add(i).read_unaligned() == c
                })) {
                    return UNSUPPORTED;
                }
                sha256 = true;
            }
            15 | 17 if salt.is_none() => { // KDF_SALT or KDF_GENERIC_PARAMETER
                if b.bytes > 4096 { return UNSUPPORTED; }
                salt = Some(core::slice::from_raw_parts(b.data, b.bytes as usize));
            }
            16 if rounds.is_none() && b.bytes == 8 => { // KDF_ITERATION_COUNT
                rounds = Some(b.data.cast::<u64>().read_unaligned());
            }
            0 | 15 | 16 | 17 => return INVALID,
            _ => return UNSUPPORTED,
        }
    }
    let Some(salt) = salt else { return INVALID };
    let rounds = rounds.unwrap_or(10_000);
    if !sha256 || rounds == 0 {
        return INVALID;
    }
    // Bound the synchronous work without reducing a requested work factor.
    if rounds > 100_000 {
        return UNSUPPORTED;
    }
    let key = Zeroizing::new(crate::crypto::pbkdf2::pbkdf2_sha256(secret, salt, rounds as u32));
    out.copy_from_nonoverlapping(key.as_ptr(), bytes as usize);
    used.write(bytes);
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
    let Some(Object::Key(Kind::Aes(Chain::Cbc), key)) = object(handle) else { return BAD_HANDLE };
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
        "BCryptSetProperty" => set_property as *const () as usize,
        "BCryptKeyDerivation" => derive as *const () as usize,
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
