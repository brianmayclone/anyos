// Media and container conditions, https://www.w3.org/TR/mediaqueries-4/

/// Keep media attributes with their parsed sheets so resize only refilters rules.
pub(crate) type MediaList = MediaQuery;

impl MediaQuery {
    /// A comma separated list. An empty one always applies.
    pub(crate) fn parse(text: &str) -> Self {
        let list = split_selector_list_text(text);
        Self(if list.is_empty() {
            MediaExpr::Known(true)
        } else {
            MediaExpr::Any(list.iter().map(|query| parse_single_media_query(query)).collect())
        })
    }

    pub(crate) fn matches(&self, width: i32, height: i32) -> bool {
        self.matches_for(Medium::Screen, width, height)
    }

    pub(crate) fn matches_for(&self, medium: Medium, width: i32, height: i32) -> bool {
        self.matches_at(medium, width, height, 100)
    }

    pub(crate) fn matches_scaled(&self, width: i32, height: i32, scale_percent: u32) -> bool {
        self.matches_at(Medium::Screen, width, height, scale_percent)
    }

    pub(crate) fn matches_at(&self, medium: Medium, width: i32, height: i32, scale_percent: u32) -> bool {
        let dppx = if medium == Medium::Print { 1.0 } else { scale_percent as f32 / 100.0 };
        self.0.evaluate(medium, Some((width as f32, height as f32, dppx)), &|_, _| None) == Some(true)
    }

    /// Both this list and an inner one have to apply.
    fn and(&self, inner: MediaQuery) -> MediaQuery {
        Self(MediaExpr::All(alloc::vec![self.0.clone(), inner.0]))
    }

    /// Imports store only the URL. Keep their existing 1x resolution filter
    /// until the importing condition can be retained with the sheet.
    fn never_on_screen(&self) -> bool {
        self.0.evaluate(Medium::Screen, None, &|_, _| None) == Some(false)
    }
}

pub fn evaluate_media_query(query: &MediaQuery, viewport_width: i32, viewport_height: i32) -> bool {
    query.matches(viewport_width, viewport_height)
}

impl MediaExpr {
    /// Whether the answer needs more than the width.
    pub(crate) fn asks_height(&self) -> bool {
        match self {
            Self::Not(inner) => inner.asks_height(),
            Self::All(list) | Self::Any(list) => list.iter().any(Self::asks_height),
            Self::Size(feature, ..) => !matches!(feature, MediaSize::Width),
            _ => false,
        }
    }

    /// Whether the answer needs the size of a container.
    pub(crate) fn asks_size(&self) -> bool {
        match self {
            Self::Not(inner) => inner.asks_size(),
            Self::All(list) | Self::Any(list) => list.iter().any(Self::asks_size),
            Self::Size(..) => true,
            _ => false,
        }
    }

    /// Calls `found` with each custom property the answer depends on.
    pub(crate) fn each_custom_property(&self, found: &mut dyn FnMut(&str)) {
        match self {
            Self::Not(inner) => inner.each_custom_property(found),
            Self::All(list) | Self::Any(list) => list.iter().for_each(|item| item.each_custom_property(found)),
            Self::Style { name, .. } => found(name),
            _ => {}
        }
    }

    /// `style` answers whether a custom property has a value, or this one.
    pub(crate) fn evaluate_with(
        &self,
        width: f32,
        height: f32,
        style: &dyn Fn(&str, Option<&str>) -> Option<bool>,
    ) -> Option<bool> {
        self.evaluate(Medium::Screen, Some((width, height, 1.0)), style)
    }

    /// Without a viewport, only evaluate conditions independent of the current
    /// layout. An unknown condition stays unknown under negation.
    fn evaluate(
        &self,
        medium: Medium,
        viewport: Option<(f32, f32, f32)>,
        style: &dyn Fn(&str, Option<&str>) -> Option<bool>,
    ) -> Option<bool> {
        match self {
            Self::Medium(kind) => Some(*kind == medium),
            Self::Known(value) => Some(*value),
            Self::Unknown => None,
            Self::Not(inner) => inner.evaluate(medium, viewport, style).map(|value| !value),
            Self::All(list) => {
                let mut result = Some(true);
                for item in list {
                    match item.evaluate(medium, viewport, style) {
                        Some(false) => return Some(false),
                        None => result = None,
                        Some(true) => {}
                    }
                }
                result
            }
            Self::Any(list) => {
                let mut result = Some(false);
                for item in list {
                    match item.evaluate(medium, viewport, style) {
                        Some(true) => return Some(true),
                        None => result = None,
                        Some(false) => {}
                    }
                }
                result
            }
            Self::Style { name, value } => style(name, value.as_deref()),
            Self::Scheme { dark } => viewport.map(|_| *dark == crate::prefers_dark_color_scheme()),
            Self::Resolution(compare, value) => Some(compare.holds(viewport.map_or(1.0, |v| v.2), *value)),
            Self::Size(feature, compare, value) => {
                let (width, height, _) = viewport?;
                let actual = match feature {
                    MediaSize::Width => width,
                    MediaSize::Height => height,
                    MediaSize::Ratio => width / height.max(1.0),
                };
                Some(compare.holds(actual, *value))
            }
        }
    }
}

