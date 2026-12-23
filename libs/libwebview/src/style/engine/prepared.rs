// Rule index — O(1) lookup by tag / ID / class
// ---------------------------------------------------------------------------

/// Number of Tag enum variants (used to size the tag bucket array).
const TAG_COUNT: usize = 128; // Tag enum has ~100 variants, 128 is safe

type Specificity = (u32, u32, u32);
type RuleMatch = (Specificity, usize);

const NORMAL: u8 = 1;
const IMPORTANT: u8 = 2;
const CUSTOM_NORMAL: u8 = 4;
const CUSTOM_IMPORTANT: u8 = 8;
/// Values that other declarations of the same element refer to.
const BASIS_NORMAL: u8 = 16;
const BASIS_IMPORTANT: u8 = 32;

/// Relative lengths need the final font size, logical sizes the final axes.
fn is_basis(property: &Property) -> bool {
    matches!(property, Property::FontSize | Property::WritingMode | Property::Font)
}

/// A selector list can match different targets with different specificities.
/// Index each branch once instead of rescanning the list for every candidate.
#[derive(Clone, Copy)]
struct IndexedSelector {
    rule: usize,
    branch: usize,
    specificity: Specificity,
    sets_content: bool,
    phases: u8,
}

/// Whether the result can change without a change to the element, its
/// ancestors or their preceding siblings, see `StyleReuse`.
fn is_distant(selector: &Selector) -> bool {
    fn simple(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().any(|class| match class {
            PseudoClass::Has(_)
            | PseudoClass::Valid
            | PseudoClass::Invalid
            | PseudoClass::Default
            | PseudoClass::Indeterminate => true,
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list)
                | PseudoClass::HostMatches(list) | PseudoClass::Slotted(list) => {
                list.iter().any(is_distant)
            }
            _ => false,
        })
    }
    match selector {
        Selector::Universal => false,
        Selector::Simple(part) => simple(part),
        Selector::Descendant(left, part)
        | Selector::Child(left, part)
        | Selector::AdjacentSibling(left, part)
        | Selector::GeneralSibling(left, part) => simple(part) || is_distant(left),
    }
}

#[derive(Clone)]
struct RuleIndex {
    selectors: Vec<IndexedSelector>,
    /// `by_tag[tag_discriminant]` = rule indices whose leaf selector requires that tag.
    by_tag: [Vec<usize>; TAG_COUNT],
    /// Rules whose leaf selector requires a specific ID.  Key = id string.
    by_id: BTreeMap<String, Vec<usize>>,
    /// Rules whose leaf selector requires a specific class.  Key = class string.
    by_class: BTreeMap<String, Vec<usize>>,
    /// Rules with a required attribute on the subject element.
    by_attribute: BTreeMap<String, Vec<usize>>,
    /// Those that require one value, by name and value in lower case.
    by_value: BTreeMap<String, BTreeMap<String, Vec<usize>>>,
    /// Rules of shadow trees for their host and the contents of their slots.
    outside: Vec<usize>,
    /// Rules without a required key (universal or pseudo-class only).
    wildcard: Vec<usize>,
}

/// Which attributes can affect the computed style of *some* element through a
/// selector, derived once from the active stylesheets.  Lets a DOM attribute
/// mutation skip the full restyle when no selector keys on that attribute
/// (the common case for framework-driven `data-*` / `aria-*` toggles that are
/// not referenced by any CSS rule).
#[derive(Clone, Default)]
pub struct AttrRecalcFeatures {
    /// Lowercased attribute names referenced by `[attr...]` selectors anywhere
    /// (author + UA sheets), including inside `:is()/:where()/:not()/:has()`.
    attr_names: BTreeSet<String>,
    /// The tests of the style attribute. Scripts set it all the time, while
    /// these rarely look for more than one word in it.
    style_tests: Vec<crate::css::AttrSelector>,
    /// Any `.class` selector (or `[class...]`) exists.
    uses_class: bool,
    /// Any `#id` selector (or `[id...]`) exists.
    uses_id: bool,
    needs_positions: bool,
    needs_chain: bool,
    /// How far selectors count siblings from the end, and those of one type.
    /// :last-child always takes part.
    reverse: u64,
    reverse_of_type: u64,
}

impl AttrRecalcFeatures {
    fn collect_selector(&mut self, sel: &Selector) {
        self.needs_positions |= matches!(
            sel,
            Selector::AdjacentSibling(..) | Selector::GeneralSibling(..)
        );
        self.needs_chain |= matches!(sel, Selector::Descendant(..) | Selector::GeneralSibling(..));
        match sel {
            Selector::Simple(s) => self.collect_simple(s),
            Selector::Descendant(rest, leaf)
            | Selector::Child(rest, leaf)
            | Selector::AdjacentSibling(rest, leaf)
            | Selector::GeneralSibling(rest, leaf) => {
                self.collect_selector(rest);
                self.collect_simple(leaf);
            }
            Selector::Universal => {}
        }
    }

