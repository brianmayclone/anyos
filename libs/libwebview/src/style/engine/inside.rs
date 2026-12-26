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

struct Inside {
    /// Number of each node in tree order and the first number after its
    /// contents. Shadow trees are not inside of their host.
    spans: Vec<(u32, u32)>,
    /// Keys with the elements that have them, in order.
    found: Vec<(u64, u32, NodeId)>,
}

impl Inside {
    fn new(dom: &Dom, asked: &[u64]) -> Self {
        let mut asked = asked.to_vec();
        asked.sort_unstable();
        asked.dedup();
        let mut inside = Inside { spans: vec![(u32::MAX, 0); dom.nodes.len()], found: Vec::new() };
        let mut next = 0;
        let mut keys = Vec::new();
        // Nodes to enter, or to leave.
        let mut open = Vec::new();
        for root in 0..dom.nodes.len() {
            if dom.nodes[root].parent.is_some() && !dom.is_shadow_root(root) {
                continue;
            }
            open.push((root, false));
            while let Some((id, done)) = open.pop() {
                if done {
                    inside.spans[id].1 = next;
                    continue;
                }
                inside.spans[id].0 = next;
                if let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type {
                    element_keys(*tag, attrs, &mut keys);
                    let wanted = keys.iter().filter(|key| asked.binary_search(key).is_ok());
                    inside.found.extend(wanted.map(|&key| (key, next, id)));
                }
                next += 1;
                open.push((id, true));
                let children = dom.nodes[id].children.iter();
                open.extend(children.filter(|&&child| dom.counts_as_child(child)).map(|&child| (child, false)));
            }
        }
        inside.found.sort_unstable();
        inside
    }

    /// The elements inside `node` that have the key. None if it is unknown.
    fn find(&self, node: NodeId, key: u64) -> Option<&[(u64, u32, NodeId)]> {
        let &(start, end) = self.spans.get(node).filter(|span| span.0 != u32::MAX)?;
        let from = self.found.partition_point(|&(other, at, _)| (other, at) <= (key, start));
        let count = self.found[from..].partition_point(|&(other, at, _)| (other, at) < (key, end));
        Some(&self.found[from..from + count])
    }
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
