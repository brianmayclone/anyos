//! Who may use the folders that MXE keeps for a user. Nothing here changes
//! files: the caller says what it found and gets what to do.

/// Reading, changing, deleting and creating for the owner, nothing for others.
pub const MINE: u16 = 0xF00;
/// The right of the group or of all others to change something.
const OTHERS_CHANGE: u16 = 0x0EE;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(owner: u16, mode: u16) -> Found {
        Found { folder: true, owner, mode }
    }

    #[test]
    fn open_folders_of_the_user_are_closed() {
        // What the kernel gives a new folder, and 0775 and 0777 of a Mac program.
        for mode in [0xFFF, 0xF33, 0xF0F, 0xF02, 0xFBB] {
            assert_eq!(judge(folder(0, mode), 0), Judgement::Open, "{mode:x}");
            assert_eq!(judge(folder(1000, mode), 1000), Judgement::Open, "{mode:x}");
        }
        for mode in [MINE, 0xF11, 0xF01] {
            assert_eq!(judge(folder(1000, mode), 1000), Judgement::Fine, "{mode:x}");
        }
    }

    #[test]
    fn nothing_of_another_account_is_taken_over() {
        for mode in [0xFFF, MINE] {
            assert_eq!(judge(folder(1001, mode), 1000), Judgement::Foreign);
            assert_eq!(judge(folder(1000, mode), 0), Judgement::Foreign);
            assert_eq!(judge(Found { folder: false, owner: 1000, mode }, 0), Judgement::Foreign);
        }
        assert_eq!(judge(folder(0, 0xFFF), 1000), Judgement::Fine);
        assert_eq!(judge(Found { folder: false, owner: 0, mode: 0xFFF }, 0), Judgement::Fine);
    }
}