    fn collect_simple(&mut self, s: &SimpleSelector) {
        if !s.classes.is_empty() {
            self.uses_class = true;
        }
        if s.id.is_some() {
            self.uses_id = true;
        }
        for a in &s.attrs {
            // Component libraries repeat a few names in thousands of rules.
            if self.attr_names.contains(&a.name) && !matches!(a.name.as_str(), "class" | "id" | "style") {
                continue;
            }
            let name = a.name.to_ascii_lowercase();
            match name.as_str() {
                "class" => self.uses_class = true,
                "id" => self.uses_id = true,
                "style" => self.style_tests.push(a.clone()),
                _ => {}
            }
            self.attr_names.insert(name);
        }
        // Functional pseudo-classes embed further selectors that may key on
        // attributes / classes / ids of the subject element.
        for pc in &s.pseudo_classes {
            match pc {
                PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list)
                | PseudoClass::HostMatches(list) | PseudoClass::Slotted(list) => {
                    for inner in list {
                        self.collect_selector(inner);
                    }
                }
                PseudoClass::Has(list) => {
                    for (_, step) in list.iter().flatten() {
                        self.collect_simple(step);
                    }
                }
                PseudoClass::Nth(nth) => {
                    self.needs_positions |= !nth.of_type;
                    if nth.from_end {
                        let reach = if nth.of_type { &mut self.reverse_of_type } else { &mut self.reverse };
                        *reach = nth.horizon().max(*reach);
                    }
                }
                PseudoClass::LastOfType | PseudoClass::OnlyOfType => {
                    self.reverse_of_type = self.reverse_of_type.max(1);
                }
                _ => {}
            }
        }
    }

    /// Whether changing the given (lowercased) attribute can change which
    /// selectors match — and therefore the computed style — of any element.
    fn selector_keys_on(&self, name_lower: &str) -> bool {
        match name_lower {
            "class" => self.uses_class,
            "id" => self.uses_id,
            other => self.attr_names.contains(other),
        }
    }
}

/// Sets of custom properties are kept as 64 bits. Different names may share
/// one, which only costs an unnecessary update.
fn variable_bit(name: &str) -> u64 {
    1 << (mix_text(0x7a, name) >> 58)
}

fn references(value: &CssValue) -> u64 {
    let text;
    let mut rest = match value {
        CssValue::Keyword(value) | CssValue::ViewportMath(value) => value.as_str(),
        CssValue::Var(..) => {
            text = custom_property_value_to_string(value).unwrap_or_default();
            &text
        }
        _ => return 0,
    };
    let mut bits = 0;
    if !rest.as_bytes().contains(&b'(') {
        return 0;
    }
    while let Some(start) = rest.find("var(") {
        rest = &rest[start + 4..];
        let end = rest.find([',', ')']).unwrap_or(rest.len());
        bits |= variable_bit(rest[..end].trim());
    }
    bits
}

fn references_of(declarations: &[Declaration]) -> u64 {
    declarations.iter().fold(0, |bits, decl| bits | references(&decl.value))
}

fn definition(decl: &Declaration) -> Option<(u64, u64)> {
    let Property::CustomProperty(name) = &decl.property else { return None };
    Some((variable_bit(name), references(&decl.value))).filter(|(_, bits)| *bits != 0)
}

