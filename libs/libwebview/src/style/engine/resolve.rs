// Resolve styles for entire DOM
// ---------------------------------------------------------------------------

/// Compute the final resolved style for every node in the DOM.
/// Returns a `Vec<ComputedStyle>` indexed by `NodeId`.
pub fn resolve_styles(
    dom: &Dom,
    stylesheets: &[&Stylesheet],
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    let prepared = PreparedStylesheets::prepare(stylesheets, viewport_width, viewport_height);
    resolve_styles_prepared_with_state(
        dom,
        &prepared,
        viewport_width,
        viewport_height,
        inline_style_cache,
        &SelectorState::default(),
    )
}

pub fn resolve_styles_prepared(
    dom: &Dom,
    prepared: &PreparedStylesheets,
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    resolve_styles_prepared_with_state(
        dom,
        prepared,
        viewport_width,
        viewport_height,
        inline_style_cache,
        &SelectorState::default(),
    )
}

pub fn resolve_styles_prepared_with_state(
    dom: &Dom,
    prepared: &PreparedStylesheets,
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
    selector_state: &SelectorState,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    resolve_styles_prepared_impl(
        dom,
        prepared,
        viewport_width,
        viewport_height,
        inline_style_cache,
        None,
        selector_state,
        None,
        None,
        &BTreeMap::new(),
    )
}

pub fn resolve_styles_prepared_budgeted(
    dom: &Dom,
    prepared: &PreparedStylesheets,
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
    node_budget: usize,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    resolve_styles_prepared_budgeted_with_state(
        dom,
        prepared,
        viewport_width,
        viewport_height,
        inline_style_cache,
        node_budget,
        &SelectorState::default(),
    )
}

pub fn resolve_styles_prepared_budgeted_with_state(
    dom: &Dom,
    prepared: &PreparedStylesheets,
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
    node_budget: usize,
    selector_state: &SelectorState,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    resolve_styles_prepared_impl(
        dom,
        prepared,
        viewport_width,
        viewport_height,
        inline_style_cache,
        Some(node_budget),
        selector_state,
        None,
        None,
        &BTreeMap::new(),
    )
}

/// A compact measurement tree has different node IDs from the document
/// that supplied the stylesheets. Resolve sheet ownership against the
/// original document and translate shadow roots into the measured tree.
pub(crate) fn resolve_measurement_styles(
    dom: &Dom,
    source: &Dom,
    map: &BTreeMap<i64, usize>,
    prepared: &PreparedStylesheets,
    width: i32,
    height: i32,
    reuse: &mut StyleReuse,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    let scopes = prepared.rule_scopes(source, |id| map.get(&(id as i64)).copied());
    resolve_styles_prepared_impl(
        dom,
        prepared,
        width,
        height,
        &mut Vec::new(),
        None,
        &SelectorState::default(),
        Some(scopes),
        Some(reuse),
        &BTreeMap::new(),
    )
}

