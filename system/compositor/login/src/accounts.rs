//! Which accounts the sign-in screen offers, and what it knows about them.
use alloc::{string::{String, ToString}, vec::Vec};
use anyos_std::{process, users};

/// Number, user name and shown name
pub type User = (u32, String, String);

/// All accounts that can sign in. The second value is false if root is last
/// and hidden: another account manages the computer, and root is only for
/// rescue. Without such an account root is always there.
pub fn all() -> (Vec<User>, bool) {
    let mut list: Vec<User> = Vec::new();
    let mut buf = [0u8; 2048];
    let len = (users::listusers(&mut buf) as usize).min(buf.len());
    for line in core::str::from_utf8(&buf[..len]).unwrap_or("").lines() {
        let mut parts = line.splitn(3, ':');
        let uid: u32 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let (name, full) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let active = process::is_directory_user(uid as u16);
        if !active && users::directory_domain(uid as u16, &mut [0; 16]).is_some() {
            continue;
        }
        let shown = if full.is_empty() || active { name } else { full };
        list.push((uid, name.to_string(), shown.to_string()));
    }
    let root = list.iter().position(|u| u.0 == 0);
    match root.filter(|_| list.len() > 1 && users::administrator_exists()) {
        Some(root) => {
            let mut user = list.remove(root);
            user.2 = anyos_std::i18n::t("Rescue account").to_string();
            list.push(user);
            (list, false)
        }
        None => (list, true),
    }
}

/// A setting of an account. The sign-in screen runs as root and may read the
/// entries of every user, the lock screen those of its own.
pub fn setting(uid: u32, key: &str) -> Option<String> {
    use libconf::{ConfClient, ConfTarget, ConfValue};
    let mut client = ConfClient::connect("login").ok()?;
    match client.get_target(ConfTarget::User(uid as u16), key).ok()?.value? {
        ConfValue::String(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}
