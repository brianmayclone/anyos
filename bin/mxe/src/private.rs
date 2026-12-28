//! The folders that MXE keeps for a user, `~/Library` above all. Only the user
//! may look into them.
//!
//! The system creates folders that are open to all. Earlier versions left them
//! so, which matters for the administrator: other accounts could reach
//! `/Users/root`. Such folders are closed at the next start, and what other
//! accounts have put there is set aside, never used and never deleted.
use anyos_std::{format, fs, println, process, sys, String, Vec};
use libmxecore::private::{judge, Found, Judgement, MINE};

/// Every home folder of macOS has these. Many programs make only their own
/// folder in them and give up when that fails.
const FOLDERS: [&str; 6] =
    ["Library", "Library/Application Support", "Library/Caches", "Library/Preferences", "Library/Logs", OWN];
/// What MXE itself keeps.
const OWN: &str = "Library/Caches/org.anyos.mxe";
/// The home folder of the administrator is `/`, MXE uses this one instead.
const ROOT_HOME: &str = "/Users/root";
/// Below [`OWN`], see [`work`].
const WORK: &str = "work";
const ASIDE: &str = "From other accounts";
/// The system takes no path that is much longer.
const DEEPEST: usize = 1000;

fn look(path: &str) -> Option<Found> {
    let mut stat = [0u32; 7];
    (fs::lstat(path, &mut stat) == 0)
        .then(|| Found { folder: stat[0] == 1 && stat[2] & 1 == 0, owner: stat[3] as u16, mode: stat[5] as u16 })
}

fn unsafe_folder(path: &str) -> String {
    format!("{} could be changed by other accounts and cannot be protected", path)
}

struct Keeper<'a> {
    home: &'a str,
    user: u16,
    moved: usize,
}

impl Keeper<'_> {
    /// The folder exists afterwards and nobody else can change it.
    fn close(&mut self, path: &str) -> Result<(), String> {
        // Another start of a program may do the same at this moment.
        for _ in 0..4 {
            match look(path) {
                None => {
                    // Open to all until its rights are set, so it is looked at once more.
                    if fs::mkdir(path) != 0 && look(path).is_none() {
                        // No space, or a medium that cannot be written. The program will tell.
                        return Ok(());
                    }
                }
                Some(found) => match judge(found, self.user) {
                    Judgement::Fine => return Ok(()),
                    Judgement::Open => {
                        if fs::chmod(path, MINE) != 0 {
                            return Err(unsafe_folder(path));
                        }
                    }
                    Judgement::Foreign => self.set_aside(path)?,
                },
            }
        }
        Err(unsafe_folder(path))
    }

    /// Moves something of another account to a folder where no program looks.
    fn set_aside(&mut self, path: &str) -> Result<(), String> {
        let failed = || format!("{} belongs to another account and cannot be moved away", path);
        let name = path.rsplit('/').next().unwrap_or("");
        // The home folder itself can only be moved beside its place.
        let folder = if path == self.home { format!("{} - {}", self.home, ASIDE) } else { format!("{}/{}", self.home, ASIDE) };
        if look(&folder).is_none() {
            fs::mkdir(&folder);
            fs::chmod(&folder, MINE);
        }
        if !look(&folder).is_some_and(|f| f.folder && judge(f, self.user) == Judgement::Fine) {
            return Err(failed());
        }
        for number in 1..10_000 {
            let target = format!("{}/{} {}", folder, number, name);
            if look(&target).is_some() {
                continue;
            }
            if fs::rename(path, &target) != 0 {
                return if look(path).is_none() { Ok(()) } else { Err(failed()) };
            }
            println!("mxe: {} belonged to another account and is now {}", path, target);
            self.moved += 1;
            return Ok(());
        }
        Err(failed())
    }

    /// Everything below a folder that others could change. Links are looked at
    /// themselves, never followed.
    fn sweep(&mut self, top: &str) -> Result<(), String> {
        let mut folders = Vec::from([String::from(top)]);
        while let Some(folder) = folders.pop() {
            for item in fs::read_dir(&folder).into_iter().flatten() {
                let path = format!("{}/{}", folder, item.name);
                if matches!(item.name.as_str(), "" | "." | "..") || (folder == self.home && item.name == ASIDE) {
                    continue;
                }
                let Some(found) = look(&path) else { continue };
                match judge(found, self.user) {
                    Judgement::Foreign => {
                        self.set_aside(&path)?;
                        continue;
                    }
                    // The folders of the list tell that this is not finished yet.
                    Judgement::Open if !self.listed(&path) && fs::chmod(&path, MINE) != 0 => return Err(unsafe_folder(&path)),
                    _ => {}
                }
                if found.folder && path.len() < DEEPEST {
                    folders.push(path);
                }
            }
        }
        Ok(())
    }

    fn listed(&self, path: &str) -> bool {
        path.strip_prefix(self.home).and_then(|p| p.strip_prefix('/')).is_some_and(|p| FOLDERS.contains(&p))
    }
}

