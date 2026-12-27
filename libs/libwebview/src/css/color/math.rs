/// The color function with the results of its math functions, or nothing if
/// it has none: `hsl(0 calc(0% + 82%) 44%)`.
fn without_math(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut done = 0;
    let mut at = text.find('(')? + 1;
    while let Some(open) = text[at..].find('(').map(|found| at + found) {
        at = open + 1;
        let start = text[..open].rfind(|c: char| !c.is_ascii_alphanumeric() && c != '-').map_or(0, |before| before + 1);
        if start < done || !is_math_function(&text[start..open]) {
            continue;
        }
        let mut depth = 0;
        let end = text[open..].find(|c| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth == 0
        })? + open + 1;
        let term = &text[start..end];
        // Percentages can be compared here, as they are all of the same kind.
        let any = FontSize::MEDIUM;
        let basis = MathBasis { viewport: (1000, 1000), font_size: any, root_font_size: any };
        let (value, unit) = match resolve_math(term, basis) {
            CssValue::Number(value) => (value, ""),
            CssValue::Percentage(value) => (value, "%"),
            // Nothing is left of the percentages.
            CssValue::Length(0, Unit::Px) if term.contains('%') => (0, "%"),
            _ => return None,
        };
        let sign = if value < 0 { "-" } else { "" };
        let size = value.unsigned_abs();
        out.push_str(&text[done..start]);
        out.push_str(&alloc::format!("{sign}{}.{:02}{unit}", size / 100, size % 100));
        done = end;
        at = end;
    }
    (done > 0).then(|| {
        out.push_str(&text[done..]);
        out
    })
}

#[cfg(test)]
mod math_in_colors {
    use super::*;

    #[test]
    fn components_can_be_calculated() {
        for (text, color) in [
            ("hsl(calc(0 + 0) calc(0% + 82%) calc(0% + 44%))", "hsl(0 82% 44%)"),
            ("hsl(0 0% calc(0% + 100%) / calc(1 / 2))", "hsl(0 0% 100% / .5)"),
            ("hsl(0, calc(5% - 5%), max(10%, 20%))", "hsl(0, 0%, 20%)"),
            ("rgba(calc(255 / 2), 0, 0, calc(1 - .25))", "rgba(127.5, 0, 0, .75)"),
            ("color-mix(in srgb, hsl(0 calc(1% + 81%) 44%), #fff)", "color-mix(in srgb, hsl(0 82% 44%), #fff)"),
        ] {
            assert!(try_parse_color(color).is_some());
            assert_eq!(try_parse_color(text), try_parse_color(color), "{text}");
        }
    }
}
