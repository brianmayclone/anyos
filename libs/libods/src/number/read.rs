use super::{country, SHORT_DATE};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error};

/// Styles for numbers by their name.
#[derive(Default)]
pub struct Formats {
    all: BTreeMap<String, One>,
}

#[derive(Default)]
struct One {
    code: String,
    /// Condition such as `value()>=0` and the style that counts then
    maps: Vec<(String, String)>,
}

impl Formats {
    /// Takes the element if it is a style for numbers.
    pub fn read(&mut self, tag: &Tag, reader: &mut Reader) -> Result<bool, Error> {
        let ("number", kind) = tag.key() else { return Ok(false) };
        if !kind.ends_with("-style") {
            return Ok(false);
        }
        let name = tag.attr("style", "name").unwrap_or("");
        let one = style(tag, kind, reader)?;
        if self.all.len() < 65_536 {
            self.all.insert(name.into(), one);
        }
        Ok(true)
    }

    /// The code of a style. An unknown name is the general format.
    pub fn code(&self, name: &str) -> String {
        let Some(one) = self.all.get(name) else { return String::from("General") };
        let part = |name: &str| self.all.get(name).map_or("General", |one| one.code.as_str());
        let tests: Vec<String> = one.maps.iter().map(|(test, _)| test.strip_prefix("value()").unwrap_or("").replace(' ', "")).collect();
        let parts: Vec<&str> = one.maps.iter().map(|(_, name)| part(name)).collect();
        match (&tests.iter().map(String::as_str).collect::<Vec<_>>()[..], &parts[..]) {
            ([], _) => one.code.clone(),
            // How Excel divides numbers without being told
            ([">=0"], [plus]) => format!("{plus};{}", one.code),
            ([">0", "<0"], [plus, minus]) => format!("{plus};{minus};{}", one.code),
            _ => {
                let mut code = String::new();
                for (test, part) in tests.iter().zip(parts).take(2) {
                    code.push_str(&format!("[{test}]{part};"));
                }
                code + &one.code
            }
        }
    }
}

fn style(tag: &Tag, kind: &str, reader: &mut Reader) -> Result<One, Error> {
    let mut one = One::default();
    // Durations longer than a day are written as `[h]`.
    let whole = tag.attr("number", "truncate-on-overflow") == Some("false");
    let mut first = true;
    let outside = reader.depth() - 1;
    while reader.depth() > outside {
        let Event::Start(part) = reader.next()? else { continue };
        let count = |name: &str| part.attr("number", name).and_then(|n| n.parse::<usize>().ok()).map(|n| n.min(30));
        let long = part.attr("number", "style") == Some("long");
        let twice = |letter: &str| letter.repeat(if long { 2 } else { 1 });
        let code = &mut one.code;
        match part.key() {
            ("style", "map") => {
                if let (Some(test), Some(name)) = (part.attr("style", "condition"), part.attr("style", "apply-style-name")) {
                    one.maps.push((test.into(), name.into()));
                }
            }
            ("style", "text-properties") => {
                const COLOURS: [(&str, &str); 7] = [("#ff0000", "Red"), ("#0000ff", "Blue"), ("#00ff00", "Green"), ("#ffff00", "Yellow"), ("#00ffff", "Cyan"), ("#ff00ff", "Magenta"), ("#ffffff", "White")];
                let colour = part.attr("fo", "color").unwrap_or("");
                if let Some((_, name)) = COLOURS.iter().find(|(rgb, _)| rgb.eq_ignore_ascii_case(colour)) {
                    code.push_str(&format!("[{name}]"));
                }
            }
            ("number", "number") => number(&part, code),
            ("number", "scientific-number") => {
                number(&part, code);
                code.push_str(if part.attr("number", "forced-exponent-sign") == Some("false") { "E-" } else { "E+" });
                code.push_str(&"0".repeat(count("min-exponent-digits").unwrap_or(2).max(1)));
            }
            ("number", "fraction") => {
                if let Some(whole) = count("min-integer-digits") {
                    code.push_str(if whole == 0 { "# " } else { "0 " });
                }
                code.push_str(&"?".repeat(count("min-numerator-digits").unwrap_or(1).max(1)));
                code.push('/');
                match part.attr("number", "denominator-value").filter(|d| d.bytes().all(|b| b.is_ascii_digit())) {
                    Some(fixed) => code.push_str(fixed),
                    None => code.push_str(&"?".repeat(count("min-denominator-digits").unwrap_or(1).max(1))),
                }
            }
            ("number", "text") => {
                let text = reader.text()?;
                letters(&text, kind == "percentage-style", code);
            }
            ("number", "currency-symbol") => {
                let own = country::number(part.attr("number", "language").unwrap_or(""), part.attr("number", "country").unwrap_or(""));
                let symbol = reader.text()?;
                match own {
                    _ if symbol.contains([']', '-']) => letters(&symbol, false, code),
                    Some(number) => code.push_str(&format!("[${symbol}-{number:X}]")),
                    None => code.push_str(&format!("[${symbol}]")),
                }
            }
            ("number", "fill-character") => {
                let fill = reader.text()?;
                if let Some(letter) = fill.chars().next() {
                    code.push('*');
                    code.push(letter);
                }
            }
            ("number", "text-content") => code.push('@'),
            ("number", "boolean") => code.push_str("General"),
            ("number", "day") => code.push_str(&twice("d")),
            ("number", "day-of-week") => code.push_str(if long { "dddd" } else { "ddd" }),
            ("number", "month") if part.attr("number", "textual") == Some("true") => code.push_str(if long { "mmmm" } else { "mmm" }),
            ("number", "month") => code.push_str(&twice("m")),
            ("number", "year") => code.push_str(if long { "yyyy" } else { "yy" }),
            ("number", name @ ("hours" | "minutes" | "seconds")) => {
                let letters = twice(&name[..1]);
                code.push_str(&if whole && first { format!("[{letters}]") } else { letters });
                if let Some(places) = count("decimal-places").filter(|p| *p > 0) {
                    code.push('.');
                    code.push_str(&"0".repeat(places.min(3)));
                }
                first = false;
            }
            ("number", "am-pm") => code.push_str("AM/PM"),
            _ => {}
        }
    }
    // The language only matters for the names of months and days.
    let own = country::number(tag.attr("number", "language").unwrap_or(""), tag.attr("number", "country").unwrap_or(""));
    if let Some(number) = own.filter(|_| one.code.contains("mmm") || one.code.contains("ddd")) {
        one.code = format!("[$-{number:X}]{}", one.code);
    }
    if kind == "date-style" && tag.attr("number", "automatic-order") == Some("true") && !one.code.contains(['h', 's']) {
        one.code = SHORT_DATE.into();
    } else if one.code.is_empty() && one.maps.is_empty() {
        one.code = "General".into();
    }
    Ok(one)
}

