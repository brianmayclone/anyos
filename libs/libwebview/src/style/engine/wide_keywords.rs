// CSS-wide keywords, https://www.w3.org/TR/css-cascade-5/#defaulting-keywords

#[derive(Clone, Copy, PartialEq)]
enum WideKeyword {
    Initial,
    Inherit,
    Unset,
    Revert,
    RevertLayer,
}

fn wide_keyword(value: &CssValue) -> Option<WideKeyword> {
    match value {
        CssValue::Inherit => Some(WideKeyword::Inherit),
        CssValue::Keyword(word) => match word.as_str() {
            "initial" => Some(WideKeyword::Initial),
            "inherit" => Some(WideKeyword::Inherit),
            "unset" => Some(WideKeyword::Unset),
            "revert" => Some(WideKeyword::Revert),
            "revert-layer" => Some(WideKeyword::RevertLayer),
            _ => None,
        },
        _ => None,
    }
}

fn is_inherited(property: &Property) -> bool {
    decl_set_flag(property) & !SET_TEXT_DECO != 0
        || matches!(property, Property::TextIndent | Property::TabSize | Property::TextShadow
            | Property::BorderCollapse | Property::BorderSpacing | Property::Cursor)
}

const EARLY_FLAGS: u32 = SET_FONT_SIZE | SET_FONT_FAMILY | SET_WRITING_MODE | SET_DIRECTION | SET_COLOR_SCHEME;

/// `all` except the properties that the cascade resolves first.
fn reset_all(style: &mut ComputedStyle, keyword: WideKeyword, parent: Option<&ComputedStyle>, initial: &ComputedStyle) {
    let (font_size, writing_mode, direction) = (style.font_size, style.writing_mode, style.direction);
    let (font_family, color_scheme) = (style.font_family.take(), style.color_scheme);
    match (keyword, parent) {
        (WideKeyword::Inherit, Some(parent)) => style.clone_from(parent),
        (WideKeyword::Initial | WideKeyword::RevertLayer, _) | (_, None) => style.clone_from(initial),
        (_, Some(parent)) => {
            style.clone_from(initial);
            inherit_unset(style, parent, SET_TEXT_DECO);
            inherit_text_details(style, parent);
            style.border_collapse = parent.border_collapse;
            (style.border_spacing_x, style.border_spacing_y) = (parent.border_spacing_x, parent.border_spacing_y);
        }
    }
    (style.font_size, style.writing_mode, style.direction) = (font_size, writing_mode, direction);
    (style.font_family, style.color_scheme) = (font_family, color_scheme);
    resolve_line_height(style);
}

