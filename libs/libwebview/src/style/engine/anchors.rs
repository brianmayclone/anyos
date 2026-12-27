// SPDX-License-Identifier: MIT
// Selectors whose `:has()` belongs to another element: `a:has(b) c`.
//
// The answers for all `c` follow from that of `a`, the anchor. An anchor can
// only answer differently if something inside or beside it changed. The answers
// of the anchors are therefore kept, and the complete selectors are evaluated
// again as soon as one of them is another. Names are not looked at here: a
// new class of `a` concerns `c` as in any other selector.

/// Add the anchors of a distant selector. False if it asks for more.
fn anchors_of(selector: &Selector, found: &mut Vec<Selector>) -> bool {
    fn compound(part: &SimpleSelector, around: Option<&SimpleSelector>, found: &mut Vec<Selector>) -> bool {
        // `.a:where(:has(b))` only concerns elements with the class.
        let named = if required_keys(part).is_some() { part } else { around.unwrap_or(part) };
        let only_names = |class: &&PseudoClass| matches!(class, PseudoClass::Is(list) | PseudoClass::Where(list)
            if list.iter().all(|inner| matches!(inner, Selector::Simple(part)
                if part.pseudo_classes.is_empty() && part.pseudo_element.is_none())));
        part.pseudo_classes.iter().all(|class| match class {
            PseudoClass::Has(list) => {
                found.push(Selector::Simple(SimpleSelector {
                    tag: named.tag,
                    custom_tag: named.custom_tag.clone(),
                    id: named.id.clone(),
                    classes: named.classes.clone(),
                    attrs: named.attrs.clone(),
                    pseudo_classes: named.pseudo_classes.iter().filter(only_names).cloned()
                        .chain([PseudoClass::Has(list.clone())]).collect(),
                    pseudo_element: None,
                }));
                list.iter().all(|chain| stays_around(chain))
            }
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
                list.iter().all(|inner| match inner {
                    Selector::Simple(inner) => compound(inner, Some(named), found),
                    inner => anchors_of(inner, found),
                })
            }
            PseudoClass::Host | PseudoClass::HostMatches(_) | PseudoClass::Slotted(_) | PseudoClass::Part(_) => false,
            other => !is_form_state(other),
        })
    }
    match selector {
        Selector::Universal => true,
        Selector::Simple(part) => compound(part, None, found),
        Selector::Descendant(left, part) | Selector::Child(left, part)
        | Selector::AdjacentSibling(left, part) | Selector::GeneralSibling(left, part) => {
            anchors_of(left, found) && compound(part, None, found)
        }
    }
}

/// The anchors of the rules of one or more sheets.
#[derive(Clone, Default)]
struct Anchors {
    /// The branches count within the list of the rule.
    index: RuleIndex,
    /// By the number of the rule, in order.
    selectors: Vec<(usize, alloc::sync::Arc<[Selector]>)>,
    /// Some `:has()` starts beside its element.
    beside: bool,
}

impl Anchors {
    fn add(&mut self, at: usize, rule: &Rule) {
        let mut found = Vec::new();
        for selector in rule.selectors.iter().filter(|selector| is_distant(selector) && !looks_inside(selector)) {
            let known = found.len();
            if asks_forms(selector) || !anchors_of(selector, &mut found) {
                found.truncate(known);
            }
        }
        if found.is_empty() {
            return;
        }
        self.beside |= found.iter().any(looks_beside);
        let selectors: alloc::sync::Arc<[Selector]> = found.into();
        self.index.add(at, &Rule { selectors: selectors.clone(), ..rule.clone() }, |_| true);
        self.selectors.push((at, selectors));
    }

    fn append(&mut self, part: &Self, first: usize) {
        self.index.append(&part.index, first);
        self.selectors.extend(part.selectors.iter().map(|(at, list)| (at + first, list.clone())));
        self.beside |= part.beside;
    }

    /// Which anchors `id` is.
    fn answer(&self, dom: &Dom, id: NodeId, scopes: &[RuleScope], context: &SelectorContext, candidates: &mut Vec<usize>) -> u64 {
        context.candidates(dom, id, &self.index, scopes, true, candidates);
        let mut hash = 0;
        for &key in candidates.iter() {
            let item = self.index.selectors[key];
            let Ok(at) = self.selectors.binary_search_by_key(&item.rule, |entry| entry.0) else { continue };
            let selector = &self.selectors[at].1[item.branch];
            if context.matches_scoped(selector, dom, id, scopes[item.rule], true) {
                hash = mix(hash, selector as *const Selector as u64);
            }
        }
        hash
    }

    /// Bring the `answers` of the last pass up to date and tell whether one is
    /// another. Without `changed` they are all looked up.
    fn update(
        &self,
        answers: &mut Vec<u64>,
        changed: Option<&[NodeId]>,
        dom: &Dom,
        scopes: &[RuleScope],
        context: &SelectorContext,
        moved: impl Fn(NodeId) -> bool,
    ) -> bool {
        let known = answers.len();
        answers.resize(dom.nodes.len(), 0);
        if self.selectors.is_empty() {
            return core::mem::take(answers).iter().any(|&answer| answer != 0);
        }
        let again = changed.map(|changed| around(dom, changed, self.beside, moved));
        let mut other = false;
        let mut candidates = Vec::new();
        for id in 0..answers.len() {
            if id < known && again.as_ref().is_some_and(|again| !again[id]) {
                continue;
            }
            let answer = self.answer(dom, id, scopes, context, &mut candidates);
            other |= core::mem::replace(&mut answers[id], answer) != answer;
        }
        other
    }
}