impl MediaCompare {
    fn holds(self, a: f32, b: f32) -> bool {
        match self {
            Self::Less => a < b,
            Self::AtMost => a <= b,
            Self::Equal => a == b,
            Self::AtLeast => a >= b,
            Self::More => a > b,
        }
    }

    fn swapped(self) -> Self {
        match self {
            Self::Less => Self::More,
            Self::AtMost => Self::AtLeast,
            Self::Equal => Self::Equal,
            Self::AtLeast => Self::AtMost,
            Self::More => Self::Less,
        }
    }
}

/// The text after a keyword that ends there.
fn after_media_keyword<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = text.get(..keyword.len()).filter(|start| start.eq_ignore_ascii_case(keyword)).map(|_| &text[keyword.len()..])?;
    (rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '(')).then(|| rest.trim_start())
}

fn parse_single_media_query(text: &str) -> MediaExpr {
    let lower = text.trim().to_ascii_lowercase();
    let text = lower.as_str();
    let mut negated = false;
    let mut rest = text;
    if let Some(after) = after_media_keyword(text, "not") {
        if !after.starts_with('(') {
            negated = true;
            rest = after;
        }
    } else if let Some(after) = after_media_keyword(text, "only") {
        rest = after;
    }
    if rest.starts_with('(') || after_media_keyword(rest, "not").is_some() {
        return parse_media_condition(rest).unwrap_or(MediaExpr::Known(false));
    }
    let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '(').unwrap_or(rest.len());
    let kind = match &rest[..end] {
        "all" => MediaExpr::Known(true),
        "screen" => MediaExpr::Medium(Medium::Screen),
        "print" => MediaExpr::Medium(Medium::Print),
        _ => MediaExpr::Known(false),
    };
    let rest = rest[end..].trim_start();
    let query = if rest.is_empty() {
        kind
    } else {
        match after_media_keyword(rest, "and").and_then(parse_media_condition) {
            Some(_) if matches!(kind, MediaExpr::Known(false)) => kind,
            Some(condition) => MediaExpr::All(alloc::vec![kind, condition]),
            None => return MediaExpr::Known(false),
        }
    };
    match query {
        MediaExpr::Known(value) => MediaExpr::Known(value != negated),
        query if negated => MediaExpr::Not(Box::new(query)),
        query => query,
    }
}

/// `not (…)`, or groups joined by `and` or `or`. Names of custom properties
/// depend on upper and lower case, all else does not.
fn parse_media_condition(text: &str) -> Option<MediaExpr> {
    let mut rest = text.trim();
    let mut terms = Vec::new();
    let mut any = false;
    loop {
        let negated = match after_media_keyword(rest, "not") {
            Some(after) => {
                rest = after;
                true
            }
            None => false,
        };
        let open = rest.find('(')?;
        let mut depth = 0;
        let close = rest.char_indices().skip_while(|&(at, _)| at < open).find_map(|(at, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(at)
        })?;
        let inner = rest[open + 1..close].trim();
        let term = if rest[..open].eq_ignore_ascii_case("style") {
            parse_style_feature(inner)
        } else if open > 0 {
            // Other functions.
            MediaExpr::Unknown
        } else if inner.starts_with('(') || after_media_keyword(inner, "not").is_some() {
            parse_media_condition(inner)?
        } else {
            parse_media_feature(&inner.to_ascii_lowercase())
        };
        terms.push(if negated { MediaExpr::Not(Box::new(term)) } else { term });
        rest = rest[close + 1..].trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(after) = after_media_keyword(rest, "and") {
            rest = after;
        } else {
            rest = after_media_keyword(rest, "or")?;
            any = true;
        }
    }
    Some(match terms.len() {
        1 => terms.pop()?,
        _ if any => MediaExpr::Any(terms),
        _ => MediaExpr::All(terms),
    })
}

