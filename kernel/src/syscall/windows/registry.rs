//! Registry hive storage for REG_OPTION_VOLATILE. The per-user volumes
//! live until shutdown, even if the last Windows process exits. No mount
//! request, failed allocation or attempted cross-user access falls back to disk.
use crate::fs::vfs::tmpfs::{encode_mode, Route, Volume};
use crate::sync::mutex::Mutex;
use crate::task::{abi::AbiPersonality, scheduler, users::windows_setup};
use alloc::{string::ToString, sync::Arc, vec::Vec};

const ROOT: &str = "/System/var/wxe/drive_c/Windows/WXEVolatile";
/// Of the machine or of a user, whose number is the same as that of the machine
/// for root. So both parts name a hive.
type Hives = Vec<((bool, u16), Arc<Volume>)>;
static HIVES: Mutex<Hives> = Mutex::new(Vec::new());

/// The hive for these keys. Somebody who may not write gets none that is missing.
pub(crate) fn hive(hives: &mut Hives, system: bool, (uid, gid): (u16, u16), writes: bool) -> Option<Arc<Volume>> {
    let name = (system, if system { 0 } else { uid });
    if let Some((_, volume)) = hives.iter().find(|(known, _)| *known == name) {
        return Some(volume.clone());
    }
    if !writes || hives.len() >= 128 {
        return None;
    }
    // Root and approved installations share the keys of the machine. For all
    // others the view in `route` cannot be written.
    let account = if system && windows_setup::available() { (windows_setup::UID, windows_setup::GID) } else { (uid, gid) };
    let volume = Volume::owned(encode_mode(0o755, true), 8 << 20, 1024, account).ok()?;
    hives.push((name, volume.clone()));
    Some(volume)
}

pub(crate) fn route(path: &str) -> Option<Route> {
    let relative = path.strip_prefix(ROOT)?;
    if !relative.is_empty() && !relative.starts_with('/') {
        return None;
    }
    if !matches!(
        scheduler::current_thread_abi(),
        AbiPersonality::WindowsX86_64 | AbiPersonality::WindowsI386
    ) {
        return Some(Route::Hidden);
    }
    let uid = scheduler::current_thread_uid();
    // The registry backend encodes each predefined handle in eight hex
    // digits. HKCU uses a per-user suffix. Other roots belong to the system.
    let system = relative.starts_with("/8000000") && !relative.starts_with("/80000001-");
    let writes = !system || windows_setup::manages();
    let account = (uid, scheduler::current_thread_gid());
    let Some(volume) = hive(&mut HIVES.lock(), system, account, writes) else {
        return Some(Route::Hidden);
    };
    let volume = if !writes {
        let mut view = volume.bind_view();
        Arc::make_mut(&mut view).readonly = true;
        view
    } else {
        volume
    };
    Some(Route::Ram(volume, relative.to_string()))
}

/// Whether the caller finds this volatile key. Nearly every search for a key
/// that is missing asks this, so it does not go through the names of files.
pub(super) fn present(path: &str) -> bool {
    let path = alloc::format!("{ROOT}/{}", path.replace('\\', "/"));
    match route(&path) {
        Some(Route::Ram(volume, relative)) => {
            volume.node(&relative).is_ok_and(|node| node.stat().file_type == crate::fs::file::FileType::Directory)
        }
        _ => false,
    }
}

/// The volatile keys of a former account go before a new one gets its number.
pub(super) fn forget(uid: u16) {
    HIVES.lock().retain(|((system, user), _)| *system || *user != uid);
}
