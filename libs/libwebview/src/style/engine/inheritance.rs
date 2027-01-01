fn resolve_line_height(style: &mut ComputedStyle) {
    // The font is not settled before the end of the cascade.
    if let Some(factor) = style.line_height_factor {
        style.line_height = line_heights::scaled(style.font_size, if factor == line_heights::NORMAL { 120 } else { factor });
    }
}

// Inheritance (only unset inheritable properties)
// ---------------------------------------------------------------------------

/// Lines run through the content, but not into boxes that stand on their own.
/// https://www.w3.org/TR/css-text-decor-3/#line-decoration
fn propagate_decoration(child: &mut ComputedStyle, parent: &ComputedStyle) {
    let apart = matches!(child.position, Position::Absolute | Position::Fixed)
        || child.float != FloatVal::None
        || matches!(child.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
            // Their children are blocks, whatever they ask for.
            && !matches!(parent.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
    if apart || parent.text_decoration == TextDeco::None {
        child.text_decoration = TextDeco::None;
        return;
    }
    child.text_decoration = parent.text_decoration;
    child.text_decoration_style = parent.text_decoration_style;
    child.text_decoration_thickness = parent.text_decoration_thickness;
    if child.text_underline_offset == 0 {
        child.text_underline_offset = parent.text_underline_offset;
    }
    // The line keeps the colour of the element that asked for it.
    child.text_decoration_color = match parent.text_decoration_color {
        0 if child.color != parent.color => parent.color,
        color => color,
    };
}

fn inherit_unset(child: &mut ComputedStyle, parent: &ComputedStyle, set: u32) {
    // Script-created descendants can precede their parent in arena order.
    if child.inherit_position {
        child.position = parent.position;
    }
    child.own_color = set & SET_COLOR != 0;
    if !child.own_color {
        child.color = parent.color;
    }
    if set & SET_FONT_SIZE == 0 {
        (child.font_size, child.font_size_basis) = (parent.font_size, parent.font_size_basis);
    }
    if set & SET_FONT_WEIGHT == 0 {
        child.font_weight = parent.font_weight;
    }
    if set & SET_FONT_STRETCH == 0 {
        child.font_stretch = parent.font_stretch;
    }
    if set & SET_FONT_STYLE == 0 {
        child.font_style = parent.font_style;
    }
    if set & SET_FONT_VARIANT == 0 {
        child.font_variant = parent.font_variant;
    }
    if set & SET_FONT_FAMILY == 0 {
        child.font_family = parent.font_family.clone();
    }
    if set & SET_DIRECTION == 0 {
        child.direction = parent.direction;
    }
    if set & SET_WRITING_MODE == 0 {
        child.writing_mode = parent.writing_mode;
    }
    if set & SET_TEXT_ALIGN == 0 {
        child.text_align = parent.text_align;
        child.text_align_set = parent.text_align_set;
    }
    if set & SET_LINE_HEIGHT == 0 {
        child.line_height_factor = parent.line_height_factor;
        child.line_height = parent.line_height;
    }
    if set & SET_WHITE_SPACE == 0 {
        child.white_space = parent.white_space;
    }
    if set & SET_LIST_STYLE == 0 {
        child.list_style.clone_from(&parent.list_style);
    }
    if set & SET_CAPTION_SIDE == 0 {
        child.caption_below = parent.caption_below;
    }
    if set & SET_LIST_STYLE_POS == 0 {
        child.list_style_position = parent.list_style_position;
    }
    // `none` does not end the line of an element around it. Without a box
    // there is nothing to draw a line of its own across.
    if set & SET_TEXT_DECO == 0 || child.text_decoration == TextDeco::None || child.display == Display::Contents {
        propagate_decoration(child, parent);
    }
    child.own_visibility = set & SET_VISIBILITY != 0;
    if !child.own_visibility {
        child.visibility = parent.visibility;
    }
    if set & SET_TEXT_TRANSFORM == 0 {
        child.text_transform = parent.text_transform;
    }
    if set & SET_LETTER_SPACING == 0 {
        child.letter_spacing = parent.letter_spacing;
    }
    if set & SET_WORD_SPACING == 0 {
        child.word_spacing = parent.word_spacing;
    }
    if set & SET_WORD_BREAK == 0 {
        child.word_break = parent.word_break;
    }
    if set & SET_OVERFLOW_WRAP == 0 {
        child.overflow_wrap = parent.overflow_wrap;
    }
    if set & SET_TEXT_WRAP_STYLE == 0 {
        child.balances_lines = parent.balances_lines;
    }
    if set & SET_ACCENT_COLOR == 0 {
        child.accent_color = parent.accent_color;
    }
    if set & SET_COLOR_SCHEME == 0 {
        child.color_scheme = parent.color_scheme;
    }
    if set & SET_POINTER_EVENTS == 0 {
        child.pointer_events = parent.pointer_events;
    }
}

fn inherit_text_details(child: &mut ComputedStyle, parent: &ComputedStyle) {
    child.text_indent = parent.text_indent;
    child.text_indent_pct = parent.text_indent_pct;
    child.tab_size = parent.tab_size;
    child.text_shadows.clone_from(&parent.text_shadows);
}

fn inherit_unset_in_dom_order(
    dom: &Dom,
    slots: &crate::layout::flat::Slots,
    styles: &mut [ComputedStyle],
    set_flags: &[u32],
    lines: &mut NormalLines,
) {
    for id in tree_order(dom, slots, styles.len()).0 {
        // Nodes in a slot inherit from the slot.
        let Some(parent_id) = slots.style_parent(dom, id).filter(|&parent| parent < styles.len() && parent != id) else {
            continue;
        };
        let (child, parent) = if parent_id < id {
            let (left, right) = styles.split_at_mut(id);
            (&mut right[0], &left[parent_id])
        } else {
            let (left, right) = styles.split_at_mut(parent_id);
            (&mut left[id], &right[0])
        };
        inherit_unset(child, parent, set_flags.get(id).copied().unwrap_or(0));
        lines.settle(child);
    }
}

/// Map a CSS property to the inheritable-set bitflag (0 if not inheritable).
fn decl_set_flag(prop: &Property) -> u32 {
    match prop {
        Property::Color => SET_COLOR,
        Property::AccentColor => SET_ACCENT_COLOR,
        Property::ColorScheme => SET_COLOR_SCHEME,
        Property::FontSize => SET_FONT_SIZE,
        Property::FontWeight => SET_FONT_WEIGHT,
        Property::FontStretch => SET_FONT_STRETCH,
        Property::FontStyle => SET_FONT_STYLE,
        Property::FontVariant => SET_FONT_VARIANT,
        Property::FontFamily => SET_FONT_FAMILY,
        Property::Direction => SET_DIRECTION,
        Property::WritingMode => SET_WRITING_MODE,
        Property::TextAlign => SET_TEXT_ALIGN,
        Property::LineHeight => SET_LINE_HEIGHT,
        Property::WhiteSpace => SET_WHITE_SPACE,
        Property::ListStyle => SET_LIST_STYLE | SET_LIST_STYLE_POS,
        Property::ListStyleType => SET_LIST_STYLE,
        Property::ListStylePosition => SET_LIST_STYLE_POS,
        Property::CaptionSide => SET_CAPTION_SIDE,
        Property::TextDecoration | Property::TextDecorationLine => SET_TEXT_DECO,
        Property::Visibility => SET_VISIBILITY,
        Property::TextTransform => SET_TEXT_TRANSFORM,
        Property::LetterSpacing => SET_LETTER_SPACING,
        Property::WordSpacing => SET_WORD_SPACING,
        Property::WordBreak => SET_WORD_BREAK,
        Property::OverflowWrap => SET_OVERFLOW_WRAP,
        Property::TextWrapMode => SET_WHITE_SPACE,
        Property::TextWrapStyle => SET_TEXT_WRAP_STYLE,
        Property::PointerEvents => SET_POINTER_EVENTS,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------

fn inherit_width(style: &mut ComputedStyle, parent_style: Option<&ComputedStyle>) {
    if let Some(parent) = parent_style {
        style.width = parent.width;
        style.width_pct = parent.width_pct;
        set_rare!(style, mixed, width_calc, parent.mixed.width_calc);
        style.width_max_content = parent.width_max_content;
        style.width_min_content = parent.width_min_content;
        style.width_fit_content = parent.width_fit_content;
    } else {
        style.width = Option::None;
        style.width_pct = Option::None;
        set_rare!(style, mixed, width_calc, Option::None);
        style.width_max_content = false;
        style.width_min_content = false;
        style.width_fit_content = false;
    }
}

fn inherit_height(style: &mut ComputedStyle, parent_style: Option<&ComputedStyle>) {
    if let Some(parent) = parent_style {
        style.height = parent.height;
        style.height_pct = parent.height_pct;
        set_rare!(style, mixed, height_calc, parent.mixed.height_calc);
    } else {
        style.height = Option::None;
        style.height_pct = Option::None;
        set_rare!(style, mixed, height_calc, Option::None);
    }
}