fn resolve_styles_prepared_impl(
    dom: &Dom,
    prepared: &PreparedStylesheets,
    viewport_width: i32,
    viewport_height: i32,
    inline_style_cache: &mut Vec<Option<Vec<Declaration>>>,
    node_budget: Option<usize>,
    selector_state: &SelectorState,
    scopes: Option<Vec<RuleScope>>,
    mut reuse: Option<&mut StyleReuse>,
    // Sizes of containers for a pass without `reuse`.
    container_sizes: &BTreeMap<NodeId, (i32, i32)>,
) -> (Vec<ComputedStyle>, PseudoStyles) {
    set_viewport_size(viewport_width, viewport_height);
    super::bare_lengths::set_quirks(dom.quirks());

    let count = dom.nodes.len();
    let resolved_count = node_budget.unwrap_or(count).min(count);
    let budgeted = resolved_count < count;
    if inline_style_cache.len() < resolved_count {
        inline_style_cache.resize_with(resolved_count, || None);
    }
    crate::debug_surf!(
        "[style] resolve_styles: {} nodes, {} stylesheets, resolved_count={}, budgeted={}",
        count,
        prepared.rules.len(),
        resolved_count,
        budgeted
    );
    #[cfg(feature = "debug_surf")]
    crate::debug_surf!(
        "[style]   RSP=0x{:X} heap=0x{:X}",
        crate::debug_rsp(),
        crate::debug_heap_pos()
    );

    // Scripts often create children before their parents. Go through the tree
    // rather than the arena: em, var() and container queries need the parent.
    // Nodes in a slot inherit from the slot, so they follow it.
    let slots = crate::layout::flat::Slots::new(dom);
    let (order, depths) = tree_order(dom, &slots, resolved_count);
    // The font-size declaration on the root uses the initial font size.
    // Descendants resolve rem against the cascaded size of that element.
    let root = dom.find_html();
    let mut root_font_size = FontSize::MEDIUM;

    let all_rules = prepared.as_rule_refs();
    let rule_scopes = scopes.unwrap_or_else(|| prepared.rule_scopes(dom, Some));
    let selector_context =
        SelectorContext::new(dom, selector_state, &prepared.attr_features, budgeted);
    crate::debug_surf!(
        "[style] collected {} applicable rules (once)",
        all_rules.len()
    );

    crate::debug_surf!(
        "[style] rule index: {} wildcard, {} keyed",
        prepared.rule_index.wildcard.len(),
        prepared.rule_index.keyed.len()
    );

    let mut plan = reuse.as_mut().map(|old| {
        old.plan(dom, prepared, (viewport_width, viewport_height), selector_state, &rule_scopes, &selector_context)
    });

    // Start from the previous pass where it still applies.
    let mut styles = Vec::new();
    let mut set_flags_by_node = Vec::new();
    let mut custom_props: Vec<Variables> = Vec::new();
    let mut pseudo = PseudoStyles::empty(0);
    let mut uses: Vec<u64> = Vec::new();
    let mut inline_definitions = false;
    let mut lines = NormalLines::default();
    let mut same_fonts = true;
    if let Some(old) = reuse.as_mut().filter(|_| plan.as_ref().is_some_and(|plan| plan.usable)) {
        // Usually nobody else holds the previous styles any more.
        styles = alloc::sync::Arc::unwrap_or_clone(core::mem::take(&mut old.styles));
        set_flags_by_node = core::mem::take(&mut old.flags);
        custom_props = core::mem::take(&mut old.custom);
        pseudo = old.pseudo.take().unwrap_or(pseudo);
        uses = core::mem::take(&mut old.uses);
        inline_definitions = old.inline_definitions;
        same_fonts = old.fonts == crate::font_generation();
        if !same_fonts {
            lines.refresh(&mut styles, &mut pseudo);
        }
    }
    let known = styles.len();
    let mut replaced = Vec::new();
    styles.resize(resolved_count, default_style());
    set_flags_by_node.resize(count, 0u32);
    uses.resize(count, 0);
    pseudo.before.resize(count, None);
    pseudo.after.resize(count, None);

    // Reusable scratch buffers for per-node matching (avoids repeated alloc/free).
    let mut matches: Vec<((u32, u32, u32), usize)> = Vec::with_capacity(64);
    let mut candidates: Vec<usize> = Vec::with_capacity(128);
    let mut match_slots = vec![usize::MAX; all_rules.len()];

    // Separate storage for custom properties (--name: value).
    // Only nodes that DEFINE custom properties have non-empty entries.
    // var() references are resolved on-demand by walking the DOM parent chain,
    // eliminating the per-node clone that caused heap-stack collision on large
    // pages (~54 MiB for chip.de's 6228 nodes).
    custom_props.resize(resolved_count, Variables::default());
    let mut active_containers: Vec<ActiveContainer> = Vec::new();
    let mut containers = reuse.as_mut().map(|old| core::mem::take(&mut old.containers))
        .unwrap_or_else(|| Containers { measured: container_sizes.clone(), ..Containers::default() });
    let were_containers = core::mem::take(&mut containers.used);
    let stale = core::mem::take(&mut containers.stale);
    let mut around = (0, 0);
    // A pass without `reuse` serves as the reference for the others.
    let mut shared = reuse.is_some().then(SharedRules::default);
    let mut variable_sets = VariableSets::new();
    let mut twins = plan.as_ref().map(|_| Twins::new(dom, prepared, &rule_scopes));

    let mut unit_width = viewport_width;
    let mut below_root = false;
    for &id in &order {
        // A scrollbar that is always there takes its place from `vw` (CSS
        // Values 4, 5.1.2). The root element comes before all others.
        if !below_root && root.is_some_and(|root| dom.nodes[id].parent == Some(root)) {
            below_root = true;
            if root.is_some_and(|root| matches!(styles[root].overflow_y, OverflowVal::Scroll)) {
                unit_width = (viewport_width - dom.gutter).max(1);
                set_viewport_size(unit_width, viewport_height);
            }
        }
        #[cfg(feature = "debug_surf")]
        {
            if id < 5 || id % 1000 == 0 {
                crate::debug_surf!(
                    "[style] node {}/{} RSP=0x{:X} heap=0x{:X}",
                    id,
                    count,
                    crate::debug_rsp(),
                    crate::debug_heap_pos()
                );
            }
        }

        let node = &dom.nodes[id];
        while let Some(container) = active_containers.last() {
            if depths[id] > container.depth {
                break;
            }
            active_containers.pop();
        }
        let parent = slots.style_parent(dom, id).filter(|&parent| parent < resolved_count);
        if let (Some(plan), Some(old)) = (plan.as_mut(), reuse.as_ref()) {
            plan.subtree[id] = parent.is_some_and(|parent| plan.subtree[parent])
                || stale.contains(&id)
                // Every rem length refers to the root element.
                || Some(id) != root && root_font_size != old.root_font
                || below_root && unit_width != old.unit_width;
            plan.variables[id] = parent.map_or(0, |parent| plan.variables[parent]);
            plan.restyle[id] |= plan.subtree[id]
                || !same_fonts && (set_flags_by_node[id] & USES_FONT != 0 || old.measured.contains(&id))
                || parent.is_some_and(|parent| plan.changed[parent])
                || plan.variables[id] & uses[id] != 0;
            if !plan.restyle[id] {
                if Some(id) == root {
                    root_font_size = styles[id].font_size;
                    super::lengths::set_font_basis(super::lengths::FontBasis { root_line: styles[id].line_height, ..Default::default() });
                }
                // Do not load the styles of every node just to ask.
                debug_assert_eq!(were_containers.contains_key(&id),
                    matches!(styles[id].container_type, ContainerTypeVal::InlineSize | ContainerTypeVal::Size));
                if were_containers.contains_key(&id) {
                    push_container(&mut active_containers, depths[id], &styles[id], viewport_width, viewport_height, id, &mut containers);
                }
                continue;
            }
        }
        let size = active_containers.last().map_or((0, 0), |container| (container.inline_size, container.block_size));
        if core::mem::replace(&mut around, size) != size {
            super::lengths::set_container(size);
        }
        let twin = match (twins.as_mut(), plan.as_ref(), parent) {
            (Some(twins), Some(plan), Some(parent)) =>
                twins.find(dom, id, parent, &plan.prints[id], prepared, &rule_scopes, &selector_context, &mut candidates),
            _ => None,
        };
        if let Some(twin) = twin {
            let (style, set_flags) = (styles[twin].clone(), set_flags_by_node[twin]);
            let variables = custom_props[twin].clone();
            let old_cp = core::mem::replace(&mut custom_props[id], variables);
            uses[id] = uses[twin];
            push_container(&mut active_containers, depths[id], &style, viewport_width, viewport_height, id, &mut containers);
            if containers.used.get(&id) != containers.used.get(&twin) {
                // What is inside may look different.
                if let Some(twins) = twins.as_mut() {
                    twins.stands_for[id] = id;
                }
            }
            if let Some(plan) = plan.as_mut() {
                plan.settle(id, known, &style, &styles, set_flags == set_flags_by_node[id], || {
                    prepared.changed_variables(&old_cp, &custom_props[id])
                }, inline_definitions);
            }
            set_flags_by_node[id] = set_flags;
            let previous = core::mem::replace(&mut styles[id], style);
            if id < known && plan.as_ref().is_some_and(|plan| plan.changed[id]) {
                replaced.push((id, previous));
            }
            continue;
        }
        let old_cp = core::mem::take(&mut custom_props[id]);
        let parent_fs = parent.map_or(FontSize::MEDIUM, |pid| styles[pid].font_size);
        let available_inline_size = active_containers
            .last()
            .map(|container| container.inline_size)
            .unwrap_or(viewport_width);
        let available_block_size = active_containers
            .last()
            .map(|container| container.block_size)
            .unwrap_or(viewport_height);
        let parent_style = parent.map(|pid| &styles[pid]);

        // Phase 1: Start from UA defaults (elements) or initial values (text).
        let (mut style, mut set_flags) = match &node.node_type {
            NodeType::Element { tag, .. } => {
                let (style, flags) = ua_style_and_flags(*tag);
                (style.with_medium_borders(), flags)
            }
            NodeType::Comment(_) => {
                let mut s = default_style();
                s.display = Display::None;
                (s, 0u32)
            }
            NodeType::Text(_) => {
                let mut s = default_style();
                s.display = Display::Inline;
                (s, 0u32)
            }
        };

        if selector_state.focus_visible_node == Some(id) {
            set_rare!(style, effects, outline_width, 2);
            set_rare!(style, effects, outline_style, BorderStyleVal::Solid);
            set_rare!(style, effects, outline_color, 0xff2869db);
        }

        if dom.tag(id) == Some(Tag::Table) && dom.quirks() {
            // Text settings end at a table (HTML, 15.3.8).
            set_flags |= SET_FONT_SIZE | SET_FONT_WEIGHT | SET_FONT_STYLE | SET_FONT_VARIANT | SET_LINE_HEIGHT
                | SET_WHITE_SPACE | SET_TEXT_ALIGN;
        }

        // Seed inheritable runtime-critical values early so relative units and
        // currentColor-dependent properties see the same baseline that later
        // inheritance will preserve.
        if let Some(parent) = parent_style {
            if set_flags & SET_FONT_SIZE == 0 {
                (style.font_size, style.font_size_basis) = (parent.font_size, parent.font_size_basis);
            }
            // font-size: smaller
            if matches!(dom.tag(id), Some(Tag::Sub | Tag::Sup | Tag::Small)) {
                style.font_size = parent.font_size.part(5, 6);
                style.font_size_basis = parent.font_size_basis;
                set_flags |= SET_FONT_SIZE;
            }
            if set_flags & SET_COLOR == 0 {
                style.color = parent.color;
            }
            if set_flags & SET_FONT_WEIGHT == 0 {
                style.font_weight = parent.font_weight;
            }
            if set_flags & SET_FONT_STRETCH == 0 {
                style.font_stretch = parent.font_stretch;
            }
            if set_flags & SET_FONT_STYLE == 0 {
                style.font_style = parent.font_style;
            }
            if set_flags & SET_WRITING_MODE == 0 {
                style.writing_mode = parent.writing_mode;
            }
            if set_flags & SET_COLOR_SCHEME == 0 {
                style.color_scheme = parent.color_scheme;
            }
            if set_flags & SET_DIRECTION == 0 {
                style.direction = parent.direction;
            }
            if set_flags & SET_TEXT_ALIGN == 0 {
                style.text_align = parent.text_align;
                style.text_align_set = parent.text_align_set;
                if dom.tag(id) == Some(Tag::Table) && parent.text_align_set && moved_by_attribute(dom, id, &styles) {
                    (style.text_align, style.text_align_set) = (TextAlignVal::Left, false);
                    set_flags |= SET_TEXT_ALIGN;
                }
                if dom.tag(id) == Some(Tag::Th) && !parent.text_align_set {
                    style.text_align = TextAlignVal::Center;
                    set_flags |= SET_TEXT_ALIGN;
                }
            }
            if set_flags & SET_WHITE_SPACE == 0 {
                style.white_space = parent.white_space;
            }
            if set_flags & SET_TEXT_TRANSFORM == 0 {
                style.text_transform = parent.text_transform;
            }
            if set_flags & SET_LETTER_SPACING == 0 {
                style.letter_spacing = parent.letter_spacing;
            }
            if set_flags & SET_WORD_SPACING == 0 {
                style.word_spacing = parent.word_spacing;
            }
            if set_flags & SET_WORD_BREAK == 0 {
                style.word_break = parent.word_break;
            }
            if set_flags & SET_OVERFLOW_WRAP == 0 {
                style.overflow_wrap = parent.overflow_wrap;
            }
            if set_flags & SET_TEXT_WRAP_STYLE == 0 {
                style.balances_lines = parent.balances_lines;
            }
            inherit_text_details(&mut style, parent);
            if dom.tag(id) != Some(Tag::Table) {
                style.border_collapse = parent.border_collapse;
                (style.border_spacing_x, style.border_spacing_y) = (parent.border_spacing_x, parent.border_spacing_y);
            }
        }

        // Bullets of nested lists change with their depth.
        if dom.tag(id) == Some(Tag::Ul) {
            let mut depth = 0;
            let mut above = parent;
            while let Some(list) = above.filter(|_| depth < 2) {
                depth += matches!(dom.tag(list), Some(Tag::Ul | Tag::Ol)) as i32;
                above = dom.nodes[list].parent;
            }
            style.list_style = [ListStyle::Disc, ListStyle::Circle, ListStyle::Square][depth as usize].clone();
        }

        // Slots and shadow trees have no box of their own.
        if tag_is_slot(dom, id) || dom.is_shadow_root(id) {
            style.display = Display::Contents;
        }

        // UA override: [hidden] → display:none (per HTML spec).
        if let NodeType::Element { attrs, .. } = &node.node_type {
            if attrs
                .iter()
                .any(|a| eq_ignore_ascii_case(&a.name, "hidden"))
            {
                style.display = Display::None;
            }
        }

        // UA override: <input type="hidden"> → display:none (per HTML spec).
        if let NodeType::Element { tag, attrs, .. } = &node.node_type {
            if *tag == Tag::Input {
                if attrs.iter().any(|a| {
                    eq_ignore_ascii_case(&a.name, "type")
                        && eq_ignore_ascii_case(&a.value, "hidden")
                }) {
                    style.display = Display::None;
                }
            }
        }

        // Phase 1b: Presentational hints from HTML attributes (specificity 0,
        // per HTML spec §15.3.3). Applied after UA styles but before author rules.
        if let NodeType::Element { tag, attrs, .. } = &node.node_type {
            if let Some(dir) = dom.attr(id, "dir") {
                if dir.eq_ignore_ascii_case("rtl") {
                    style.direction = crate::style::Direction::Rtl;
                    set_flags |= SET_DIRECTION;
                } else if dir.eq_ignore_ascii_case("ltr") {
                    style.direction = crate::style::Direction::Ltr;
                    set_flags |= SET_DIRECTION;
                }
            }
            // `align` attribute on div, main, nav, header, footer, section,
            // article, aside, hgroup, address, center, p, h1-h6, blockquote,
            // figure, figcaption, details, summary, dialog, search.
            // Maps to text-align (HTML spec §15.3.3).
            apply_table_attributes(&mut style, dom, id, *tag);
            apply_embedded_attributes(&mut style, dom, id, *tag);
            if let Some(color) = dom.attr(id, "color").filter(|_| *tag == Tag::Hr).and_then(crate::css::legacy_color) {
                style.color = color;
                set_flags |= SET_COLOR;
            }
            if *tag == Tag::Svg {
                apply_drawing_size(&mut style, dom, id, parent_fs, root_font_size);
            }
            if matches!(tag, Tag::Td | Tag::Th) && dom.attr(id, "nowrap").is_some() {
                set_flags |= SET_WHITE_SPACE;
            }
            let supports_align = matches!(
                tag,
                Tag::Div
                    | Tag::Main
                    | Tag::Nav
                    | Tag::Header
                    | Tag::Footer
                    | Tag::Section
                    | Tag::Article
                    | Tag::Aside
                    | Tag::Hgroup
                    | Tag::Address
                    | Tag::Center
                    | Tag::P
                    | Tag::H1
                    | Tag::H2
                    | Tag::H3
                    | Tag::H4
                    | Tag::H5
                    | Tag::H6
                    | Tag::Blockquote
                    | Tag::Figure
                    | Tag::Figcaption
                    | Tag::Details
                    | Tag::Summary
                    | Tag::Dialog
                    | Tag::Search
                    | Tag::Td
                    | Tag::Th
                    | Tag::Tr
                    | Tag::Tbody
                    | Tag::Thead
                    | Tag::Tfoot
            );
            if supports_align {
                for a in attrs {
                    if eq_ignore_ascii_case(&a.name, "align") {
                        let val = a.value.trim();
                        let align = if val.eq_ignore_ascii_case("left") {
                            Some(TextAlignVal::Left)
                        } else if val.eq_ignore_ascii_case("right") {
                            Some(TextAlignVal::Right)
                        } else if val.eq_ignore_ascii_case("center") {
                            Some(TextAlignVal::Center)
                        } else if val.eq_ignore_ascii_case("justify") {
                            Some(TextAlignVal::Justify)
                        } else {
                            None
                        };
                        if let Some(ta) = align {
                            style.text_align = ta;
                            style.text_align_set = true;
                            set_flags |= SET_TEXT_ALIGN;
                        }
                        break;
                    }
                }
            }
        }

        // Phase 2 + 3: Apply author rules and inline styles.
        // Custom property declarations are stored in custom_props[id].
        // var() references are resolved by walking the parent chain.
        if matches!(node.node_type, NodeType::Element { .. }) {
            let mut own_props = Vec::new();
            // Variables of the shadow tree are not among the ancestors.
            let mut around = slots.slot(id);
            while let Some(above) = around.filter(|&above| above < resolved_count && !dom.is_shadow_root(above)) {
                for (name, value) in custom_props[above].iter() {
                    if own_custom_property(&own_props, name).is_none() {
                        store_custom_prop(&mut own_props, name, value);
                    }
                }
                around = slots.parent(dom, above);
            }
            if id == 0 {
                seed_registered(&prepared.registered, &mut own_props);
            }
            let mut own_props = Variables::from(own_props);
            let ancestors_cp = &custom_props[..];

            // Utility names are only hints while author CSS is missing. Once
            // available, the cascade owns breakpoints, sizing and visibility.
            if !prepared.has_utility_css {
                if let NodeType::Element { attrs, .. } = &node.node_type {
                    apply_tailwind_display_fallback(&mut style, attrs, viewport_width);
                    apply_tailwind_spacing_fallback(&mut style, attrs);
                    apply_flexbox_grid_column_fallback(&mut style, attrs, viewport_width);
                }
            }

            // Uses a cache to avoid re-parsing style="..." on every relayout.
            let inline_source = match &node.node_type {
                NodeType::Element { attrs, .. } => {
                    attrs.iter().find(|a| eq_ignore_ascii_case(&a.name, "style"))
                }
                _ => None,
            };
            let inline_decls: &[Declaration] = match inline_source {
                Some(a) => inline_style_cache[id].get_or_insert_with(|| crate::css::parse_inline_style(&a.value)),
                None => &[],
            };

            let (author_flags, inline_applied) = apply_author_rules(
                &mut style,
                parent_style,
                dom,
                id,
                &all_rules,
                &rule_scopes,
                prepared.layer_count,
                &prepared.rule_index,
                &mut candidates,
                &mut match_slots,
                &mut matches,
                parent_fs,
                root_font_size,
                &mut own_props,
                ancestors_cp,
                &mut variable_sets,
                &selector_context,
                &active_containers,
                inline_decls,
                shared.as_mut().map(|shared| (shared, &styles[..])),
            );
            set_flags |= author_flags;
            uses[id] = matches.iter().fold(references_of(inline_decls), |bits, &(_, rule)| {
                bits | prepared.rule_references[rule]
            });
            // These also decide whether the rules apply.
            for query in candidates.iter().filter_map(|&key| all_rules[prepared.rule_index.selectors[key].rule].0.container_query.as_ref()) {
                uses[id] |= query_references(query);
            }
            if slots.slot(id).is_some() {
                // Its own list repeats the values of the shadow tree.
                uses[id] = u64::MAX;
            }
            inline_definitions |= inline_decls.iter().any(|decl| definition(decl).is_some());

            // Phase 3: Inline styles that depend on nothing in the rules.
            if !inline_applied {
                let mut below = Below::wanted_by(inline_decls.iter().any(reverts_layer));
                below.enter(|| INLINE_LAYER, &style, set_flags);
                for important in [false, true] {
                    apply_decls(
                        &mut style,
                        inline_decls,
                        false,
                        important,
                        false,
                        parent_style,
                        dom,
                        id,
                        &own_props,
                        ancestors_cp,
                        parent_fs,
                        root_font_size,
                        &mut set_flags,
                        below.get(),
                    );
                }
            }
            if !prepared.registered.is_empty() {
                fix_lengths(&prepared.registered, &mut own_props, style.font_size, dom, id, ancestors_cp);
            }
            custom_props[id] = own_props;
        }

        // Wait until all declarations have run, since a later style can also
        // make a border visible.
        style.finish_borders();

        // Where scripts run, `<noscript>` stands for nothing, whatever the
        // page says about it.
        if dom.is_closed_details_content(id) || dom.tag(id) == Some(Tag::Noscript) {
            style.display = Display::None;
        }

        // (Phase 3b removed: custom properties are resolved on-demand via
        // parent chain walk, eliminating the per-node clone that caused
        // heap-stack collision on large pages.)

        // The document root chooses the default foreground for its canvas.
        // Preserve author-specified colors, including an explicit black.
        if Some(id) == root && style.color_scheme == ColorSchemeVal::Dark && set_flags & SET_COLOR == 0 {
            style.color = 0xFFFFFFFF;
            set_flags |= SET_COLOR;
        }

        if let Some(tag) = dom.tag(id) {
            settle_control_display(&mut style, tag);
        }

        // Controls with the look of the browser follow the colour scheme.
        if style.color_scheme == ColorSchemeVal::Dark
            && matches!(node.node_type, NodeType::Element { tag: Tag::Input | Tag::Button | Tag::Select | Tag::Textarea, .. })
            && style.keeps_native_look()
        {
            style.background_color = if style.background_color == 0xFFFFFFFF { 0xFF3B3B3B } else { 0xFF6B6B6B };
            if style.color == 0xFF000000 {
                style.color = 0xFFFFFFFF;
            }
        }

        // Phase 4: Inherit inheritable properties NOT explicitly set.
        if let Some(pid) = parent {
            inherit_unset(&mut style, &styles[pid], set_flags);
        }

        lines.settle(&mut style);
        style.settle();

        if Some(id) == root {
            root_font_size = style.font_size;
            super::lengths::set_font_basis(super::lengths::FontBasis { root_line: style.line_height, ..Default::default() });
        }
        push_container(&mut active_containers, depths[id], &style, viewport_width, viewport_height, id, &mut containers);
        if let Some(plan) = plan.as_mut() {
            plan.settle(id, known, &style, &styles, set_flags == set_flags_by_node[id], || {
                prepared.changed_variables(&old_cp, &custom_props[id])
            }, inline_definitions);
        }
        set_flags_by_node[id] = set_flags;
        let previous = core::mem::replace(&mut styles[id], style);
        if id < known && plan.as_ref().is_some_and(|plan| plan.changed[id]) {
            replaced.push((id, previous));
        }
    }

    super::lengths::set_container((0, 0));
    if budgeted {
        let mut hidden = default_style();
        hidden.display = Display::None;
        styles.resize(count, hidden);
        // The unresolved tail can contain parents of resolved nodes.
        inherit_unset_in_dom_order(dom, &slots, &mut styles, &set_flags_by_node, &mut lines);
    }

    crate::debug_surf!("[style] resolve_styles done: {} styles", styles.len());
    #[cfg(feature = "debug_surf")]
    crate::debug_surf!(
        "[style]   RSP=0x{:X} heap=0x{:X}",
        crate::debug_rsp(),
        crate::debug_heap_pos()
    );

    // ── Phase 7: Resolve ::before/::after pseudo-element styles ──
    let pseudo_index = prepared.pseudo_index.as_deref();
    if pseudo_index.is_none() {
        pseudo = PseudoStyles::empty(count);
    }
    let mut after_matches: Vec<RuleMatch> = Vec::with_capacity(16);
    let mut after_slots = vec![usize::MAX; all_rules.len()];
    let mut letter_matches: Vec<RuleMatch> = Vec::new();
    let mut letter_slots = vec![usize::MAX; all_rules.len()];
    let mut part_matches: Vec<RuleMatch> = Vec::new();
    // Of generated content only.
    let mut measured = reuse.as_mut().filter(|_| plan.as_ref().is_some_and(|plan| plan.usable))
        .map(|old| core::mem::take(&mut old.measured)).unwrap_or_default();
    super::lengths::take_measured();
    let mut part_slots = vec![usize::MAX; all_rules.len()];
    let mut pseudo_active_containers: Vec<ActiveContainer> = Vec::new();
    around = (0, 0);
    for &id in &order {
        while let Some(container) = pseudo_active_containers.last() {
            if depths[id] > container.depth {
                break;
            }
            pseudo_active_containers.pop();
        }
        let size = pseudo_active_containers.last().map_or((0, 0), |container| (container.inline_size, container.block_size));
        if core::mem::replace(&mut around, size) != size {
            super::lengths::set_container(size);
        }
        let node = &dom.nodes[id];
        // A first letter inherits from the innermost element around it.
        let letter_changed = plan.as_ref().is_some_and(|plan| {
            pseudo.letters.styles.get(&id).is_some_and(|&(known, _)| {
                let parent = crate::layout::letter::parent_of(dom, &styles, &pseudo, id);
                parent != known || plan.restyle[parent]
            })
        });
        // The place of a removed element may hold text now.
        if pseudo_index.is_none() || letter_changed || plan.as_ref().is_none_or(|plan| plan.restyle[id]) {
            if !pseudo.letters.styles.is_empty() {
                pseudo.letters.styles.remove(&id);
            }
            if !pseudo.parts.is_empty() {
                pseudo.parts.remove(&id);
            }
            pseudo.before[id] = None;
            pseudo.after[id] = None;
            if !pseudo.hidden.is_empty() {
                pseudo.hidden.remove(&(id, false));
                pseudo.hidden.remove(&(id, true));
            }
        }
        let (tag, attrs) = match &node.node_type {
            NodeType::Element { tag, attrs } => (*tag, attrs),
            _ => continue,
        };
        // An image with a selected source is a replaced element. It has no
        // generated child boxes, even when the source comes from picture
        // or a lazy-loading attribute instead of an explicit src.
        if tag == Tag::Img && dom.image_source(id).is_some() {
            continue;
        }
        let Some(pseudo_index) = pseudo_index else { break };
        if !letter_changed && plan.as_ref().is_some_and(|plan| !plan.restyle[id]) {
            push_container(&mut pseudo_active_containers, depths[id], &styles[id], viewport_width, viewport_height, id, &mut containers);
            continue;
        }
        // The style of a first letter also depends on what is in the element.
        let twin = twins.as_ref().map(|twins| twins.stands_for[id])
            .filter(|twin| *twin != id && !pseudo.letters.styles.contains_key(twin));
        if let Some(twin) = twin {
            uses[id] = uses[twin];
            pseudo.before[id] = pseudo.before[twin].clone();
            pseudo.after[id] = pseudo.after[twin].clone();
            if let Some(style) = pseudo.parts.get(&twin).cloned() {
                pseudo.parts.insert(id, style);
            }
            for after in [false, true] {
                if let Some(style) = pseudo.hidden.get(&(twin, after)).cloned() {
                    pseudo.hidden.insert((id, after), style);
                }
            }
            push_container(&mut pseudo_active_containers, depths[id], &styles[id], viewport_width, viewport_height, id, &mut containers);
            continue;
        }
        selector_context.candidates(dom, id, pseudo_index, &rule_scopes, true, &mut candidates);
        // Resets also write `::backdrop` and the like without an element.
        let part = parts::of(tag, &styles[id]);
        candidates.retain(|&key| {
            let item = pseudo_index.selectors[key];
            match all_rules[item.rule].0.selectors[item.branch].pseudo_element() {
                Some(PseudoElement::Before | PseudoElement::After | PseudoElement::FirstLetter) => true,
                other => other.is_some() && other == part,
            }
        });
        // Reset stylesheets often style every ::before and ::after. Only a
        // matching content declaration can generate a box in this renderer.
        if candidates.iter().any(|&key| pseudo_index.selectors[key].sets_content) {
            matches.clear();
            after_matches.clear();
            letter_matches.clear();
            part_matches.clear();
            let (mut before_content, mut after_content) = (false, false);
            for &key in &candidates {
                let item = pseudo_index.selectors[key];
                let rule = all_rules[item.rule].0;
                let sel = &rule.selectors[item.branch];
                if let Some(ref query) = rule.container_query {
                    uses[id] |= query_references(query);
                    if !container_query_matches(query, &pseudo_active_containers, &|name| custom_property_value(name, dom, id, &custom_props)) {
                        continue;
                    }
                }
                if !selector_context.matches_scoped(sel, dom, id, rule_scopes[item.rule], true) {
                    continue;
                }
                uses[id] |= prepared.rule_references[item.rule];
                match sel.pseudo_element() {
                    Some(PseudoElement::Before) => {
                        before_content |= item.sets_content;
                        record_match(&mut matches, &mut match_slots, item);
                    }
                    Some(PseudoElement::After) => {
                        after_content |= item.sets_content;
                        record_match(&mut after_matches, &mut after_slots, item);
                    }
                    Some(PseudoElement::FirstLetter) => record_match(&mut letter_matches, &mut letter_slots, item),
                    Some(_) => record_match(&mut part_matches, &mut part_slots, item),
                    None => {}
                }
            }
            if before_content {
                let made = resolve_pseudo_matches(
                    dom, id, &custom_props,
                    &styles[id],
                    &mut matches,
                    &all_rules,
                    prepared.layer_count,
                    root_font_size,
                    &rule_scopes,
                    &selector_context,
                    PseudoElement::Before,
                    &mut lines,
                );
                pseudo.store(id, false, made.map(alloc::sync::Arc::new));
            }
            if after_content {
                let made = resolve_pseudo_matches(
                    dom, id, &custom_props,
                    &styles[id],
                    &mut after_matches,
                    &all_rules,
                    prepared.layer_count,
                    root_font_size,
                    &rule_scopes,
                    &selector_context,
                    PseudoElement::After,
                    &mut lines,
                );
                pseudo.store(id, true, made.map(alloc::sync::Arc::new));
            }
            if let Some(part) = part.filter(|_| !part_matches.is_empty()) {
                let made = resolve_pseudo_matches(
                    dom, id, &custom_props,
                    &styles[id],
                    &mut part_matches,
                    &all_rules,
                    prepared.layer_count,
                    root_font_size,
                    &rule_scopes,
                    &selector_context,
                    part,
                    &mut lines,
                );
                if let Some(style) = made {
                    pseudo.parts.insert(id, alloc::sync::Arc::new(style));
                }
            }
            if !letter_matches.is_empty() {
                let parent = crate::layout::letter::parent_of(dom, &styles, &pseudo, id);
                let made = resolve_pseudo_matches(
                    dom, id, &custom_props,
                    &styles[parent],
                    &mut letter_matches,
                    &all_rules,
                    prepared.layer_count,
                    root_font_size,
                    &rule_scopes,
                    &selector_context,
                    PseudoElement::FirstLetter,
                    &mut lines,
                );
                if let Some(style) = made {
                    pseudo.letters.styles.insert(id, (parent, alloc::sync::Arc::new(style)));
                }
            }
        }
        let made = pseudo.before[id].is_some() || pseudo.after[id].is_some()
            || pseudo.parts.contains_key(&id) || pseudo.letters.styles.contains_key(&id);
        if made && super::lengths::take_measured() {
            measured.insert(id);
        } else if !measured.is_empty() {
            measured.remove(&id);
        }
        push_container(&mut pseudo_active_containers, depths[id], &styles[id], viewport_width, viewport_height, id, &mut containers);
    }

    super::lengths::set_container((0, 0));
    crate::layout::letter::find_all(dom, &styles, &mut pseudo);

    if let (Some(plan), Some(old)) = (plan, reuse) {
        old.viewport = (viewport_width, viewport_height);
        old.state = *selector_state;
        old.hosts = prepared.runs.iter().filter_map(|run| match *rule_scopes.get(run.start)? {
            RuleScope::Shadow(root) => Some((root, dom.nodes[root].parent?)),
            _ => None,
        }).collect();
        old.scopes = rule_scopes;
        old.replaced = plan.usable.then_some(replaced);
        old.other_lines = !same_fonts;
        old.fonts = crate::font_generation();
        old.prints = plan.prints;
        old.near = plan.near;
        old.formless = plan.formless;
        old.anchored = plan.anchored;
        old.tokens = plan.tokens;
        old.flags = set_flags_by_node;
        old.custom = custom_props;
        old.uses = uses;
        old.inline_definitions = inline_definitions;
        old.pseudo = Some(pseudo.clone());
        old.root_font = root_font_size;
        old.containers = containers;
        old.unit_width = unit_width;
        old.measured = measured;
    }
    (styles, pseudo)
}

