// SPDX-License-Identifier: MIT
// Selectors whose `:has()` belongs to the styled element itself.
//
// Such an element can only answer differently if something inside it changed,
// or something beside it for `:has(+ a)`. After a change these selectors are
// therefore only evaluated around the changed nodes. `body:has(a) b` is none
// of them: there the answer of one element concerns others.

/// Whether an element decides about this step of a `:has()` by itself or by
/// its place. States that follow from other elements do not count.
fn stands_alone(step: &SimpleSelector) -> bool {
    step.pseudo_classes.iter().all(|class| match class {
        PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
            list.iter().all(|inner| matches!(inner, Selector::Simple(part) if stands_alone(part)))
        }
        PseudoClass::FirstChild | PseudoClass::LastChild | PseudoClass::Nth(_) | PseudoClass::OnlyChild
        | PseudoClass::FirstOfType | PseudoClass::LastOfType | PseudoClass::OnlyOfType | PseudoClass::Empty
        | PseudoClass::Link | PseudoClass::Visited | PseudoClass::PopoverOpen => true,
        // A pass with other states starts over.
        PseudoClass::Hover | PseudoClass::Active | PseudoClass::Focus | PseudoClass::FocusVisible
        | PseudoClass::FocusWithin => true,
        // The choice of an option depends on the whole list.
        PseudoClass::Checked => step.tag == Some(Tag::Input),
        _ => false,
    })
}

/// Whether `inner_index` takes this selector. It must be distant.
fn looks_inside(selector: &Selector) -> bool {
    fn compound(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().all(|class| match class {
            PseudoClass::Has(list) => list.iter().flatten().all(|(_, step)| stands_alone(step)),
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
fn around(dom: &Dom, changed: &[NodeId], beside: bool) -> Vec<bool> {
    let mut found = vec![false; dom.nodes.len()];
    let mut path = Vec::new();
    for &id in changed {
        let mut at = Some(id);
        while let Some(id) = at.filter(|&id| id < found.len() && !found[id]) {
            found[id] = true;
            path.push(id);
            at = dom.nodes[id].parent;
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
