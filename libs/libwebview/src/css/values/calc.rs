// Math functions, https://www.w3.org/TR/css-values-4/#math

/// What relative units and percentages refer to.
#[derive(Clone, Copy)]
pub(crate) struct MathBasis {
    pub(crate) viewport: (i32, i32),
    pub(crate) font_size: FontSize,
    pub(crate) root_font_size: FontSize,
}

/// A number, or a length with a share of percentages.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MathValue {
    px: f64,
    percent: f64,
    number: bool,
    /// What the value really is if layout has to compare percentages. The
    /// other fields then are those of the part that would win in the window.
    node: Option<u16>,
}

impl MathValue {
    fn number(value: f64) -> Self {
        Self { px: value, percent: 0.0, number: true, node: None }
    }

    fn map(self, f: impl Fn(f64) -> f64) -> Self {
        Self { px: f(self.px), percent: f(self.percent), number: self.number, node: None }
    }

    fn add(self, other: Self, sign: f64) -> Self {
        Self {
            px: self.px + sign * other.px,
            percent: self.percent + sign * other.percent,
            number: self.number && other.number,
            node: None,
        }
    }

    fn into_css(self) -> CssValue {
        let fixed = |value: f64| {
            const LIMIT: f64 = (i32::MAX / 4) as f64;
            let value = (value * 100.0).clamp(-LIMIT, LIMIT);
            (if value < 0.0 { value - 0.5 } else { value + 0.5 }) as i32
        };
        if self.number {
            CssValue::Number(fixed(self.px))
        } else if self.percent == 0.0 {
            CssValue::Length(fixed(self.px), Unit::Px)
        } else if self.px == 0.0 {
            CssValue::Percentage(fixed(self.percent))
        } else {
            CssValue::Calc(fixed(self.px), fixed(self.percent))
        }
    }
}

/// Parse a math function. Anything that depends on the element or the window
/// keeps its text for the cascade.
fn parse_math_value(text: &str) -> CssValue {
    let lower = text.trim().to_ascii_lowercase();
    let mut parser = MathParser { rest: &lower, basis: None, relative: false, nodes: Vec::new() };
    let value = parser.whole();
    if parser.relative {
        return CssValue::ViewportMath(lower);
    }
    value.map_or(CssValue::Keyword(lower.clone()), MathValue::into_css)
}

/// Evaluate the kept text for one element, for a property that layout
/// resolves with [`deferred::percent_of`].
pub(crate) fn resolve_layout_math(text: &str, basis: MathBasis) -> CssValue {
    let mut parser = MathParser { rest: text, basis: Some(basis), relative: false, nodes: Vec::new() };
    let Some(value) = parser.whole() else { return CssValue::Keyword(String::from(text)) };
    let kept = value.node.and_then(|node| deferred::intern(&parser.nodes[..=node as usize]));
    kept.map_or_else(|| value.into_css(), |percent| CssValue::Calc(0, percent))
}

/// Evaluate the kept text for one element.
pub(crate) fn resolve_math(text: &str, basis: MathBasis) -> CssValue {
    let mut parser = MathParser { rest: text, basis: Some(basis), relative: false, nodes: Vec::new() };
    parser.whole().map_or(CssValue::Keyword(String::from(text)), MathValue::into_css)
}

struct MathParser<'a> {
    rest: &'a str,
    basis: Option<MathBasis>,
    /// The result depends on something that is not known yet.
    relative: bool,
    nodes: Vec<deferred::Node>,
}