/// All nodes below `count`, parents first. Detached trees follow the document.
/// All nodes, each before those inside it, and the depth of every node.
fn tree_order(dom: &Dom, slots: &crate::layout::flat::Slots, count: usize) -> (Vec<NodeId>, Vec<u32>) {
    let mut order = Vec::with_capacity(count);
    let mut depths = vec![0; dom.nodes.len()];
    let mut seen = vec![false; dom.nodes.len()];
    let mut stack = Vec::new();
    // The second round covers nodes missing from their parent's child list.
    for attached in [false, true] {
        for root in 0..dom.nodes.len() {
            if seen[root] || dom.nodes[root].parent.is_some() != attached {
                continue;
            }
            stack.push((root, 0));
            while let Some((id, depth)) = stack.pop() {
                if core::mem::replace(&mut seen[id], true) {
                    continue;
                }
                if id < count {
                    order.push(id);
                }
                depths[id] = depth;
                let children = dom.nodes[id].children.iter().rev().copied();
                if slots.is_empty() {
                    stack.extend(children.filter(|&child| dom.nodes.get(child).is_some_and(|node| node.parent == Some(id)))
                        .map(|child| (child, depth + 1)));
                    continue;
                }
                stack.extend(slots.nodes(id).iter().rev().map(|&node| (node, depth + 1)));
                stack.extend(children.filter(|&child| {
                    dom.nodes.get(child).is_some() && slots.parent(dom, child) == Some(id)
                }).map(|child| (child, depth + 1)));
            }
        }
    }
    (order, depths)
}