/// The inside of `style(…)` (CSS Containment 3, section 3.2). Other browsers
/// ask for custom properties only, too.
fn parse_style_feature(text: &str) -> MediaExpr {
    let (name, value) = match text.split_once(':') {
        Some((name, value)) => (name.trim(), Some(value.trim())),
        None => (text, None),
    };
    if !name.starts_with("--") || name.contains(char::is_whitespace) || value.is_some_and(|value| value.contains("var(")) {
        return MediaExpr::Unknown;
    }
    MediaExpr::Style { name: String::from(name), value: value.map(String::from) }
}

fn parse_media_feature(text: &str) -> MediaExpr {
    if let Some((name, value)) = text.split_once(':') {
        let (name, value) = (name.trim(), value.trim());
        let name = name.strip_prefix("-webkit-").unwrap_or(name);
        return if let Some(name) = name.strip_prefix("min-") {
            compare_media_feature(name, MediaCompare::AtLeast, value)
        } else if let Some(name) = name.strip_prefix("max-") {
            compare_media_feature(name, MediaCompare::AtMost, value)
        } else {
            keyword_media_feature(name, value)
                .unwrap_or_else(|| compare_media_feature(name, MediaCompare::Equal, value))
        };
    }
    if !text.contains(['<', '>', '=']) {
        return match text {
            "hover" | "any-hover" | "pointer" | "any-pointer" | "update" | "overflow-inline" => {
                MediaExpr::Medium(Medium::Screen)
            }
            "color" | "scripting" | "color-gamut" | "overflow-block" => MediaExpr::Known(true),
            "width" => MediaExpr::Size(MediaSize::Width, MediaCompare::More, 0.0),
            "height" => MediaExpr::Size(MediaSize::Height, MediaCompare::More, 0.0),
            "monochrome" | "color-index" | "grid" | "forced-colors" | "inverted-colors" | "prefers-contrast"
            | "prefers-reduced-motion" | "prefers-reduced-data" | "prefers-reduced-transparency" => MediaExpr::Known(false),
            _ => MediaExpr::Unknown,
        };
    }
    // `width >= 40rem`, `40rem <= width` or `40rem <= width < 60rem`.
    let mut parts = Vec::new();
    let mut signs = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let equal = bytes.get(at + 1) == Some(&b'=');
        let sign = match (bytes[at], equal) {
            (b'<', true) => MediaCompare::AtMost,
            (b'<', false) => MediaCompare::Less,
            (b'>', true) => MediaCompare::AtLeast,
            (b'>', false) => MediaCompare::More,
            (b'=', _) => MediaCompare::Equal,
            _ => {
                at += 1;
                continue;
            }
        };
        parts.push(text[start..at].trim());
        signs.push(sign);
        at += if equal { 2 } else { 1 };
        start = at;
    }
    parts.push(text[start..].trim());
    match (parts.as_slice(), signs.as_slice()) {
        (&[a, b], &[sign]) => {
            if a.starts_with(|c: char| c.is_ascii_alphabetic()) && !a.contains('(') {
                compare_media_feature(a, sign, b)
            } else {
                compare_media_feature(b, sign.swapped(), a)
            }
        }
        (&[low, name, high], &[first, second]) => MediaExpr::All(alloc::vec![
            compare_media_feature(name, first.swapped(), low),
            compare_media_feature(name, second, high),
        ]),
        _ => MediaExpr::Unknown,
    }
}

fn compare_media_feature(name: &str, compare: MediaCompare, value: &str) -> MediaExpr {
    let size = match name {
        "width" | "device-width" | "inline-size" => MediaSize::Width,
        "height" | "device-height" | "block-size" => MediaSize::Height,
        "aspect-ratio" | "device-aspect-ratio" => {
            let ratio = match value.split_once('/') {
                Some((a, b)) => parse_float_px(a).zip(parse_float_px(b)).map(|(a, b)| a / b),
                None => parse_float_px(value),
            };
            return ratio.map_or(MediaExpr::Unknown, |ratio| MediaExpr::Size(MediaSize::Ratio, compare, ratio));
        }
        "resolution" | "device-pixel-ratio" => {
            let unit = value.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            let scale = match unit {
                "dppx" | "x" | "" => 1.0,
                "dpi" => 1.0 / 96.0,
                "dpcm" => 2.54 / 96.0,
                _ => return MediaExpr::Unknown,
            };
            // Evaluate at the current screen scale when applying the sheet.
            return parse_float_px(value).map_or(MediaExpr::Unknown, |n| MediaExpr::Resolution(compare, n * scale));
        }
        "color" => return parse_float_px(value).map_or(MediaExpr::Unknown, |n| MediaExpr::Known(compare.holds(8.0, n))),
        "monochrome" | "color-index" | "grid" => {
            return parse_float_px(value).map_or(MediaExpr::Unknown, |n| MediaExpr::Known(compare.holds(0.0, n)));
        }
        _ => return MediaExpr::Unknown,
    };
    parse_media_length(value).map_or(MediaExpr::Unknown, |px| MediaExpr::Size(size, compare, px))
}

