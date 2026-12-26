//! Bringing commits of another branch here, and taking commits back: the
//! commands, and what the answers of Git mean.
use alloc::format;
use alloc::string::String;

/// What has begun and waits for the user, mostly because of conflicts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Merge,
    Apply,
    Revert,
}

impl Join {
    pub const ALL: [Join; 3] = [Join::Merge, Join::Apply, Join::Revert];

    /// The file in the folder of Git that says so.
    pub fn file(self) -> &'static str {
        match self {
            Join::Merge => "MERGE_HEAD",
            Join::Apply => "CHERRY_PICK_HEAD",
            Join::Revert => "REVERT_HEAD",
        }
    }

    /// Shown while it waits.
    pub fn text(self) -> &'static str {
        match self {
            Join::Merge => "Merge not finished",
            Join::Apply => "Applying not finished",
            Join::Revert => "Reverting not finished",
        }
    }

    /// `what` is a branch or a commit. A commit that joins two branches is
    /// seen from the first one.
    pub fn command(self, what: &str, joins: bool) -> String {
        let side = if joins { "-m 1 " } else { "" };
        match self {
            Join::Merge => format!("merge --no-edit {what}"),
            Join::Apply => format!("cherry-pick {side}{what}"),
            Join::Revert => format!("revert --no-edit {side}{what}"),
        }
    }

    /// Brings back how it was before.
    pub fn abort(self) -> &'static str {
        match self {
            Join::Merge => "merge --abort",
            Join::Apply => "cherry-pick --abort",
            Join::Revert => "revert --abort",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Everything is here already.
    Nothing,
    Conflicts,
    /// Files with changes that no commit has are in the way.
    InTheWay,
    Failed,
}

pub fn outcome(output: &str, failed: bool) -> Outcome {
    let says = |text: &str| output.contains(text);
    if !failed {
        return if says("Already up to date") { Outcome::Nothing } else { Outcome::Done };
    }
    if says("CONFLICT") {
        Outcome::Conflicts
    } else if says("would be overwritten") {
        Outcome::InTheWay
    } else if says("is now empty") || says("nothing to commit") || says("nothing added to commit") {
        Outcome::Nothing
    } else {
        Outcome::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(Join::Merge.command("origin/x", false), "merge --no-edit origin/x");
        assert_eq!(Join::Apply.command("1234567", true), "cherry-pick -m 1 1234567");
        assert_eq!(Join::Revert.command("1234567", false), "revert --no-edit 1234567");
    }

    #[test]
    fn answers() {
        assert_eq!(outcome("Already up to date.\n", false), Outcome::Nothing);
        assert_eq!(outcome("[main 1] x\n", false), Outcome::Done);
        assert_eq!(outcome("CONFLICT (content): Merge conflict in a\n", true), Outcome::Conflicts);
        assert_eq!(outcome("error: Your local changes to the following files would be overwritten by merge:\n", true), Outcome::InTheWay);
        assert_eq!(outcome("The previous cherry-pick is now empty, possibly\n", true), Outcome::Nothing);
        assert_eq!(outcome("fatal: x\n", true), Outcome::Failed);
    }
}