fn number(part: &Tag, code: &mut String) {
    let count = |name: &str| part.attr("number", name).and_then(|n| n.parse::<usize>().ok()).map(|n| n.min(30));
    let whole = count("min-integer-digits").unwrap_or(0);
    let grouping = part.attr("number", "grouping") == Some("true");
    let Some(places) = count("decimal-places") else {
        // Without a number of places it shows as many as there are.
        code.push_str(&if whole > 1 { "0".repeat(whole) } else { String::from("General") });
        return;
    };
    if grouping {
        // At least four places, so that the comma has digits on both sides
        let digits: Vec<char> = (0..whole.max(4)).map(|place| if place < whole { '0' } else { '#' }).collect();
        for (place, digit) in digits.iter().enumerate().rev() {
            code.push(*digit);
            if place > 0 && place % 3 == 0 {
                code.push(',');
            }
        }
    } else if let Some(blank) = part.attr("loext", "max-blank-integer-digits").and_then(|n| n.parse::<usize>().ok()).filter(|n| *n > 0) {
        // `"-"??`: empty places instead of zeros
        let blank = blank.min(whole);
        code.push_str(&"?".repeat(blank));
        code.push_str(&"0".repeat(whole - blank));
    } else if whole == 0 {
        code.push('#');
    } else {
        code.push_str(&"0".repeat(whole));
    }
    if places > 0 {
        let fixed = count("min-decimal-places").unwrap_or(places).min(places);
        code.push('.');
        code.push_str(&"0".repeat(fixed));
        code.push_str(&"#".repeat(places - fixed));
    }
    let factor = part.attr("number", "display-factor").and_then(|f| f.parse::<f64>().ok()).unwrap_or(1.0);
    let mut reached = 1000.0;
    while reached <= factor && reached < 1e12 {
        code.push(',');
        reached *= 1000.0;
    }
}

/// Text inside a format. Letters that mean something are put into quotes.
fn letters(text: &str, percent: bool, code: &mut String) {
    let plain = |c: char| matches!(c, ' ' | '-' | '+' | '(' | ')' | ':' | '/' | '.' | ',') ;
    // `.` between day and month is no decimal point, but `0.` followed by digits would be.
    let safe = text.chars().all(plain) && !text.contains(['.', ',', '/']);
    if percent && text.contains('%') {
        for (place, part) in text.split('%').enumerate() {
            if place > 0 {
                code.push('%');
            }
            if !part.is_empty() {
                letters(part, false, code);
            }
        }
    } else if safe {
        code.push_str(text);
    } else if text.chars().count() == 1 && !text.contains('"') {
        code.push('\\');
        code.push_str(text);
    } else {
        for (place, part) in text.split('"').enumerate() {
            if place > 0 {
                code.push_str("\\\"");
            }
            if !part.is_empty() {
                code.push('"');
                code.push_str(part);
                code.push('"');
            }
        }
    }
}
