//! Whether the Linux environment is installed. lxed writes the answer to the
//! registry, everybody else only asks `readiness`.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Installation {
    Missing,
    /// It is being set up, repaired or deleted.
    Changing,
    /// A setup was interrupted or failed.
    Incomplete,
    Ready,
}

impl Installation {
    pub fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Changing => "changing",
            Self::Incomplete => "incomplete",
            Self::Ready => "ready",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Missing, Self::Changing, Self::Incomplete, Self::Ready]
            .into_iter()
            .find(|state| state.name() == name)
    }
}

/// What the files on the disk say.
#[derive(Clone, Copy, Default)]
pub struct Findings {
    pub shell: bool,
    /// Parts of Debian, with or without the shell.
    pub parts: bool,
    /// All packages of the setup are there.
    pub packages: bool,
    /// The last setup reported success.
    pub finished: bool,
}

/// The state while nothing changes the environment. `before` is the state
/// ahead of the last change. A ready environment stays ready if the user
/// removes a package of the setup or a repeated setup fails.
pub fn settle(before: Option<Installation>, found: Findings) -> Installation {
    let ready = match before {
        Some(Installation::Ready) => true,
        // An environment that came with the system or from an older one.
        None => found.packages || found.finished,
        _ => found.packages,
    };
    match (found.shell, ready) {
        (true, true) => Installation::Ready,
        (true, false) => Installation::Incomplete,
        (false, _) if found.parts => Installation::Incomplete,
        (false, _) => Installation::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::{Installation::*, *};

    const FULL: Findings = Findings { shell: true, parts: true, packages: true, finished: true };

    #[test]
    fn names_are_read_back() {
        for state in [Missing, Changing, Incomplete, Ready] {
            assert_eq!(Installation::from_name(state.name()), Some(state));
        }
        assert_eq!(Installation::from_name("yes"), None);
    }

    #[test]
    fn a_complete_setup_is_ready() {
        for before in [None, Some(Missing), Some(Changing), Some(Incomplete), Some(Ready)] {
            assert_eq!(settle(before, FULL), Ready);
        }
    }

    #[test]
    fn an_interrupted_setup_is_incomplete() {
        let half = Findings { packages: false, finished: false, ..FULL };
        for before in [None, Some(Missing), Some(Changing), Some(Incomplete)] {
            assert_eq!(settle(before, half), Incomplete);
            assert_eq!(settle(before, Findings { shell: false, ..half }), Incomplete);
        }
        // The report of an earlier setup does not count after an interruption.
        assert_eq!(settle(Some(Changing), Findings { finished: true, ..half }), Incomplete);
    }

    #[test]
    fn a_removed_package_does_not_matter() {
        assert_eq!(settle(Some(Ready), Findings { packages: false, ..FULL }), Ready);
        assert_eq!(settle(None, Findings { packages: false, ..FULL }), Ready);
    }

    #[test]
    fn nothing_there_is_missing() {
        for before in [None, Some(Missing), Some(Changing), Some(Ready)] {
            assert_eq!(settle(before, Findings::default()), Missing);
        }
    }
}
