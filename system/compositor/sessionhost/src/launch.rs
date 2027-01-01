use anyos_std::prelude::*;
use anyos_std::ipc;
use anyos_std::permissions;
use anyos_std::process;
use libgpu_abi::adapter;

use crate::program_start::{self, Published};

const PERM_DIALOG_PATH: &str = "/System/permdialog";

/// A start that waits for the user's answer in the permission dialog.
pub struct Asking {
    /// 0 while the question for another program is on the screen
    pub dialog: u32,
    question: String,
    pub requester: u32,
    path: String,
    args: String,
    folder: String,
}

/// Give the next program the graphics card that the user has chosen for it.
fn choose_card(path: &str) {
    let all = libconf_schema::profile("sessionhost").read_string("graphics_card_programs").unwrap_or_default();
    let wanted = adapter::choices(&all).find(|(_, p)| *p == path.trim_end_matches('/'));
    match wanted.and_then(|(wanted, _)| adapter::program_word(wanted)) {
        Some(word) => anyos_std::env::set(adapter::PROGRAM_KEY, word),
        None => anyos_std::env::unset(adapter::PROGRAM_KEY),
    };
}

/// Start the program in `folder`, so that its arguments can name files there.
/// Without one, or if the folder is gone, it starts in the usual place.
fn spawn_in(folder: &str, path: &str, args: &str) -> u32 {
    choose_card(path);
    let moved = !folder.is_empty() && anyos_std::fs::chdir(folder) == 0;
    let tid = process::spawn_piped(path, args, 0);
    if moved {
        anyos_std::fs::chdir("/");
    }
    tid
}

/// Ask the next question, one at a time. Returns a start that cannot be asked
/// about, because the dialog does not open.
pub fn ask_next(asking: &mut Vec<Asking>) -> Option<Asking> {
    if asking.iter().any(|a| a.dialog != 0) {
        return None;
    }
    let next = asking.first_mut()?;
    let tid = process::spawn_piped(PERM_DIALOG_PATH, &next.question, 0);
    anyos_std::println!("[sessionhost/launch] permdialog tid={}", tid);
    if tid == u32::MAX || tid == permissions::PERM_NEEDED {
        return Some(asking.remove(0));
    }
    next.dialog = tid;
    None
}

impl Asking {
    /// Start the program if the dialog ended with "Allow".
    pub fn finish(self, exit_code: u32, announced: &mut Vec<Published>) -> u32 {
        anyos_std::println!("[sessionhost/launch] permdialog exit={}", exit_code);
        if exit_code != 0 {
            return u32::MAX; // User denied
        }
        // Retry — permissions should now be stored
        let tid = spawn_in(&self.folder, &self.path, &self.args);
        anyos_std::println!("[sessionhost/launch] retry spawn returned {}", tid);
        announce(announced, tid, &self.path, &self.args);
        tid
    }
}

/// The Dock shows the program from now on. It reads the message at once, but
/// a few are kept in case it is busy.
fn announce(announced: &mut Vec<Published>, tid: u32, path: &str, args: &str) {
    if tid == permissions::PERM_NEEDED {
        return;
    }
    if let Some(message) = program_start::publish(tid, path, args) {
        if announced.len() == 16 {
            announced.remove(0);
        }
        announced.push(message);
    }
}

/// Launch an app from a shared memory path buffer.
///
/// The SHM contains: "path\x1Fargs" (args optional), after "folder\x1F" if
/// `with_folder` is set.
/// Returns the spawned TID, or u32::MAX on failure. If the user has to be
/// asked first, the start is added to `asking` and there is no result yet.
pub fn launch_app(
    shm_id: u32, with_folder: bool, requester: u32, asking: &mut Vec<Asking>, announced: &mut Vec<Published>,
) -> Option<u32> {
    if shm_id == 0 {
        anyos_std::println!("[sessionhost/launch] invalid shm_id=0");
        return Some(u32::MAX);
    }

    // Map the shared memory to read the path
    let addr = ipc::shm_map(shm_id);
    if addr == 0 {
        anyos_std::println!("[sessionhost/launch] shm_map failed");
        return Some(u32::MAX);
    }
    anyos_std::println!("[sessionhost/launch] shm mapped addr=0x{:x}", addr);

    // The region belongs to the caller, so never read past its size.
    let size = (ipc::shm_size(shm_id) as usize).min(2 * process::ARGS_MAX + anyos_std::fs::PATH_MAX + 1);
    let shm_ptr = addr as *const u8;
    let mut buf: Vec<u8> = (0..size)
        .map(|i| unsafe { shm_ptr.add(i).read_volatile() })
        .take_while(|&b| b != 0)
        .collect();
    if buf.len() == size {
        buf.clear(); // no closing zero: refused, not cut
    }
    let mut folder = String::new();
    if let Some(end) = buf.iter().position(|&b| b == 0x1F).filter(|_| with_folder) {
        folder = String::from_utf8_lossy(&buf[..end]).into_owned();
        buf.drain(..=end);
    }
    let len = buf.len();

    ipc::shm_unmap(shm_id);
    ipc::shm_destroy(shm_id);

    if len == 0 {
        anyos_std::println!("[sessionhost/launch] empty request");
        return Some(u32::MAX);
    }

    // Split on \x1F: "path\x1Fargs"
    let sep = buf[..len].iter().position(|&b| b == 0x1F);
    let (path_bytes, args_bytes) = match sep {
        Some(pos) => (&buf[..pos], &buf[pos + 1..len]),
        None => (&buf[..len], &[] as &[u8]),
    };

    let path = match core::str::from_utf8(path_bytes) {
        Ok(s) => s,
        Err(_) => {
            anyos_std::println!("[sessionhost/launch] invalid utf8 path");
            return Some(u32::MAX);
        }
    };
    let args = core::str::from_utf8(args_bytes).unwrap_or("");
    // Launch arguments can contain private URLs or account identifiers.
    anyos_std::println!("[sessionhost/launch] spawn path='{}'", path);

    if asking.iter().any(|a| a.path == path) {
        anyos_std::println!("[sessionhost/launch] already asking");
        return Some(process::LAUNCH_ASKING);
    }

    // Programs inherit this environment. The language may have changed since
    // the session started.
    if let Some(lang) = libconf_schema::profile("sessionhost").read_string("language") {
        anyos_std::env::set("LANG", &lang);
    }

    // Try to spawn
    let tid = spawn_in(&folder, path, args);
    anyos_std::println!("[sessionhost/launch] spawn_piped returned {}", tid);

    if tid == permissions::PERM_NEEDED {
        anyos_std::println!("[sessionhost/launch] permission required");
        // What the dialog will show
        let mut info_buf = [0u8; 512];
        let info_len = permissions::perm_pending_info(&mut info_buf);
        if info_len == 0 {
            anyos_std::println!("[sessionhost/launch] perm_pending_info empty");
            return Some(u32::MAX);
        }
        let info = match core::str::from_utf8(&info_buf[..info_len as usize]) {
            Ok(s) => s,
            Err(_) => {
                anyos_std::println!("[sessionhost/launch] invalid permission info utf8");
                return Some(u32::MAX);
            }
        };

        asking.push(Asking {
            dialog: 0, question: info.into(), requester, path: path.into(), args: args.into(), folder,
        });
        return None;
    }

    anyos_std::println!("[sessionhost/launch] done tid={}", tid);
    announce(announced, tid, path, args);
    Some(tid)
}