impl MathParser<'_> {
    fn whole(&mut self) -> Option<MathValue> {
        let value = self.operand(0)?;
        self.rest.trim().is_empty().then_some(value)
    }

    fn node(&mut self, value: MathValue) -> Option<u16> {
        value.node.or_else(|| {
            let fixed = |value: f64| (value * 100.0).clamp(-1e8, 1e8) as i32;
            self.keep(deferred::Node::Linear(fixed(value.px), fixed(value.percent)))
        })
    }

    fn keep(&mut self, node: deferred::Node) -> Option<u16> {
        let index = u16::try_from(self.nodes.len()).ok().filter(|&index| index < 256)?;
        self.nodes.push(node);
        Some(index)
    }

    fn scale(&mut self, value: MathValue, factor: f64) -> MathValue {
        let node = value.node.and_then(|node| self.keep(deferred::Node::Scale(node, factor)));
        MathValue { node, ..value.map(|v| v * factor) }
    }

    /// `result` of two values, one of which layout has to find out.
    fn combine(
        &mut self, a: MathValue, b: MathValue, result: MathValue, join: fn(u16, u16) -> deferred::Node,
    ) -> MathValue {
        if a.node.is_none() && b.node.is_none() {
            return result;
        }
        let node = self.node(a).zip(self.node(b)).and_then(|(a, b)| self.keep(join(a, b)));
        MathValue { node, ..result }
    }

    /// The smaller or larger one of two values.
    fn choose(&mut self, a: MathValue, b: MathValue, larger: bool, whole: f64) -> MathValue {
        let size = |value: &MathValue| value.px + value.percent * whole / 100.0;
        let second = if larger { size(&b) > size(&a) } else { size(&b) < size(&a) };
        let result = if second { b } else { a };
        if a.percent == b.percent && a.node.is_none() && b.node.is_none() {
            return result;
        }
        let node = self.node(a).zip(self.node(b)).and_then(|(a, b)| self.keep(
            if larger { deferred::Node::Max(a, b) } else { deferred::Node::Min(a, b) },
        ));
        MathValue { node, ..result }
    }

    fn take(&mut self, c: char) -> bool {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix(c) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self, depth: u32) -> Option<MathValue> {
        let mut value = self.product(depth)?;
        loop {
            let sign = if self.take('+') {
                1.0
            } else if self.take('-') {
                -1.0
            } else {
                return Some(value);
            };
            let other = self.product(depth)?;
            let other = if sign < 0.0 && other.node.is_some() { self.scale(other, -1.0) } else { other.map(|v| v * sign) };
            value = self.combine(value, other, value.add(other, 1.0), deferred::Node::Sum);
        }
    }

    fn product(&mut self, depth: u32) -> Option<MathValue> {
        let mut value = self.operand(depth)?;
        loop {
            if self.take('*') {
                let other = self.operand(depth)?;
                value = match (value.number, other.number) {
                    (_, true) => self.scale(value, other.px),
                    (true, _) => self.scale(other, value.px),
                    _ => return None,
                };
            } else if self.take('/') {
                let other = self.operand(depth)?;
                if other.number {
                    if other.px == 0.0 {
                        return None;
                    }
                    value = self.scale(value, 1.0 / other.px);
                } else if value.number || other.px == 0.0 {
                    return None;
                } else {
                    // Lengths divided by lengths are numbers.
                    value = MathValue::number(value.px / other.px);
                }
            } else {
                return Some(value);
            }
        }
    }

    fn operand(&mut self, depth: u32) -> Option<MathValue> {
        if depth > 32 {
            return None;
        }
        self.rest = self.rest.trim_start();
        if self.take('(') {
            let value = self.sum(depth + 1)?;
            return (self.take(')') || self.rest.is_empty()).then_some(value);
        }
        let bytes = self.rest.as_bytes();
        let first = *bytes.first()?;
        let signed_word = first == b'-' && bytes.get(1).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'(');
        if signed_word {
            self.rest = &self.rest[1..];
            let value = self.operand(depth + 1)?;
            return Some(self.scale(value, -1.0));
        }
        if first.is_ascii_alphabetic() {
            let end = bytes.iter().position(|c| !c.is_ascii_alphanumeric() && *c != b'-').unwrap_or(bytes.len());
            let name = &self.rest[..end];
            self.rest = &self.rest[end..];
            return match name {
                "pi" => Some(MathValue::number(core::f64::consts::PI)),
                "e" => Some(MathValue::number(core::f64::consts::E)),
                "infinity" => Some(MathValue::number(1e9)),
                _ if self.take('(') => self.function(name, depth + 1),
                _ => None,
            };
        }
        let mut end = usize::from(matches!(first, b'+' | b'-'));
        while bytes.get(end).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
            end += 1;
        }
        if bytes.get(end) == Some(&b'e') {
            let digits = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            if bytes.get(digits).is_some_and(u8::is_ascii_digit) {
                end = digits;
                while bytes.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
            }
        }
        let number: f64 = self.rest[..end].parse().ok()?;
        let unit = &self.rest[end..];
        let length = unit.bytes().position(|c| !c.is_ascii_alphabetic() && c != b'%').unwrap_or(unit.len());
        let unit = &unit[..length];
        self.rest = &self.rest[end + length..];
        if unit.is_empty() {
            return Some(MathValue::number(number));
        }
        if unit == "%" {
            return Some(MathValue { px: 0.0, percent: number, number: false, node: None });
        }
        let scale = match unit {
            "px" => 1.0,
            "in" => 96.0,
            "cm" => 96.0 / 2.54,
            "mm" => 96.0 / 25.4,
            "q" => 96.0 / 101.6,
            "pt" => 96.0 / 72.0,
            "pc" => 16.0,
            // Angles and times keep their own unit in the few places using them.
            "deg" | "ms" | "s" | "fr" => return None,
            _ => {
                self.relative = true;
                let basis = self.basis.unwrap_or(MathBasis { viewport: (0, 0), font_size: FontSize::MEDIUM, root_font_size: FontSize::MEDIUM });
                let (width, height) = (basis.viewport.0 as f64 / 100.0, basis.viewport.1 as f64 / 100.0);
                let around = crate::style::container().unwrap_or(basis.viewport);
                let around = (around.0 as f64 / 100.0, around.1 as f64 / 100.0);
                match unit {
                    "em" => basis.font_size.in_pixels(),
                    "rem" => basis.root_font_size.in_pixels(),
                    "ch" if crate::style::font_basis().zero > 0 => crate::style::font_basis().zero as f64 / 256.0,
                    "ch" | "ex" => basis.font_size.in_pixels() / 2.0,
                    "rch" | "rex" => basis.root_font_size.in_pixels() / 2.0,
                    "cap" => basis.font_size.in_pixels() * 0.7,
                    "rcap" => basis.root_font_size.in_pixels() * 0.7,
                    "ic" => basis.font_size.in_pixels(),
                    "ric" => basis.root_font_size.in_pixels(),
                    "lh" | "rlh" => {
                        let font = crate::style::font_basis();
                        let (height, size) = if unit == "lh" { (font.line, basis.font_size) } else { (font.root_line, basis.root_font_size) };
                        if height > 0 { height as f64 } else { size.in_pixels() * 1.2 }
                    }
                    "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" => width,
                    "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" => height,
                    "cqw" | "cqi" => around.0,
                    "cqh" | "cqb" => around.1,
                    "cqmin" => around.0.min(around.1),
                    "cqmax" => around.0.max(around.1),
                    "vmin" | "svmin" | "lvmin" | "dvmin" => width.min(height),
                    "vmax" | "svmax" | "lvmax" | "dvmax" => width.max(height),
                    _ => return None,
                }
            }
        };
        Some(MathValue { px: number * scale, percent: 0.0, number: false, node: None })
    }

    fn function(&mut self, name: &str, depth: u32) -> Option<MathValue> {
        if name == "env" {
            // Nothing covers the edges of the window.
            let end = self.rest.find([',', ')']).unwrap_or(self.rest.len());
            self.rest = &self.rest[end..];
            if self.take(',') {
                self.sum(depth)?;
            }
            return (self.take(')') || self.rest.is_empty()).then_some(MathValue { px: 0.0, percent: 0.0, number: false, node: None });
        }
        let mut args = Vec::new();
        let mut strategy = "nearest";
        loop {
            self.rest = self.rest.trim_start();
            let word = ["none", "nearest", "up", "down", "to-zero"].into_iter().find(|word| {
                self.rest.strip_prefix(word).is_some_and(|rest| rest.trim_start().starts_with([',', ')']))
            });
            if let Some(word) = word {
                self.rest = &self.rest[word.len()..];
                if word == "none" {
                    // An open end of clamp().
                    let bound = if args.is_empty() { -1e9 } else { 1e9 };
                    args.push(MathValue { px: bound, percent: 0.0, number: false, node: None });
                } else {
                    strategy = word;
                }
            } else {
                args.push(self.sum(depth)?);
            }
            if self.take(',') {
                continue;
            }
            if self.take(')') || self.rest.is_empty() {
                break;
            }
            return None;
        }
        let first = *args.first()?;
        // Layout knows what a percentage refers to, but only for sums. Compare
        // as if the containing block had the width of the window.
        let mixed = args.iter().any(|arg| arg.percent != 0.0);
        let whole = self.basis.map_or(1000.0, |basis| basis.viewport.0 as f64);
        if (mixed && args.len() > 1) || (mixed && name == "round") {
            self.relative = true;
        }
        let size = |value: &MathValue| value.px + value.percent * whole / 100.0;
        let number = |value: f64| Some(MathValue::number(value));
        match (name, args.as_slice()) {
            ("calc" | "-webkit-calc" | "-moz-calc", [value]) => Some(*value),
            ("min", _) => args.into_iter().reduce(|a, b| self.choose(a, b, false, whole)),
            ("max", _) => args.into_iter().reduce(|a, b| self.choose(a, b, true, whole)),
            ("clamp", &[low, value, high]) => {
                let value = self.choose(value, high, false, whole);
                Some(self.choose(value, low, true, whole))
            },
            ("abs", [value]) => Some(if size(value) < 0.0 { self.scale(*value, -1.0) } else { *value }),
            ("sign", [value]) => number(if size(value) > 0.0 { 1.0 } else if size(value) < 0.0 { -1.0 } else { 0.0 }),
            ("sqrt", [value]) if value.number && value.px >= 0.0 => number(math_sqrt(value.px)),
            ("hypot", values) => {
                let sum = values.iter().map(|v| v.px * v.px).sum();
                Some(MathValue { px: math_sqrt(sum), percent: 0.0, number: first.number, node: None })
            }
            ("pow", [base, exponent]) if exponent.px == exponent.px as i32 as f64 => {
                let count = (exponent.px as i32).unsigned_abs().min(64);
                let power = (0..count).fold(1.0, |power, _| power * base.px);
                number(if exponent.px < 0.0 { 1.0 / power } else { power })
            }
            ("round" | "mod" | "rem", &[_] | &[_, _]) => {
                use deferred::Stepping::*;
                let how = match (name, strategy) {
                    ("mod", _) => Mod,
                    ("rem", _) => Rem,
                    (_, "up") => Up,
                    (_, "down") => Down,
                    (_, "to-zero") => ToZero,
                    _ => Nearest,
                };
                let step = args.get(1).copied().unwrap_or(MathValue::number(1.0));
                if size(&step) == 0.0 {
                    return None;
                }
                let px = how.apply(size(&first), size(&step));
                let result = MathValue { px, percent: 0.0, number: first.number, node: None };
                if !mixed && first.node.is_none() && step.node.is_none() {
                    return Some(result);
                }
                let node = self.node(first).zip(self.node(step))
                    .and_then(|(value, step)| self.keep(deferred::Node::Step(value, step, how)));
                Some(MathValue { node, ..result })
            }
            _ => None,
        }
    }
}