fn apply_author_rules(
    style: &mut ComputedStyle,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: NodeId,
    all_rules: &[(&Rule, usize)],
    rule_scopes: &[RuleScope],
    layer_count: usize,
    rule_index: &RuleIndex,
    candidates: &mut Vec<usize>,
    match_slots: &mut [usize],
    matches: &mut Vec<((u32, u32, u32), usize)>,
    parent_fs: FontSize,
    root_fs: FontSize,
    own: &mut Variables,
    ancestors_cp: &[Variables],
    variable_sets: &mut VariableSets,
    selector_state: &SelectorContext,
    active_containers: &[ActiveContainer],
    inline: &[Declaration],
    mut shared: Option<(&mut SharedRules, &[ComputedStyle])>,
) -> (u32, bool) {
    // Reuse the caller's matches buffer (avoids alloc/free per node).
    matches.clear();

    // Use the rule index to get only candidate rules for this node's tag/id/classes.
    let node = &dom.nodes[node_id];
    let (tag, attrs) = match &node.node_type {
        NodeType::Element { tag, attrs } => (tag, attrs),
        _ => return (0, true),
    };
    selector_state.candidates(dom, node_id, rule_index, rule_scopes, true, candidates);
    // The reference pass has no `shared`. It also proves the index itself.
    #[cfg(feature = "host")]
    if shared.is_none() && node_id % 16 == 0 {
        let mut found = candidates.clone();
        found.sort_unstable();
        for (key, item) in rule_index.selectors.iter().enumerate() {
            let selector = &all_rules[item.rule].0.selectors[item.branch];
            if found.binary_search(&key).is_err()
                && selector_state.matches_scoped(selector, dom, node_id, rule_scopes[item.rule], false)
            {
                std::eprintln!("[style] index misses a selector of rule {} for node {node_id}", item.rule);
                assert!(!cfg!(test), "the rule index misses a selector");
            }
        }
    }
    let mut phases = 0;
    let mut defining = Vec::new();

    for &key in candidates.iter() {
        let item = rule_index.selectors[key];
        let rule = all_rules[item.rule].0;
        if let Some(ref query) = rule.container_query {
            let value_of = |name: &str| custom_property_value(name, dom, node.parent?, ancestors_cp);
            if !container_query_matches(query, active_containers, &value_of) {
                continue;
            }
        }
        let sel = &rule.selectors[item.branch];
        if selector_state.matches_scoped(sel, dom, node_id, rule_scopes[item.rule], false) {
            phases |= item.phases;
            if item.phases & (CUSTOM_NORMAL | CUSTOM_IMPORTANT) != 0 {
                defining.push(item.rule);
            }
            record_match(matches, match_slots, item);
        }
    }

    // Lists repeat elements that match the same rules under equal parents.
    // Scoped rules also compare distances, so their order may differ.
    let parent = node.parent.filter(|_| parent_style.is_some());
    // Inline declarations usually follow the rules. They take part in the
    // cascade when they change what the rules refer to, or can lose to them.
    let mixed = !inline.is_empty()
        && (phases & (IMPORTANT | CUSTOM_IMPORTANT) != 0
            || inline.iter().any(|decl| {
                is_basis(&decl.property) || in_lines(decl) || matches!(decl.property, Property::CustomProperty(_))
            }));
    let inline = if mixed { inline } else { &[] };
    // The size in the markup of a drawing can follow the font of the rules.
    let sized_by_font = *tag == Tag::Svg && ["width", "height"].iter().any(|name| {
        dom.attr(node_id, name).is_some_and(|text| {
            let text = text.trim_end();
            text.ends_with(|end: char| end.is_ascii_alphabetic()) && !text.ends_with("px")
        })
    });
    if matches.is_empty() || mixed || sized_by_font || !selector_state.scopes.is_empty() {
        shared = None;
    }
    let lines = phases & LINES != 0 || inline.iter().any(in_lines);
    let mut environment = custom_property_environment(dom, node.parent, ancestors_cp);
    if let Some(container) = active_containers.last() {
        environment = mix(mix(mix(1, environment as u64), container.inline_size as u64), container.block_size as u64) as usize;
    }
    let mut key = 0;
    if let Some((known, styles)) = &shared {
        key = matches.iter().fold(environment as u64, |hash, &(rank, rule)| {
            mix(mix(hash, rule as u64), u64::from(rank.1) << 32 | u64::from(rank.2))
        });
        if let Some(entry) = known.0.get(&key) {
            if entry.matches == *matches
                && entry.environment == environment
                && entry.font_sizes == (parent_fs, root_fs)
                && match (entry.parent, parent) {
                    (Some(a), Some(b)) => a == b || styles[a] == styles[b],
                    (a, b) => a == b,
                }
                && entry.before == *style
            {
                style.clone_from(&entry.after);
                own.clone_from(&entry.custom);
                return (entry.set_flags, false);
            }
        }
    }
    let before = shared.is_some().then(|| (matches.clone(), style.clone()));

    let mut set_flags: u32 = 0;

    // Sort only when crossing layer order. Without @layer both importance
    // levels have the same ordering. Resolve custom properties before use.
    let mut sorted = None;
    let mut sort = |matches: &mut Vec<RuleMatch>, important: bool| {
        let reversed = important && (layer_count != 0 || !selector_state.scopes.is_empty());
        if sorted != Some(reversed) {
            sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_state, dom, node_id);
            sorted = Some(reversed);
        }
    };
    if mixed || !defining.is_empty() {
        // The variables follow from the rules that set some, in their order.
        // Components repeat long lists of them on every instance.
        let mut order = Vec::with_capacity(defining.len() * 2);
        for important in [false, true] {
            sort(matches, important);
            order.extend(matches.iter().map(|&(_, rule)| (rule, important)).filter(|(rule, _)| defining.contains(rule)));
            if mixed {
                order.push((usize::MAX, important));
            }
        }
        let plain = own.is_empty() && !mixed;
        if let Some(known) = variable_sets.get(&order).filter(|_| plain) {
            own.clone_from(known);
        } else {
            let mut list = own.to_vec();
            for &(rule, important) in &order {
                let declarations = all_rules.get(rule).map_or(inline, |(rule, _)| &rule.declarations[..]);
                apply_custom_props_from_decls(declarations, important, &mut list);
            }
            *own = list.into();
            if plain {
                variable_sets.insert(order, own.clone());
            }
        }
    }
    let mut below = Below::wanted_by(phases & REVERTS != 0 || inline.iter().any(reverts_layer));
    for (phase, important) in [
        (BASIS_NORMAL, false),
        (BASIS_IMPORTANT, true),
        (NORMAL, false),
        (IMPORTANT, true),
    ] {
        if phase == NORMAL {
            fit_monospace_size(style, parent_style, &mut set_flags);
            if sized_by_font {
                apply_drawing_size(style, dom, node_id, parent_fs, root_fs);
            }
            if lines {
                super::lengths::set_font_basis(super::lengths::FontBasis {
                    line: parent_style.map_or(0, |parent| parent.line_height),
                    ..super::lengths::font_basis()
                });
                let mut order = Vec::with_capacity(matches.len() * 2 + 2);
                for important in [false, true] {
                    sort(matches, important);
                    order.extend(matches.iter().map(|&(_, rule)| (&all_rules[rule].0.declarations[..], important)));
                    order.push((inline, important));
                }
                let basis = coming_font_basis(
                    style,
                    order.iter().flat_map(|&(list, important)| list.iter().map(move |decl| (decl, important))),
                    parent_style, dom, node_id, own, ancestors_cp, root_fs,
                );
                super::lengths::set_font_basis(basis);
                set_flags |= USES_FONT;
            }
        }
        if phases & phase == 0 && !mixed {
            continue;
        }
        sort(matches, important);
        below.restart();
        let rules = matches.iter().map(|&(_, idx)| (Some(idx), &all_rules[idx].0.declarations[..]));
        for (rule, declarations) in rules.chain(core::iter::once((None, inline))) {
            below.enter(|| rule.map_or(INLINE_LAYER, |idx| (
                scope_rank(rule_scopes[idx], selector_state, dom, node_id, important),
                cascade_layer_key(all_rules[idx].0.layer_index, important, layer_count),
            )), style, set_flags);
            apply_decls(
                style,
                declarations,
                rule.is_some_and(|idx| rule_scopes[idx] == RuleScope::UserAgent),
                important,
                phase == BASIS_NORMAL || phase == BASIS_IMPORTANT,
                parent_style,
                dom,
                node_id,
                own,
                ancestors_cp,
                parent_fs,
                root_fs,
                &mut set_flags,
                below.get(),
            );
        }
    }
    if lines {
        super::lengths::set_font_basis(super::lengths::FontBasis { line: 0, zero: 0, ..super::lengths::font_basis() });
    }
    // Generated content can read attributes of this very element.
    if let (Some((known, _)), Some((matches, before))) = (shared, before) {
        if style.generated.content.is_none() && style.generated.content_url.is_none() {
            known.0.insert(key, SharedRule {
                matches, environment, parent, font_sizes: (parent_fs, root_fs),
                before, after: style.clone(), custom: own.clone(), set_flags,
            });
        }
    }
    (set_flags, mixed)
}