fn keyword_media_feature(name: &str, value: &str) -> Option<MediaExpr> {
    let expected = match name {
        "prefers-color-scheme" => return Some(MediaExpr::Scheme { dark: value == "dark" }),
        "orientation" => return Some(match value {
            "landscape" => MediaExpr::Size(MediaSize::Ratio, MediaCompare::More, 1.0),
            "portrait" => MediaExpr::Size(MediaSize::Ratio, MediaCompare::AtMost, 1.0),
            _ => MediaExpr::Unknown,
        }),
        "hover" | "any-hover" => return Some(device_keyword(value, "hover", "none")),
        "pointer" | "any-pointer" => return Some(device_keyword(value, "fine", "none")),
        "prefers-reduced-motion" | "prefers-contrast" | "prefers-reduced-data" | "prefers-reduced-transparency" => "no-preference",
        "color-gamut" => "srgb",
        "display-mode" => "browser",
        "forced-colors" | "inverted-colors" => "none",
        "scripting" => "enabled",
        "update" => return Some(device_keyword(value, "fast", "none")),
        "scan" => "progressive",
        "dynamic-range" | "video-dynamic-range" => "standard",
        "overflow-block" => return Some(device_keyword(value, "scroll", "paged")),
        "overflow-inline" => return Some(device_keyword(value, "scroll", "none")),
        _ => return None,
    };
    Some(MediaExpr::Known(value == expected))
}

fn device_keyword(value: &str, screen: &str, print: &str) -> MediaExpr {
    if value == screen {
        MediaExpr::Medium(Medium::Screen)
    } else if value == print {
        MediaExpr::Medium(Medium::Print)
    } else {
        MediaExpr::Known(false)
    }
}

/// CSS pixels of the first entry of a `sizes` attribute that applies
/// (HTML, 4.8.4.2.2: parse a sizes attribute).
pub(crate) fn source_size(sizes: &str, viewport: (i32, i32), scale_percent: u32) -> i32 {
    let basis = MathBasis { viewport, font_size: FontSize::MEDIUM, root_font_size: FontSize::MEDIUM };
    for entry in split_selector_list_text(sizes) {
        let entry = entry.trim();
        let start = if entry.ends_with(')') {
            let mut depth = 0;
            let open = entry.char_indices().rev().find(|(_, c)| {
                depth += match c { ')' => 1, '(' => -1, _ => 0 };
                depth == 0
            }).map_or(0, |(at, _)| at);
            entry[..open].rfind(|c: char| c.is_ascii_whitespace() || c == ')').map_or(0, |at| at + 1)
        } else {
            entry.rfind(|c: char| c.is_ascii_whitespace() || c == ')').map_or(0, |at| at + 1)
        };
        let (condition, size) = (entry[..start].trim(), entry[start..].to_ascii_lowercase());
        if !condition.is_empty() && !MediaQuery::parse(condition).matches_scaled(viewport.0, viewport.1, scale_percent) {
            continue;
        }
        if let CssValue::Length(px, Unit::Px) = resolve_math(&alloc::format!("calc({size})"), basis) {
            if px >= 0 {
                return px / 100;
            }
        }
    }
    viewport.0
}

fn parse_media_length(value: &str) -> Option<f32> {
    if value.contains('(') {
        // Font relative units refer to the initial font size.
        let basis = MathBasis { viewport: (0, 0), font_size: FontSize::MEDIUM, root_font_size: FontSize::MEDIUM };
        return match resolve_math(value, basis) {
            CssValue::Length(px, Unit::Px) => Some(px as f32 / 100.0),
            _ => None,
        };
    }
    let digits = value.trim_start_matches(['-', '+']);
    let number = parse_float_px(digits)?;
    let number = if value.starts_with('-') { -number } else { number };
    let unit = digits.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let scale = match unit {
        "px" => 1.0,
        "rem" | "em" => 16.0,
        "ch" | "ex" => 8.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "pt" => 96.0 / 72.0,
        "" if number == 0.0 => 0.0,
        _ => return None,
    };
    Some(number * scale)
}

#[cfg(test)]
mod media_query_tests {
    use super::*;