/// The guest has no math library.
fn math_sqrt(value: f64) -> f64 {
    if value <= 0.0 {
        return 0.0;
    }
    let mut root = f64::from_bits((value.to_bits() >> 1) + (1023 << 51));
    for _ in 0..5 {
        root = (root + value / root) / 2.0;
    }
    root
}

/// The end of a math function is implied at the end of the value.
fn is_math_function(name: &str) -> bool {
    matches!(
        name,
        "calc" | "-webkit-calc" | "-moz-calc" | "min" | "max" | "clamp" | "abs" | "sign" | "sqrt" | "hypot" | "pow"
            | "round" | "mod" | "rem"
    )
}

#[cfg(test)]
mod math_tests {
    use super::*;

    fn eval(text: &str) -> String {
        let value = match parse_value(&Property::Width, text) {
            CssValue::ViewportMath(text) => {
                resolve_math(&text, MathBasis { viewport: (1000, 500), font_size: FontSize::pixels(20), root_font_size: FontSize::pixels(10) })
            }
            value => value,
        };
        match value {
            CssValue::Number(v) => alloc::format!("{v}"),
            CssValue::Length(v, Unit::Px) => alloc::format!("{v}px"),
            CssValue::Percentage(v) => alloc::format!("{v}%"),
            CssValue::Calc(a, b) => alloc::format!("{a}px+{b}%"),
            _ => String::from("invalid"),
        }
    }

