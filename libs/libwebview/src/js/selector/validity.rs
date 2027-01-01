//! Form validation with the pending changes of the current script.
use super::{tree_order, Tree};
use alloc::vec::Vec;

impl Tree<'_> {
    // A selector can run before a script's option changes reach the arena.
    pub(super) fn select_valid(&self, id: i64) -> bool {
        if !self.has(id, "required") || self.disabled(id) {
            return true;
        }
        let mut options = Vec::new();
        let mut collect = |child| {
            if self.is_tag(child, "option") {
                options.push(child);
            }
            true
        };
        self.children(id, |child| {
            if self.is_tag(child, "optgroup") {
                self.children(child, &mut collect);
            } else {
                collect(child);
            }
            true
        });
        !crate::dom::select_missing(
            id,
            |node, key| self.attr(node, key),
            &options,
            |n| self.parent(n),
            |option| {
                if let Some(&at) = self.query.pending.cleared.get(&option) {
                    if let Some(crate::js::DomMutation::SetTextContent { text, .. }) =
                        self.bridge.and_then(|bridge| bridge.mutations.get(at))
                    {
                        return text.clone();
                    }
                }
                match self.real(option) {
                    Some(real) => self.dom.text_content(real),
                    None => self
                        .node(option)
                        .map(|node| node.text_content.clone())
                        .unwrap_or_default(),
                }
            },
        )
    }

    pub(super) fn form_valid(&self, id: i64) -> bool {
        let valid = |child| {
            if self.is_tag(child, "select") && !self.has(child, "multiple") {
                self.select_valid(child)
            } else {
                !self.one_of(child, &["input", "textarea", "select"])
                    || self.real(child).is_none_or(|real| {
                        crate::dom::validate_with_attrs(self.dom, real, |key| self.attr(child, key)).is_valid()
                    })
            }
        };
        if !self.live {
            return self.real(id).is_some_and(|real| {
                tree_order(self.dom, real, false).all(|child| valid(child as i64))
            });
        }
        let mut pending = alloc::vec![id];
        // A pending move may temporarily introduce a cycle.
        let mut budget =
            self.dom.nodes.len() + self.bridge.map_or(0, |bridge| bridge.virtual_nodes.len());
        while let Some(node) = pending.pop() {
            if budget == 0 || !valid(node) {
                return false;
            }
            budget -= 1;
            if !self.is_tag(node, "template") {
                self.children(node, |child| {
                    pending.push(child);
                    true
                });
            }
        }
        true
    }
}