/// Controls are never split into lines or taken apart as tables, whatever the
/// page says. https://drafts.csswg.org/css-tables-3/#fixup-algorithm
fn settle_control_display(style: &mut ComputedStyle, tag: Tag) {
    let part = style.table_part;
    match tag {
        // The parts of these controls are never parts of the line.
        Tag::Button | Tag::Select if style.display == Display::Inline => style.display = Display::InlineBlock,
        Tag::Input | Tag::Select | Tag::Textarea | Tag::Button if !matches!(part, TablePart::None | TablePart::Table) => {
            (style.display, style.table_part) = (Display::InlineBlock, TablePart::None);
        }
        // A fieldset lays out its legend itself.
        Tag::Fieldset if part == TablePart::Table => style.table_part = TablePart::None,
        _ => {}
    }
}

/// The font family `monospace` alone has a default size of 13 pixels instead
/// of 16. Lengths of the page are not affected.
fn fit_monospace_size(style: &mut ComputedStyle, parent: Option<&ComputedStyle>, set_flags: &mut u32) {
    let monospace = |style: &ComputedStyle| style.font_family.as_deref()
        .is_some_and(|family| family.trim().eq_ignore_ascii_case("monospace"));
    let before = parent.is_some_and(monospace);
    let now = if *set_flags & SET_FONT_FAMILY != 0 { monospace(style) } else { before };
    let basis = style.font_size_basis;
    if basis == FontSizeBasis::OwnKeyword {
        style.font_size_basis = FontSizeBasis::Keyword;
    }
    let (size, scaled) = match basis {
        FontSizeBasis::Length => return,
        FontSizeBasis::OwnKeyword if now => (style.font_size, true),
        FontSizeBasis::Keyword if now != before => (style.font_size, now),
        _ => return,
    };
    style.font_size = if scaled { size.part(13, 16) } else { size.part(16, 13) };
    *set_flags |= SET_FONT_SIZE;
}

/// Custom properties by the rules that set them, each with its importance.
type VariableSets = BTreeMap<Vec<(usize, bool)>, Variables>;

/// Results of applying author rules, for reuse within one pass.
#[derive(Default)]
struct SharedRules(BTreeMap<u64, SharedRule>);

/// Everything the application of matched rules reads, and what came out.
struct SharedRule {
    matches: Vec<((u32, u32, u32), usize)>,
    environment: usize,
    parent: Option<NodeId>,
    font_sizes: (FontSize, FontSize),
    before: ComputedStyle,
    after: ComputedStyle,
    custom: Variables,
    set_flags: u32,
}

fn tag_is_slot(dom: &Dom, id: NodeId) -> bool {
    dom.tag(id) == Some(Tag::Unknown) && dom.raw_tag_name(id) == Some("slot")
}