/// Take the value of a property, or of all longhands of a shorthand, from
/// another style. False for properties without a computed value.
fn copy_property(style: &mut ComputedStyle, from: &ComputedStyle, property: &Property) -> bool {
    macro_rules! take {
        ($field:ident) => { style.$field.clone_from(&from.$field) };
        ($part:ident . $field:ident) => {
            if style.$part.$field != from.$part.$field {
                style.$part.$field.clone_from(&from.$part.$field);
            }
        };
    }
    macro_rules! copy {
        ($($name:ident $(. $field:ident)?),+ $(,)?) => {{ $(take!($name $(. $field)?);)+ }};
    }
    // The first entry of a layered property and those after it.
    macro_rules! layers {
        ($tail:ident, $($part:ident . $field:ident),+) => { layers!(backdrop.background_rest, $tail, $($part . $field),+) };
        ($holder:ident . $rest:ident, $tail:ident, $($part:ident . $field:ident),+) => {{
            copy!($($part . $field),+);
            let tail = from.$holder.$rest.as_ref().map(|rest| rest.$tail.clone()).unwrap_or_default();
            if !tail.is_empty() || style.$holder.$rest.is_some() {
                style.$holder.$rest.get_or_insert_with(Default::default).$tail = tail;
            }
        }};
    }
    macro_rules! each {
        ($($longhand:ident),+ $(,)?) => {{ $(copy_property(style, from, &Property::$longhand);)+ }};
    }
    containing::copy(style, from, property);
    match property {
        Property::Display => copy!(display, legacy_box, table_part),
        Property::Color => copy!(color),
        Property::BackgroundColor => copy!(background_color, background_color_is_current, background_color_specified),
        Property::Background => each!(
            BackgroundColor, BackgroundImage, BackgroundPosition, BackgroundRepeat, BackgroundSize, BackgroundClip,
            BackgroundOrigin,
        ),
        Property::Mask => each!(MaskImage, MaskPosition, MaskRepeat, MaskSize, MaskClip, MaskOrigin, MaskComposite),
        Property::FontSize => copy!(font_size, font_size_basis),
        Property::FontWeight => copy!(font_weight),
        Property::FontStretch => copy!(font_stretch),
        Property::FontStyle => copy!(font_style),
        Property::FontVariant => copy!(font_variant),
        Property::FontFamily => copy!(font_family),
        Property::LineHeight => copy!(line_height, line_height_factor),
        Property::Direction => copy!(direction),
        Property::WritingMode => copy!(writing_mode),
        Property::TextAlign => copy!(text_align, text_align_set),
        Property::TextDecorationLine => copy!(text_decoration),
        Property::TextDecoration => copy!(
            text_decoration, text_decoration_color, text_decoration_style, text_decoration_thickness,
        ),
        Property::TextDecorationColor => copy!(text_decoration_color),
        Property::TextDecorationStyle => copy!(text_decoration_style),
        Property::TextDecorationThickness => copy!(text_decoration_thickness),
        Property::TextUnderlineOffset => copy!(text_underline_offset),
        Property::TextIndent => copy!(text_indent, text_indent_pct),
        Property::VerticalAlign => copy!(vertical_align),
        Property::InlineSize if style.writing_mode.is_vertical() => each!(Height),
        Property::BlockSize if style.writing_mode.is_vertical() => each!(Width),
        Property::Width | Property::InlineSize =>
            copy!(width, width_pct, mixed.width_calc, width_max_content, width_min_content, width_fit_content),
        Property::Height | Property::BlockSize => copy!(height, height_pct, mixed.height_calc, height_by_content),
        Property::MaxWidth => copy!(max_width, mixed.max_width_calc, max_width_content),
        Property::MinWidth => copy!(min_width, min_width_auto, mixed.min_width_calc, min_width_content),
        Property::MaxHeight => copy!(max_height, mixed.max_height_calc),
        Property::MinHeight => copy!(min_height, min_height_auto, mixed.min_height_calc),
        Property::Margin => each!(MarginTop, MarginRight, MarginBottom, MarginLeft),
        Property::MarginInline => each!(MarginLeft, MarginRight),
        Property::MarginBlock => each!(MarginTop, MarginBottom),
        Property::MarginTop => copy!(margin_top, mixed.margin_top_calc, margin_top_auto),
        Property::MarginRight => copy!(margin_right, mixed.margin_right_calc, margin_right_auto),
        Property::MarginBottom => copy!(margin_bottom, mixed.margin_bottom_calc, margin_bottom_auto),
        Property::MarginLeft => copy!(margin_left, mixed.margin_left_calc, margin_left_auto),
        Property::Padding => each!(PaddingTop, PaddingRight, PaddingBottom, PaddingLeft),
        Property::PaddingInline => each!(PaddingLeft, PaddingRight),
        Property::PaddingBlock => each!(PaddingTop, PaddingBottom),
        Property::PaddingTop => copy!(padding_top, mixed.padding_top_pct),
        Property::PaddingRight => copy!(padding_right, mixed.padding_right_pct),
        Property::PaddingBottom => copy!(padding_bottom, mixed.padding_bottom_pct),
        Property::PaddingLeft => copy!(padding_left, mixed.padding_left_pct),
        Property::Border => copy!(
            border_color, border_top, border_right, border_bottom, border_left, effects.border_image,
        ),
        Property::BorderInline => each!(BorderLeft, BorderRight),
        Property::BorderBlock => each!(BorderTop, BorderBottom),
        Property::BorderInlineWidth => each!(BorderLeftWidth, BorderRightWidth),
        Property::BorderBlockWidth => each!(BorderTopWidth, BorderBottomWidth),
        Property::BorderInlineStyle => each!(BorderLeftStyle, BorderRightStyle),
        Property::BorderBlockStyle => each!(BorderTopStyle, BorderBottomStyle),
        Property::BorderInlineColor => each!(BorderLeftColor, BorderRightColor),
        Property::BorderBlockColor => each!(BorderTopColor, BorderBottomColor),
        Property::BorderTop => copy!(border_top),
        Property::BorderRight => copy!(border_right),
        Property::BorderBottom => copy!(border_bottom),
        Property::BorderLeft => copy!(border_left),
        Property::BorderColor => {
            copy!(border_color);
            each!(BorderTopColor, BorderRightColor, BorderBottomColor, BorderLeftColor);
        }
        Property::BorderWidth => each!(BorderTopWidth, BorderRightWidth, BorderBottomWidth, BorderLeftWidth),
        Property::BorderStyle => each!(BorderTopStyle, BorderRightStyle, BorderBottomStyle, BorderLeftStyle),
        Property::BorderTopWidth => style.border_top.width = from.border_top.width,
        Property::BorderRightWidth => style.border_right.width = from.border_right.width,
        Property::BorderBottomWidth => style.border_bottom.width = from.border_bottom.width,
        Property::BorderLeftWidth => style.border_left.width = from.border_left.width,
        Property::BorderTopColor => style.border_top.color = from.border_top.color,
        Property::BorderRightColor => style.border_right.color = from.border_right.color,
        Property::BorderBottomColor => style.border_bottom.color = from.border_bottom.color,
        Property::BorderLeftColor => style.border_left.color = from.border_left.color,
        Property::BorderTopStyle => style.border_top.style = from.border_top.style,
        Property::BorderRightStyle => style.border_right.style = from.border_right.style,
        Property::BorderBottomStyle => style.border_bottom.style = from.border_bottom.style,
        Property::BorderLeftStyle => style.border_left.style = from.border_left.style,
        Property::BorderRadius => copy!(
            border_radius, border_top_left_radius, border_top_right_radius, border_bottom_right_radius,
            border_bottom_left_radius,
        ),
        Property::BorderTopLeftRadius => copy!(border_top_left_radius),
        Property::BorderTopRightRadius => copy!(border_top_right_radius),
        Property::BorderBottomRightRadius => copy!(border_bottom_right_radius),
        Property::BorderBottomLeftRadius => copy!(border_bottom_left_radius),
        Property::ListStyle => copy!(list_style, list_style_position),
        Property::ListStyleType => copy!(list_style),
        Property::ListStylePosition => copy!(list_style_position),
        Property::CaptionSide => copy!(caption_below),
        Property::WhiteSpace => copy!(white_space),
        Property::Overflow => copy!(overflow_x, overflow_y),
        Property::OverflowX => copy!(overflow_x),
        Property::OverflowY => copy!(overflow_y),
        Property::Position => copy!(position),
        Property::Inset => each!(Top, Right, Bottom, Left),
        Property::InsetInline => each!(Left, Right),
        Property::InsetBlock => each!(Top, Bottom),
        Property::Top => copy!(top, mixed.top_calc),
        Property::Right => copy!(right_offset, mixed.right_calc),
        Property::Bottom => copy!(bottom_offset, mixed.bottom_calc),
        Property::Left => copy!(left_offset, mixed.left_calc),
        Property::ZIndex => copy!(z_index, z_index_auto),
        Property::FlexDirection => copy!(flex_direction),
        Property::FlexWrap => copy!(flex_wrap),
        Property::FlexFlow => copy!(flex_direction, flex_wrap),
        Property::Flex => each!(FlexGrow, FlexShrink, FlexBasis),
        Property::FlexGrow => copy!(flex_grow),
        Property::FlexShrink => copy!(flex_shrink),
        Property::FlexBasis => copy!(flex_basis, flex_basis_pct, mixed.flex_basis_calc),
        Property::JustifyContent => copy!(justify_content),
        Property::JustifyItems => copy!(justify_items, justify_items_specified, justify_items_inline),
        Property::JustifySelf => copy!(justify_self, justify_self_is_normal, justify_self_inline),
        Property::AlignContent => copy!(align_content, align_content_is_normal),
        Property::AlignItems => copy!(align_items),
        Property::AlignSelf => copy!(align_self, align_self_is_normal),
        Property::PlaceItems => each!(AlignItems, JustifyItems),
        Property::PlaceSelf => each!(AlignSelf, JustifySelf),
        Property::PlaceContent => each!(AlignContent, JustifyContent),
        Property::Gap => copy!(row_gap, column_gap, columns.zero_gap, columns.gap_pct, columns.row_gap_pct),
        Property::Columns => each!(ColumnWidth, ColumnCount),
        Property::ColumnCount => copy!(columns.count),
        Property::ColumnWidth => copy!(columns.width),
        Property::ColumnFill => copy!(columns.fill_auto),
        Property::ColumnSpan => copy!(columns.span_all),
        Property::ColumnRule | Property::ColumnRuleWidth | Property::ColumnRuleStyle | Property::ColumnRuleColor =>
            copy!(columns.rule),
        Property::BreakBefore => copy!(columns.break_before, columns.page_before, columns.avoid_before),
        Property::BreakAfter => copy!(columns.break_after, columns.page_after, columns.avoid_after),
        Property::BreakInside => copy!(columns.keep_together),
        Property::RowGap => copy!(row_gap, columns.row_gap_pct),
        Property::ColumnGap => copy!(column_gap, columns.zero_gap, columns.gap_pct),
        Property::Order => copy!(order),
        Property::BoxSizing => copy!(box_sizing),
        Property::Float => copy!(float),
        Property::Clear => copy!(clear),
        Property::Opacity => copy!(opacity),
        Property::Visibility => copy!(visibility),
        Property::TextTransform => copy!(text_transform),
        Property::LetterSpacing => copy!(letter_spacing),
        Property::WordSpacing => copy!(word_spacing),
        Property::WordBreak => copy!(word_break),
        Property::OverflowWrap => copy!(overflow_wrap),
        Property::TextWrapMode => copy!(white_space),
        Property::TextWrapStyle => copy!(balances_lines),
        Property::TextOverflow => copy!(text_overflow),
        Property::LineClamp | Property::WebkitLineClamp => copy!(line_clamp, legacy_clamp),
        Property::WebkitBoxOrient => copy!(legacy_vertical),
        Property::Outline => copy!(effects.outline_width, effects.outline_style, effects.outline_color),
        Property::OutlineColor => copy!(effects.outline_color),
        Property::OutlineStyle => copy!(effects.outline_style),
        Property::OutlineWidth => copy!(effects.outline_width),
        Property::OutlineOffset => copy!(effects.outline_offset),
        Property::BoxShadow => copy!(effects.box_shadows),
        Property::TextShadow => copy!(text_shadows),
        Property::BackgroundImage => layers!(images, backdrop.background_image),
        Property::BackgroundPosition => each!(BackgroundPositionX, BackgroundPositionY),
        Property::BackgroundPositionX => {
            layers!(xs, backdrop.background_position_x, backdrop.background_position_x_is_percent);
            style.backdrop.background_offset[0] = from.backdrop.background_offset[0];
        }
        Property::BackgroundPositionY => {
            layers!(ys, backdrop.background_position_y, backdrop.background_position_y_is_percent);
            style.backdrop.background_offset[1] = from.backdrop.background_offset[1];
        }
        Property::BackgroundRepeat => layers!(repeats, backdrop.background_repeat),
        Property::BackgroundSize => layers!(sizes, backdrop.background_size),
        Property::BackgroundClip => layers!(clips, backdrop.background_clip),
        Property::BackgroundOrigin => layers!(origins, backdrop.background_origin),
        Property::MaskImage => layers!(mask.mask_rest, images, mask.mask_image),
        Property::MaskPosition => {
            layers!(mask.mask_rest, xs, mask.mask_position_x, mask.mask_position_x_is_percent, mask.mask_offset);
            layers!(mask.mask_rest, ys, mask.mask_position_y, mask.mask_position_y_is_percent);
        }
        Property::MaskRepeat => layers!(mask.mask_rest, repeats, mask.mask_repeat),
        Property::MaskSize => layers!(mask.mask_rest, sizes, mask.mask_size),
        Property::MaskClip => layers!(mask.mask_rest, clips, mask.mask_clip),
        Property::MaskOrigin => layers!(mask.mask_rest, origins, mask.mask_origin),
        Property::MaskComposite => copy!(mask.mask_composite),
        Property::BorderImage => copy!(effects.border_image),
        Property::BorderImageSource | Property::BorderImageSlice | Property::BorderImageWidth
        | Property::BorderImageOutset | Property::BorderImageRepeat => {
            let source = from.effects.border_image.clone();
            change_border_image(style, |image| image.copy(source.as_deref(), property));
        }
        Property::Transform => copy!(
            effects.transform_tx, effects.transform_ty, effects.transform_tx_pct, effects.transform_ty_pct, effects.transform_sx, effects.transform_sy, effects.transform_rotate,
        ),
        Property::Translate => copy!(effects.transform_tx, effects.transform_ty, effects.transform_tx_pct, effects.transform_ty_pct),
        Property::Scale => copy!(effects.transform_sx, effects.transform_sy),
        Property::Rotate => copy!(effects.transform_rotate),
        Property::TransformOrigin => copy!(
            effects.transform_origin_x, effects.transform_origin_x_is_percent, effects.transform_origin_y, effects.transform_origin_y_is_percent,
        ),
        Property::Content => copy!(generated.content, generated.content_template, generated.content_url),
        Property::ObjectFit => copy!(effects.object_fit),
        Property::ObjectPosition => copy!(
            effects.object_position_x, effects.object_position_x_is_percent, effects.object_position_y, effects.object_position_y_is_percent,
        ),
        Property::Filter => copy!(effects.filter),
        Property::BackdropFilter => copy!(effects.backdrop_filter),
        Property::AspectRatio => copy!(aspect_ratio, aspect_ratio_auto),
        Property::ClipPath => copy!(effects.clip_path),
        Property::Clip => copy!(effects.clip_rect),
        Property::TabSize => copy!(tab_size),
        Property::CounterReset => copy!(generated.counter_reset),
        Property::CounterIncrement => copy!(generated.counter_increment),
        Property::BorderCollapse => copy!(border_collapse),
        Property::BorderSpacing => copy!(border_spacing_x, border_spacing_y),
        Property::TableLayout => copy!(table_layout_fixed),
        Property::Transition => copy!(effects.transitions),
        Property::Animation => copy!(effects.animations),
        Property::GridTemplateColumns => copy!(grid.grid_template_columns),
        Property::GridTemplateRows => copy!(grid.grid_template_rows),
        Property::GridTemplateAreas => copy!(grid.grid_template_areas),
        Property::GridTemplate => each!(GridTemplateColumns, GridTemplateRows, GridTemplateAreas),
        Property::GridAutoColumns => copy!(grid.grid_auto_columns),
        Property::GridAutoRows => copy!(grid.grid_auto_rows),
        Property::GridAutoFlow => copy!(grid.grid_auto_flow_column, grid.grid_auto_flow_dense),
        Property::Grid => each!(GridTemplate, GridAutoColumns, GridAutoRows, GridAutoFlow),
        Property::GridColumn => copy!(grid.grid_column_start, grid.grid_column_end),
        Property::GridColumnStart => copy!(grid.grid_column_start),
        Property::GridColumnEnd => copy!(grid.grid_column_end),
        Property::GridRow => copy!(grid.grid_row_start, grid.grid_row_end),
        Property::GridRowStart => copy!(grid.grid_row_start),
        Property::GridRowEnd => copy!(grid.grid_row_end),
        Property::GridArea => each!(GridColumn, GridRow),
        Property::PointerEvents => copy!(pointer_events),
        Property::UserSelect => copy!(user_select),
        Property::Appearance => copy!(appearance),
        Property::AccentColor => copy!(accent_color),
        Property::ColorScheme => copy!(color_scheme),
        Property::ContainerType => copy!(container_type),
        Property::ContainerName => copy!(container_names),
        Property::ScrollBehavior => copy!(scroll_behavior),
        Property::OverflowAnchor => copy!(no_scroll_anchor),
        Property::Perspective | Property::WillChange | Property::Contain => {}
        _ => return false,
    }
    true
}

