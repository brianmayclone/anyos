//! The folders that MXE keeps for a user, `~/Library` above all. Only the user
//! may look into them, see `libmxecore::private`.
use anyos_std::{format, fs, i18n, println, process, sys, String, Vec};
use libmxecore::private::{self, Files, Found, Keeper, OWN};

/// Below [`OWN`], see [`work`].
const WORK: &str = "work";

struct Disk;

fn look(path: &str) -> Option<Found> {
    let mut stat = [0u32; 7];
    (fs::lstat(path, &mut stat) == 0)
        .then(|| Found { folder: stat[0] == 1 && stat[2] & 1 == 0, owner: stat[3] as u16, mode: stat[5] as u16 })
}

impl Files for Disk {
    fn look(&self, path: &str) -> Option<Found> {
        look(path)
    }
    fn list(&self, folder: &str) -> Option<Vec<String>> {
        fs::read_dir(folder).ok().map(|items| items.map(|item| item.name).collect())
    }
    fn make(&self, folder: &str) -> bool {
        fs::mkdir(folder) == 0
    }
    fn set_mode(&self, path: &str, mode: u16) -> bool {
        // Not `chmod_unix`, which looks at what is behind a link.
        fs::chmod(path, mode) == 0
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        fs::rename(from, to) == 0
    }
}

pub fn home(wanted: Option<String>, user_name: &str) -> String {
    private::home(&Disk, wanted, user_name, process::getuid())
}

/// Creates what is missing, closes what others could change and tells about it.
pub fn prepare(home: &str) -> Result<(), String> {
    let done = private::prepare(&Disk, home, process::getuid())?;
    clean(&format!("{}/{}/{}", home, OWN, WORK));
    for (from, to) in &done.moved {
        println!("mxe: {} belonged to another account and is now {}", from, to);
    }
    for path in &done.unchecked {
        println!("mxe: {} could not be checked for files of other accounts", path);
    }
    let mut lines = Vec::new();
    if done.exposed {
        lines.push("Other accounts could open the settings of macOS programs. This is closed now. Restart the computer, because programs that are already running can keep files open.");
    }
    if !done.moved.is_empty() {
        lines.push("Files of other accounts were moved to the folder \"From other accounts\" and are not used.");
    }
    if !done.unchecked.is_empty() {
        lines.push("Some folders could not be checked for files of other accounts. The next start tries it again.");
    }
    if !lines.is_empty() {
        i18n::init();
        for line in &lines {
            println!("mxe: {}", line);
        }
        let lines: Vec<&str> = lines.into_iter().map(i18n::t).collect();
        anyos_std::ui::window::show_notification(i18n::t("macOS programs"), &format!("{}: {}", home, lines.join(" ")), 0);
    }
    Ok(())
}

/// A folder of MXE for this user, below [`OWN`]. Nobody else can replace a file in it.
pub fn folder(home: &str, name: &str) -> Result<String, String> {
    let path = format!("{}/{}/{}", home, OWN, name);
    Keeper::new(&Disk, home, process::getuid()).close(&path)?;
    match look(&path) {
        Some(found) if found.folder => Ok(path),
        _ => Err(format!("cannot create the folder: {}", path)),
    }
}

/// Where a download or an unpacked package lies while it is installed. The names
/// there end with `-` and the number of the process.
pub fn work(home: &str) -> Result<String, String> {
    let path = folder(home, WORK)?;
    clean(&path);
    Ok(path)
}

/// Removes what processes have left there that were killed or ended with the computer.
fn clean(work: &str) {
    let mut left = fs::read_dir(work).into_iter().flatten().filter(|item| !item.is_dir()).peekable();
    if left.peek().is_none() {
        return;
    }
    let Some(records) = sys::threads() else { return };
    let runs = |pid: u32| records.chunks_exact(sys::THREAD_RECORD).any(|r| r[..4] == pid.to_le_bytes());
    // Otherwise the list does not hold what it should.
    if !runs(process::getpid()) {
        return;
    }
    for item in left {
        if item.name.rsplit('-').next().and_then(|n| n.parse().ok()).is_some_and(|pid| !runs(pid)) {
            fs::unlink(&format!("{}/{}", work, item.name));
        }
    }
}
