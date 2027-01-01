// SPDX-License-Identifier: MIT
//! Host calls through the kernel's Win64 CNG export table.
#![allow(dead_code)]
extern crate alloc;
use std::ptr::{null, null_mut};

#[path = "../../../kernel/src/crypto/hmac.rs"]
mod hmac;
#[path = "../../../kernel/src/crypto/pbkdf2.rs"]
mod pbkdf2;
#[path = "../../../kernel/src/crypto/sha1.rs"]
mod sha1;
#[path = "../../../kernel/src/crypto/sha256.rs"]
mod sha256;
mod crypto {
    pub(crate) use super::{hmac, pbkdf2, sha1, sha256};
    pub mod random {
        pub fn fill_random(_: &mut [u8]) {
            unreachable!()
        }
    }
}
#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { println!($($arg)*) };
}
mod storport {
    pub unsafe fn field<T: Copy>(p: *const u8, offset: usize) -> T {
        p.add(offset).cast::<T>().read_unaligned()
    }
}
#[path = "../../../drivers/nt/cng.rs"]
mod cng;

macro_rules! export {
    ($name:literal, $($arg:ty),*) => {{
        unsafe { std::mem::transmute::<u64, unsafe extern "win64" fn($($arg),*) -> u32>(
            cng::find($name).expect($name)
        ) }
    }};
}

const BAD_HANDLE: u32 = 0xc0000008;
const INVALID: u32 = 0xc000000d;
const UNSUPPORTED: u32 = 0xc00000bb;
const TOO_SMALL: u32 = 0xc0000023;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn open(id: &str) -> u64 {
    let open = export!(
        "BCryptOpenAlgorithmProvider",
        *mut u64,
        *const u16,
        u64,
        u32
    );
    let mut provider = 0;
    assert_eq!(unsafe { open(&mut provider, wide(id).as_ptr(), 0, 0) }, 0);
    provider
}

fn key(provider: u64, secret: &[u8]) -> u64 {
    let create = export!(
        "BCryptGenerateSymmetricKey",
        u64,
        *mut u64,
        u64,
        u32,
        *const u8,
        u32,
        u32
    );
    let mut key = 0;
    assert_eq!(
        unsafe {
            create(
                provider,
                &mut key,
                0,
                0,
                secret.as_ptr(),
                secret.len() as u32,
                0,
            )
        },
        0
    );
    key
}

fn close(provider: u64, key: u64) {
    let destroy = export!("BCryptDestroyKey", u64);
    let close = export!("BCryptCloseAlgorithmProvider", u64);
    assert_eq!(unsafe { destroy(key) }, 0);
    assert_eq!(unsafe { close(provider) }, 0);
}

