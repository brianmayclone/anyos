//! Number formatting for the built-in locales (German, English, French, Spanish).
//! Keep the formatter's immutable options on the bound function so callers
//! can pass `formatter.format` directly to array operations.
use super::{native_ctor_fn, native_fn, Vm};
use crate::value::{JsValue, Property};
use alloc::{collections::BTreeSet, string::String, vec::Vec};

pub(super) fn install(vm: &mut Vm) {
    let intl = JsValue::new_object();
    for (name, ctor) in [
        ("NumberFormat", native_ctor_fn("NumberFormat", number_format)),
        ("DateTimeFormat", native_ctor_fn("DateTimeFormat", date_time_format)),
    ] {
        ctor.set_property(
            "supportedLocalesOf".into(),
            native_fn("supportedLocalesOf", supported_locales),
        );
        if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
            let mut proto = proto.borrow_mut();
            proto.prototype = Some(vm.object_proto.clone());
            proto.set_hidden("constructor".into(), ctor.clone());
            proto.properties.insert(super::native_symbol::WELL_KNOWN_TO_STRING_TAG.into(), Property::class_name(&alloc::format!("Intl.{name}")));
        }
        intl.set_property(name.into(), ctor);
    }
    vm.set_global("Intl", intl);
}

// Match the formatter's language data without applying the en-US default.
// Preserve requested subtags and first-occurrence order for supported locales.
fn supported_locales(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let list = match args.first() {
        Some(JsValue::String(locale)) => alloc::vec![JsValue::String(locale.clone())],
        Some(JsValue::Array(a)) => a.borrow().elements.values().cloned().collect(),
        Some(JsValue::Null) => {
            vm.throw_native(vm.make_type_error("Invalid locale list"));
            return JsValue::Undefined;
        }
        _ => Vec::new(),
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in list {
        if !matches!(item, JsValue::String(_) | JsValue::Object(_)) {
            vm.throw_native(vm.make_type_error("Invalid locale identifier"));
            return JsValue::Undefined;
        }
        let name = item.to_js_string().to_ascii_lowercase();
        let mut parts = name.split('-');
        let lang = parts.next().unwrap_or("");
        if !(2..=8).contains(&lang.len()) || lang.len() == 4 ||
            !lang.bytes().all(|c| c.is_ascii_alphabetic()) {
            vm.throw_native(vm.make_range_error("Invalid language tag"));
            return JsValue::Undefined;
        }
        let mut canonical = String::from(lang);
        let mut extension = false;
        for subtag in parts {
            if subtag.is_empty() || subtag.len() > 8 || !subtag.bytes().all(|b| b.is_ascii_alphanumeric()) {
                vm.throw_native(vm.make_range_error("Invalid language subtag"));
                return JsValue::Undefined;
            }
            extension |= subtag.len() == 1;
            canonical.push('-');
            if !extension && subtag.len() == 2 {
                canonical.push_str(&subtag.to_ascii_uppercase());
            } else if !extension && subtag.len() == 4 && subtag.as_bytes()[0].is_ascii_alphabetic() {
                canonical.push_str(&subtag[..1].to_ascii_uppercase());
                canonical.push_str(&subtag[1..]);
            } else {
                canonical.push_str(subtag);
            }
        }
        if matches!(lang, "en" | "fr" | "es" | "de") && seen.insert(canonical.clone()) {
            out.push(JsValue::String(canonical.into()));
        }
    }
    JsValue::new_array(out)
}

fn locale_name(vm: &mut Vm, args: &[JsValue]) -> &'static str {
    let name = args
        .first()
        .map(|v| match v {
            JsValue::Array(a) => a.borrow().get(0).to_js_string(),
            v => v.to_js_string(),
        })
        .filter(|name| !name.is_empty() && name != "undefined")
        .unwrap_or_else(|| {
            let navigator = vm.get_global("navigator");
            vm.get_property_invoking_getter(&navigator, "language").to_js_string()
        })
        .to_ascii_lowercase();
    match name.split('-').next().unwrap_or("") {
        "de" => "de-DE",
        "fr" => "fr-FR",
        "es" => "es-ES",
        "en" if ["gb", "au", "nz", "ie"].iter().any(|r| name.split('-').any(|part| part == *r)) => "en-GB",
        _ => "en-US",
    }
}