#[derive(Clone, Copy)]
enum RuleOwner {
    UserAgent,
    Author(Option<usize>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuleScope {
    UserAgent,
    Document,
    Shadow(usize),
    Inactive,
}

#[derive(Clone)]
pub struct PreparedStylesheets {
    has_utility_css: bool,
    pub(crate) has_svg_paint: bool,
    /// Owners of applied top-level sheets. Imported rules belong to their
    /// containing sheet and must not extend document.styleSheets.
    pub(crate) sheet_owners: Vec<usize>,
    rules: Vec<(Rule, usize)>,
    rule_owners: Vec<RuleOwner>,
    /// The custom properties each rule refers to.
    rule_references: Vec<u64>,
    /// Names of custom properties with those that their values refer to.
    definitions: Vec<(u64, u64)>,
    rule_index: RuleIndex,
    pseudo_index: Option<alloc::boxed::Box<RuleIndex>>,
    distant_index: RuleIndex,
    /// The rules that paint an inline SVG, and those that hide parts of it.
    paint_index: RuleIndex,
    hide_index: RuleIndex,
    layer_count: usize,
    attr_features: AttrRecalcFeatures,
}

impl PreparedStylesheets {
    pub fn prepare(stylesheets: &[&Stylesheet], viewport_width: i32, viewport_height: i32) -> Self {
        let mut global_layer_order: Vec<String> = Vec::new();
        for sheet in stylesheets {
            for layer_name in &sheet.layer_order {
                if !global_layer_order
                    .iter()
                    .any(|existing| existing == layer_name)
                {
                    global_layer_order.push(layer_name.clone());
                }
            }
        }

        let global_layer_order = crate::css::arrange_layers(&global_layer_order);
        let mut rules: Vec<(Rule, usize)> = Vec::new();
        let mut rule_owners = Vec::new();
        let mut append = |rule: &Rule, owner: RuleOwner| {
            let mut prepared_rule = rule.clone();
            prepared_rule.layer_index = prepared_rule.layer_name.as_ref().and_then(|name| {
                global_layer_order
                    .iter()
                    .position(|existing| existing == name)
            });
            rules.push((prepared_rule, rules.len()));
            rule_owners.push(owner);
        };
        // Apply matching media blocks where they occurred. Appending them
        // after the sheet would override later rules of equal specificity.
        for sheet in stylesheets {
            let owner = if sheet.user_agent {
                RuleOwner::UserAgent
            } else {
                RuleOwner::Author(sheet.owner())
            };
            let mut cursor = 0;
            for mr in &sheet.media_rules {
                let at = mr.insert_at.clamp(cursor, sheet.rules.len());
                for rule in &sheet.rules[cursor..at] {
                    append(rule, owner);
                }
                cursor = at;
                if crate::css::evaluate_media_query(&mr.query, viewport_width, viewport_height) {
                    for rule in &mr.rules {
                        append(rule, owner);
                    }
                }
            }
            for rule in &sheet.rules[cursor..] {
                append(rule, owner);
            }
        }
        let refs: Vec<(&Rule, usize)> = rules.iter().map(|(rule, order)| (rule, *order)).collect();
        let rule_index = RuleIndex::build(&refs, false);
        let pseudo_index = refs
            .iter()
            .any(|(rule, _)| {
                rule.selectors.iter().any(|s| s.pseudo_element().is_some())
                    && rule.declarations.iter().any(|d| matches!(d.property, Property::Content))
            })
            .then(|| alloc::boxed::Box::new(RuleIndex::build(&refs, true)));

        let distant_index = RuleIndex::build_matching(&refs, |_| true, is_distant);
        // A page draws hundreds of icons, and few of its rules have anything
        // to do with them.
        let icons = |relevant: &dyn Fn(usize, &Property) -> bool| RuleIndex::build_matching(
            &refs,
            |at| {
                let rule = refs[at].0;
                rule.container_query.is_none() && rule.declarations.iter().any(|d| relevant(at, &d.property))
            },
            |selector| selector.pseudo_element().is_none(),
        );
        let paint_index = icons(&|_, property| matches!(property, Property::SvgFill | Property::SvgStroke));
        // The defaults of HTML do not concern SVG.
        let hide_index = icons(&|at, property| {
            matches!(property, Property::Display | Property::Visibility)
                && !matches!(rule_owners[at], RuleOwner::UserAgent)
        });

        // Derive the attribute-invalidation feature set from every rule that is
        // active for this viewport (media-excluded rules cannot affect style, so
        // excluding them keeps the set tight without losing correctness).
        let mut attr_features = AttrRecalcFeatures::default();
        for (rule, _order) in &rules {
            for sel in rule.selectors.iter() {
                attr_features.collect_selector(sel);
            }
        }

        // Include inactive media rules: an authored responsive class must
        // stay inactive outside its breakpoint. Unrelated CSS may arrive
        // before the utility sheet, so its presence alone is insufficient.
        let has_utility_css = stylesheets.iter().any(|sheet| {
            sheet.rules.iter().chain(sheet.media_rules.iter().flat_map(|m| m.rules.iter()))
                .any(|rule| rule.selectors.iter().filter_map(leaf_simple).any(|leaf| {
                    leaf.classes.iter().any(|class| {
                        let name = class.rsplit(':').next().unwrap_or(class);
                        tailwind_display_utility(name).is_some()
                            || tailwind_max_width_value(name).is_some()
                            || name.starts_with("fb-col-")
                            || name.split_once('-').is_some_and(|(key, value)| {
                                matches!(key, "p" | "px" | "py" | "pt" | "pr" | "pb" | "pl"
                                    | "m" | "mx" | "my" | "mt" | "mr" | "mb" | "ml" | "w" | "h" | "gap")
                                    && tailwind_spacing_value(Some(value)).is_some()
                            })
                    })
                }))
        });
        Self {
            has_utility_css,
            sheet_owners: stylesheets.iter().filter_map(|sheet| match sheet.source_order.as_slice() {
                [id, usize::MAX] => Some(*id),
                _ => None,
            }).collect(),
            has_svg_paint: rules.iter().any(|(rule, _)| {
                rule.declarations.iter().any(|d| matches!(d.property, Property::SvgFill | Property::SvgStroke
                    | Property::Display | Property::Visibility))
            }),
            rule_references: rules.iter().map(|(rule, _)| references_of(&rule.declarations)).collect(),
            definitions: rules.iter().flat_map(|(rule, _)| rule.declarations.iter()).filter_map(definition).collect(),
            rules,
            rule_owners,
            rule_index,
            pseudo_index,
            distant_index,
            paint_index,
            hide_index,
            layer_count: global_layer_order.len(),
            attr_features,
        }
    }

    /// The custom properties whose computed value may differ between the lists.
    fn changed_variables(&self, old: &Variables, new: &Variables) -> u64 {
        if old == new {
            return 0;
        }
        let missing = |list: &Variables, other: &Variables| {
            list.iter()
                .filter(|(name, value)| own_custom_property(other, name) != Some(value.as_str()))
                .fold(0, |bits, (name, _)| bits | variable_bit(name))
        };
        let mut bits = missing(old, new) | missing(new, old);
        loop {
            let before = bits;
            for &(name, used) in &self.definitions {
                if used & bits != 0 {
                    bits |= name;
                }
            }
            if bits == before {
                return bits;
            }
        }
    }

    /// Whether a change to the given (lowercased) attribute can affect the
    /// computed style of any element via a selector in the active sheets.
    pub fn attribute_can_affect_style(&self, name_lower: &str) -> bool {
        self.attr_features.selector_keys_on(name_lower)
    }

    /// Reuse the active media rules, selector index and cascade priorities.
    /// HTML keeps SVG contents as raw markup instead of HTML layout nodes.
    pub(crate) fn svg_paints(&self, dom: &Dom, source: &Dom, ancestors: &[usize], start: usize) -> Vec<[Option<&CssValue>; 4]> {
        let state = SelectorState::default();
        let context = SelectorContext::new(dom, &state, &self.attr_features, false);
        let mut owners = BTreeMap::new();
        let mut scope_of = |rule: usize| self.rule_scope(rule, source, &mut owners,
            |root| ancestors.iter().position(|id| *id == root));
        let mut candidates = Vec::new();
        let mut paints = Vec::new();
        for (id, node) in dom.nodes.iter().enumerate() {
            let mut winners = [None; 4];
            if let crate::dom::NodeType::Element { tag, attrs } = &node.node_type {
                // Of the ancestors only the paint is inherited here.
                let indexes = [(&self.paint_index, 0), (&self.hide_index, 2)];
                for (index, first) in indexes.into_iter().take(if id < start { 1 } else { 2 }) {
                    index.candidates(*tag, attrs, true, &mut candidates);
                    for &key in &candidates {
                        let item = index.selectors[key];
                        let (rule, order) = &self.rules[item.rule];
                        let scope = scope_of(item.rule);
                        if scope == RuleScope::Inactive {
                            continue;
                        }
                        for d in rule.declarations.iter() {
                            let winner = match (&d.property, first) {
                                (Property::SvgFill, 0) => &mut winners[0],
                                (Property::SvgStroke, 0) => &mut winners[1],
                                (Property::Display, 2) => &mut winners[2],
                                (Property::Visibility, 2) => &mut winners[3],
                                _ => continue,
                            };
                            let key = (
                                d.important,
                                scope_rank(scope, &context, id, d.important),
                                cascade_layer_key(rule.layer_index, d.important, self.layer_count),
                                item.specificity,
                                *order,
                            );
                            if winner.as_ref().is_some_and(|(best, _)| key < *best)
                                || !context.matches_scoped(&rule.selectors[item.branch], dom, id, scope, false)
                            {
                                continue;
                            }
                            *winner = Some((key, &d.value));
                        }
                    }
                }
            }
            paints.push(winners.map(|item| item.map(|(_, value)| value)));
        }
        paints
    }

    fn rule_scopes(&self, dom: &Dom, map_root: impl Fn(usize) -> Option<usize>) -> Vec<RuleScope> {
        let mut owners = BTreeMap::new();
        (0..self.rules.len()).map(|rule| self.rule_scope(rule, dom, &mut owners, &map_root)).collect()
    }

    /// The tree a rule applies to. `owners` remembers those of style elements.
    fn rule_scope(
        &self,
        rule: usize,
        dom: &Dom,
        owners: &mut BTreeMap<usize, RuleScope>,
        map_root: impl Fn(usize) -> Option<usize>,
    ) -> RuleScope {
        match self.rule_owners[rule] {
            RuleOwner::UserAgent => RuleScope::UserAgent,
            RuleOwner::Author(None) => RuleScope::Document,
            RuleOwner::Author(Some(id)) => *owners.entry(id).or_insert_with(|| {
                // Detached style elements (including old component trees)
                // may remain in the arena after replacement.
                let mut current = Some(id);
                for _ in 0..dom.nodes.len() {
                    let Some(node) = current else { break };
                    if node == 0 {
                        break;
                    }
                    current = dom.nodes.get(node).and_then(|n| n.parent);
                }
                if current != Some(0) {
                    return RuleScope::Inactive;
                }
                match shadow_root(dom, id) {
                    Some(root) => map_root(root).map_or(RuleScope::Inactive, RuleScope::Shadow),
                    None => RuleScope::Document,
                }
            }),
        }
    }

    fn as_rule_refs(&self) -> Vec<(&Rule, usize)> {
        self.rules
            .iter()
            .map(|(rule, order)| (rule, *order))
            .collect()
    }
}

impl RuleIndex {
    /// Build the rule index from the collected rules.
    fn build(all_rules: &[(&Rule, usize)], pseudo: bool) -> Self {
        Self::build_matching(all_rules, |_| true, |selector| selector.pseudo_element().is_some() == pseudo)
    }

    fn build_matching(
        all_rules: &[(&Rule, usize)],
        relevant: impl Fn(usize) -> bool,
        wanted: impl Fn(&Selector) -> bool,
    ) -> Self {
        const EMPTY_VEC: Vec<usize> = Vec::new();
        let mut idx = RuleIndex {
            by_tag: [EMPTY_VEC; TAG_COUNT],
            by_id: BTreeMap::new(),
            by_class: BTreeMap::new(),
            by_attribute: BTreeMap::new(),
            by_value: BTreeMap::new(),
            outside: Vec::new(),
            wildcard: Vec::new(),
            selectors: Vec::new(),
        };

        for (rule_idx, (rule, _order)) in all_rules.iter().enumerate() {
            if !rule.selectors.iter().any(&wanted) || !relevant(rule_idx) {
                continue;
            }
            // Match one required key per selector. A rule with a selector
            // list still gets one entry for each alternative. For example
            // div.sports need only be checked for nodes with class sports.
            let sets_content =
                rule.declarations.iter().any(|d| matches!(d.property, Property::Content));
            let mut phases = 0;
            for decl in rule.declarations.iter() {
                phases |= if decl.important { IMPORTANT } else { NORMAL };
                if matches!(decl.property, Property::CustomProperty(_)) {
                    phases |= if decl.important {
                        CUSTOM_IMPORTANT
                    } else {
                        CUSTOM_NORMAL
                    };
                }
                if is_basis(&decl.property) {
                    phases |= if decl.important { BASIS_IMPORTANT } else { BASIS_NORMAL };
                }
            }
            for (branch, selector) in rule.selectors.iter().enumerate() {
                if !wanted(selector) {
                    continue;
                }
                let key = idx.selectors.len();
                idx.selectors.push(IndexedSelector {
                    rule: rule_idx,
                    branch,
                    specificity: selector.specificity(),
                    sets_content,
                    phases,
                });
                // The parts next to `::slotted()` belong to the slot.
                let slotted = |leaf: &&SimpleSelector| {
                    leaf.pseudo_classes.iter().any(|class| matches!(class, PseudoClass::Slotted(_)))
                };
                if let Some(leaf) = leaf_simple(selector).filter(|leaf| !slotted(leaf)) {
                    // Class and ID values are case-sensitive. Only HTML
                    // attribute names use the folded-key lookup.
                    if let Some(id) = &leaf.id {
                        idx.by_id.entry(id.clone()).or_default().push(key);
                        continue;
                    }
                    if let Some(class) = leaf.classes.first() {
                        idx.by_class.entry(class.clone()).or_default().push(key);
                        continue;
                    }
                    if let Some((attr, value)) = leaf.attrs.iter().find_map(|attr| {
                        Some((attr, attr.value.as_ref().filter(|_| attr.op == AttrOp::Exact)?))
                    }) {
                        let values = idx.by_value.entry(attr.name.to_ascii_lowercase()).or_default();
                        push_keyed(values, value, key);
                        continue;
                    }
                    if let Some(attr) = leaf.attrs.first() {
                        push_keyed(&mut idx.by_attribute, &attr.name, key);
                        continue;
                    }
                    if let Some(tag) = leaf.tag.and_then(|tag| idx.by_tag.get_mut(tag as usize)) {
                        tag.push(key);
                        continue;
                    }
                }
                let outside = leaf_simple(selector).is_some_and(|leaf| {
                    leaf.pseudo_classes.iter().any(|class| matches!(class,
                        PseudoClass::Host | PseudoClass::HostMatches(_) | PseudoClass::Slotted(_)))
                });
                if outside { idx.outside.push(key) } else { idx.wildcard.push(key) }
            }
        }
        idx
    }

    fn candidates(
        &self,
        tag: Tag,
        attrs: &[crate::dom::Attr],
        outside: bool,
        buf: &mut Vec<usize>,
    ) {
        buf.clear();
        let mut append = |indices: &[usize]| buf.extend_from_slice(indices);
        if let Some(indices) = self.by_tag.get(tag as usize) {
            append(indices);
        }
        for attr in attrs {
            if attr.name.eq_ignore_ascii_case("id") {
                if let Some(indices) = self.by_id.get(&attr.value) {
                    append(indices);
                }
            } else if attr.name.eq_ignore_ascii_case("class") {
                for class in attr.value.split_ascii_whitespace() {
                    if let Some(indices) = self.by_class.get(class) {
                        append(indices);
                    }
                }
            }
            if let Some(indices) = keyed_bucket(&self.by_attribute, &attr.name) {
                append(indices);
            }
            if let Some(indices) = keyed_bucket(&self.by_value, &attr.name)
                .and_then(|values| keyed_bucket(values, &attr.value))
            {
                append(indices);
            }
        }
        append(&self.wildcard);
        if outside {
            append(&self.outside);
        }
    }
}

/// Keep the strongest matching selector per rule. Slots are reused across
/// nodes without clearing a rule-sized array. Always check the rule id since
/// the previous node may have matched a different set, in a different order.
fn record_match(matches: &mut Vec<RuleMatch>, slots: &mut [usize], item: IndexedSelector) {
    let slot = &mut slots[item.rule];
    if let Some((specificity, rule)) = matches.get_mut(*slot) {
        if *rule == item.rule {
            *specificity = (*specificity).max(item.specificity);
            return;
        }
    }
    *slot = matches.len();
    matches.push((item.specificity, item.rule));
}

fn cascade_layer_key(layer_index: Option<usize>, important: bool, layer_count: usize) -> usize {
    if !important {
        layer_index.unwrap_or(layer_count)
    } else if let Some(idx) = layer_index {
        layer_count.saturating_sub(idx)
    } else {
        0
    }
}

// On a host, outer-tree normal rules take priority over shadow rules,
// while important declarations reverse that order.
fn scope_rank(scope: RuleScope, context: &SelectorContext, node: NodeId, important: bool) -> u8 {
    match scope {
        RuleScope::UserAgent => if important { 3 } else { 0 },
        RuleScope::Shadow(root) if context.scopes.get(node).copied().flatten() != Some(root) => {
            if important { 2 } else { 1 }
        }
        _ => if important { 1 } else { 2 },
    }
}

fn sort_matches_for_phase(
    matches: &mut Vec<((u32, u32, u32), usize)>,
    all_rules: &[(&Rule, usize)],
    important: bool,
    layer_count: usize,
    rule_scopes: &[RuleScope],
    context: &SelectorContext,
    node: NodeId,
) {
    if matches.len() < 2 {
        return;
    }
    matches.sort_by(|a, b| {
        let (rule_a, order_a) = all_rules[a.1];
        let (rule_b, order_b) = all_rules[b.1];
        scope_rank(rule_scopes[a.1], context, node, important)
            .cmp(&scope_rank(rule_scopes[b.1], context, node, important))
            .then_with(|| cascade_layer_key(rule_a.layer_index, important, layer_count)
                .cmp(&cascade_layer_key(rule_b.layer_index, important, layer_count)))
            .then(a.0.cmp(&b.0))
            .then(order_a.cmp(&order_b))
    });
}

fn resolve_pseudo_matches(
    dom: &Dom,
    node_id: NodeId,
    custom_props: &[Variables],
    base: &ComputedStyle,
    matches: &mut Vec<RuleMatch>,
    all_rules: &[(&Rule, usize)],
    layer_count: usize,
    root_fs: i32,
    rule_scopes: &[RuleScope],
    selector_context: &SelectorContext,
) -> Option<alloc::sync::Arc<ComputedStyle>> {
    // A pseudo-element is a child. Cloning the originating element also
    // copied its positioning, insets, transforms and percentage sizes.
    let mut ps = default_style();
    ps.display = Display::Inline;
    inherit_unset(&mut ps, base, 0);
    // The pseudo-element inherits its originating element's computed custom
    // properties. Never let local overrides leak back to siblings or the host.
    let mut local;
    let vars = if matches.iter().any(|&(_, idx)| {
        all_rules[idx].0.declarations.iter().any(|decl| matches!(decl.property, Property::CustomProperty(_)))
    }) {
        local = custom_props[node_id].to_vec();
        for important in [false, true] {
            sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_context, node_id);
            for &(_, idx) in matches.iter() {
                apply_custom_props_from_decls(&all_rules[idx].0.declarations, important, &mut local);
            }
        }
        &local[..]
    } else {
        &custom_props[node_id][..]
    };
    let mut flags = 0;
    for (basis, important) in [(true, false), (true, true), (false, false), (false, true)] {
        sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_context, node_id);
        for &(_, idx) in matches.iter() {
            apply_decls(
                &mut ps, &all_rules[idx].0.declarations, important, basis, Some(base), dom,
                node_id, vars, custom_props, base.font_size, root_fs, &mut flags,
            );
        }
    }
    if ps.display == Display::None || ps.content.is_none() {
        return None;
    }
    resolve_line_height(&mut ps);
    Some(alloc::sync::Arc::new(ps))
}

