// CSS Color 5, 4: colours derived from the channels of another colour.

/// Arithmetic over the channel names of the origin colour.
struct ChannelMath<'a> {
    rest: &'a str,
    names: [(&'a str, f64); 4],
    /// What 100% stands for.
    whole: f64,
}

impl ChannelMath<'_> {
    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            self.rest = self.rest.trim_start();
            let Some(sign @ (b'+' | b'-')) = self.rest.bytes().next() else { return Some(value) };
            self.rest = &self.rest[1..];
            let other = self.product()?;
            value = if sign == b'+' { value + other } else { value - other };
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.operand()?;
        loop {
            self.rest = self.rest.trim_start();
            let Some(sign @ (b'*' | b'/')) = self.rest.bytes().next() else { return Some(value) };
            self.rest = &self.rest[1..];
            let other = self.operand()?;
            value = if sign == b'*' { value * other } else { value / other };
        }
    }

    fn operand(&mut self) -> Option<f64> {
        self.rest = self.rest.trim_start();
        if let Some(rest) = self.rest.strip_prefix("calc(").or_else(|| self.rest.strip_prefix('(')) {
            self.rest = rest;
            let value = self.sum()?;
            self.rest = self.rest.trim_start().strip_prefix(')')?;
            return Some(value);
        }
        let word = |c: char| c.is_ascii_alphanumeric() || c == '.';
        let signed = self.rest.starts_with(['-', '+']) as usize;
        let mut end = signed + self.rest[signed..].find(|c| !word(c)).unwrap_or(self.rest.len() - signed);
        let text = &self.rest[..end];
        if let Some(&(_, value)) = self.names.iter().find(|(name, _)| *name == text) {
            self.rest = &self.rest[end..];
            return Some(value);
        }
        let mut scale = 1.0;
        if self.rest[end..].starts_with('%') {
            scale = self.whole / 100.0;
            end += 1;
        }
        self.rest = &self.rest[end..];
        if text == "none" {
            return Some(0.0);
        }
        let number = parse_decimal_scaled(text.strip_suffix("deg").unwrap_or(text))?;
        Some(number as f64 / 1e6 * scale)
    }
}