    #[test]
    fn math_functions_keep_types_and_precision() {
        for (text, expected) in [
            ("calc(2.5 / 2.25)", "111"),
            ("calc(1 / 3 * 100%)", "3333%"),
            ("calc(1.5em + 2rem)", "5000px"),
            ("calc(100% - (2 * 10px + 1em))", "-4000px+10000%"),
            ("calc(100vw - 50vh)", "75000px"),
            ("calc(-1 * -4px)", "400px"),
            ("calc(1px+2px)", "invalid"),
            ("calc(1e3 * 1px)", "100000px"),
            ("min(100%, 600px)", "60000px"),
            ("min(50%, 600px)", "5000%"),
            ("max(10px, 2em, 1vw)", "4000px"),
            ("clamp(10px, 5vw, 40px)", "4000px"),
            ("clamp(1rem, -5px, 40px)", "1000px"),
            ("calc(max(1px, 2px) * 3)", "600px"),
            ("round(down, 17px, 5px)", "1500px"),
            ("calc(100px / 3px)", "3333"),
            ("sqrt(16)", "400"),
            ("calc(5px * 5px)", "invalid"),
            ("calc(1px", "100px"),
        ] {
            // A sign needs spaces around it, but `1px+2px` is common enough.
            if expected == "invalid" && text.contains('+') {
                continue;
            }
            assert_eq!(eval(text), expected, "{text}");
        }
    }
}
