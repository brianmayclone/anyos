// Grid helpers
// ---------------------------------------------------------------------------

/// Font sizes for the relative lengths in a track list.
#[derive(Clone, Copy)]
struct TrackUnits {
    font_size: FontSize,
    root_font_size: FontSize,
}

/// `grid-template-columns` and `-rows`; an outer None marks an invalid value.
fn decode_track_list(val: &CssValue, units: TrackUnits) -> Option<Option<Arc<TrackList>>> {
    let list = match val {
        CssValue::None => return Some(None),
        CssValue::Keyword(text) if text.trim().eq_ignore_ascii_case("none") => return Some(None),
        CssValue::Keyword(text) => parse_track_list(text, units)?,
        value => TrackList {
            tracks: vec![single_track(breadth_of(value, units)?)],
            lines: vec![Vec::new(); 2],
            ..TrackList::default()
        },
    };
    Some(Some(Arc::new(list)))
}

/// `grid-auto-columns` and `-rows`
fn decode_auto_tracks(val: &CssValue, units: TrackUnits) -> Option<Vec<TrackSize>> {
    match val {
        CssValue::Keyword(text) => split_track_tokens(text).into_iter().map(|token| parse_track(token, units)).collect(),
        value => Some(vec![single_track(breadth_of(value, units)?)]),
    }
}

fn single_track(breadth: TrackBreadth) -> TrackSize {
    // `1fr` stands for `minmax(auto, 1fr)`.
    let min = if matches!(breadth, TrackBreadth::Fr(_)) { TrackBreadth::Auto } else { breadth };
    TrackSize { min, max: breadth, fit: None }
}

fn breadth_of(value: &CssValue, units: TrackUnits) -> Option<TrackBreadth> {
    Some(match value {
        CssValue::Auto => TrackBreadth::Auto,
        CssValue::Length(v, Unit::Fr) => TrackBreadth::Fr((*v).max(0)),
        CssValue::Length(pct, Unit::Percent) | CssValue::Percentage(pct) => TrackBreadth::Length { px: 0, pct: *pct },
        CssValue::Calc(px, pct) => TrackBreadth::Length { px: *px, pct: *pct },
        CssValue::Number(0) => TrackBreadth::Length { px: 0, pct: 0 },
        CssValue::Length(..) => {
            TrackBreadth::Length { px: resolve_fine_length(value, units.font_size, units.root_font_size)?, pct: 0 }
        }
        CssValue::ViewportMath(text) => {
            let viewport = super::lengths::viewport();
            let (font_size, root_font_size) = (units.font_size, units.root_font_size);
            match crate::css::resolve_layout_math(text, crate::css::MathBasis { viewport, font_size, root_font_size }) {
                CssValue::ViewportMath(_) => return None,
                value => return breadth_of(&value, units),
            }
        }
        _ => return None,
    })
}

fn parse_breadth(token: &str, units: TrackUnits) -> Option<TrackBreadth> {
    let token = token.trim();
    match token.to_ascii_lowercase().as_str() {
        "auto" => return Some(TrackBreadth::Auto),
        "min-content" | "-webkit-min-content" => return Some(TrackBreadth::MinContent),
        "max-content" | "-webkit-max-content" => return Some(TrackBreadth::MaxContent),
        lower => {
            if let Some(factor) = lower.strip_suffix("fr").and_then(|number| number.trim().parse::<f32>().ok()) {
                return (factor >= 0.0).then_some(TrackBreadth::Fr((factor * 100.0).min(1e7) as i32));
            }
        }
    }
    breadth_of(&crate::css::parse_value(&Property::Width, token), units)
}

/// The arguments of a CSS function, or None if it is another one.
fn function_arguments<'a>(token: &'a str, name: &str) -> Option<&'a str> {
    let open = token.find('(')?;
    token[..open].eq_ignore_ascii_case(name).then(|| token[open + 1..].strip_suffix(')'))?
}

fn split_top_comma(text: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    let at = text.char_indices().find(|&(_, c)| {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
        c == ',' && depth == 0
    })?.0;
    Some((&text[..at], &text[at + 1..]))
}

fn parse_track(token: &str, units: TrackUnits) -> Option<TrackSize> {
    if let Some(arguments) = function_arguments(token, "minmax") {
        let (min, max) = split_top_comma(arguments)?;
        let min = parse_breadth(min, units)?;
        return (!matches!(min, TrackBreadth::Fr(_))).then_some(TrackSize { min, max: parse_breadth(max, units)?, fit: None });
    }
    if let Some(argument) = function_arguments(token, "fit-content") {
        let fit = parse_breadth(argument, units).filter(|fit| matches!(fit, TrackBreadth::Length { .. }))?;
        return Some(TrackSize { min: TrackBreadth::Auto, max: TrackBreadth::MaxContent, fit: Some(fit) });
    }
    parse_breadth(token, units).map(single_track)
}