fn apply_decl_with_vars(
    style: &mut ComputedStyle,
    decl: &Declaration,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: usize,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
    parent_fs: i32,
    root_fs: i32,
    set_flags: &mut u32,
) {
    // https://www.w3.org/TR/css-variables-1/#substitute-a-var
    let text = match &decl.value {
        CssValue::Var(..) => custom_property_value_to_string(&decl.value),
        CssValue::Keyword(text) if text.contains("var(") => Some(text.clone()),
        _ => None,
    };
    let resolved;
    let decl = if let Some(text) = text {
        let text = resolve_nested_vars(&text, dom, node_id, node_cp, ancestors_cp);
        let wide = text.as_deref().is_none_or(custom_property_is_wide_keyword);
        if let Some(parts) = text.as_deref().filter(|_| !wide)
            .and_then(|text| crate::css::expand_resolved(&decl.property, text))
        {
            for part in &parts {
                apply_decl_with_vars(
                    style, part, parent_style, dom, node_id, node_cp, ancestors_cp, parent_fs, root_fs, set_flags,
                );
            }
            return;
        }
        let value = match text {
            Some(text) if !wide => crate::css::parse_value(&decl.property, &text),
            // A missing variable makes the declaration behave like `unset`.
            text => CssValue::Keyword(text.map_or(String::from("unset"), |text| text.trim().to_ascii_lowercase())),
        };
        resolved = Declaration { property: decl.property.clone(), value, important: decl.important };
        &resolved
    } else {
        decl
    };
    if let Some(keyword) = wide_keyword(&decl.value) {
        apply_wide_keyword(style, &decl.property, keyword, parent_style, dom.tag(node_id), set_flags);
        return;
    }
    if let (Property::Content, CssValue::Keyword(raw)) = (&decl.property, &decl.value) {
        (style.content, style.content_url) = parse_generated_content(raw, Some((dom, node_id)));
        return;
    }
    *set_flags |= decl_set_flag(&decl.property);
    apply_declaration(style, decl, parent_style, parent_fs, root_fs);
}

