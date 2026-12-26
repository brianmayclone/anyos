// SPDX-License-Identifier: MIT
// Where the elements are that `:has()` looks for.
//
// Without this, each element that a rule with `:has()` could apply to would
// search everything inside it, for `body` that is the whole page.

/// Where to find what the last of the steps needs, if it can be at any depth
/// inside the element.
fn inside_key(steps: &[(crate::css::Combinator, SimpleSelector)]) -> Option<u64> {
    use crate::css::Combinator::{Child, Descendant};
    let (_, last) = steps.last()?;
    let elsewhere = |class: &PseudoClass| matches!(class, PseudoClass::Part(_) | PseudoClass::Slotted(_)
        | PseudoClass::Host | PseudoClass::HostMatches(_));
    if !steps.iter().any(|(axis, _)| *axis == Descendant)
        || !steps.iter().all(|(axis, _)| matches!(axis, Child | Descendant))
        || last.pseudo_classes.iter().any(elsewhere)
    {
        return None;
    }
    required_key(last)
}

/// The elements that have the keys rules ask for. From one pass to the next
/// only the entries of changed nodes are different.
#[derive(Clone, Default)]
struct Holders {
    /// In order, without repetition.
    asked: Vec<u64>,
    /// For each of them the elements that have it.
    lists: Vec<Vec<NodeId>>,
}

impl Holders {
    fn new(dom: &Dom, asked: &[u64]) -> Self {
        let asked = Self::in_order(asked);
        let mut holders = Self { lists: vec![Vec::new(); asked.len()], asked };
        holders.add(dom, 0..dom.nodes.len());
        holders
    }

    fn in_order(asked: &[u64]) -> Vec<u64> {
        let mut asked = asked.to_vec();
        asked.sort_unstable();
        asked.dedup();
        asked
    }

    fn add(&mut self, dom: &Dom, nodes: impl Iterator<Item = NodeId>) {
        let mut keys = Vec::new();
        for id in nodes {
            let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type else { continue };
            element_keys(*tag, attrs, &mut keys);
            for key in &keys {
                if let Ok(at) = self.asked.binary_search(key) {
                    self.lists[at].push(id);
                }
            }
        }
    }

    /// Follow the changes since the last call. `modified` is in order.
    fn update(&mut self, dom: &Dom, modified: &[NodeId]) {
        for list in &mut self.lists {
            list.retain(|id| modified.binary_search(id).is_err());
        }
        self.add(dom, modified.iter().copied());
    }
}

const HAS_KEY: u8 = 1;
/// Something inside the node has it.
const HOLDS_KEY: u8 = 2;

/// Answers for one state of the document.
struct Inside {
    holders: alloc::sync::Arc<Holders>,
    /// For each key, once someone needs it, `HAS_KEY` and `HOLDS_KEY` of all
    /// nodes. Shadow trees are not inside of their host.
    marks: core::cell::RefCell<Vec<Option<alloc::rc::Rc<Vec<u8>>>>>,
}

impl Inside {
    fn new(holders: alloc::sync::Arc<Holders>) -> Self {
        let marks = core::cell::RefCell::new(vec![None; holders.asked.len()]);
        Self { holders, marks }
    }

    /// None if nobody has asked for the key.
    fn marks(&self, dom: &Dom, key: u64) -> Option<alloc::rc::Rc<Vec<u8>>> {
        let at = self.holders.asked.binary_search(&key).ok()?;
        let mut known = self.marks.borrow_mut();
        let marks = known[at].get_or_insert_with(|| {
            let mut marks = vec![0u8; dom.nodes.len()];
            for &id in &self.holders.lists[at] {
                marks[id] |= HAS_KEY;
                let mut inner = id;
                while let Some(id) = dom.nodes[inner].parent.filter(|_| !dom.is_shadow_root(inner)) {
                    if marks[id] & HOLDS_KEY != 0 {
                        break;
                    }
                    marks[id] |= HOLDS_KEY;
                    inner = id;
                }
            }
            alloc::rc::Rc::new(marks)
        });
        Some(alloc::rc::Rc::clone(marks))
    }
}

/// Whether an element inside `node` that these marks tell of meets a condition.
fn any_inside(dom: &Dom, node: NodeId, marks: &[u8], mut meets: impl FnMut(NodeId) -> bool) -> bool {
    let mut open = vec![node];
    while let Some(node) = open.pop() {
        for &child in &dom.nodes[node].children {
            if marks[child] == 0 || dom.nodes[child].parent != Some(node) || !dom.counts_as_child(child) {
                continue;
            }
            if marks[child] & HAS_KEY != 0 && meets(child) {
                return true;
            }
            if marks[child] & HOLDS_KEY != 0 {
                open.push(child);
            }
        }
    }
    false
}

/// Whether a list of words separated by spaces, such as `class`, has a word.
fn has_word(text: &str, word: &str) -> bool {
    let (text, word) = (text.as_bytes(), word.as_bytes());
    let Some((&first, _)) = word.split_first() else { return false };
    let ends = |at: usize| text.get(at).is_none_or(u8::is_ascii_whitespace);
    let last = text.len().checked_sub(word.len());
    last.is_some_and(|last| {
        (0..=last).any(|at| {
            text[at] == first && (at == 0 || ends(at - 1)) && ends(at + word.len()) && text[at..].starts_with(word)
        })
    }) && !word.iter().any(u8::is_ascii_whitespace)
}

#[cfg(test)]
#[test]
fn words_of_a_list() {
    for (text, word, found) in [
        ("a bb  ccc", "a", true), ("a bb  ccc", "bb", true), ("a bb\tccc", "ccc", true), ("a bb ccc", "cc", false),
        ("abb bb", "bb", true), ("abb", "bb", false), ("", "a", false), ("a", "", false), ("a b", "a b", false),
    ] {
        assert_eq!(has_word(text, word), found, "{text:?} {word:?}");
    }
}