const NUMBER_OPTIONS: [(&str, &[&str]); 9] = [
    ("style", &["decimal", "percent", "currency", "unit"]),
    ("currency", &[]),
    ("currencyDisplay", &["symbol", "narrowSymbol", "code", "name"]),
    ("currencySign", &["standard", "accounting"]),
    ("unit", &[]),
    ("unitDisplay", &["short", "narrow", "long"]),
    ("notation", &["standard", "compact", "scientific", "engineering"]),
    ("compactDisplay", &["short", "long"]),
    ("signDisplay", &["auto", "never", "always", "exceptZero", "negative"]),
];

fn number_settings(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let locales = supported_locales(vm, args);
    if locales.is_undefined() {
        return JsValue::Undefined;
    }
    let locale = locale_name(vm, &[locales]);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let settings = JsValue::new_object();
    settings.set_property("locale".into(), JsValue::String(locale.into()));
    settings.set_property("numberingSystem".into(), JsValue::String("latn".into()));
    for (name, allowed) in NUMBER_OPTIONS {
        let value = options.get_property(name);
        let value = match (&value, allowed.first()) {
            (JsValue::Undefined, Some(default)) => String::from(*default),
            (JsValue::Undefined, None) => continue,
            _ => value.to_js_string(),
        };
        if !allowed.is_empty() && !allowed.contains(&value.as_str()) {
            vm.throw_native(vm.make_range_error(&alloc::format!("Value {value} out of range for Intl.NumberFormat options property {name}")));
            return JsValue::Undefined;
        }
        let value = if name == "currency" { value.to_ascii_uppercase() } else { value };
        settings.set_property(name.into(), JsValue::String(value.into()));
    }
    let text = |name: &str| settings.get_property(name).to_js_string();
    let style = text("style");
    for (wanted, needed) in [("currency", "currency"), ("unit", "unit")] {
        if style == wanted && settings.get_property(needed).is_undefined() {
            vm.throw_native(vm.make_type_error(&alloc::format!("{} code is required with {wanted} style.", if wanted == "unit" { "Unit" } else { "Currency" })));
            return JsValue::Undefined;
        }
    }
    let compact = text("notation") == "compact";
    let digits = |key| {
        let value = options.get_property(key);
        (!value.is_undefined()).then(|| value.to_number())
    };
    let (low, high): (f64, f64) = match style.as_str() {
        "currency" if matches!(text("currency").as_str(), "JPY" | "KRW" | "VND" | "CLP" | "ISK") => (0.0, 0.0),
        "currency" if !compact => (2.0, 2.0),
        "percent" => (0.0, 0.0),
        _ if compact => (0.0, 0.0),
        _ => (0.0, 3.0),
    };
    // A given limit moves the default of the other one.
    let (minimum, maximum) = match (digits("minimumFractionDigits"), digits("maximumFractionDigits")) {
        (Some(min), Some(max)) => (min, max),
        (Some(min), None) => (min, min.max(high)),
        (None, Some(max)) => (low.min(max), max),
        (None, None) => (low, high),
    };
    let significant = (digits("minimumSignificantDigits"), digits("maximumSignificantDigits"));
    let whole = digits("minimumIntegerDigits").unwrap_or(1.0);
    let bad_significant = [significant.0, significant.1].iter().flatten().any(|d| !(1.0..=21.0).contains(d))
        || matches!(significant, (Some(a), Some(b)) if a > b);
    if !(0.0 <= minimum && minimum <= maximum && maximum <= 100.) || !(1.0..=21.0).contains(&whole) || bad_significant {
        vm.throw_native(vm.make_range_error("Invalid fraction digits"));
        return JsValue::Undefined;
    }
    for (name, value) in [("minimumIntegerDigits", whole), ("minimumFractionDigits", minimum), ("maximumFractionDigits", maximum)] {
        settings.set_property(name.into(), JsValue::Number(value as u32 as f64));
    }
    if significant.0.is_some() || significant.1.is_some() {
        settings.set_property("minimumSignificantDigits".into(), JsValue::Number(significant.0.unwrap_or(1.0)));
        settings.set_property("maximumSignificantDigits".into(), JsValue::Number(significant.1.unwrap_or(21.0)));
    } else if compact && digits("minimumFractionDigits").is_none() && digits("maximumFractionDigits").is_none() {
        settings.set_hidden_property("\0round".into(), JsValue::Bool(true));
    }
    let grouping = options.get_property("useGrouping");
    settings.set_property("useGrouping".into(), JsValue::Bool(grouping.is_undefined() || grouping.to_boolean() && grouping.to_js_string() != "false"));
    settings
}

