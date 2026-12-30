//! The folders that MXE keeps for a user, and who may use them. The files are
//! behind [`Files`], see `keeper.rs` for what is done with them.
mod keeper;
#[cfg(test)]
mod tests;

pub use keeper::{home, prepare, Files, Keeper, Outcome, OWN, ROOT_HOME};

/// Reading, changing, deleting and creating for the owner, nothing for others.
pub const MINE: u16 = 0xF00;
/// Others can only go through to what they may use there, 0711. Linux programs
/// of the administrator run as another user and need the way to the documents.
pub const PASS: u16 = 0xFB00;
/// The same for a folder below which is still something to look at. Programs see
/// 0700 in both cases. As it is in the rights, it cannot get lost in between.
pub const UNCHECKED: u16 = 0x9B00;
/// The right of the group or of all others to change something.
const OTHERS_CHANGE: u16 = 0x0EE;
/// Unix rights, with which only the owner of something may delete or rename it.
const STICKY: u16 = 0x8400;

/// What lies at a path, without following a link.
#[derive(Clone, Copy)]
pub struct Found {
    /// A folder and not a link to one.
    pub folder: bool,
    pub owner: u16,
    pub mode: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judgement {
    Fine,
    /// It belongs to the user, but others could change it.
    Open,
    /// Another account has put it there.
    Foreign,
}

/// The administrator can change everything anyway, so what belongs to root is
/// not foreign. Links of the user are the choice of the user.
pub fn judge(found: Found, user: u16) -> Judgement {
    if found.owner != user && found.owner != 0 {
        Judgement::Foreign
    } else if found.folder && found.owner == user && found.mode & OTHERS_CHANGE != 0 {
        Judgement::Open
    } else {
        Judgement::Fine
    }
}

/// Whether others can replace what lies in a folder with these rights.
pub fn replaceable(mode: u16) -> bool {
    mode & OTHERS_CHANGE != 0 && mode & STICKY != STICKY
}

/// The same rights, but nobody can replace what belongs to others.
pub fn stick(mode: u16) -> u16 {
    if mode & 0x8000 != 0 {
        return mode | STICKY;
    }
    // Who may read a folder may enter it. Unix has no own right to delete.
    let enter = (0..3).filter(|i| mode >> (4 * i) & 1 != 0).fold(0, |bits, i| bits | 1 << (12 + i));
    STICKY | mode & 0xBBB | enter
}