/// The number an attribute starts with.
fn number_attribute(dom: &Dom, id: NodeId, name: &str) -> Option<i32> {
    let text = dom.attr(id, name)?.trim();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    text[..digits].parse().ok().filter(|&value| value < 1 << 20)
}

/// `width` and `height` of an outer `<svg>` are properties written as
/// attributes: any length, and pixels without a unit (SVG 2, 7.2).
fn apply_drawing_size(style: &mut ComputedStyle, dom: &Dom, id: NodeId, parent_fs: FontSize, root_fs: FontSize) {
    for name in ["width", "height"] {
        let Some(text) = dom.attr(id, name).map(str::trim).filter(|text| !text.is_empty()) else { continue };
        let plain = text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.');
        let unit = if plain { "px" } else { "" };
        for declaration in crate::css::parse_inline_style(&alloc::format!("{name}:{text}{unit}")) {
            apply_declaration(style, &declaration, None, parent_fs, root_fs);
        }
    }
}

/// Presentational hints of embedded content,
/// https://html.spec.whatwg.org/#attributes-for-embedded-content-and-images
fn apply_embedded_attributes(style: &mut ComputedStyle, dom: &Dom, id: NodeId, tag: Tag) {
    if !matches!(tag, Tag::Img | Tag::Iframe | Tag::Video | Tag::Embed | Tag::Object) {
        return;
    }
    let sized = dom.image_dimensions(id);
    let percent = |name: &str| dom.attr(sized, name).is_some_and(|text| text.trim().ends_with('%'));
    if let Some(width) = number_attribute(dom, sized, "width") {
        if percent("width") { style.width_pct = Some(width * 100) } else { style.width = Some(width) }
    }
    if let Some(height) = number_attribute(dom, sized, "height") {
        if percent("height") { style.height_pct = Some(height * 100) } else { style.height = Some(height) }
    }
    if tag == Tag::Video {
        return;
    }
    if let Some(space) = number_attribute(dom, id, "hspace") {
        (style.margin_left, style.margin_right) = (space, space);
    }
    if let Some(space) = number_attribute(dom, id, "vspace") {
        (style.margin_top, style.margin_bottom) = (space, space);
    }
    match dom.attr(id, "align").map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("left") => style.float = FloatVal::Left,
        Some(value) if value.eq_ignore_ascii_case("right") => style.float = FloatVal::Right,
        Some(value) if value.eq_ignore_ascii_case("top") => style.vertical_align = VerticalAlign::Top,
        Some(value) if value.eq_ignore_ascii_case("middle") => style.vertical_align = VerticalAlign::Middle,
        _ => {}
    }
    if let Some(width) = number_attribute(dom, id, "border").filter(|&width| width > 0 && tag == Tag::Img) {
        let side = BorderSide { width, style: BorderStyleVal::Solid, color: 0xFF000000 };
        style.border_color = side.color;
        (style.border_top, style.border_right) = (side, side);
        (style.border_bottom, style.border_left) = (side, side);
    }
}

/// Whether `<center>` or the `align` attribute gives this place its alignment.
/// They move a table as a whole and leave its text alone,
/// https://html.spec.whatwg.org/#align-descendants
fn moved_by_attribute(dom: &Dom, id: NodeId, styles: &[ComputedStyle]) -> bool {
    let mut above = dom.nodes[id].parent;
    while let Some(id) = above {
        if dom.tag(id) == Some(Tag::Center) || dom.attr(id, "align").is_some() {
            return true;
        }
        above = dom.nodes[id].parent;
        // The one that sets it in a stylesheet is where the search ends.
        if !above.is_some_and(|parent| styles[parent].text_align == styles[id].text_align && styles[parent].text_align_set) {
            return false;
        }
    }
    false
}

/// Presentational hints of table elements,
/// https://html.spec.whatwg.org/#tables-2
fn apply_table_attributes(style: &mut ComputedStyle, dom: &Dom, id: NodeId, tag: Tag) {
    let cell = matches!(tag, Tag::Td | Tag::Th);
    let row = matches!(tag, Tag::Tr | Tag::Thead | Tag::Tbody | Tag::Tfoot);
    if !cell && !row && !matches!(tag, Tag::Table | Tag::Col | Tag::Colgroup) {
        return;
    }
    let number = |node: NodeId, name: &str| number_attribute(dom, node, name);
    let percent = |name: &str| dom.attr(id, name).is_some_and(|text| text.trim().ends_with('%'));
    if let Some(width) = number(id, "width").filter(|&width| width > 0 && !row) {
        if percent("width") {
            style.width_pct = Some(width * 100);
        } else {
            style.width = Some(width);
        }
    }
    if let Some(height) = number(id, "height").filter(|&height| height > 0) {
        if percent("height") {
            style.height_pct = Some(height * 100);
        } else {
            style.height = Some(height);
        }
    }
    if let Some(color) = dom.attr(id, "bgcolor").and_then(crate::css::legacy_color) {
        style.background_color = color;
        style.background_color_specified = true;
    }
    match dom.attr(id, "valign").map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("top") => style.vertical_align = VerticalAlign::Top,
        Some(value) if value.eq_ignore_ascii_case("middle") => style.vertical_align = VerticalAlign::Middle,
        Some(value) if value.eq_ignore_ascii_case("bottom") => style.vertical_align = VerticalAlign::Bottom,
        Some(value) if value.eq_ignore_ascii_case("baseline") => style.vertical_align = VerticalAlign::Baseline,
        _ => {}
    }
    let line = |width, line_style| BorderSide { width, style: line_style, color: 0xFF808080 };
    let mut frame = None;
    if tag == Tag::Table {
        if let Some(spacing) = number(id, "cellspacing") {
            (style.border_spacing_x, style.border_spacing_y) = (spacing, spacing);
        }
        // Without a number the attribute means one pixel.
        if let Some(border) = dom.attr(id, "border") {
            let width = if border.trim().is_empty() { 1 } else { number(id, "border").unwrap_or(1) };
            frame = (width > 0).then(|| line(width, BorderStyleVal::Outset));
        }
        match dom.attr(id, "align").map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("center") =>
                (style.margin_left_auto, style.margin_right_auto) = (true, true),
            Some(value) if value.eq_ignore_ascii_case("left") => style.float = FloatVal::Left,
            Some(value) if value.eq_ignore_ascii_case("right") => style.float = FloatVal::Right,
            _ => {}
        }
    }
    if cell {
        if dom.attr(id, "nowrap").is_some() {
            style.white_space = WhiteSpace::Nowrap;
        }
        let mut above = dom.nodes[id].parent;
        for _ in 0..3 {
            above = above.filter(|&node| dom.tag(node) != Some(Tag::Table)).and_then(|node| dom.nodes[node].parent).or(above);
        }
        if let Some(table) = above.filter(|&node| dom.tag(node) == Some(Tag::Table)) {
            if let Some(padding) = number(table, "cellpadding") {
                (style.padding_top, style.padding_right) = (padding, padding);
                (style.padding_bottom, style.padding_left) = (padding, padding);
            }
            if dom.attr(table, "border").is_some() && number(table, "border") != Some(0) {
                frame = Some(line(1, BorderStyleVal::Inset));
            }
        }
    }
    if let Some(side) = frame {
        style.border_color = side.color;
        (style.border_top, style.border_right) = (side, side);
        (style.border_bottom, style.border_left) = (side, side);
    }
}

/// The nearest ancestor that defines custom properties. All of its
/// descendants up to the next such element see the same values.
fn custom_property_environment(
    dom: &Dom,
    mut node: Option<NodeId>,
    ancestors_cp: &[Variables],
) -> usize {
    while let Some(id) = node {
        if ancestors_cp.get(id).is_some_and(|own| !own.is_empty()) {
            return id;
        }
        node = dom.nodes[id].parent;
    }
    usize::MAX
}

fn apply_tailwind_display_fallback(
    style: &mut ComputedStyle,
    attrs: &[crate::dom::Attr],
    viewport_width: i32,
) {
    let Some(class_attr) = attrs
        .iter()
        .find(|a| eq_ignore_ascii_case(&a.name, "class"))
    else {
        return;
    };

    let mut base_display = None;
    let mut sm_display = None;
    let mut md_display = None;
    let mut lg_display = None;
    let mut xl_display = None;
    let mut xxl_display = None;
    let mut max_sm_display = None;
    let mut max_md_display = None;
    let mut max_lg_display = None;
    let mut max_xl_display = None;

    for class_name in class_attr.value.split_ascii_whitespace() {
        let mut matched_prefix = None;
        let mut utility = class_name;
        if let Some((prefix, rest)) = class_name.split_once(':') {
            matched_prefix = Some(prefix);
            utility = rest.rsplit(':').next().unwrap_or(rest);
        }
        let Some(display) = tailwind_display_utility(utility) else {
            continue;
        };
        match matched_prefix {
            Some("sm") => sm_display = Some(display),
            Some("md") => md_display = Some(display),
            Some("lg") => lg_display = Some(display),
            Some("xl") => xl_display = Some(display),
            Some("2xl") => xxl_display = Some(display),
            Some("max-sm") => max_sm_display = Some(display),
            Some("max-md") => max_md_display = Some(display),
            Some("max-lg") => max_lg_display = Some(display),
            Some("max-xl") => max_xl_display = Some(display),
            None => base_display = Some(display),
            _ => {}
        }
    }

    let mut display = base_display;
    if viewport_width >= 640 {
        display = sm_display.or(display);
    } else {
        display = max_sm_display.or(display);
    }
    if viewport_width >= 768 {
        display = md_display.or(display);
    } else {
        display = max_md_display.or(display);
    }
    if viewport_width >= 1024 {
        display = lg_display.or(display);
    } else {
        display = max_lg_display.or(display);
    }
    if viewport_width >= 1280 {
        display = xl_display.or(display);
    } else {
        display = max_xl_display.or(display);
    }
    if viewport_width >= 1536 {
        display = xxl_display.or(display);
    }
    if let Some(display) = display {
        style.display = display;
    }
}