fn number_format(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let settings = number_settings(vm, args);
    if settings.is_undefined() {
        return JsValue::Undefined;
    }
    let out = JsValue::new_object();
    for (name, callback) in [
        ("format", native_fn("format", format_number)),
        ("formatToParts", native_fn("formatToParts", number_parts)),
        ("formatRange", native_fn("formatRange", |vm, args| {
            let one = |i: usize| render_number(&vm.current_this, args.get(i).map_or(f64::NAN, JsValue::to_number)).to_js_string();
            let (from, to) = (one(0), one(1));
            JsValue::String(if from == to { alloc::format!("~{from}") } else { alloc::format!("{from}–{to}") }.into())
        })),
        (
            "resolvedOptions",
            native_fn("resolvedOptions", resolved_options),
        ),
    ] {
        if let JsValue::Function(func) = &callback {
            func.borrow_mut().this_binding = Some(settings.clone());
        }
        out.set_property(name.into(), callback);
    }
    out
}

fn resolved_options(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let copy = JsValue::new_object();
    if let JsValue::Object(settings) = &vm.current_this {
        for (key, attr) in &settings.borrow().properties {
            if attr.enumerable {
                copy.set_property(key.clone().into(), attr.value.clone());
            }
        }
    }
    copy
}

/// The formatted text split at its digits and separators.
fn number_parts(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = format_number(vm, args).to_js_string();
    let settings = &vm.current_this;
    let decimal = if settings.get_property("locale").to_js_string().starts_with("en") { '.' } else { ',' };
    let symbol = match settings.get_property("style").to_js_string().as_str() {
        "currency" => "currency",
        "percent" => "percentSign",
        "unit" => "unit",
        _ => "compact",
    };
    let first = text.find(|c: char| c.is_ascii_digit());
    let last = text.rfind(|c: char| c.is_ascii_digit());
    let mut parts: Vec<(&str, String)> = Vec::new();
    let mut fraction = false;
    for (at, c) in text.char_indices() {
        let inside = first.is_some_and(|f| at > f) && last.is_some_and(|l| at < l);
        let kind = match c {
            '0'..='9' => if fraction { "fraction" } else { "integer" },
            '-' => "minusSign",
            '+' => "plusSign",
            '∞' => "infinity",
            _ if inside && c == decimal => { fraction = true; "decimal" }
            _ if inside => "group",
            c if c.is_whitespace() => "literal",
            _ if text == "NaN" => "nan",
            _ => symbol,
        };
        match parts.last_mut() {
            Some((last, value)) if *last == kind && !matches!(kind, "group" | "decimal") => value.push(c),
            _ => parts.push((kind, String::from(c))),
        }
    }
    JsValue::new_array(parts.into_iter().map(|(kind, value)| make_part(kind, &value)).collect())
}

fn make_part(kind: &str, value: &str) -> JsValue {
    let part = JsValue::new_object();
    part.set_property("type".into(), JsValue::String(kind.into()));
    part.set_property("value".into(), JsValue::String(value.into()));
    part
}

fn format_number(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(args) = &super::native_string::numbers(vm, args, &[0]) else { return JsValue::Undefined };
    render_number(&vm.current_this, args.first().map_or(f64::NAN, JsValue::to_number))
}

pub(super) fn format_localized_number(vm: &mut Vm, args: &[JsValue], value: f64) -> JsValue {
    let settings = number_settings(vm, args);
    if settings.is_undefined() {
        return JsValue::Undefined;
    }
    render_number(&settings, value)
}