#[test]
fn aes_cbc_property_and_plaintext() {
    let set = export!("BCryptSetProperty", u64, *const u16, *const u16, u32, u32);
    let get = export!(
        "BCryptGetProperty",
        u64,
        *const u16,
        *mut u8,
        u32,
        *mut u32,
        u32
    );
    let p = open("AES");
    let id = wide("ChainingMode");
    let cbc = wide("ChainingModeCBC");
    let set_mode = |h, mode: &[u16], flags| unsafe {
        set(
            h,
            id.as_ptr(),
            mode.as_ptr(),
            (mode.len() * 2) as u32,
            flags,
        )
    };
    assert_eq!(set_mode(0, &cbc, 0), BAD_HANDLE);
    assert_eq!(set_mode(p, &cbc, 1), INVALID);
    assert_eq!(set_mode(p, &cbc, 0), 0);
    let key = key(p, &hex("2b7e151628aed2a6abf7158809cf4f3c"));
    for handle in [p, key] {
        assert_eq!(set_mode(handle, &wide("ChainingModeGCM"), 0), UNSUPPORTED);
        let mut used = 0;
        let mut dst = [0xaaaau16; 17];
        let read = |ptr, n, used: &mut u32| unsafe { get(handle, id.as_ptr(), ptr, n, used, 0) };
        assert_eq!(read(null_mut(), 0, &mut used), 0);
        assert_eq!(used, 32);
        used = 0;
        assert_eq!(read(dst.as_mut_ptr().cast(), 31, &mut used), TOO_SMALL);
        assert_eq!(used, 32);
        assert_eq!(dst, [0xaaaa; 17]);
        assert_eq!(read(dst.as_mut_ptr().cast(), 32, &mut used), 0);
        assert_eq!(&dst[..16], cbc.as_slice());
        assert_eq!(dst[16], 0xaaaa);
        assert_eq!(unsafe { set(handle, id.as_ptr(), cbc.as_ptr(), 0, 0) }, 0);
        assert_eq!(unsafe { set(handle, id.as_ptr(), null(), 0, 0) }, INVALID);
    }
    // NIST SP 800-38A F.2.2, first AES-128-CBC block.
    let decrypt = export!(
        "BCryptDecrypt",
        u64,
        *const u8,
        u32,
        u64,
        *mut u8,
        u32,
        *mut u8,
        u32,
        *mut u32,
        u32
    );
    let mut iv = hex("000102030405060708090a0b0c0d0e0f");
    let block = hex("7649abac8119b246cee98e9b12e9197d");
    let mut plain = [0u8; 16];
    let mut used = 0;
    assert_eq!(
        unsafe {
            decrypt(
                key,
                block.as_ptr(),
                16,
                0,
                iv.as_mut_ptr(),
                16,
                plain.as_mut_ptr(),
                16,
                &mut used,
                0,
            )
        },
        0
    );
    assert_eq!(used, 16);
    assert_eq!(iv, block);
    assert_eq!(plain.as_slice(), hex("6bc1bee22e409f96e93d7e117393172a"));
    close(p, key);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Buffer(u32, u32, *const u8);
#[repr(C)]
struct Desc(u32, u32, *const Buffer);

#[test]
fn pbkdf2_sha256() {
    let derive = export!(
        "BCryptKeyDerivation",
        u64,
        *const Desc,
        *mut u8,
        u32,
        *mut u32,
        u32
    );
    let p = open("PBKDF2");
    let key = key(p, b"password");
    let hash_name = wide("SHA256");
    let hash = Buffer(14, 0, hash_name.as_ptr().cast());
    let salt = Buffer(4, 15, b"salt".as_ptr());
    let iters = |n: &u64| Buffer(8, 16, std::ptr::from_ref(n).cast());
    let test = |bufs: &[Buffer], len, status, expected: &str| {
        let d = Desc(0, bufs.len() as u32, bufs.as_ptr());
        let mut out = [0xffu8; 33];
        let mut used = 0xffff;
        assert_eq!(
            unsafe { derive(key, &d, out.as_mut_ptr(), len, &mut used, 0) },
            status
        );
        let want = hex(expected);
        assert_eq!(used, if status == 0 { len } else { 0xffff });
        assert_eq!(&out[..want.len()], want.as_slice());
        assert!(out[want.len()..].iter().all(|v| *v == 0xff));
    };
    // Independent references from hashlib.pbkdf2_hmac("sha256", b"password", b"salt", n).
    test(
        &[salt, hash, iters(&2)],
        32,
        0,
        "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43",
    );
    test(
        &[hash, Buffer(4, 17, salt.2)],
        16,
        0,
        "5ec02b91a4b59c6f59dd5fbe4ca649ec",
    );
    test(&[hash, salt], 33, UNSUPPORTED, "");
    test(&[hash, salt, iters(&0)], 32, INVALID, "");
    test(&[hash, salt, iters(&100001)], 32, UNSUPPORTED, "");
    test(&[hash, salt, iters(&0x100000001)], 32, UNSUPPORTED, "");
    test(&[hash, hash, salt], 32, INVALID, "");
    test(&[hash, salt, salt], 32, INVALID, "");
    test(&[salt, iters(&1)], 32, INVALID, "");
    test(&[hash, iters(&1)], 32, INVALID, "");
    test(
        &[salt, Buffer(14, 0, wide("SHA512").as_ptr().cast())],
        32,
        UNSUPPORTED,
        "",
    );
    test(&[salt, Buffer(12, 0, hash.2)], 32, INVALID, "");
    test(&[salt, hash, Buffer(4, 16, salt.2)], 32, INVALID, "");
    test(&[hash, salt, Buffer(4, 99, salt.2)], 32, UNSUPPORTED, "");
    close(p, key);
}
