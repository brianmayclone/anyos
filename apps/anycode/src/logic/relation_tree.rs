//! The tree of callers or types. It grows step by step, because every step is
//! a question to the language server.
use alloc::vec::Vec;

use super::lsp::relatives::Relative;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Unknown,
    Asked,
    Known,
}

pub struct Node {
    pub relative: Relative,
    pub parent: Option<usize>,
    pub state: State,
    pub open: bool,
    /// The same entry stands further up already.
    pub again: bool,
}

#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    pub fn new(roots: Vec<Relative>) -> Self {
        let mut tree = Self::default();
        tree.add(None, roots);
        tree.nodes.iter_mut().filter(|n| n.parent.is_none()).for_each(|n| n.open = true);
        tree
    }

    /// What the server said about the next step from `parent`.
    pub fn add(&mut self, parent: Option<usize>, list: Vec<Relative>) {
        if let Some(node) = parent.and_then(|p| self.nodes.get_mut(p)) {
            node.state = State::Known;
        }
        for mut relative in list {
            let family = relative.family.take();
            let again = self.above(parent, &relative);
            let state = if again { State::Known } else { State::Unknown };
            self.nodes.push(Node { relative, parent, state, open: false, again });
            if let Some(family) = family.filter(|_| !again) {
                self.add(Some(self.nodes.len() - 1), family);
            }
        }
    }

    fn above(&self, mut parent: Option<usize>, relative: &Relative) -> bool {
        while let Some(node) = parent.map(|p| &self.nodes[p]) {
            let other = &node.relative;
            if (&other.name, &other.path, other.at) == (&relative.name, &relative.path, relative.at) {
                return true;
            }
            parent = node.parent;
        }
        false
    }

    /// The next open entry whose followers are not known yet.
    pub fn next_question(&mut self) -> Option<usize> {
        let index = self.nodes.iter().position(|n| n.open && n.state == State::Unknown)?;
        self.nodes[index].state = State::Asked;
        Some(index)
    }

    /// The entries from top to bottom.
    pub fn rows(&self) -> Vec<usize> {
        let mut rows = Vec::with_capacity(self.nodes.len());
        let mut waiting: Vec<usize> = self.below(None).collect();
        waiting.reverse();
        while let Some(index) = waiting.pop() {
            rows.push(index);
            let from = waiting.len();
            waiting.extend(self.below(Some(index)));
            waiting[from..].reverse();
        }
        rows
    }

    pub fn below(&self, parent: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        (0..self.nodes.len()).filter(move |i| self.nodes[*i].parent == parent)
    }
}

#[cfg(test)]
mod tests {
    use super::super::lsp::{relatives::Direction, Client};
    use anyos_std::json::Value;
    use super::*;
    use alloc::format;

    fn relatives(names: &[&str]) -> Vec<Relative> {
        let list: Vec<_> = names
            .iter()
            .map(|n| format!(r#"{{"name":"{n}","uri":"file:///a.c","selectionRange":{{"start":{{"line":1,"character":0}}}}}}"#))
            .collect();
        let client = Client::new("/m", "/m", |_| "c", Value::Null);
        client.relatives(Direction::Callers, &Value::parse(&format!("[{}]", list.join(","))).unwrap())
    }

    fn names(tree: &Tree) -> Vec<&str> {
        tree.rows().into_iter().map(|i| tree.nodes[i].relative.name.as_str()).collect()
    }

    #[test]
    fn it_grows_below_the_right_entry() {
        let mut tree = Tree::new(relatives(&["f"]));
        assert_eq!(tree.next_question(), Some(0));
        assert_eq!(tree.next_question(), None);
        tree.add(Some(0), relatives(&["a", "b"]));
        assert_eq!(tree.next_question(), None);
        tree.nodes[1].open = true;
        assert_eq!(tree.next_question(), Some(1));
        tree.add(Some(1), relatives(&["c"]));
        assert_eq!(names(&tree), ["f", "a", "c", "b"]);
    }

    #[test]
    fn a_function_that_calls_itself_ends_there() {
        let mut tree = Tree::new(relatives(&["f"]));
        tree.add(Some(0), relatives(&["f", "g"]));
        assert!(tree.nodes[1].again && !tree.nodes[2].again);
        tree.nodes[1].open = true;
        tree.nodes[0].open = false;
        assert_eq!(tree.next_question(), None);
    }

    #[test]
    fn a_whole_family_needs_no_questions() {
        let mut top = relatives(&["C"]);
        let mut b = relatives(&["B"]);
        b[0].family = Some(relatives(&["A"]));
        b[0].family.as_mut().unwrap()[0].family = Some(Vec::new());
        top[0].family = Some(b);
        let mut tree = Tree::new(top);
        assert_eq!(names(&tree), ["C", "B", "A"]);
        tree.nodes.iter_mut().for_each(|n| n.open = true);
        assert_eq!(tree.next_question(), None);
    }
}