/// Round the shortest decimal text of a number, halves away from zero.
fn round_decimal(value: f64, places: usize) -> String {
    let text = alloc::format!("{value}");
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes()).collect();
    let keep = whole.len() + places;
    if fraction.len() > places {
        let mut carry = digits[keep] >= b'5';
        digits.truncate(keep);
        for digit in digits.iter_mut().rev() {
            if !carry {
                break;
            }
            carry = *digit == b'9';
            *digit = if carry { b'0' } else { *digit + 1 };
        }
        if carry {
            digits.insert(0, b'1');
        }
    } else {
        digits.resize(keep, b'0');
    }
    if places > 0 {
        digits.insert(digits.len() - places, b'.');
    }
    String::from_utf8(digits).unwrap_or(text)
}

fn render_number(options: &JsValue, value: f64) -> JsValue {
    let text = |name: &str| options.get_property(name).to_js_string();
    let locale = text("locale");
    let (group, decimal) = match locale.as_str() {
        "de-DE" | "es-ES" => ('.', ','),
        "fr-FR" => ('\u{202f}', ','),
        _ => (',', '.'),
    };
    let english = locale.starts_with("en");
    if value.is_nan() {
        return JsValue::String("NaN".into());
    }
    let style = text("style");
    let mut amount = value.abs();
    if style == "percent" {
        amount *= 100.;
    }
    let mut suffix = "";
    if text("notation") == "compact" && amount.is_finite() {
        // The unit follows the rounded amount: 999 999 is one million.
        let long = text("compactDisplay") == "long";
        let steps: [(f64, &str, &str); 4] = match locale.as_str() {
            "de-DE" => [(1e12, "\u{a0}Bio.", " Billionen"), (1e9, "\u{a0}Mrd.", " Milliarden"), (1e6, "\u{a0}Mio.", " Millionen"), (1e3, "", " Tausend")],
            "fr-FR" => [(1e12, "\u{a0}Bn", " billions"), (1e9, "\u{a0}Md", " milliards"), (1e6, "\u{a0}M", " millions"), (1e3, "\u{a0}k", " mille")],
            "es-ES" => [(1e12, "\u{a0}B", " billones"), (1e9, "", ""), (1e6, "\u{a0}M", " millones"), (1e3, "\u{a0}mil", " mil")],
            "en-GB" if !long => [(1e12, "tn", ""), (1e9, "bn", ""), (1e6, "m", ""), (1e3, "k", "")],
            _ => [(1e12, "T", " trillion"), (1e9, "B", " billion"), (1e6, "M", " million"), (1e3, "K", " thousand")],
        };
        for (size, short, name) in steps {
            let name = if long { name } else { short };
            if amount >= size * 0.9995 && !name.is_empty() {
                amount /= size;
                suffix = name;
                break;
            }
        }
    }
    let mut out = String::new();
    let mut zero = false;
    if amount.is_infinite() {
        out.push('∞');
    } else {
        let count = |name: &str| options.get_property(name).to_number() as usize;
        let mut minimum = count("minimumFractionDigits");
        let mut maximum = count("maximumFractionDigits").min(100);
        // Position of the first digit relative to the decimal point.
        let lead = || {
            let text = alloc::format!("{amount:e}");
            text.rsplit('e').next().and_then(|e| e.parse::<i32>().ok()).unwrap_or(0)
        };
        let mut round_whole = 0;
        if options.get_property("\0round").to_boolean() {
            maximum = if amount < 99.5 { (1 - lead()).max(0) as usize } else { 0 };
            if amount < 9.95 { maximum = maximum.max(1); }
        } else if !options.get_property("maximumSignificantDigits").is_undefined() {
            let last = lead() + 1;
            maximum = (count("maximumSignificantDigits") as i32 - last).max(0) as usize;
            minimum = (count("minimumSignificantDigits") as i32 - last).max(0) as usize;
            round_whole = (last - count("maximumSignificantDigits") as i32).max(0) as usize;
        }
        let mut digits = round_decimal(amount, maximum);
        if round_whole > 0 && round_whole < digits.len() {
            // Fewer significant digits than the whole part has.
            let precision = digits.len() - round_whole - 1;
            let text = alloc::format!("{:.*e}", precision, amount);
            let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
            let mut kept: String = mantissa.chars().filter(char::is_ascii_digit).collect();
            let length = exponent.parse::<usize>().unwrap_or(0) + 1;
            while kept.len() < length {
                kept.push('0');
            }
            digits = kept;
        }
        let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
        let mut whole = String::from(whole);
        while whole.len() < count("minimumIntegerDigits") {
            whole.insert(0, '0');
        }
        zero = digits.bytes().all(|b| matches!(b, b'0' | b'.'));
        // Spanish groups from five digits on.
        let grouped = options.get_property("useGrouping").to_boolean() && (locale != "es-ES" || whole.len() > 4)
            && (text("notation") != "compact" || whole.len() > 4);
        for (i, c) in whole.char_indices() {
            if grouped && i > 0 && (whole.len() - i) % 3 == 0 {
                out.push(group);
            }
            out.push(c);
        }
        let length = fraction.trim_end_matches('0').len().max(minimum).min(fraction.len());
        if length > 0 {
            out.push(decimal);
            out.push_str(&fraction[..length]);
        }
    }
    out.push_str(suffix);
    let mut before = String::new();
    match style.as_str() {
        "percent" => {
            if !english {
                out.push('\u{a0}');
            }
            out.push('%');
        }
        "currency" => {
            let code = text("currency");
            let symbol = match (text("currencyDisplay").as_str(), code.as_str()) {
                ("code", _) => code.as_str(),
                ("name", "EUR") => if locale == "en-US" || locale == "en-GB" { "euros" } else if locale == "es-ES" { "euros" } else { "Euro" },
                ("name", "USD") => if locale == "de-DE" { "US-Dollar" } else { "US dollars" },
                (_, "EUR") => "€",
                ("symbol", "USD") if locale == "en-GB" => "US$",
                ("symbol", "JPY") if locale == "en-GB" => "JP¥",
                (_, "USD") => "$",
                (_, "GBP") => "£",
                (_, "JPY") => "¥",
                (_, "INR") => "₹",
                (_, "KRW") => "₩",
                (_, "ILS") => "₪",
                (_, "VND") => "₫",
                ("narrowSymbol", "PLN") => "zł",
                ("narrowSymbol", "TRY") => "₺",
                ("narrowSymbol", "UAH") => "₴",
                ("narrowSymbol", "RUB") => "₽",
                ("narrowSymbol", "SEK" | "DKK" | "NOK") => "kr",
                ("narrowSymbol", "CZK") => "Kč",
                _ => code.as_str(),
            };
            if english && text("currencyDisplay") != "name" {
                before.push_str(symbol);
                if symbol.len() == 3 && symbol.bytes().all(|b| b.is_ascii_uppercase()) {
                    before.push('\u{a0}');
                }
            } else {
                out.push(if text("currencyDisplay") == "name" { ' ' } else { '\u{a0}' });
                out.push_str(symbol);
            }
        }
        "unit" => {
            let unit = text("unit");
            let one = out == "1";
            let german = locale == "de-DE";
            let long = text("unitDisplay") == "long";
            let label = match unit.as_str() {
                "kilometer" => "km", "meter" => "m", "centimeter" => "cm", "millimeter" => "mm", "mile" => "mi",
                "kilogram" => "kg", "gram" => "g", "liter" => if german { "l" } else { "L" }, "milliliter" => if german { "ml" } else { "mL" },
                "celsius" => "°C", "fahrenheit" => "°F", "percent" => "%", "degree" => "°",
                "kilometer-per-hour" => "km/h", "mile-per-hour" => if german { "mi/h" } else { "mph" }, "meter-per-second" => "m/s",
                "byte" => if german { "Byte" } else { "byte" }, "kilobyte" => "kB", "megabyte" => "MB", "gigabyte" => "GB", "terabyte" => "TB",
                "millisecond" => "ms",
                "second" => if !german { "sec" } else if !long { "Sek." } else if one { "Sekunde" } else { "Sekunden" },
                "minute" => if !german { "min" } else if !long { "Min." } else if one { "Minute" } else { "Minuten" },
                "hour" => if !german { "hr" } else if !long { "Std." } else if one { "Stunde" } else { "Stunden" },
                "day" => match (german, one) { (true, true) => "Tag", (true, false) => "Tage", (false, true) => "day", _ => "days" },
                "week" => match (german, one) { (true, true) => "Woche", (true, false) => "Wochen", (false, true) => "wk", _ => "wks" },
                "month" => match (german, one) { (true, true) => "Monat", (true, false) => "Monate", (false, true) => "mth", _ => "mths" },
                "year" => match (german, one) { (true, true) => "Jahr", (true, false) => "Jahre", (false, true) => "yr", _ => "yrs" },
                other => other,
            };
            if !(matches!(label, "°") || english && label.starts_with(['°', '%'])) {
                out.push(' ');
            }
            out.push_str(label);
        }
        _ => {}
    }
    let negative = value.is_sign_negative();
    let sign = match text("signDisplay").as_str() {
        "never" => "",
        "always" => if negative { "-" } else { "+" },
        "exceptZero" => if zero { "" } else if negative { "-" } else { "+" },
        "negative" => if negative && !zero { "-" } else { "" },
        _ => if negative { "-" } else { "" },
    };
    before.insert_str(0, sign);
    before.push_str(&out);
    JsValue::String(before.into())
}

