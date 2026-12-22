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
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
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
    /// Any `.class` selector (or `[class...]`) exists.
    uses_class: bool,
    /// Any `#id` selector (or `[id...]`) exists.
    uses_id: bool,
    needs_positions: bool,
    needs_chain: bool,
    /// A selector counts siblings from the end, beyond :last-child.
    needs_reverse: bool,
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
            let name = a.name.to_ascii_lowercase();
            match name.as_str() {
                "class" => self.uses_class = true,
                "id" => self.uses_id = true,
                _ => {}
            }
            self.attr_names.insert(name);
        }
        // Functional pseudo-classes embed further selectors that may key on
        // attributes / classes / ids of the subject element.
        for pc in &s.pseudo_classes {
            match pc {
                PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
                    for inner in list {
                        self.collect_selector(inner);
                    }
                }
                PseudoClass::Has(list) => {
                    for (_, step) in list.iter().flatten() {
                        self.collect_simple(step);
                    }
                }
                PseudoClass::NthChild(_) => self.needs_positions = true,
                PseudoClass::NthLastChild(_) => {
                    self.needs_positions = true;
                    self.needs_reverse = true;
                }
                PseudoClass::LastOfType => self.needs_reverse = true,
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
    rule_index: RuleIndex,
    pseudo_index: Option<alloc::boxed::Box<RuleIndex>>,
    distant_index: RuleIndex,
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
                RuleOwner::Author(sheet.source_order.first().copied())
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

        let distant_index = RuleIndex::build_matching(&refs, is_distant);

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
                rule.declarations.iter().any(|d| matches!(d.property, Property::SvgFill | Property::SvgStroke))
            }),
            rules,
            rule_owners,
            rule_index,
            pseudo_index,
            distant_index,
            layer_count: global_layer_order.len(),
            attr_features,
        }
    }

    /// Whether a change to the given (lowercased) attribute can affect the
    /// computed style of any element via a selector in the active sheets.
    pub fn attribute_can_affect_style(&self, name_lower: &str) -> bool {
        self.attr_features.selector_keys_on(name_lower)
    }

    /// Reuse the active media rules, selector index and cascade priorities.
    /// HTML keeps SVG contents as raw markup instead of HTML layout nodes.
    pub(crate) fn svg_paints(&self, dom: &Dom, source: &Dom, ancestors: &[usize], start: usize) -> Vec<[Option<&CssValue>; 2]> {
        let state = SelectorState::default();
        let context = SelectorContext::new(dom, &state, &self.attr_features, false);
        let rule_scopes = self.rule_scopes(source, |root| ancestors.iter().position(|id| *id == root));
        let mut candidates = Vec::new();
        let mut paints = Vec::new();
        for (id, node) in dom.nodes.iter().enumerate().skip(start) {
            let mut winners = [None, None];
            if let crate::dom::NodeType::Element { tag, attrs } = &node.node_type {
                self.rule_index.candidates(*tag, attrs, &mut candidates);
                for &index in &candidates {
                    let item = self.rule_index.selectors[index];
                    let (rule, order) = &self.rules[item.rule];
                    if rule.container_query.is_some() {
                        continue;
                    }
                    for d in rule.declarations.iter() {
                        let winner = match d.property {
                            Property::SvgFill => &mut winners[0],
                            Property::SvgStroke => &mut winners[1],
                            _ => continue,
                        };
                        let key = (
                            d.important,
                            scope_rank(rule_scopes[item.rule], &context, id, d.important),
                            cascade_layer_key(rule.layer_index, d.important, self.layer_count),
                            item.specificity,
                            *order,
                        );
                        if winner.as_ref().is_some_and(|(best, _)| key < *best)
                            || !context.matches_scoped(&rule.selectors[item.branch], dom, id, rule_scopes[item.rule], false)
                        {
                            continue;
                        }
                        *winner = Some((key, &d.value));
                    }
                }
            }
            paints.push(winners.map(|item| item.map(|(_, value)| value)));
        }
        paints
    }


    fn rule_scopes(&self, dom: &Dom, map_root: impl Fn(usize) -> Option<usize>) -> Vec<RuleScope> {
        let mut owners = BTreeMap::new();
        self.rule_owners.iter().map(|owner| match *owner {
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
        }).collect()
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
        Self::build_matching(all_rules, |selector| selector.pseudo_element().is_some() == pseudo)
    }

    fn build_matching(all_rules: &[(&Rule, usize)], wanted: impl Fn(&Selector) -> bool) -> Self {
        const EMPTY_VEC: Vec<usize> = Vec::new();
        let mut idx = RuleIndex {
            by_tag: [EMPTY_VEC; TAG_COUNT],
            by_id: BTreeMap::new(),
            by_class: BTreeMap::new(),
            by_attribute: BTreeMap::new(),
            wildcard: Vec::new(),
            selectors: Vec::new(),
        };

        for (rule_idx, (rule, _order)) in all_rules.iter().enumerate() {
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
                if let Some(leaf) = leaf_simple(selector) {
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
                    if let Some(attr) = leaf.attrs.first() {
                        push_keyed(&mut idx.by_attribute, &attr.name, key);
                        continue;
                    }
                    if let Some(tag) = leaf.tag.and_then(|tag| idx.by_tag.get_mut(tag as usize)) {
                        tag.push(key);
                        continue;
                    }
                }
                idx.wildcard.push(key);
            }
        }
        idx
    }

    fn candidates(
        &self,
        tag: Tag,
        attrs: &[crate::dom::Attr],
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
        }
        append(&self.wildcard);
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
    custom_props: &[Vec<(String, String)>],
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
        local = custom_props[node_id].clone();
        for important in [false, true] {
            sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_context, node_id);
            for &(_, idx) in matches.iter() {
                apply_custom_props_from_decls(&all_rules[idx].0.declarations, important, &mut local);
            }
        }
        &local
    } else {
        &custom_props[node_id]
    };
    let mut flags = 0;
    for important in [false, true] {
        sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_context, node_id);
        for &(_, idx) in matches.iter() {
            for decl in all_rules[idx].0.declarations.iter() {
                if decl.important == important {
                    apply_decl_with_vars(
                        &mut ps, decl, Some(base), dom, node_id,
                        vars, custom_props, base.font_size, root_fs, &mut flags,
                    );
                }
            }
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
    ancestors_cp: &[Vec<(String, String)>],
    parent_fs: i32,
    root_fs: i32,
    set_flags: &mut u32,
) {
    let resolved;
    let decl = if let CssValue::Var(_, _) = &decl.value {
        resolved = resolve_var_in_decl(decl, dom, node_id, node_cp, ancestors_cp);
        &resolved
    } else if has_nested_var(decl) {
        resolved = resolve_nested_var_decl(decl, dom, node_id, node_cp, ancestors_cp);
        &resolved
    } else {
        decl
    };
    if let (Property::Content, CssValue::Keyword(raw)) = (&decl.property, &decl.value) {
        (style.content, style.content_url) = parse_generated_content(raw, Some((dom, node_id)));
        return;
    }
    // A later inherited value cancels any earlier explicit value. Update
    // immediately for em units and pseudo-elements, and repeat in DOM order
    // for children created before their parents.
    let flag = decl_set_flag(&decl.property);
    if flag & (SET_VISIBILITY | SET_FONT_SIZE | SET_FONT_FAMILY | SET_FONT_WEIGHT
        | SET_FONT_STYLE | SET_FONT_VARIANT | SET_LINE_HEIGHT) != 0
        && (matches!(decl.value, CssValue::Inherit)
            || matches!(&decl.value, CssValue::Keyword(k) if k == "unset"))
    {
        *set_flags &= !flag;
        if let Some(parent) = parent_style {
            inherit_unset(style, parent, !flag);
            return;
        }
    } else {
        *set_flags |= flag;
    }
    apply_declaration(style, decl, parent_style, parent_fs, root_fs);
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

fn apply_decls_two_pass(
    style: &mut ComputedStyle,
    declarations: &[Declaration],
    important: bool,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: usize,
    node_cp: &mut Vec<(String, String)>,
    ancestors_cp: &[Vec<(String, String)>],
    parent_fs: i32,
    root_fs: i32,
    set_flags: &mut u32,
) {
    // Both callers have already cascaded all custom properties, including
    // !important ones. Replaying a normal custom property here would
    // overwrite the winning value before resolving a var() reference.
    if let [decl] = declarations {
        if decl.important == important && !matches!(decl.property, Property::CustomProperty(_)) {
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
        return;
    }
    for decl in declarations {
        if decl.important == important
            && matches!(decl.property, Property::FontSize | Property::WritingMode)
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
    for decl in declarations {
        if decl.important == important
            && !matches!(
                decl.property,
                Property::FontSize | Property::WritingMode | Property::CustomProperty(_)
            )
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
fn keyed_bucket<'a>(
    buckets: &'a BTreeMap<String, Vec<usize>>,
    key: &str,
) -> Option<&'a Vec<usize>> {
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