/// Split at blanks outside of parentheses.
fn channel_words(text: &str) -> Vec<&str> {
    let (mut words, mut start, mut depth) = (Vec::new(), 0, 0i32);
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b if b.is_ascii_whitespace() && depth == 0 => {
                words.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    words.push(&text[start..]);
    words.retain(|word| !word.is_empty());
    words
}

fn cube_root(x: f64) -> f64 {
    if x < 0.0 { -exp_approx(ln_approx(-x) / 3.0) } else { exp_approx(ln_approx(x) / 3.0) }
}

/// Lightness, chroma and hue in degrees.
fn polar([l, a, b]: [f64; 3]) -> [f64; 3] {
    let chroma = exp_approx(ln_approx(a * a + b * b) / 2.0);
    if chroma < 1e-5 {
        return [l, 0.0, 0.0];
    }
    // Halving the angle twice brings the series into its quick range.
    let half = |t: f64| t / (1.0 + exp_approx(ln_approx(1.0 + t * t) / 2.0));
    let (x, y) = (a.abs(), b.abs());
    let t = half(half(if x > y { y / x } else { x / y }));
    let t2 = t * t;
    let angle = 4.0 * t * (1.0 - t2 * (1.0 / 3.0 - t2 * (0.2 - t2 * (1.0 / 7.0 - t2 / 9.0)))) * 180.0 / core::f64::consts::PI;
    let angle = if x > y { angle } else { 90.0 - angle };
    let angle = if a < 0.0 { 180.0 - angle } else { angle };
    [l, chroma, if b < 0.0 { 360.0 - angle } else { angle }]
}

fn rectangular([l, c, h]: [f64; 3]) -> [f64; 3] {
    let h = h * core::f64::consts::PI / 180.0;
    [l, c * cos_f64(h), c * sin_f64(h)]
}

pub(crate) fn srgb_to_oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(srgb_to_linear);
    let l = cube_root(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    let m = cube_root(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    let s = cube_root(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

fn srgb_to_lab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(srgb_to_linear);
    // Relative to the D50 white the space is defined for.
    let x = (0.4360747 * r + 0.3850649 * g + 0.1430804 * b) / 0.9642956;
    let y = 0.2225045 * r + 0.7168786 * g + 0.0606169 * b;
    let z = (0.0139322 * r + 0.0971045 * g + 0.7141733 * b) / 0.8251046;
    let f = |t: f64| if t > 216.0 / 24389.0 { cube_root(t) } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
}

/// Hue in degrees, smallest and largest channel.
fn hue_range([r, g, b]: [f64; 3]) -> (f64, f64, f64) {
    let (low, high) = (r.min(g).min(b), r.max(g).max(b));
    let d = high - low;
    let hue = if d == 0.0 {
        0.0
    } else if high == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if high == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (hue * 60.0, low, high)
}

/// The colour between `low` and `high` with this hue.
fn hue_color(hue: f64, low: f64, high: f64) -> [f64; 3] {
    let turn = hue % 360.0;
    let turn = if turn < 0.0 { turn + 360.0 } else { turn };
    [0.0, 240.0, 120.0].map(|shift| {
        let h = (turn + shift) % 360.0 / 60.0;
        let share = if h < 3.0 { 2.0 - h } else { h - 4.0 };
        low + (high - low) * share.clamp(0.0, 1.0)
    })
}

/// `rest` is what follows "from", in lower case and without the last bracket.
fn relative_color(function: &str, rest: &str) -> Option<u32> {
    let clean = strip_css_comments(rest);
    let (channels, alpha) = split_color_alpha(&clean);
    let mut words = channel_words(channels).into_iter();
    let origin = try_parse_color(words.next()?)?;
    let [origin_alpha, r, g, b] = origin.to_be_bytes().map(|byte| f64::from(byte) / 255.0);
    let rgb = [r, g, b];
    let space = if function == "color" { words.next()? } else { function };
    let (hue, low, high) = hue_range(rgb);
    let (names, values, whole) = match space {
        "rgb" | "rgba" => (["r", "g", "b"], rgb.map(|v| v * 255.0), [255.0; 3]),
        "hsl" | "hsla" => {
            let spread = 1.0 - (high + low - 1.0).abs();
            let saturation = if spread <= 0.0 { 0.0 } else { (high - low) / spread };
            (["h", "s", "l"], [hue, saturation * 100.0, (high + low) * 50.0], [360.0, 100.0, 100.0])
        }
        "hwb" => (["h", "w", "b"], [hue, low * 100.0, (1.0 - high) * 100.0], [360.0, 100.0, 100.0]),
        "lab" => (["l", "a", "b"], srgb_to_lab(rgb), [100.0, 125.0, 125.0]),
        "lch" => (["l", "c", "h"], polar(srgb_to_lab(rgb)), [100.0, 150.0, 360.0]),
        "oklab" => (["l", "a", "b"], srgb_to_oklab(rgb), [1.0, 0.4, 0.4]),
        "oklch" => (["l", "c", "h"], polar(srgb_to_oklab(rgb)), [1.0, 0.4, 360.0]),
        "srgb" => (["r", "g", "b"], rgb, [1.0; 3]),
        "srgb-linear" => (["r", "g", "b"], rgb.map(srgb_to_linear), [1.0; 3]),
        _ => return None,
    };
    let names = [(names[0], values[0]), (names[1], values[1]), (names[2], values[2]), ("alpha", origin_alpha)];
    let evaluate = |text: &str, whole: f64| {
        let mut math = ChannelMath { rest: text, names, whole };
        let value = math.operand()?;
        (math.rest.trim().is_empty() && value.is_finite()).then_some(value)
    };
    let mut out = [0.0; 3];
    for (value, whole) in out.iter_mut().zip(whole) {
        *value = evaluate(words.next()?, whole)?;
    }
    if words.next().is_some() {
        return None;
    }
    let alpha = match alpha {
        Some(text) => evaluate(text, 1.0)?,
        None => origin_alpha,
    };
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let bytes = |rgb: [f64; 3]| (byte(rgb[0]), byte(rgb[1]), byte(rgb[2]));
    let (r, g, b) = match space {
        "rgb" | "rgba" => bytes(out.map(|v| v / 255.0)),
        "hsl" | "hsla" => {
            let (s, l) = ((out[1] / 100.0).clamp(0.0, 1.0), (out[2] / 100.0).clamp(0.0, 1.0));
            let reach = s * l.min(1.0 - l);
            bytes(hue_color(out[0], l - reach, l + reach))
        }
        "hwb" => {
            let (w, k) = ((out[1] / 100.0).max(0.0), (out[2] / 100.0).max(0.0));
            if w + k >= 1.0 { bytes([w / (w + k); 3]) } else { bytes(hue_color(out[0], w, 1.0 - k)) }
        }
        "lab" => lab_to_srgb(out[0], out[1], out[2]),
        "lch" => {
            let [l, a, b] = rectangular(out);
            lab_to_srgb(l, a, b)
        }
        "oklab" => oklab_to_srgb(out[0], out[1], out[2]),
        "oklch" => {
            let [l, a, b] = rectangular(out);
            oklab_to_srgb(l, a, b)
        }
        "srgb" => bytes(out),
        _ => bytes(out.map(|c| if c <= 0.0031308 { c * 12.92 } else { 1.055 * powf_approx(c, 1.0 / 2.4) - 0.055 })),
    };
    Some((byte(alpha) << 24) | (r << 16) | (g << 8) | b)
}

#[cfg(test)]
mod relative_color_tests {
    use super::try_parse_color;

    #[test]
    fn channels_of_another_colour_can_be_reused_and_changed() {
        let near = |text: &str, expected: u32| {
            let got = try_parse_color(text).unwrap_or_else(|| panic!("{text}"));
            let apart = got.to_be_bytes().iter().zip(expected.to_be_bytes()).any(|(a, b)| a.abs_diff(b) > 1);
            assert!(!apart, "{text}: {got:08x}, expected {expected:08x}");
        };
        // Every space leads back to the colour it started from.
        for (hex, value) in [("#3b82f6", 0xff3b82f6), ("#c01040", 0xffc01040), ("#0f0", 0xff00ff00), ("#777", 0xff777777), ("#f0a", 0xffff00aa)] {
            for form in ["rgb(from C r g b)", "hsl(from C h s l)", "hwb(from C h w b)", "lab(from C l a b)", "lch(from C l c h)",
                "oklab(from C l a b)", "oklch(from C l c h)", "color(from C srgb r g b)", "color(from C srgb-linear r g b)"] {
                near(&form.replace('C', hex), value);
            }
        }
        near("rgb(from green r g b / 50%)", 0x80008000);
        near("rgb(from #11223380 r g b / calc(alpha / 2))", 0x40112233);
        near("rgb(from rgb(10 20 30) calc(r * 2) calc((g + 5) * 2) 100%)", 0xff1432ff);
        near("hsl(from red calc(h + 120) s l)", 0xff00ff00);
        near("hsl(from red calc(h - 120) s 25%)", 0xff000080);
        near("oklch(from #808080 calc(l + 1) c h)", 0xffffffff);
        for wrong in ["rgb(from green r g)", "rgb(from green r g b b)", "rgb(from nothing r g b)", "rgb(from green h g b)"] {
            assert_eq!(try_parse_color(wrong), None, "{wrong}");
        }
        assert_eq!(try_parse_color("rgba(1,2,3,.5)"), Some(0x80010203));
    }
}