#[cfg(all(test, feature = "host"))]
mod wide_keyword_tests {
    use crate::WebView;

    fn style_of(html: &str) -> crate::style::ComputedStyle {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(html);
        view.relayout();
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("t")).unwrap();
        view.resolved_style_ref(id).unwrap().clone()
    }

    #[test]
    fn borders_have_the_colour_of_the_text_that_wins() {
        let color = |css: &str| style_of(&alloc::format!("<style>{css}</style><p id=t>x</p>")).border_bottom.color;
        for css in [
            "p{border:1px solid}#t{color:red}",
            "p{border:1px solid currentcolor;color:red}",
            "p{border-color:currentcolor;border-style:solid}#t{color:red}",
            "p{border-style:solid}#t{color:red}",
            "p{border-bottom:1px solid}#t{color:red}",
            "p{border:1px solid blue}#t{border-color:unset;color:red}",
        ] {
            assert_eq!(color(css), 0xFFFF0000, "{css}");
        }
        assert_eq!(color("p{border:1px solid blue;color:red}"), 0xFF0000FF);
        assert_eq!(style_of("<style>p{outline:1px solid;color:red}</style><p id=t>x</p>").effects.outline_color, 0xFFFF0000);
    }

    #[test]
    fn borders_start_with_a_medium_width_that_needs_a_style() {
        let widths = |css: &str| {
            let style = style_of(&alloc::format!("<style>:root{{--c:#888}}section{{{css}}}</style><section id=t>x</section>"));
            [style.border_top, style.border_right, style.border_bottom, style.border_left].map(|side| side.width)
        };
        for (css, expected) in [
            ("border-width:1px", [0; 4]),
            ("border-style:solid", [3; 4]),
            ("border-top:1px solid var(--c);border-top:unset", [0; 4]),
            ("border:2px solid red;border-width:unset", [3; 4]),
            ("border:2px solid red;border-block:unset", [0, 2, 0, 2]),
            ("border:2px solid red;border-inline-width:initial", [2, 3, 2, 3]),
            ("border:9px solid red;border-top:unset;border-top-style:solid", [3, 9, 9, 9]),
        ] {
            assert_eq!(widths(css), expected, "{css}");
        }
    }

    #[test]
    fn unset_inherits_or_resets_and_revert_restores_the_browser_style() {
        let page = |rule: &str| style_of(&alloc::format!(
            "<style>div{{color:#010203;margin:7px}} b{{color:red;margin:3px;font-weight:300}} b{{{rule}}}</style><div><b id=t>x</b></div>"
        ));
        let unset = page("color:unset;margin:unset;font-weight:unset");
        assert_eq!((unset.color, unset.margin_left, unset.font_weight.0), (0xff010203, 0, 400));
        let initial = page("color:initial;margin:initial");
        assert_eq!((initial.color, initial.margin_left), (0xff000000, 0));
        let inherit = page("margin:inherit");
        assert_eq!((inherit.margin_top, inherit.margin_left), (7, 7));
        assert_eq!(page("font-weight:revert").font_weight.0, 700);
        let all = page("all:unset");
        assert_eq!((all.color, all.margin_left, all.font_weight.0), (0xff010203, 0, 400));
    }

    #[test]
    fn revert_layer_shows_what_the_layers_below_say() {
        let page = |rules: &str, inline: &str| style_of(&alloc::format!(
            "<style>@layer low, high; @layer low {{ b {{ color:#010203; margin:7px; width:50px; font-size:20px }} }}{rules}</style>\
             <div style='color:#040506'><b id=t style='{inline}'>x</b></div>"
        ));
        let one = page("@layer high { b { margin:9px; color:red; width:10px } #t { margin:revert-layer; color:revert-layer } }", "");
        assert_eq!((one.margin_left, one.color, one.width), (7, 0xff010203, Some(10)));
        let all = page("@layer high { b { margin:9px; font-size:30px; font-weight:300 } #t { all:revert-layer } }", "");
        assert_eq!((all.margin_left, all.color, all.width), (7, 0xff010203, Some(50)));
        assert_eq!((all.font_size.px(), all.font_weight.0), (20, 700));
        // Below the lowest layer there is the browser, for colours the parent.
        let lowest = page("@layer low { #t { margin:revert-layer; color:revert-layer; font-weight:revert-layer } }", "");
        assert_eq!((lowest.margin_left, lowest.color, lowest.font_weight.0), (0, 0xff040506, 700));
        // Rules outside of layers are above them, the attribute is above all.
        assert_eq!(page("b { margin:9px } #t { margin:var(--none, revert-layer) }", "").margin_left, 7);
        assert_eq!(page("b { margin:9px }", "margin:1px;margin:revert-layer").margin_left, 9);
        let hidden = page("@supports not (all: revert-layer) { b { margin:1px } }", "");
        assert_eq!(hidden.margin_left, 7);
    }

    #[test]
    fn decorations_stay_out_of_separate_boxes() {
        let of = |rule: &str| {
            let style = style_of(&alloc::format!(
                "<style>a{{color:#00f;text-decoration:underline}} #t{{color:red;{rule}}}</style><a href=x><span id=t>x</span></a>"
            ));
            (style.text_decoration == crate::style::TextDeco::Underline).then_some(style.text_decoration_color)
        };
        for rule in ["", "display:block", "position:relative", "display:flex"] {
            assert_eq!(of(rule), Some(0xff0000ff), "{rule}");
        }
        assert_eq!(of("text-decoration:underline"), Some(0));
        assert_eq!(of("text-decoration:dotted red underline 2px"), Some(0xffff0000));
        assert_eq!(of("text-decoration-color:green;text-decoration-line:underline"), Some(0xff008000));
        assert_eq!(of("text-decoration:underline;text-decoration:underline 3 wrong"), Some(0));
        assert_eq!(of("text-decoration:underline transparent").map(|color| color >> 24), Some(0));
        assert_eq!(of("text-decoration:none"), Some(0xff0000ff));
        assert_eq!(of("text-decoration:none;float:left"), None);
        // The line of the link goes on, a box that is not there has none.
        assert_eq!(of("display:contents;text-decoration:underline"), Some(0xff0000ff));
        for rule in ["position:absolute", "position:fixed", "float:left", "display:inline-block", "display:inline-flex"] {
            assert_eq!(of(rule), None, "{rule}");
        }
    }

    #[test]
    fn initial_display_is_inline() {
        for value in ["display:initial", "display:unset", "display:var(--q,initial)", "display:var(--q)", "all:initial", "all:unset"] {
            for tag in ["div", "x-y", "li"] {
                let style = style_of(&alloc::format!("<{tag} id=t style='{value}'>x</{tag}>"));
                assert_eq!(style.display, crate::style::Display::Inline, "{tag} {value}");
            }
        }
        assert_eq!(style_of("<div id=t style='display:revert'>x</div>").display, crate::style::Display::Block);
    }

    #[test]
    fn variables_fill_whole_shorthands() {
        let style = style_of(
            "<style>:root{--c:1,2,3;--b:2px solid;--m:1px 2px;--f:italic 700 20px/2}\
             #t{color:rgb(var(--c,9,9,9));border:var(--b) rgb(var(--c));margin:var(--m) 3px;font:var(--f) serif;\
             background-color:rgb(var(--missing,255,255,255));padding-left:5px;padding-left:var(--missing)}</style><p id=t>x",
        );
        assert_eq!(style.color, 0xff010203);
        assert_eq!((style.border_top.width, style.border_left.color), (2, 0xff010203));
        assert_eq!((style.margin_top, style.margin_right, style.margin_bottom), (1, 2, 3));
        assert_eq!((style.font_size.px(), style.line_height, style.font_weight.0), (20, 40, 700));
        assert_eq!(style.background_color, 0xffffffff);
        assert_eq!(style.padding_left, 0);
    }
}