fn tailwind_display_utility(class_name: &str) -> Option<Display> {
    match class_name {
        "hidden" => Some(Display::None),
        "block" => Some(Display::Block),
        "inline" => Some(Display::Inline),
        "inline-block" => Some(Display::InlineBlock),
        // Approximate CSS table wrappers as block boxes until the layout
        // engine has full CSS table display support.  This is especially
        // important for the ubiquitous clearfix idiom
        // `::after { display: table; clear: both; content: "" }`.
        "table" => Some(Display::Block),
        "inline-table" => Some(Display::InlineBlock),
        "flex" => Some(Display::Flex),
        "inline-flex" => Some(Display::InlineFlex),
        "grid" => Some(Display::Grid),
        "inline-grid" => Some(Display::InlineGrid),
        "flow-root" => Some(Display::FlowRoot),
        "contents" => Some(Display::Contents),
        _ => None,
    }
}

fn apply_tailwind_spacing_fallback(style: &mut ComputedStyle, attrs: &[crate::dom::Attr]) {
    let Some(class_attr) = attrs
        .iter()
        .find(|a| eq_ignore_ascii_case(&a.name, "class"))
    else {
        return;
    };

    for class_name in class_attr.value.split_ascii_whitespace() {
        let utility = class_name.rsplit(':').next().unwrap_or(class_name);

        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("gap-")) {
            style.row_gap = px;
            style.column_gap = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("gap-x-")) {
            style.column_gap = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("gap-y-")) {
            style.row_gap = px;
            continue;
        }

        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("p-")) {
            style.padding_top = px;
            style.padding_right = px;
            style.padding_bottom = px;
            style.padding_left = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("px-")) {
            style.padding_left = px;
            style.padding_right = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("py-")) {
            style.padding_top = px;
            style.padding_bottom = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("pt-")) {
            style.padding_top = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("pr-")) {
            style.padding_right = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("pb-")) {
            style.padding_bottom = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("pl-")) {
            style.padding_left = px;
            continue;
        }

        if utility == "mx-auto" {
            style.margin_left_auto = true;
            style.margin_right_auto = true;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("m-")) {
            style.margin_top = px;
            style.margin_right = px;
            style.margin_bottom = px;
            style.margin_left = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("mx-")) {
            style.margin_left = px;
            style.margin_right = px;
            style.margin_left_auto = false;
            style.margin_right_auto = false;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("my-")) {
            style.margin_top = px;
            style.margin_bottom = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("mt-")) {
            style.margin_top = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("mr-")) {
            style.margin_right = px;
            style.margin_right_auto = false;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("mb-")) {
            style.margin_bottom = px;
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("ml-")) {
            style.margin_left = px;
            style.margin_left_auto = false;
            continue;
        }

        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("w-")) {
            style.width = Some(px);
            style.width_pct = None;
            set_rare!(style, mixed, width_calc, None);
            continue;
        }
        if let Some(px) = tailwind_spacing_value(utility.strip_prefix("h-")) {
            style.height = Some(px);
            style.height_pct = None;
            set_rare!(style, mixed, height_calc, None);
            continue;
        }
        if let Some(px) = tailwind_max_width_value(utility) {
            style.max_width = Some(px);
            set_rare!(style, mixed, max_width_calc, None);
        }
    }
}

fn tailwind_spacing_value(rest: Option<&str>) -> Option<i32> {
    let rest = rest?;
    match rest {
        "px" => return Some(1),
        "0" => return Some(0),
        "0.5" => return Some(2),
        "1" => return Some(4),
        "1.5" => return Some(6),
        "2" => return Some(8),
        "2.5" => return Some(10),
        "3" => return Some(12),
        "3.5" => return Some(14),
        "4" => return Some(16),
        "5" => return Some(20),
        "6" => return Some(24),
        "7" => return Some(28),
        "8" => return Some(32),
        "9" => return Some(36),
        "10" => return Some(40),
        "11" => return Some(44),
        "12" => return Some(48),
        "14" => return Some(56),
        "16" => return Some(64),
        "20" => return Some(80),
        "24" => return Some(96),
        "28" => return Some(112),
        "32" => return Some(128),
        _ => {}
    }
    None
}

fn tailwind_max_width_value(class_name: &str) -> Option<i32> {
    match class_name {
        "max-w-xs" => Some(320),
        "max-w-sm" => Some(384),
        "max-w-md" => Some(448),
        "max-w-lg" => Some(512),
        "max-w-xl" => Some(576),
        "max-w-2xl" => Some(672),
        "max-w-3xl" => Some(768),
        "max-w-4xl" => Some(896),
        "max-w-5xl" => Some(1024),
        "max-w-6xl" => Some(1152),
        "max-w-7xl" => Some(1280),
        _ => None,
    }
}

fn apply_flexbox_grid_column_fallback(
    style: &mut ComputedStyle,
    attrs: &[crate::dom::Attr],
    viewport_width: i32,
) {
    let Some(class_attr) = attrs
        .iter()
        .find(|a| eq_ignore_ascii_case(&a.name, "class"))
    else {
        return;
    };

    let mut base: Option<i32> = None;
    let mut sm: Option<i32> = None;
    let mut md: Option<i32> = None;
    let mut lg: Option<i32> = None;
    let mut xl: Option<i32> = None;

    for class_name in class_attr.value.split_ascii_whitespace() {
        if let Some(cols) = parse_fb_col_class(class_name, "fb-col-") {
            base = Some(cols);
            continue;
        }
        if let Some(cols) = parse_fb_col_class(class_name, "fb-col-sm-") {
            sm = Some(cols);
            continue;
        }
        if let Some(cols) = parse_fb_col_class(class_name, "fb-col-md-") {
            md = Some(cols);
            continue;
        }
        if let Some(cols) = parse_fb_col_class(class_name, "fb-col-lg-") {
            lg = Some(cols);
            continue;
        }
        if let Some(cols) = parse_fb_col_class(class_name, "fb-col-xl-") {
            xl = Some(cols);
        }
    }

    let mut cols = base;
    if viewport_width >= 660 {
        cols = sm.or(md).or(cols);
    }
    if viewport_width >= 1000 {
        cols = lg.or(cols);
    }
    if viewport_width >= 1200 {
        cols = xl.or(cols);
    }

    let Some(cols) = cols else {
        return;
    };
    let pct = ((cols.clamp(1, 12) as i64 * 10000 + 6) / 12) as i32;
    style.width = None;
    set_rare!(style, mixed, width_calc, None);
    style.width_pct = Some(pct);
}

fn parse_fb_col_class(class_name: &str, prefix: &str) -> Option<i32> {
    let rest = class_name.strip_prefix(prefix)?;
    if rest.is_empty() || rest.as_bytes().iter().any(|b| !b.is_ascii_digit()) {
        return None;
    }
    let cols = rest.parse::<i32>().ok()?;
    if (1..=12).contains(&cols) {
        Some(cols)
    } else {
        None
    }
}

/// The custom properties an element sets itself. Scripts and later passes
/// share them.
#[derive(Clone, Debug, Default)]
pub struct Variables(Option<alloc::sync::Arc<[(String, String)]>>);

impl From<Vec<(String, String)>> for Variables {
    fn from(list: Vec<(String, String)>) -> Self {
        Self((!list.is_empty()).then(|| list.into()))
    }
}

impl core::ops::Deref for Variables {
    type Target = [(String, String)];
    fn deref(&self) -> &Self::Target {
        self.0.as_deref().unwrap_or(&[])
    }
}

impl PartialEq for Variables {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => alloc::sync::Arc::ptr_eq(a, b) || a == b,
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}

impl Eq for Variables {}

/// Computed value of a custom property. None if it has none.
pub(crate) fn custom_property_value(name: &str, dom: &Dom, node: NodeId, all: &[Variables]) -> Option<String> {
    let own = all.get(node).map_or(&[][..], |own| own);
    let (value, owner) = lookup_custom_property(name, own, dom, node, all)
        .filter(|(value, _)| !custom_property_is_wide_keyword(value))?;
    resolve_property_vars(name, value, dom, owner, if owner == node { own } else { &all[owner] }, all).map(|value| String::from(value.trim()))
}

/// Store a custom property in a node's custom property list.
fn store_custom_prop(cp: &mut Vec<(String, String)>, name: &str, val: &str) {
    // Themes redefine hundreds of names. Sort a long list as soon as it gets
    // there and keep it sorted, as lookups from descendants expect.
    if cp.len() >= SORTED_CUSTOM_PROPERTIES {
        match cp.binary_search_by(|(key, _)| key.as_str().cmp(name)) {
            Ok(index) => cp[index].1 = String::from(val),
            Err(index) => cp.insert(index, (String::from(name), String::from(val))),
        }
    } else if let Some(existing) = cp.iter_mut().find(|(k, _)| k == name) {
        existing.1 = String::from(val);
    } else {
        cp.push((String::from(name), String::from(val)));
        if cp.len() == SORTED_CUSTOM_PROPERTIES {
            cp.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
    }
}

fn custom_property_value_to_string(value: &CssValue) -> Option<String> {
    match value {
        CssValue::Keyword(s) | CssValue::ViewportMath(s) => Some(s.clone()),
        CssValue::Color(c) => {
            let a = (c >> 24) & 0xff;
            let r = (c >> 16) & 0xff;
            let g = (c >> 8) & 0xff;
            let b = c & 0xff;
            if a == 255 {
                Some(format!("#{:02x}{:02x}{:02x}", r, g, b))
            } else {
                Some(format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a))
            }
        }
        CssValue::Length(v, unit) => Some(format!("{}{}", *v as f32 / 100.0, unit_suffix(*unit))),
        CssValue::Percentage(v) => Some(format!("{}%", *v as f32 / 100.0)),
        CssValue::Number(v) => Some(format!("{}", *v as f32 / 100.0)),
        CssValue::Auto => Some(String::from("auto")),
        CssValue::None => Some(String::from("none")),
        CssValue::Inherit => Some(String::from("inherit")),
        CssValue::CurrentColor => Some(String::from("currentColor")),
        CssValue::Calc(px, pct) => {
            Some(format!("calc({}px + {}%)", *px as f32 / 100.0, *pct as f32 / 100.0))
        }
        CssValue::Var(name, fallback) => {
            let mut out = String::from("var(");
            out.push_str(name);
            if let Some(fallback) = fallback {
                if let Some(fallback_text) = custom_property_value_to_string(fallback) {
                    out.push_str(", ");
                    out.push_str(&fallback_text);
                }
            }
            out.push(')');
            Some(out)
        }
    }
}

