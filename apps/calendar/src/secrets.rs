//! Passwords and OAuth refresh tokens live in the system keyring (keyringd),
//! never in `calendar.json`.
use alloc::{format, string::String};

fn name(cal_id: u32) -> String {
    format!("calendar/{}/secret", cal_id)
}

/// Store the secret of a calendar. An empty secret removes the record.
/// The value is read back to be sure it really landed in the keyring.
pub fn store(cal_id: u32, secret: &str) -> bool {
    let Ok(mut k) = libkeyring::Keyring::connect() else { return false };
    if secret.is_empty() {
        return k.delete(&name(cal_id)).is_ok();
    }
    k.store(&name(cal_id), secret.as_bytes()).is_ok()
        && k.load(&name(cal_id)).ok().as_deref() == Some(secret.as_bytes())
}

/// `None` if there is no secret. An error means that nobody knows.
pub fn load(cal_id: u32) -> Result<Option<String>, libkeyring::Error> {
    match libkeyring::Keyring::connect()?.load(&name(cal_id)) {
        Ok(secret) => Ok(String::from_utf8(secret).ok()),
        Err(libkeyring::Error::NotFound | libkeyring::Error::Damaged) => Ok(None),
        Err(error) => Err(error),
    }
}

/// False if it may still be there.
pub fn delete(cal_id: u32) -> bool {
    libkeyring::Keyring::connect().and_then(|mut k| k.delete(&name(cal_id))).is_ok()
}