fn apply_wide_keyword(
    style: &mut ComputedStyle,
    property: &Property,
    keyword: WideKeyword,
    parent: Option<&ComputedStyle>,
    tag: Option<Tag>,
    set_flags: &mut u32,
) {
    if matches!(property, Property::Font | Property::FontDetails) {
        let parts: &[Property] = if *property == Property::Font { &[Property::FontSize] } else {
            &[Property::FontFamily, Property::FontWeight, Property::FontStyle, Property::FontVariant, Property::LineHeight]
        };
        for part in parts {
            apply_wide_keyword(style, part, keyword, parent, tag, set_flags);
        }
        return;
    }
    // Both the browser's own style and the initial values are rarely needed.
    let (origin, origin_flags) = match tag {
        Some(tag) if keyword == WideKeyword::Revert => ua_style_and_flags(tag),
        _ => (default_style(), 0),
    };
    let early = SET_FONT_SIZE | SET_WRITING_MODE | SET_DIRECTION;
    if *property == Property::All {
        reset_all(style, keyword, parent, &origin);
        let set = if keyword == WideKeyword::Initial { !0 } else { origin_flags | SET_TEXT_DECO };
        *set_flags = *set_flags & early | set & !early;
        return;
    }
    let flag = decl_set_flag(property);
    let inherits = match keyword {
        WideKeyword::Initial => false,
        WideKeyword::Inherit => true,
        WideKeyword::Unset => is_inherited(property),
        WideKeyword::Revert => is_inherited(property) && origin_flags & flag == 0,
    };
    if !inherits {
        *set_flags |= flag;
        copy_property(style, &origin, property);
        return;
    }
    // A later inherited value cancels any earlier explicit one. Update
    // immediately for em units and pseudo-elements, and repeat in DOM order
    // for children created before their parents.
    if is_inherited(property) {
        *set_flags &= !flag;
    } else {
        *set_flags |= flag;
    }
    style.inherit_position |= *property == Property::Position;
    if let Some(parent) = parent {
        copy_property(style, parent, property);
    }
}