fn unit_suffix(unit: Unit) -> &'static str {
    match unit {
        Unit::Px => "px",
        Unit::Em => "em",
        Unit::Rem => "rem",
        Unit::In => "in",
        Unit::Cm => "cm",
        Unit::Mm => "mm",
        Unit::Pt => "pt",
        Unit::Pc => "pc",
        Unit::Q => "q",
        Unit::Percent => "%",
        Unit::Fr => "fr",
        Unit::Vw => "vw",
        Unit::Vh => "vh",
        Unit::Vmin => "vmin",
        Unit::Vmax => "vmax",
    }
}

// Small local lists stay linear to avoid sorting overhead.
const SORTED_CUSTOM_PROPERTIES: usize = 32;

/// The bits of all names that two sorted lists do not agree on.
fn differing_names(old: &[(String, String)], new: &[(String, String)], bit: impl Fn(&str) -> u64) -> u64 {
    use core::cmp::Ordering::{Greater, Less};
    let (mut a, mut b, mut bits) = (0, 0, 0);
    while a < old.len() || b < new.len() {
        let order = match (old.get(a), new.get(b)) {
            // Mostly the same names, only the values are compared.
            (Some(old), Some(new)) => old.0.cmp(&new.0),
            (old, _) => if old.is_some() { Less } else { Greater },
        };
        if order.is_ne() || old[a].1 != new[b].1 {
            bits |= bit(if order == Greater { &new[b].0 } else { &old[a].0 });
        }
        a += usize::from(order != Greater);
        b += usize::from(order != Less);
    }
    bits
}

/// Look up a custom property in a list made by `store_custom_prop`.
fn own_custom_property<'a>(list: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = if list.len() >= SORTED_CUSTOM_PROPERTIES {
        list.binary_search_by(|(key, _)| key.as_str().cmp(name)).ok().map(|index| &list[index])
    } else {
        list.iter().find(|(key, _)| key == name)
    };
    found.map(|(_, value)| value.as_str())
}

/// In front of names that do not inherit. Node 0 keeps their initial values.
/// Sorts before the names themselves.
const OWN_ONLY: char = '!';

/// The registered initial value of a property that does not inherit.
fn initial_of_own_only<'a>(root: &'a [(String, String)], name: &str) -> Option<&'a str> {
    if !root.first()?.0.starts_with(OWN_ONLY) {
        return None;
    }
    let found = if root.len() >= SORTED_CUSTOM_PROPERTIES {
        root.binary_search_by(|(key, _)| key.strip_prefix(OWN_ONLY).map_or(core::cmp::Ordering::Greater, |key| key.cmp(name)))
            .ok().map(|index| &root[index])
    } else {
        root.iter().find(|(key, _)| key.strip_prefix(OWN_ONLY) == Some(name))
    };
    found.map(|(_, value)| value.as_str())
}

/// Initial values apply where nothing sets the property, so the root has them.
fn seed_registered(registered: &[crate::css::PropertyRule], own: &mut Vec<(String, String)>) {
    for rule in registered.iter().filter(|rule| !rule.inherits) {
        let mut name = String::from(OWN_ONLY);
        name.push_str(&rule.name);
        store_custom_prop(own, &name, rule.initial.as_deref().unwrap_or("initial"));
    }
    for rule in registered.iter().filter(|rule| rule.inherits) {
        if let Some(initial) = &rule.initial {
            store_custom_prop(own, &rule.name, initial);
        }
    }
}

/// Lengths in `em` count for the element that sets a typed property, not for
/// those that use it.
fn fix_lengths(
    registered: &[crate::css::PropertyRule], own: &mut Variables, font_size: FontSize,
    dom: &Dom, node: NodeId, all: &[Variables],
) {
    let relative = |name: &str, value: &str| (value.contains("em") || value.contains("var("))
        && registered.binary_search_by(|rule| rule.name.as_str().cmp(name)).is_ok_and(|index| registered[index].typed);
    if !own.iter().any(|(name, value)| relative(name, value)) {
        return;
    }
    let mut list = own.to_vec();
    for (name, value) in &mut list {
        if relative(name, value) {
            if let Some(resolved) = resolve_property_vars(name, value, dom, node, own, all) {
                *value = in_pixels(&resolved, font_size);
            }
        }
    }
    *own = list.into();
}

/// Replace lengths in `em` by pixels.
fn in_pixels(text: &str, font_size: FontSize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("em") {
        let (before, after) = (&rest[..at], &rest[at + 2..]);
        let digits = before.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        let ends = !after.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        let named = digits.ends_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        match before[digits.len()..].parse::<f32>() {
            Ok(number) if ends && !named => {
                out.push_str(digits);
                out.push_str(&format!("{}px", number * font_size.in_pixels() as f32));
            }
            _ => out.push_str(&rest[..at + 2]),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Look up a custom property by walking the DOM parent chain.
///
/// Checks the current node's own custom properties first, then walks up
/// the ancestor chain. Returns the raw value and the node that set it:
/// references inside the value mean what they do there.
fn lookup_custom_property<'a>(
    name: &str,
    node_cp: &'a [(String, String)],
    dom: &Dom,
    node_id: NodeId,
    ancestors_cp: &'a [Variables],
) -> Option<(&'a str, NodeId)> {
    // Check this node's own custom properties first.
    if let Some(value) = own_custom_property(node_cp, name) {
        return Some((value, node_id));
    }
    let root = if node_id == 0 { node_cp } else { ancestors_cp.first().map_or(&[][..], |root| root) };
    if let Some(initial) = initial_of_own_only(root, name) {
        return Some((initial, 0));
    }
    // Walk up the parent chain.
    let mut cur = dom.nodes[node_id].parent;
    while let Some(pid) = cur {
        if let Some(props) = ancestors_cp.get(pid) {
            if let Some(value) = own_custom_property(props, name) {
                return Some((value, pid));
            }
        }
        cur = dom.nodes.get(pid).and_then(|node| node.parent);
    }
    None
}

fn custom_property_is_wide_keyword(value: &str) -> bool {
    ["initial", "inherit", "unset", "revert", "revert-layer"].iter().any(|word| value.trim().eq_ignore_ascii_case(word))
}

/// Replace `var()` references within a value, e.g.
/// "rgb(31 30 28/var(--tw-bg-opacity,1))" → "rgb(31 30 28/1)".
/// None if a variable without a fallback is missing.
fn resolve_nested_vars(
    value: &str,
    dom: &Dom,
    node_id: NodeId,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
) -> Option<String> {
    Expansion { budget: 512, cycle: usize::MAX }.run(None, value, dom, node_id, node_cp, ancestors_cp)
}

/// As above for the value of a custom property, which may refer to itself.
fn resolve_property_vars(
    name: &str,
    value: &str,
    dom: &Dom,
    node_id: NodeId,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
) -> Option<String> {
    let open = Open { name, owner: node_id, depth: 0, outer: None };
    Expansion { budget: 512, cycle: usize::MAX }.run(Some(&open), value, dom, node_id, node_cp, ancestors_cp)
}

/// A custom property whose value is being expanded.
struct Open<'a> {
    name: &'a str,
    owner: NodeId,
    depth: usize,
    outer: Option<&'a Open<'a>>,
}

struct Expansion {
    /// Bounds the work for repeatedly nested references.
    budget: usize,
    /// Depth of the outermost property found to refer to itself. All those in
    /// such a cycle have no value, whatever their fallbacks are.
    /// https://www.w3.org/TR/css-variables-1/#cycles
    cycle: usize,
}

impl Expansion {

    fn run(
        &mut self,
        within: Option<&Open>,
        value: &str,
        dom: &Dom,
        node_id: NodeId,
        node_cp: &[(String, String)],
        ancestors_cp: &[Variables],
    ) -> Option<String> {
        let depth = within.map_or(0, |property| property.depth + 1);
        if self.budget == 0 || depth > 24 {
            return None;
        }
        self.budget -= 1;
        let mut result = String::with_capacity(value.len());
        let mut rest = value;
        while let Some(start) = rest.find("var(") {
            result.push_str(&rest[..start]);
            let inner = &rest[start + 4..];
            let mut open = 1;
            let end = inner.bytes().position(|byte| {
                open += match byte { b'(' => 1, b')' => -1, _ => 0 };
                open == 0
            }).unwrap_or(inner.len());
            rest = inner.get(end + 1..).unwrap_or("");
            let (name, fallback) = match inner[..end].split_once(',') {
                Some((name, fallback)) => (name.trim(), Some(fallback.trim())),
                None => (inner[..end].trim(), None),
            };
            // `initial` is the value of a variable without any.
            let known = lookup_custom_property(name, node_cp, dom, node_id, ancestors_cp)
                .filter(|(value, _)| !custom_property_is_wide_keyword(value));
            let mut found = None;
            if let Some((value, owner)) = known {
                let mut outer = within;
                while let Some(property) = outer {
                    if property.owner == owner && property.name == name {
                        self.cycle = self.cycle.min(property.depth);
                        return None;
                    }
                    outer = property.outer;
                }
                let own = if owner == node_id { node_cp } else { &ancestors_cp[owner] };
                let inner = Open { name, owner, depth, outer: within };
                found = self.run(Some(&inner), value, dom, owner, own, ancestors_cp);
                if self.cycle < depth {
                    return None;
                }
                if self.cycle == depth {
                    (self.cycle, found) = (usize::MAX, None);
                }
            }
            let value = match (found, fallback) {
                (Some(value), _) => value,
                (None, Some(fallback)) => self.run(within, fallback, dom, node_id, node_cp, ancestors_cp)?,
                (None, None) => return None,
            };
            // Adjacent tokens stay separate.
            if !value.is_empty() && result.ends_with(|c: char| c.is_ascii_alphanumeric()) {
                result.push(' ');
            }
            result.push_str(&value);
            if !value.is_empty() && rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '#' || c == '.') {
                result.push(' ');
            }
            if result.len() > 1 << 16 {
                return None;
            }
        }
        result.push_str(rest);
        Some(result)
    }
}

// ---------------------------------------------------------------------------