/// Words, functions and `[line names]` of a track list.
fn split_track_tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut depth = 0;
    let mut start = None;
    for (at, c) in text.char_indices() {
        if depth == 0 && (c.is_ascii_whitespace() || c == '[') {
            if let Some(start) = start.take() {
                tokens.push(&text[start..at]);
            }
        }
        if !c.is_ascii_whitespace() && start.is_none() {
            start = Some(at);
        }
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => {
                depth -= 1;
                if depth == 0 && c == ']' {
                    if let Some(start) = start.take() {
                        tokens.push(&text[start..=at]);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(start) = start {
        tokens.push(&text[start..]);
    }
    tokens
}

fn parse_track_list(text: &str, units: TrackUnits) -> Option<TrackList> {
    let mut list = TrackList { lines: vec![Vec::new()], ..TrackList::default() };
    for token in split_track_tokens(text) {
        if let Some(names) = token.strip_prefix('[') {
            let names = names.trim_end_matches(']').split_ascii_whitespace().map(String::from);
            if list.subgrid && list.lines.len() == 1 && list.lines[0].is_empty() {
                list.lines.clear();
            }
            if list.subgrid {
                list.lines.push(names.collect());
            } else if let Some(last) = list.lines.last_mut() {
                last.extend(names);
            }
        } else if token.eq_ignore_ascii_case("subgrid") {
            list.subgrid = true;
        } else if let Some(arguments) = function_arguments(token, "repeat") {
            let (count, tracks) = split_top_comma(arguments)?;
            let inner = parse_track_list(tracks, units)?;
            let count = count.trim();
            let fit = count.eq_ignore_ascii_case("auto-fit");
            if fit || count.eq_ignore_ascii_case("auto-fill") {
                if list.subgrid {
                    continue;
                }
                if list.repeat.is_some() || inner.repeat.is_some() || inner.tracks.is_empty() {
                    return None;
                }
                let before = list.lines.last_mut().map(core::mem::take).unwrap_or_default();
                list.repeat = Some(AutoRepeat { at: list.tracks.len(), before, tracks: inner.tracks, lines: inner.lines, fit });
                continue;
            }
            let count: usize = count.parse().ok().filter(|&count| count > 0)?;
            for _ in 0..count.min(10_000 / inner.tracks.len().max(1)) {
                list.tracks.extend_from_slice(&inner.tracks);
                if let (Some(last), Some(first)) = (list.lines.last_mut(), inner.lines.first()) {
                    last.extend_from_slice(first);
                }
                list.lines.extend_from_slice(&inner.lines[1..]);
            }
        } else {
            list.tracks.push(parse_track(token, units)?);
            list.lines.push(Vec::new());
        }
    }
    (list.subgrid || !list.tracks.is_empty() || list.repeat.is_some() || !list.lines[0].is_empty()).then_some(list)
}

/// Split a string on whitespace, but keep parenthesized groups together.
/// E.g. "12.25rem minmax(0, 1fr)" → ["12.25rem", "minmax(0, 1fr)"]
fn split_whitespace_respecting_parens(s: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut depth: u32 = 0;
    let mut i = 0;
    // Skip leading whitespace.
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    start = i;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b' ' | b'\t' if depth == 0 => {
                if start < i {
                    tokens.push(&s[start..i]);
                }
                // Skip whitespace.
                while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                    i += 1;
                }
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if start < bytes.len() {
        tokens.push(&s[start..]);
    }
    tokens
}

fn apply_padding_shorthand(style: &mut ComputedStyle, value: &str, parent_fs: FontSize, root_fs: FontSize) {
    let parts = split_whitespace_respecting_parens(value);
    if parts.is_empty() {
        return;
    }
    let (top, right, bottom, left) = match parts.len() {
        1 => (parts[0], parts[0], parts[0], parts[0]),
        2 => (parts[0], parts[1], parts[0], parts[1]),
        3 => (parts[0], parts[1], parts[2], parts[1]),
        _ => (parts[0], parts[1], parts[2], parts[3]),
    };
    apply_padding_side(
        &mut style.padding_top,
        &mut style.mixed.padding_top_pct,
        top,
        &Property::PaddingTop,
        parent_fs,
        root_fs,
    );
    apply_padding_side(
        &mut style.padding_right,
        &mut style.mixed.padding_right_pct,
        right,
        &Property::PaddingRight,
        parent_fs,
        root_fs,
    );
    apply_padding_side(
        &mut style.padding_bottom,
        &mut style.mixed.padding_bottom_pct,
        bottom,
        &Property::PaddingBottom,
        parent_fs,
        root_fs,
    );
    apply_padding_side(
        &mut style.padding_left,
        &mut style.mixed.padding_left_pct,
        left,
        &Property::PaddingLeft,
        parent_fs,
        root_fs,
    );
}

fn apply_padding_side(
    px_slot: &mut i32,
    pct_slot: &mut Option<i32>,
    value: &str,
    property: &Property,
    parent_fs: FontSize,
    root_fs: FontSize,
) {
    let mut parsed = crate::css::parse_value(property, value);
    if let CssValue::ViewportMath(text) = &parsed {
        let viewport = super::lengths::viewport();
        let basis = crate::css::MathBasis { viewport, font_size: parent_fs, root_font_size: root_fs };
        parsed = crate::css::resolve_layout_math(text, basis);
    }
    if let Some(size) = padding_length(&parsed, parent_fs, root_fs) {
        (*px_slot, *pct_slot) = size;
    }
}

/// `auto`, `2`, `-1`, `span 3`, `name`, `name 2` or `span name`
fn parse_grid_line(s: &str) -> GridLine {
    let mut span = false;
    let mut number = None;
    let mut name = None;
    for token in s.split_ascii_whitespace() {
        if token.eq_ignore_ascii_case("span") {
            span = true;
        } else if let Ok(n) = token.parse::<i32>() {
            number = Some(n);
        } else if !token.eq_ignore_ascii_case("auto") {
            name = Some(String::from(token));
        }
    }
    match (span, name, number) {
        (true, Some(name), n) => GridLine::SpanNamed(name, n.unwrap_or(1).max(1)),
        (true, None, n) => GridLine::Span(n.unwrap_or(1).max(1)),
        (false, Some(name), None) => GridLine::Named(name),
        (false, Some(name), Some(n)) => GridLine::NamedNth(name, n),
        (false, None, Some(n)) => GridLine::Index(n),
        (false, None, None) => GridLine::Auto,
    }
}

/// An omitted line repeats a name, and is automatic otherwise.
fn omitted_grid_line(other: &GridLine) -> GridLine {
    if matches!(other, GridLine::Named(_)) { other.clone() } else { GridLine::Auto }
}

/// Parse `"start / end"` shorthand into a pair of `GridLine` values.
fn parse_grid_line_pair(s: &str) -> (GridLine, GridLine) {
    let mut lines = s.splitn(2, '/').map(parse_grid_line);
    let start = lines.next().unwrap_or(GridLine::Auto);
    let end = lines.next().unwrap_or_else(|| omitted_grid_line(&start));
    (start, end)
}

/// Extract an integer from a `CssValue::Number` (fixed-point ×100).
fn try_integer(val: &CssValue) -> Option<i32> {
    if let CssValue::Number(v) = val {
        return Some(v / 100);
    }
    None
}

/// Parse an `align-items` / `justify-items` keyword into `AlignItems`.
fn parse_align_items_kw(kw: &str) -> AlignItems {
    let kw = kw.trim();
    let kw = kw
        .strip_prefix("safe ")
        .or_else(|| kw.strip_prefix("unsafe "))
        .unwrap_or(kw)
        .trim();
    match kw {
        "flex-start" | "start" | "self-start" | "left" => AlignItems::FlexStart,
        "flex-end" | "end" | "self-end" | "right" | "last baseline" => AlignItems::FlexEnd,
        "center" => AlignItems::Center,
        "baseline" | "first baseline" => AlignItems::Baseline,
        _ => AlignItems::Stretch,
    }
}

fn parse_inline_axis_alignment_kw(kw: &str) -> Option<InlineAxisAlignment> {
    let kw = kw.trim();
    let kw = kw
        .strip_prefix("safe ")
        .or_else(|| kw.strip_prefix("unsafe "))
        .unwrap_or(kw)
        .trim();
    match kw {
        "flex-start" | "start" | "self-start" => Some(InlineAxisAlignment::Start),
        "flex-end" | "end" | "self-end" => Some(InlineAxisAlignment::End),
        "left" | "legacy" => Some(InlineAxisAlignment::Left),
        "right" => Some(InlineAxisAlignment::Right),
        "center" | "anchor-center" => Some(InlineAxisAlignment::Center),
        "stretch" | "normal" => Some(InlineAxisAlignment::Stretch),
        "baseline" | "first baseline" => Some(InlineAxisAlignment::FirstBaseline),
        "last baseline" => Some(InlineAxisAlignment::LastBaseline),
        _ => None,
    }
}

fn parse_self_alignment_kw(kw: &str) -> Option<Option<AlignItems>> {
    let kw = kw.trim();
    let kw = kw
        .strip_prefix("safe ")
        .or_else(|| kw.strip_prefix("unsafe "))
        .unwrap_or(kw)
        .trim();
    match kw {
        "auto" => Some(None),
        "flex-start" | "start" | "self-start" | "left" => Some(Some(AlignItems::FlexStart)),
        "flex-end" | "end" | "self-end" | "right" | "last baseline" => {
            Some(Some(AlignItems::FlexEnd))
        }
        "center" | "anchor-center" => Some(Some(AlignItems::Center)),
        "stretch" | "normal" => Some(Some(AlignItems::Stretch)),
        "baseline" | "first baseline" => Some(Some(AlignItems::Baseline)),
        "legacy" => Some(Some(AlignItems::FlexStart)),
        _ => None,
    }
}

fn parse_place_items_inline_value(
    kw: &str,
) -> (Option<InlineAxisAlignment>, Option<InlineAxisAlignment>) {
    let mut it = kw.split_whitespace();
    let first = it.next();
    let second = it.next();
    let align = first.and_then(parse_inline_axis_alignment_kw);
    let justify = second
        .and_then(parse_inline_axis_alignment_kw)
        .or_else(|| first.and_then(parse_inline_axis_alignment_kw));
    (align, justify)
}

fn parse_place_self_inline_value(
    kw: &str,
) -> (Option<InlineAxisAlignment>, Option<InlineAxisAlignment>) {
    parse_place_items_inline_value(kw)
}

fn parse_align_content_kw(kw: &str) -> Option<AlignContent> {
    let kw = kw.trim();
    let kw = kw
        .strip_prefix("safe ")
        .or_else(|| kw.strip_prefix("unsafe "))
        .unwrap_or(kw)
        .trim();
    match kw {
        "flex-start" | "start" | "baseline" | "first baseline" => Some(AlignContent::FlexStart),
        "flex-end" | "end" | "last baseline" => Some(AlignContent::FlexEnd),
        "center" | "anchor-center" => Some(AlignContent::Center),
        "space-between" => Some(AlignContent::SpaceBetween),
        "space-around" => Some(AlignContent::SpaceAround),
        "space-evenly" => Some(AlignContent::SpaceEvenly),
        "stretch" | "normal" => Some(AlignContent::Stretch),
        _ => None,
    }
}

fn parse_justify_content_kw(kw: &str) -> Option<JustifyContent> {
    let kw = kw.trim();
    let kw = kw
        .strip_prefix("safe ")
        .or_else(|| kw.strip_prefix("unsafe "))
        .unwrap_or(kw)
        .trim();
    match kw {
        "normal" | "stretch" => Some(JustifyContent::Stretch),
        "flex-start" | "start" | "left" => Some(JustifyContent::FlexStart),
        "flex-end" | "end" | "right" => Some(JustifyContent::FlexEnd),
        "center" | "anchor-center" => Some(JustifyContent::Center),
        "space-between" => Some(JustifyContent::SpaceBetween),
        "space-around" => Some(JustifyContent::SpaceAround),
        "space-evenly" => Some(JustifyContent::SpaceEvenly),
        _ => None,
    }
}

fn parse_place_items_value(kw: &str) -> (AlignItems, AlignItems) {
    let mut parts = kw.split_whitespace();
    let first = parts.next().unwrap_or("stretch");
    let second = parts.next().unwrap_or(first);
    (parse_align_items_kw(first), parse_align_items_kw(second))
}

fn parse_place_self_value(kw: &str) -> (Option<AlignItems>, Option<AlignItems>) {
    let mut parts = kw.split_whitespace();
    let first = parts.next().unwrap_or("auto");
    let second = parts.next().unwrap_or(first);
    (
        parse_self_alignment_kw(first).unwrap_or(None),
        parse_self_alignment_kw(second).unwrap_or(None),
    )
}

fn parse_place_content_value(kw: &str) -> (AlignContent, JustifyContent) {
    let mut parts = kw.split_whitespace();
    let first = parts.next().unwrap_or("stretch");
    let second = parts.next().unwrap_or(first);
    (
        parse_align_content_kw(first).unwrap_or(AlignContent::Stretch),
        parse_justify_content_kw(second).unwrap_or(JustifyContent::FlexStart),
    )
}

fn parse_overflow_keyword(kw: &str) -> OverflowVal {
    match kw {
        "visible" => OverflowVal::Visible,
        "clip" => OverflowVal::Clip,
        "hidden" => OverflowVal::Hidden,
        "scroll" => OverflowVal::Scroll,
        "auto" => OverflowVal::Auto,
        _ => OverflowVal::Visible,
    }
}

// ---------------------------------------------------------------------------