/// The folder for the settings of the user, from what `HOME` says. The
/// administrator does not use the folder of somebody else: that account could
/// give programs settings that then work with all rights.
pub fn home(wanted: Option<String>, user_name: &str) -> String {
    let own = || format!("/Users/{}", user_name);
    // The home folder of root is `/`. macOS programs need another one: settings of
    // a user and those of all users would be the same files in `/Library`.
    let Some(home) = wanted.filter(|h| h != "/") else { return own() };
    let user = process::getuid();
    if user == 0 && look(&home).is_some_and(|f| judge(f, user) == Judgement::Foreign) { own() } else { home }
}

/// Creates what is missing and closes what others could change.
pub fn prepare(home: &str) -> Result<(), String> {
    let user = process::getuid();
    let mut keeper = Keeper { home, user, moved: 0 };
    let folders = FOLDERS.map(|f| format!("{}/{}", home, f));
    let before = look(home);
    if user != 0 && before.is_some_and(|f| f.owner != user) {
        // Not the folder of this account. Its rights are not for MXE to change.
        for folder in &folders {
            if look(folder).is_none() && fs::mkdir(folder) == 0 {
                fs::chmod(folder, MINE);
            }
        }
        return Ok(());
    }
    // The system looks after the folders of accounts, but not after this one of
    // the administrator, which only MXE uses. `HOME` can also name a folder that
    // is open on purpose, like `/Users/Shared`. That one stays as it is.
    let top = if home == ROOT_HOME || before.is_none() { home } else { &folders[0] };
    // Those of the list are closed last. So an open one also tells that an
    // earlier start did not come to its end.
    let suspect = [top].into_iter().chain(folders.iter().map(|f| f.as_str()))
        .any(|path| look(path).is_some_and(|f| judge(f, user) != Judgement::Fine));
    let reachable = home == ROOT_HOME || before.is_some_and(|f| f.mode & 0x0FF != 0);
    // From here on nobody else gets in, so nothing new can appear below.
    keeper.close(top)?;
    if suspect && reachable {
        keeper.sweep(top)?;
    }
    if look(&folders[0]).is_none() {
        keeper.close(&folders[0])?;
    }
    for folder in folders[1..].iter().chain(&folders[..1]) {
        keeper.close(folder)?;
    }
    clean(&format!("{}/{}/{}", home, OWN, WORK));
    if keeper.moved > 0 {
        let text = format!("Files of other accounts were in {}. They are now in \"{}\" and are not used.", home, ASIDE);
        println!("mxe: {}", text);
        anyos_std::ui::window::show_notification("macOS programs", &text, 0);
    }
    Ok(())
}

/// A folder of MXE for this user, below [`OWN`]. Nobody else can replace a file in it.
pub fn folder(home: &str, name: &str) -> Result<String, String> {
    let path = format!("{}/{}/{}", home, OWN, name);
    Keeper { home, user: process::getuid(), moved: 0 }.close(&path)?;
    match look(&path) {
        Some(found) if found.folder => Ok(path),
        _ => Err(format!("cannot create {}", path)),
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
