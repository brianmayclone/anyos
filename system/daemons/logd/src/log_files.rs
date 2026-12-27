//! Folder and files of the log. Everybody may read them, as the event viewer
//! does with the rights of its user. Only the system changes them.
use alloc::{format, string::String};
use anyos_std::fs;

/// The owner has all rights, everybody else reads. In a folder that includes
/// looking up its files.
const READABLE: u16 = 0xF11;
const PRIVATE: u16 = 0xF00;
/// Files that earlier settings may have left.
const MOST_FILES: u32 = 9;

pub fn name(folder: &str, number: u32) -> String {
    if number == 0 { format!("{folder}/system.log") } else { format!("{folder}/system.log.{number}") }
}

/// Creates the folder if needed and sets the rights of what is there. The
/// folder comes first: nobody can exchange a file in it after that.
pub fn prepare(folder: &str, files: u32) -> bool {
    fs::mkdir(folder);
    if !matches!(kind(folder), Some(Kind::Folder)) || !own(folder) {
        return false;
    }
    let mut complete = true;
    for path in (0..files.max(MOST_FILES)).map(|number| name(folder, number)) {
        complete &= match kind(&path) {
            None => true,
            Some(Kind::File) => own(&path),
            // A link leads to something that is not part of the log.
            Some(Kind::Other) => fs::unlink(&path) == 0,
            Some(Kind::Folder) => fs::remove_tree(&path),
        };
    }
    complete
}

/// Creates the current file if it is missing. It gets its rights in a private
/// folder, so nobody can open it for writing in between.
pub fn ensure_current(folder: &str) {
    let path = name(folder, 0);
    if kind(&path).is_some() {
        return;
    }
    let private = format!("{folder}/new");
    let draft = name(&private, 0);
    if matches!(kind(&private), Some(Kind::File | Kind::Other)) {
        fs::unlink(&private);
    }
    fs::mkdir(&private);
    if !matches!(kind(&private), Some(Kind::Folder)) || fs::chown(&private, 0, 0) != 0 || fs::chmod(&private, PRIVATE) != 0 {
        return;
    }
    fs::unlink(&draft);
    let file = fs::open(&draft, 1 | 4); // write + create
    if file != u32::MAX {
        fs::close(file);
        if own(&draft) {
            fs::rename(&draft, &path);
        }
    }
}

enum Kind {
    File,
    Folder,
    Other,
}

/// What the path itself is, without following a link.
fn kind(path: &str) -> Option<Kind> {
    let mut info = [0u32; 7];
    if fs::lstat(path, &mut info) != 0 {
        return None;
    }
    Some(match (info[2] & 1 != 0, info[0]) {
        (false, 0) => Kind::File,
        (false, 1) => Kind::Folder,
        _ => Kind::Other,
    })
}

fn own(path: &str) -> bool {
    fs::chown(path, 0, 0) == 0 && fs::chmod(path, READABLE) == 0
}