fn apply_custom_props_from_decls(
    declarations: &[Declaration],
    important: bool,
    node_cp: &mut Vec<(String, String)>,
) {
    for decl in declarations {
        if decl.important != important {
            continue;
        }
        if let Property::CustomProperty(ref name) = decl.property {
            if let Some(val) = custom_property_value_to_string(&decl.value) {
                store_custom_prop(node_cp, name, &val);
            }
        }
    }
}

/// Apply the declarations of one importance: first those that determine the
/// basis of relative values, in a later call all others. Custom properties
/// have been cascaded before.
fn apply_decls(
    style: &mut ComputedStyle,
    declarations: &[Declaration],
    important: bool,
    basis: bool,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: usize,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
    parent_fs: i32,
    root_fs: i32,
    set_flags: &mut u32,
) {
    for decl in declarations {
        if decl.important == important
            && is_basis(&decl.property) == basis
            && !matches!(decl.property, Property::CustomProperty(_))
        {
            apply_decl_with_vars(
                style,
                decl,
                parent_style,
                dom,
                node_id,
                node_cp,
                ancestors_cp,
                parent_fs,
                root_fs,
                set_flags,
            );
        }
    }
}

/// Extract the leaf (rightmost) SimpleSelector from a combinator chain.
/// Returns None for Universal selectors.
fn leaf_simple(sel: &Selector) -> Option<&SimpleSelector> {
    match sel {
        Selector::Simple(s) => Some(s),
        Selector::Descendant(_, leaf)
        | Selector::Child(_, leaf)
        | Selector::AdjacentSibling(_, leaf)
        | Selector::GeneralSibling(_, leaf) => Some(leaf),
        Selector::Universal => None,
    }
}

