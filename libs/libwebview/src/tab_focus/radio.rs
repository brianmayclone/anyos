//! Tab prefers a selected radio, then the last focused member. Arrows follow tree order.
use super::*;
use alloc::collections::BTreeMap;

fn group(dom: &Dom, node: usize) -> Option<(Option<usize>, &str)> {
    if !WebView::is_radio(dom, node) {
        return None;
    }
    let name = dom.attr(node, "name").filter(|s| !s.is_empty())?;
    Some((WebView::find_form_for_node_in_dom(dom, node), name))
}

/// Keep the last focused option per group in this document, even when
/// focus moves through a different control between two radio buttons.
#[derive(Default)]
pub(crate) struct RadioFocus {
    members: core::cell::RefCell<BTreeMap<usize, (Option<usize>, alloc::string::String)>>,
}

impl RadioFocus {
    pub(crate) fn remember(&self, dom: &Dom, node: usize) {
        if node >= dom.nodes.len() {
            return;
        }
        let Some((form, name)) = group(dom, node) else {
            return;
        };
        let mut members = self.members.borrow_mut();
        members.retain(|_, (owner, key)| *owner != form || key != name);
        members.insert(node, (form, name.into()));
    }
}

pub(super) fn next_stop(dom: &Dom, order: &[(i32, usize)], from: usize) -> Option<usize> {
    let current = group(dom, from);
    let remembered = dom.radio_focus.members.borrow();
    let mut stops = BTreeMap::new();
    for &(_, node) in order {
        let Some(key) = group(dom, node) else {
            continue;
        };
        if dom.attr(node, "checked").is_some() {
            stops.insert(key, node);
        } else if remembered
            .get(&node)
            .is_some_and(|(form, name)| (*form, name.as_str()) == key)
        {
            stops.entry(key).or_insert(node);
        }
    }
    // A group with neither an eligible selection nor a remembered member
    // starts at the nearest option in the requested direction.
    let start = order
        .iter()
        .position(|&(_, id)| id == from)
        .map_or(0, |p| p + 1);
    order[start..].iter().map(|&(_, id)| id).find(|&id| {
        group(dom, id).is_none_or(|key| {
            Some(key) != current && stops.get(&key).is_none_or(|&stop| stop == id)
        })
    })
}

impl WebView {
    pub(crate) fn is_radio(dom: &Dom, node: usize) -> bool {
        dom.tag(node) == Some(Tag::Input)
            && dom
                .attr(node, "type")
                .is_some_and(|ty| ty.eq_ignore_ascii_case("radio"))
    }

    pub(super) fn radio_arrow(&mut self, from: usize, reverse: bool) {
        if !self.focused_key_target(from) {
            return;
        }
        self.complete_deferred_layout();
        let Some(dom) = self.dom_val.as_ref() else {
            return;
        };
        let Some(key) = group(dom, from) else { return };
        let mut members = self.focus_candidates(dom);
        members.retain(|&(_, node)| group(dom, node) == Some(key));
        let Some(pos) = members.iter().position(|&(_, id)| id == from) else {
            return;
        };
        if members.len() < 2 {
            return;
        }
        let offset = if reverse { members.len() - 1 } else { 1 };
        let next = members[(pos + offset) % members.len()].1;
        self.dispatch_dom_event_and_apply(next, "focus", &EventData::MoveFocus { to: true });
        // Focus listeners can redirect focus, disable or regroup the target.
        if self.focused_key_target(next)
            && self.dom_val.as_ref().is_some_and(|dom| {
                group(dom, from).is_some_and(|g| group(dom, next) == Some(g))
                    && self.enabled_target(dom, next)
                    && dom.attr(next, "checked").is_none()
            })
        {
            self.activate_key_target(next);
        }
    }
}
