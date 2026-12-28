//! The calculations behind `crypto.subtle`. The interface is in `crypto.js`.
mod ciphers;
mod curves;
mod digest;
mod rsa;
#[cfg(all(test, feature = "host"))]
mod tests;

pub(in crate::js) use digest::{integrity_matches, sha1};
#[cfg(test)]
pub(in crate::js) use digest::sha256_of;

use crate::js::{fetch::snapshot_buffer, http::buffer_bytes, window::fill_random};
use alloc::vec::Vec;
use curves::on_curve;
use libjs::{JsValue, Vm};

/// `__crypto(operation, algorithm, ...)`: buffers in, a buffer or a truth
/// value out, `null` if the data does not fit.
pub(in crate::js) fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = |at: usize| args.get(at).map(JsValue::to_js_string).unwrap_or_default();
    let number = |at: usize| args.get(at).map_or(0., JsValue::to_number) as u32;
    let bytes = |at: usize| args.get(at).and_then(buffer_bytes).unwrap_or_default();
    let salt = |at: usize| args.get(at).filter(|value| !matches!(value, JsValue::Undefined)).map(|_| number(at) as usize);
    let name = text(1);
    let result = match text(0).as_str() {
        "digest" => digest::digest(&name, &bytes(2)),
        "hmac" => ciphers::hmac(&name, &bytes(2), &bytes(3)),
        "equal" => return JsValue::Bool(ciphers::equal(&bytes(2), &bytes(3))),
        "pbkdf2" => ciphers::pbkdf2(&name, &bytes(2), &bytes(3), number(4), number(5) as usize),
        "hkdf" => ciphers::hkdf(&name, &bytes(2), &bytes(3), &bytes(4), number(5) as usize),
        "rsa-key" => rsa::generate(number(2), &bytes(3)),
        "rsa-public" => rsa::public_of(&bytes(2)),
        "rsa-read" => rsa::read(&name, &bytes(2)),
        "rsa-write" => rsa::write(&name, &bytes(2)),
        "rsa-part" => rsa::part(&bytes(2), number(3) as usize),
        "rsa-build" => rsa::build(&(2..args.len()).map(bytes).collect::<Vec<_>>()),
        "rsa-encrypt" => rsa::encrypt(&name, &bytes(2), &bytes(3), bytes(4)),
        "rsa-decrypt" => rsa::decrypt(&name, &bytes(2), &bytes(3), bytes(4)),
        "rsa-sign" => rsa::sign(&name, &bytes(2), &bytes(3), salt(4)),
        "rsa-verify" => {
            let valid = rsa::verify(&name, &bytes(2), &bytes(3), &bytes(4), salt(5));
            return JsValue::Bool(valid == Some(true));
        }
        "encrypt" => match name.as_str() {
            "AES-GCM" => ciphers::gcm_seal(&bytes(2), &bytes(3), &bytes(5), &bytes(4), number(6) as usize / 8),
            "AES-CBC" => ciphers::cbc(&bytes(2), &bytes(3), &bytes(4), true),
            "AES-KW" => libmailcrypt::aes::key_wrap(&bytes(2), &bytes(4)),
            _ => counted(&bytes(2), &bytes(3), bytes(4), number(6)),
        },
        "decrypt" => match name.as_str() {
            "AES-GCM" => ciphers::gcm_open(&bytes(2), &bytes(3), &bytes(5), &bytes(4), number(6) as usize / 8),
            "AES-CBC" => ciphers::cbc(&bytes(2), &bytes(3), &bytes(4), false),
            "AES-KW" => libmailcrypt::aes::key_unwrap(&bytes(2), &bytes(4)),
            _ => counted(&bytes(2), &bytes(3), bytes(4), number(6)),
        },
        "curve-key" => new_private(&name),
        "curve-public" => on_curve!(name.as_str(), public_of(&bytes(2))),
        "curve-point" => on_curve!(name.as_str(), point(&bytes(2))),
        "curve-sign" => on_curve!(name.as_str(), sign(&bytes(2), &bytes(3))),
        "curve-agree" => on_curve!(name.as_str(), agree(&bytes(2), &bytes(3))),
        "curve-verify" => {
            let valid = on_curve!(name.as_str(), verify(&bytes(2), &bytes(3), &bytes(4)));
            return JsValue::Bool(valid == Some(true));
        }
        _ => None,
    };
    result.map_or(JsValue::Null, |bytes| snapshot_buffer(vm, &bytes))
}

fn counted(key: &[u8], counter: &[u8], mut data: Vec<u8>, bits: u32) -> Option<Vec<u8>> {
    ciphers::ctr(key, counter, bits, &mut data).map(|()| data)
}

fn new_private(name: &str) -> Option<Vec<u8>> {
    let mut key = alloc::vec![0; curves::size(name)?];
    // Nearly every number of this size is a key.
    (0..8).find_map(|_| (fill_random(&mut key) && on_curve!(name, is_private(&key))).then_some(()))?;
    Some(key)
}
