//! The folders every user has.

use crate::{format, fs, process, String};

const MINE: u16 = 0xF00;

/// The folder of the current user, `/Users/NAME`. None for system accounts.
pub fn home() -> Option<String> {
    let mut buf = [0u8; 257];
    let len = process::gethomedir(process::getuid(), &mut buf) as usize;
    let home = core::str::from_utf8(buf.get(..len)?).ok()?.trim_end_matches(['/', '\0']);
    home.strip_prefix("/Users/").is_some_and(|name| !name.is_empty()).then(|| home.into())
}

/// Creates `Documents` and `Downloads` if they are missing, readable only for
/// the user. What is already there stays as it is. The administrator of a new
/// installation lives in `/` and has them there.
pub fn ensure() {
    let home = match home() {
        Some(home) => home,
        None if process::getuid() == 0 => String::new(),
        None => return,
    };
    let mut stat = [0u32; 7];
    if fs::stat(if home.is_empty() { "/" } else { &home }, &mut stat) != 0 {
        return;
    }
    for name in ["Documents", "Downloads"] {
        let path = format!("{home}/{name}");
        if fs::lstat(&path, &mut stat) != 0 && fs::mkdir(&path) == 0 {
            fs::chmod(&path, MINE);
        }
    }
}

/// A folder below `/tmp` that only the current user can look into. It is empty
/// after a restart. None if somebody else has prepared one with this name or it
/// cannot be protected: then nothing may be stored there.
pub fn private_temp() -> Option<String> {
    let user = process::getuid();
    let path = format!("/tmp/user-{user}");
    let made = fs::mkdir(&path) == 0;
    // Others may have opened it before its rights were set.
    if made && (fs::chmod(&path, MINE) != 0 || fs::read_dir(&path).ok()?.any(|item| !matches!(item.name.as_str(), "." | ".."))) {
        return None;
    }
    let mut stat = [0u32; 7];
    let [kind, _, flags, owner, _, mode, _] = if fs::lstat(&path, &mut stat) == 0 { stat } else { return None };
    (kind == 1 && flags & 1 == 0 && owner == user as u32 && mode as u16 == MINE).then_some(path)
}
