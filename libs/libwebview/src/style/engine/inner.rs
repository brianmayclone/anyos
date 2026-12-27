// SPDX-License-Identifier: MIT
// Selectors whose `:has()` belongs to the styled element itself.
//
// Such an element can only answer differently if something inside it changed,
// or something beside it for `:has(+ a)`. After a change these selectors are
// therefore only evaluated around the changed nodes. `body:has(a) b` is none
// of them: there the answer of one element concerns others.

/// Whether only what `around` marks can alter the answer of this `:has()`.
fn stays_around(chain: &[(crate::css::Combinator, SimpleSelector)]) -> bool {
    use crate::css::Combinator::{Child, Descendant};
    // Siblings of what is inside are inside as well.
    let inside = matches!(chain.first(), Some((Child | Descendant, _)));
    chain.iter().all(|(_, step)| stands_alone(step, inside))
}

/// Whether an element decides about this step of a `:has()` by itself or by
/// its place, with `inside` also by its siblings.
fn stands_alone(step: &SimpleSelector, inside: bool) -> bool {
    fn all_of(selector: &Selector, inside: bool) -> bool {
        match selector {
            Selector::Simple(part) => stands_alone(part, inside),
            Selector::AdjacentSibling(left, part) | Selector::GeneralSibling(left, part) => {
                inside && stands_alone(part, inside) && all_of(left, inside)
            }
            _ => false,
        }
    }
    step.pseudo_classes.iter().all(|class| match class {
        PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
            list.iter().all(|inner| all_of(inner, inside))
        }
        PseudoClass::FirstChild | PseudoClass::LastChild | PseudoClass::Nth(_) | PseudoClass::OnlyChild
        | PseudoClass::FirstOfType | PseudoClass::LastOfType | PseudoClass::OnlyOfType | PseudoClass::Empty
        | PseudoClass::Link | PseudoClass::Visited | PseudoClass::PopoverOpen => true,
        // A pass with other states starts over.
        PseudoClass::Hover | PseudoClass::Active | PseudoClass::Focus | PseudoClass::FocusVisible
        | PseudoClass::FocusWithin => true,
        // The list of an option and a fieldset decide as well, see `around`.
        PseudoClass::Checked | PseudoClass::Disabled | PseudoClass::Enabled => true,
        _ => false,
    })
}

/// Whether `inner_index` takes this selector. It must be distant.
fn looks_inside(selector: &Selector) -> bool {
    fn compound(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().all(|class| match class {
            PseudoClass::Has(list) => list.iter().all(|chain| stays_around(chain)),
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => list.iter()
                .all(|inner| !is_distant(inner) || matches!(inner, Selector::Simple(part) if compound(part))),
            PseudoClass::Host | PseudoClass::HostMatches(_) | PseudoClass::Slotted(_) | PseudoClass::Part(_) => false,
            other => !is_form_state(other),
        })
    }
    match selector {
        Selector::Universal => false,
        Selector::Simple(part) => compound(part),
        Selector::Descendant(left, part) | Selector::Child(left, part)
        | Selector::AdjacentSibling(left, part) | Selector::GeneralSibling(left, part) => {
            !is_distant(left) && compound(part)
        }
    }
}

/// Whether some `:has()` of the styled element starts beside it.
fn looks_beside(selector: &Selector) -> bool {
    use crate::css::Combinator::{AdjacentSibling, GeneralSibling};
    fn compound(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().any(|class| match class {
            PseudoClass::Has(list) => list.iter()
                .any(|chain| matches!(chain.first(), Some((AdjacentSibling | GeneralSibling, _)))),
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => list.iter().any(looks_beside),
            _ => false,
        })
    }
    leaf_simple(selector).is_some_and(compound)
}

/// The changed nodes and all around them. With `beside` also the siblings
/// that a `+` or `~` leads from: all inside a changed node, whose list may be
/// another, and those before the others.
///
/// Lists decide about the state of all they contain. So do disabled fieldsets
/// and the place of an element, `moved` tells about both. Another first
/// legend, which stays enabled, is a change of the fieldset.
fn around(dom: &Dom, changed: &[NodeId], beside: bool, moved: impl Fn(NodeId) -> bool) -> Vec<bool> {
    let mut found = vec![false; dom.nodes.len()];
    let mut path = Vec::new();
    let mut whole = Vec::new();
    for &id in changed {
        let mut at = Some(id);
        while let Some(id) = at.filter(|&id| id < found.len() && !found[id]) {
            found[id] = true;
            path.push(id);
            if dom.tag(id) == Some(Tag::Select) {
                whole.push(id);
            }
            at = dom.nodes[id].parent;
        }
    }
    whole.extend(changed.iter().copied().filter(|&id| {
        id < found.len() && (dom.tag(id) == Some(Tag::Fieldset) || !dom.nodes[id].children.is_empty() && moved(id))
    }));
    let mut seen = vec![false; if whole.is_empty() { 0 } else { found.len() }];
    while let Some(id) = whole.pop() {
        if id < seen.len() && !core::mem::replace(&mut seen[id], true) {
            found[id] = true;
            whole.extend_from_slice(&dom.nodes[id].children);
        }
    }
    if beside {
        for &id in changed.iter().filter(|&&id| id < dom.nodes.len()) {
            for &child in &dom.nodes[id].children {
                if let Some(found) = found.get_mut(child) {
                    *found = true;
                }
            }
        }
        for id in path {
            let Some(parent) = dom.nodes[id].parent else { continue };
            for &child in dom.nodes[parent].children.iter().take_while(|&&child| child != id) {
                if let Some(found) = found.get_mut(child) {
                    *found = true;
                }
            }
        }
    }
    found
}

/// Whether two indexes consist of the same selectors for the same trees.
/// Shared rules keep their address while either sheet list lives.
fn same_selectors(
    old: (&PreparedStylesheets, &RuleIndex, &[RuleScope]),
    new: (&PreparedStylesheets, &RuleIndex, &[RuleScope]),
) -> bool {
    let describe = |(sheets, index, scopes): (&PreparedStylesheets, &RuleIndex, &[RuleScope]), at: usize| {
        let item = index.selectors[at];
        (alloc::sync::Arc::as_ptr(&sheets.rules[item.rule].0.selectors) as *const Selector as usize,
            item.branch, scopes.get(item.rule).copied())
    };
    old.1.selectors.len() == new.1.selectors.len()
        && (0..old.1.selectors.len()).all(|at| describe(old, at) == describe(new, at))
}