    #[test]
    fn one_sheet_can_target_paper_and_screen_independently() {
        let sheet = parse_stylesheet("@media print { @media (min-width: 600px) { p { color: red } } }");
        let query = &sheet.media_rules.iter().find(|block| !block.rules.is_empty()).unwrap().query;
        assert!(!query.matches(800, 900));
        assert!(query.matches_for(Medium::Print, 600, 900));
        assert!(!query.matches_for(Medium::Print, 599, 900));
        assert!(!query.matches(800, 900));
        for (text, screen, print) in [
            ("screen, only print", true, true),
            ("not print", true, false),
            ("not screen and (min-width: 1px)", false, true),
            ("print and (unknown-feature)", false, false),
            ("(overflow-block: paged) and (overflow-inline: none)", false, true),
            ("(hover: none) and (pointer: none) and (update: none)", false, true),
            ("(hover) or (pointer) or (update) or (overflow-inline)", true, false),
        ] {
            let query = MediaQuery::parse(text);
            assert_eq!(query.matches(800, 900), screen, "{text}");
            assert_eq!(query.matches_for(Medium::Print, 800, 900), print, "{text}");
        }
    }

    #[test]
    fn screen_imports_keep_conditions_that_can_change() {
        let sheet = parse_stylesheet(r#"
            @import "paper" print and (min-width: 10px);
            @import "small" print, screen and (max-width: 100px);
            @import "dark" screen and (prefers-color-scheme: dark);
            @import "screen" not print;
        "#);
        assert_eq!(sheet.imports, ["small", "dark", "screen"]);
    }

    #[test]
    fn resolution_changes_without_reparsing_the_query() {
        let sheet = parse_stylesheet(r#"
            @import "hidpi" (min-resolution: 2dppx);
            @import "normal" (max-resolution: 1dppx);
        "#);
        assert_eq!(sheet.imports, ["normal"]);
        for condition in ["(min-resolution: 144dpi)", "(resolution >= 1.5x)",
                          "(-webkit-min-device-pixel-ratio: 1.5)"] {
            let query = MediaQuery::parse(condition);
            assert!(!query.matches_scaled(800, 600, 100), "{condition}");
            assert!(query.matches_scaled(800, 600, 150), "{condition}");
            assert!(!query.matches_at(Medium::Print, 800, 600, 200));
        }
        let sizes = "(min-resolution: 2dppx) 30px, 60px";
        assert_eq!(source_size(sizes, (800, 600), 150), 60);
        assert_eq!(source_size(sizes, (800, 600), 200), 30);
    }

    #[test]
    fn media_queries_follow_the_grammar() {
        for (text, width, height, expected) in [
            ("", 800, 600, true),
            ("(min-width: 1280px)", 1365, 700, true),
            ("(min-width: 1280px)", 1024, 700, false),
            ("(width >= 48rem)", 768, 700, true),
            ("(width>=48rem)", 767, 700, false),
            ("(width < 48rem)", 768, 700, false),
            ("(40rem<=width<60rem)", 640, 700, true),
            ("(40rem<=width<60rem)", 960, 700, false),
            ("(600px < width)", 600, 700, false),
            ("not all and (min-width: 768px)", 640, 700, true),
            ("not all and (min-width: 768px)", 1365, 700, false),
            ("print, (min-width: 100px)", 800, 700, true),
            ("print, screen and (max-width: 100px)", 800, 700, false),
            ("only print", 800, 700, false),
            ("not print", 800, 700, true),
            ("print and (min-width: 1px)", 800, 700, false),
            ("not (min-width: 900px)", 800, 700, true),
            ("(min-width: 900px) or (hover: hover)", 800, 700, true),
            ("((min-width: 900px) or (hover)) and (not (width: 5px))", 800, 700, true),
            ("(min-width: 1px)and (max-width: 900px)", 800, 700, true),
            ("(orientation: portrait)", 800, 800, true),
            ("(min-aspect-ratio: 16/9)", 1600, 900, true),
            ("(max-aspect-ratio: 1)", 1600, 900, false),
            ("(-webkit-min-device-pixel-ratio: 2), (min-resolution: 192dpi)", 800, 700, false),
            ("(min-resolution: 1dppx)", 800, 700, true),
            ("(prefers-reduced-motion: reduce)", 800, 700, false),
            ("(prefers-reduced-motion)", 800, 700, false),
            ("not (unheard-of: 3)", 800, 700, false),
            ("(unheard-of: 3), screen", 800, 700, true),
            ("only all and (pointer: fine), only all and (pointer: coarse)", 800, 700, true),
            ("only screen and (-webkit-min-device-pixel-ratio:0)", 800, 700, true),
        ] {
            assert_eq!(MediaQuery::parse(text).matches(width, height), expected, "{text} at {width}x{height}");
        }
    }
}
