//! A document for a program that already runs goes to that program, as on macOS.
//!
//! Everybody may write to a pipe with a name. So the pipe only says that there
//! is something, and the path lies in a file in the folder of the user. The
//! running side takes a file by removing it. If nobody takes it in time, the
//! sender removes it and starts the program once more.
use anyos_std::{format, fs, ipc, process, sys, String, Vec};

const WAIT_MS: u32 = 3_000;
const MAX_PATH: u32 = 4096;

fn place(home: &str) -> String {
    format!("{}/Library/Caches/org.anyos.mxe/open", home)
}

/// The same for each start of this application by this user.
fn key(bundle: &str) -> String {
    let hash = bundle.trim_end_matches('/').bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{}-{:016x}", process::getuid(), hash)
}

/// True if the running program has taken the document.
pub fn offer(home: &str, bundle: &str, file: &str) -> bool {
    let key = key(bundle);
    let pipe = ipc::pipe_open(&format!("mxe-open-{}", key));
    if pipe == 0 || pipe == u32::MAX {
        return false;
    }
    let folder = place(home);
    let mut at = home.len();
    while let Some(next) = folder[at + 1..].find('/') {
        at += 1 + next;
        fs::mkdir(&folder[..at]);
    }
    fs::mkdir(&folder);
    // Complete under its name at once: the other side may look at any time.
    let path = format!("{}/{}.{}", folder, key, process::getpid());
    let draft = format!("{}/.{}", folder, process::getpid());
    if fs::write_bytes(&draft, file.as_bytes()).is_err() || fs::rename(&draft, &path) != 0 {
        fs::unlink(&draft);
        return false;
    }
    ipc::pipe_write(pipe, b"\n");
    let began = sys::uptime_ms();
    while sys::uptime_ms().wrapping_sub(began) < WAIT_MS {
        if fs::lstat(&path, &mut [0; 7]) != 0 {
            return true;
        }
        process::sleep(10);
    }
    // Only one side can remove it.
    fs::unlink(&path) != 0
}

/// The side of the running program.
pub struct Inbox {
    pipe: u32,
    key: String,
    folder: String,
}

impl Inbox {
    /// `None` for a program outside of a bundle.
    pub fn open(home: &str, program: &str) -> Option<Inbox> {
        let bundle = &program[..program.find(".app/Contents/")? + 4];
        let key = key(bundle);
        let pipe = ipc::pipe_create(&format!("mxe-open-{}", key));
        (pipe != 0 && pipe != u32::MAX).then(|| Inbox { pipe, key, folder: place(home) })
    }

    /// The documents that have arrived.
    pub fn take(&self) -> Vec<String> {
        let mut signs = [0u8; 64];
        if !matches!(ipc::pipe_read(self.pipe, &mut signs), 1..=64) {
            return Vec::new();
        }
        let mut list = Vec::new();
        for entry in fs::read_dir(&self.folder).into_iter().flatten() {
            if !entry.name.strip_prefix(self.key.as_str()).is_some_and(|rest| rest.starts_with('.')) {
                continue;
            }
            let path = format!("{}/{}", self.folder, entry.name);
            let mut stat = [0u32; 7];
            if fs::lstat(&path, &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 || stat[1] > MAX_PATH {
                continue;
            }
            let file = fs::read_to_string(&path);
            if fs::unlink(&path) == 0 {
                list.extend(file.ok().filter(|f| f.starts_with('/')));
            }
        }
        list
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        ipc::pipe_close(self.pipe);
    }
}
