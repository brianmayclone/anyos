//! Keys that protect data of one user (DPAPI and the credential store).
//!
//! All users of anyOS share the Windows drive, so the profile directory
//! cannot keep a key private. The kernel derives one key per effective user
//! from a system secret that only root can read. Session keys come from
//! memory and end with the boot.

use crate::crypto::{hmac::hmac_sha256, random};
use crate::sync::mutex::Mutex;

pub(super) const KEY: u32 = 0x0316;
static SESSION: Mutex<Option<[u8; 32]>> = Mutex::new(None);

fn session() -> Option<[u8; 32]> {
    let mut seed = SESSION.lock();
    if seed.is_none() {
        let mut next = [0u8; 32];
        if random::fill_from_rng(&mut next) != next.len() {
            return None;
        }
        *seed = Some(next);
    }
    *seed
}

fn derive(secret: &[u8; 32], kind: u32, uid: u32) -> [u8; 32] {
    let mut label = *b"WXE key\0\0\0\0\0\0\0\0\0";
    label[8..12].copy_from_slice(&kind.to_le_bytes());
    label[12..16].copy_from_slice(&uid.to_le_bytes());
    hmac_sha256(secret, &label)
}

/// Kind 0: the user, 1: the user until the next boot, 2: this machine.
pub(super) fn key(out: u64, kind: u32) -> Result<(), u32> {
    let uid = crate::syscall::handlers::sys_getuid();
    let (secret, uid) = match kind {
        0 => (crate::task::users::system_secret(), uid),
        1 => (session(), uid),
        2 => (crate::task::users::system_secret(), u32::MAX),
        _ => return Err(87),
    };
    let key = derive(&secret.ok_or(1312u32)?, kind, uid);
    if crate::syscall::handlers::helpers::copy_to_user_bytes(out, &key, key.len()) {
        Ok(())
    } else {
        Err(998)
    }
}
