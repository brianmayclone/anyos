//! Registry hive storage for REG_OPTION_VOLATILE. The per-user volumes
//! live until shutdown, even if the last Windows process exits. No mount
//! request, failed allocation or attempted cross-user access falls back to disk.
use crate::fs::vfs::tmpfs::{encode_mode, Route, Volume};
use crate::sync::mutex::Mutex;
use crate::task::{abi::AbiPersonality, scheduler, users::windows_setup};
use alloc::{string::ToString, sync::Arc, vec::Vec};

const ROOT: &str = "/System/var/wxe/drive_c/Windows/WXEVolatile";
static HIVES: Mutex<Vec<(u16, Arc<Volume>)>> = Mutex::new(Vec::new());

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
    let owner = if system { 0 } else { uid };
    let writes = !system || windows_setup::manages();
    let mut hives = HIVES.lock();
    let volume = if let Some((_, volume)) = hives.iter().find(|(id, _)| *id == owner) {
        volume.clone()
    } else {
        if !writes || hives.len() >= 128 {
            return Some(Route::Hidden);
        }
        // Root and approved installations share the keys of the machine. For all
        // others the view below cannot be written.
        let account = if system && windows_setup::available() {
            (windows_setup::UID, windows_setup::GID)
        } else {
            (uid, scheduler::current_thread_gid())
        };
        let Ok(volume) = Volume::owned(encode_mode(0o755, true), 8 << 20, 1024, account) else {
            return Some(Route::Hidden);
        };
        hives.push((owner, volume.clone()));
        volume
    };
    drop(hives);
    let volume = if !writes {
        let mut view = volume.bind_view();
        Arc::make_mut(&mut view).readonly = true;
        view
    } else {
        volume
    };
    Some(Route::Ram(volume, relative.to_string()))
}