/// Push `value` into the keyed bucket list.
fn push_keyed(buckets: &mut BTreeMap<String, Vec<usize>>, key: &str, value: usize) {
    buckets
        .entry(key.to_ascii_lowercase())
        .or_default()
        .push(value);
}

#[inline]
fn keyed_bucket<'a, T>(buckets: &'a BTreeMap<String, T>, key: &str) -> Option<&'a T> {
    if buckets.is_empty() {
        return None;
    }
    if key.bytes().any(|b| b.is_ascii_uppercase()) {
        buckets.get(key.to_ascii_lowercase().as_str())
    } else {
        buckets.get(key)
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
#[test]
fn shadow_style_rules_keep_their_own_tree_scope() {
    let mut dom = crate::html::parse(r#"
        <html><head><style id="outer-style"></style></head><body>
        <p id="outer">Outer</p>
        <first-component id="first">
            <div id="first-shadow">
                <style id="first-style"></style><p id="one">One</p>
                <second-component id="second">
                    <div id="second-shadow"><style id="second-style"></style><p id="two">Two</p></div>
                </second-component>
            </div>
        </first-component>
        </body></html>
    "#);
    let id = |name: &str| (0..dom.nodes.len()).find(|&i| dom.attr(i, "id") == Some(name)).unwrap();
    let (outer_style, first_style, second_style, outer, first, second, one, two, first_shadow, second_shadow) =
        (id("outer-style"), id("first-style"), id("second-style"), id("outer"),
         id("first"), id("second"), id("one"), id("two"), id("first-shadow"), id("second-shadow"));
    dom.set_attr(first_shadow, "\0shadow", "open");
    dom.set_attr(second_shadow, "\0shadow", "closed");
    let mut outer_css = crate::css::parse_stylesheet("p { color: #ff0000; } body p { background-color: black; } first-component { color: #112233; background-color: black !important; }");
    outer_css.source_order = vec![outer_style, usize::MAX];
    let mut first_css = crate::css::parse_stylesheet(
        ":host { display:block; color: #00ff00; background-color: white !important; } :host > p { background-color: white; } p { color: #00ff00; } body p { background-color: red; }"
    );
    first_css.source_order = vec![first_style, usize::MAX];
    let mut second_css = crate::css::parse_stylesheet(
        ":host { display:block; } p { color: #0000ff; background-color: silver; } first-component p { background-color: red; }"
    );
    second_css.source_order = vec![second_style, usize::MAX];
    let (styles, _) = resolve_styles(&dom, &[&outer_css, &first_css, &second_css], 800, 600, &mut Vec::new());
    assert_eq!(styles[outer].color, 0xffff0000);
    assert_eq!(styles[first].display, Display::Block);
    assert_eq!(styles[first].color, 0xff112233);
    assert_eq!(styles[first].background_color, 0xffffffff);
    assert_eq!(styles[second].display, Display::Block);
    assert_eq!(styles[one].color, 0xff00ff00);
    assert_eq!(styles[one].background_color, 0xffffffff);
    assert_eq!(styles[two].color, 0xff0000ff);
    assert_eq!(styles[two].background_color, 0xffc0c0c0);

    dom.remove_child(first, first_shadow);
    let (styles, _) = resolve_styles(&dom, &[&outer_css, &first_css, &second_css], 800, 600, &mut Vec::new());
    assert_eq!(styles[outer].color, 0xffff0000);
    assert_eq!(styles[first].color, 0xff112233);
    assert_eq!(styles[first].background_color, 0xff000000);
}