#[cfg(test)]
mod tests {
    use crate::JsEngine;
    #[test]
    fn supported_locales_filter_without_fallback() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const requested = ["de-de", "xx", "es", "DE-DE", "fr-Latn-fr", "en-us-u-ca-gregory"];
            Intl.NumberFormat.supportedLocalesOf(requested).join(",") + "/" +
                Intl.DateTimeFormat.supportedLocalesOf("de").join(",")
        "#);
        assert_eq!(value.to_js_string(), "de-DE,es,fr-Latn-FR,en-US-u-ca-gregory/de");
    }

    #[test]
    fn number_locales_do_not_parse_locale_tags_as_radices() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const parts = [
                (0.25).toLocaleString("de-DE", {style:"percent"}),
                new Number(1234.5).toLocaleString(["xx", "de"], {minimumFractionDigits:2}),
                (255).toString(16)
            ];
            try { Number.prototype.toLocaleString.call({}); } catch (e) { parts.push(e.name); }
            try { (1).toLocaleString("de_DE"); } catch (e) { parts.push(e.name); }
            parts.join("/")
        "#);
        assert_eq!(value.to_js_string(), "25\u{a0}%/1.234,50/ff/TypeError/RangeError");
    }

    #[test]
    fn decimal_separators_and_bound_format() {
        let mut engine = JsEngine::new();
        let value = engine.eval(
            r#"
            const de = new Intl.NumberFormat("de-DE", {minimumFractionDigits:2});
            const percent = Intl.NumberFormat("en-US", {style:"percent"});
            [1234.5, -12].map(de.format).join("/") + "/" + percent.format(0.25)
        "#,
        );
        assert_eq!(value.to_js_string(), "1.234,50/-12,00/25%");
    }
}

mod dates;
use dates::date_time_format;
pub(super) use dates::zone_name;

#[test]
fn utc_date_formatter_and_numeric_parts() {
    let mut engine = crate::JsEngine::new();
    let value = engine.eval(r#"
        const f = new Intl.DateTimeFormat("de-DE", {year:"numeric",month:"2-digit",
            day:"2-digit",hour:"2-digit",minute:"2-digit",second:"2-digit",timeZone:"UTC"});
        const epoch = f.formatToParts(new Date(0)).map(p=>p.value).join("");
        [f.resolvedOptions().timeZone,epoch,f.format(-1),Intl.DateTimeFormat("en").format(0)].join("|")
    "#);
    assert_eq!(
        value.to_js_string(),
        "UTC|01.01.1970, 00:00:00|31.12.1969, 23:59:59|1/1/1970"
    );
}
