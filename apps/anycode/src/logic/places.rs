//! The places in the texts where the user has been, for Back and Forward.
use alloc::string::String;
use alloc::vec::Vec;

/// Moves within so many lines are no jump.
const NEAR: u32 = 10;
const MOST: usize = 60;

#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub column: u32,
}

#[derive(Default)]
pub struct Places {
    list: Vec<Place>,
    /// The place in `list` where the user is.
    at: usize,
}

impl Places {
    pub const fn new() -> Self {
        Self { list: Vec::new(), at: 0 }
    }

    /// The caret stands here now. After a jump this is a new place, and those
    /// that Forward would have led to are gone.
    pub fn seen(&mut self, path: &str, line: u32, column: u32) {
        if let Some(here) = self.list.get_mut(self.at) {
            if here.path == path && here.line.abs_diff(line) < NEAR {
                (here.line, here.column) = (line, column);
                return;
            }
            self.list.truncate(self.at + 1);
        }
        self.list.push(Place { path: path.into(), line, column });
        if self.list.len() > MOST {
            self.list.remove(0);
        }
        self.at = self.list.len() - 1;
    }

    pub fn can_go(&self, back: bool) -> bool {
        if back { self.at > 0 } else { self.at + 1 < self.list.len() }
    }

    pub fn go(&mut self, back: bool) -> Option<Place> {
        if !self.can_go(back) {
            return None;
        }
        self.at = if back { self.at - 1 } else { self.at + 1 };
        self.list.get(self.at).cloned()
    }

    /// Leaves out the files that are gone.
    pub fn retain(&mut self, exists: impl Fn(&str) -> bool) {
        let before = self.list.iter().take(self.at).filter(|p| exists(&p.path)).count();
        self.list.retain(|p| exists(&p.path));
        self.at = before.min(self.list.len().saturating_sub(1));
    }

    /// A file has another path now.
    pub fn renamed(&mut self, path: impl Fn(&str) -> Option<String>) {
        for place in &mut self.list {
            if let Some(new) = path(&place.path) {
                place.path = new;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(place: Option<Place>) -> Option<(String, u32)> {
        place.map(|p| (p.path, p.line))
    }

    #[test]
    fn back_and_forward() {
        let mut p = Places::new();
        assert!(!p.can_go(true) && !p.can_go(false));
        p.seen("a", 1, 0);
        p.seen("a", 5, 2);
        p.seen("b", 100, 0);
        p.seen("b", 300, 0);
        assert_eq!(line(p.go(true)), Some(("b".into(), 100)));
        // The caret arrives there, which is no new jump.
        p.seen("b", 100, 0);
        assert_eq!(line(p.go(true)), Some(("a".into(), 5)));
        assert_eq!(p.go(true), None);
        assert_eq!(line(p.go(false)), Some(("b".into(), 100)));
        assert!(p.can_go(false));
        p.seen("c", 0, 0);
        assert!(!p.can_go(false));
        assert_eq!(line(p.go(true)), Some(("b".into(), 100)));
    }

    #[test]
    fn old_and_deleted_places_go() {
        let mut p = Places::new();
        for i in 0..100 {
            p.seen(if i % 2 == 0 { "a" } else { "b" }, i * 20, 0);
        }
        assert_eq!(p.list.len(), MOST);
        p.retain(|path| path == "b");
        assert_eq!(p.list.len(), MOST / 2);
        assert_eq!((p.at, p.list[p.at].line), (29, 99 * 20));
        p.renamed(|path| (path == "b").then(|| "c".into()));
        assert_eq!(line(p.go(true)), Some(("c".into(), 97 * 20)));
        p.retain(|_| false);
        assert_eq!(p.go(true), None);
        p.seen("d", 1, 0);
        assert!(!p.can_go(true));
    }
}
