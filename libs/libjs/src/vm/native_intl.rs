//! Decimal, percent and numeric UTC date formatting for the built-in Latin locales.
//! Keep the formatter's immutable options on the bound function so callers
//! can pass `formatter.format` directly to array operations.
use super::{native_ctor_fn, native_fn, Vm};
use crate::value::JsValue;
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

fn locale_name(args: &[JsValue]) -> &'static str {
    let locale = match args.first() {
        Some(JsValue::String(value)) => value.clone(),
        Some(JsValue::Array(list)) => list.borrow().get(0).to_js_string().into(),
        _ => String::new().into(),
    };
    match locale
        .split('-')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "de" => "de-DE",
        "fr" => "fr-FR",
        "es" => "es-ES",
        _ => "en-US",
    }
}

fn number_settings(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let locales = supported_locales(vm, args);
    if locales.is_undefined() {
        return JsValue::Undefined;
    }
    let locale = locale_name(&[locales]);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let style = match options.get_property("style") {
        JsValue::String(value) => value,
        _ => String::from("decimal").into(),
    };
    if !matches!(style.as_str(), "decimal" | "percent") {
        vm.throw_native(vm.make_range_error("Unsupported NumberFormat style"));
        return JsValue::Undefined;
    }
    let digits = |key, default| {
        let value = options.get_property(key);
        if value.is_undefined() {
            default
        } else {
            value.to_number()
        }
    };
    let default_max = if style == "percent" { 0.0 } else { 3.0 };
    let minimum = digits("minimumFractionDigits", 0.0);
    let maximum = digits("maximumFractionDigits", minimum.max(default_max));
    if !(0.0 <= minimum && minimum <= maximum && maximum <= 100.) {
        vm.throw_native(vm.make_range_error("Invalid fraction digits"));
        return JsValue::Undefined;
    }
    let settings = JsValue::new_object();
    settings.set_property("locale".into(), JsValue::String(locale.into()));
    settings.set_property("style".into(), JsValue::String(style));
    settings.set_property(
        "minimumFractionDigits".into(),
        JsValue::Number(minimum as u32 as f64),
    );
    settings.set_property(
        "maximumFractionDigits".into(),
        JsValue::Number(maximum as u32 as f64),
    );
    settings.set_property(
        "useGrouping".into(),
        JsValue::Bool(!matches!(
            options.get_property("useGrouping"),
            JsValue::Bool(false)
        )),
    );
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
    let out = JsValue::new_object();
    for name in [
        "locale",
        "style",
        "minimumFractionDigits",
        "maximumFractionDigits",
        "useGrouping",
    ] {
        out.set_property(name.into(), vm.current_this.get_property(name));
    }
    out
}

fn format_number(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    render_number(&vm.current_this, args.first().map_or(f64::NAN, JsValue::to_number))
}

pub(super) fn format_localized_number(vm: &mut Vm, args: &[JsValue], value: f64) -> JsValue {
    let settings = number_settings(vm, args);
    if settings.is_undefined() {
        return JsValue::Undefined;
    }
    render_number(&settings, value)
}

fn render_number(options: &JsValue, mut value: f64) -> JsValue {
    let locale = options.get_property("locale").to_js_string();
    let (group, decimal) = match locale.as_str() {
        "de-DE" | "es-ES" => ('.', ','),
        "fr-FR" => ('\u{202f}', ','),
        _ => (',', '.'),
    };
    let style = options.get_property("style").to_js_string();
    if value.is_nan() {
        return JsValue::String("NaN".into());
    }
    if style == "percent" {
        value *= 100.;
    }
    let mut out = String::new();
    if value.is_sign_negative() {
        out.push('-');
    }
    if value.is_infinite() {
        out.push('∞');
    } else {
        let minimum = options.get_property("minimumFractionDigits").to_number() as usize;
        let maximum = options.get_property("maximumFractionDigits").to_number() as usize;
        let digits = alloc::format!("{:.*}", maximum.min(100), value.abs());
        let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
        let group_enabled = options.get_property("useGrouping").to_boolean();
        for (i, c) in whole.char_indices() {
            if group_enabled && i > 0 && (whole.len() - i) % 3 == 0 {
                out.push(group);
            }
            out.push(c);
        }
        let length = fraction
            .trim_end_matches('0')
            .len()
            .max(minimum)
            .min(fraction.len());
        if length > 0 {
            out.push(decimal);
            out.push_str(&fraction[..length]);
        }
    }
    if style == "percent" {
        if locale != "en-US" {
            out.push('\u{a0}');
        }
        out.push('%');
    }
    JsValue::String(out.into())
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

const DATE_FIELDS: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];

/// Date uses UTC throughout this engine. Expose that same time zone to
/// applications and keep formatter state private to the bound functions.
fn date_time_format(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let locale = locale_name(args);
    let opts = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let zone = opts.get_property("timeZone");
    if !zone.is_undefined()
        && !matches!(
            zone.to_js_string().to_ascii_uppercase().as_str(),
            "UTC" | "GMT" | "ETC/UTC" | "ETC/GMT"
        )
    {
        vm.throw_native(vm.make_range_error("Unsupported time zone"));
        return JsValue::Undefined;
    }
    let settings = JsValue::new_object();
    for (name, value) in [
        ("locale", locale),
        ("calendar", "gregory"),
        ("numberingSystem", "latn"),
        ("timeZone", "UTC"),
    ] {
        settings.set_property(name.into(), JsValue::String(value.into()));
    }
    let mut has_fields = false;
    for key in DATE_FIELDS {
        let v = opts.get_property(key);
        if v.is_undefined() {
            continue;
        }
        let format = v.to_js_string();
        if !matches!(format.as_str(), "numeric" | "2-digit") {
            vm.throw_native(vm.make_range_error("Unsupported date component format"));
            return JsValue::Undefined;
        }
        has_fields = true;
        settings.set_property(key.into(), JsValue::String(format.into()));
    }
    if !has_fields {
        for key in ["year", "month", "day"] {
            settings.set_property(key.into(), JsValue::String("numeric".into()));
        }
    }
    if !settings.get_property("hour").is_undefined() {
        let h12 = opts.get_property("hour12");
        let use12 = if h12.is_undefined() {
            locale == "en-US"
        } else {
            h12.to_boolean()
        };
        settings.set_property("hour12".into(), JsValue::Bool(use12));
        settings.set_property(
            "hourCycle".into(),
            JsValue::String(if use12 { "h12" } else { "h23" }.into()),
        );
    }
    let out = JsValue::new_object();
    if let JsValue::Object(obj) = &out {
        let intl = vm.get_global("Intl");
        if let JsValue::Function(ctor) = intl.get_property("DateTimeFormat") {
            obj.borrow_mut().prototype = ctor.borrow().prototype.clone();
        }
    }
    for (name, callback) in [
        (
            "format",
            native_fn("format", |vm, args| format_date(vm, args, false)),
        ),
        (
            "formatToParts",
            native_fn("formatToParts", |vm, args| format_date(vm, args, true)),
        ),
        (
            "resolvedOptions",
            native_fn("resolvedOptions", |vm, _| {
                let copy = JsValue::new_object();
                if let JsValue::Object(settings) = &vm.current_this {
                    for (key, attr) in &settings.borrow().properties {
                        copy.set_property(key.clone().into(), attr.value.clone());
                    }
                }
                copy
            }),
        ),
    ] {
        if let JsValue::Function(func) = &callback {
            func.borrow_mut().this_binding = Some(settings.clone());
        }
        out.set_property(name.into(), callback);
    }
    out
}

fn format_date(vm: &mut Vm, args: &[JsValue], as_parts: bool) -> JsValue {
    use super::native_date;
    let ms = match args.first() {
        None | Some(JsValue::Undefined) => native_date::date_now(vm, &[]).to_number(),
        Some(JsValue::Object(date))
            if date.borrow().internal_tag.as_deref() == Some("__date__") =>
        {
            date.borrow().get("__ms").to_number()
        }
        Some(v) => v.to_number(),
    };
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        vm.throw_native(vm.make_range_error("Invalid time value"));
        return JsValue::Undefined;
    }
    let (year, month, day, hour, minute, second, _) = native_date::decompose(ms);
    let settings = &vm.current_this;
    let locale = settings.get_property("locale").to_js_string();
    let us = locale == "en-US";
    let h12 = settings.get_property("hour12").to_boolean();
    let time_hour = if h12 { (hour + 11) % 12 + 1 } else { hour };
    let mut text = String::new();
    let mut parts = alloc::vec::Vec::new();
    let mut push = |kind: &str, value: &str| {
        if as_parts {
            let part = JsValue::new_object();
            part.set_property("type".into(), JsValue::String(kind.into()));
            part.set_property("value".into(), JsValue::String(value.into()));
            parts.push(part);
        } else {
            text.push_str(value);
        }
    };
    let year = if year <= 0 { 1 - year } else { year };
    let mut values = [
        day as i64,
        (month + 1) as i64,
        year,
        time_hour as i64,
        minute as i64,
        second as i64,
    ];
    let mut names = ["day", "month", "year", "hour", "minute", "second"];
    if us {
        values.swap(0, 1);
        names.swap(0, 1);
    }
    let mut has_date = false;
    let mut has_time = false;
    for (i, (name, value)) in names.into_iter().zip(values).enumerate() {
        let JsValue::String(fmt) = settings.get_property(name) else {
            continue;
        };
        let two = fmt == "2-digit" || (i > 3 && has_time);
        if i < 3 {
            if has_date {
                push("literal", if locale == "de-DE" { "." } else { "/" });
            }
            has_date = true;
        } else {
            if has_time {
                push("literal", ":");
            } else if has_date {
                push("literal", ", ");
            }
            has_time = true;
        }
        if two {
            push(name, &alloc::format!("{:02}", value % 100));
        } else {
            push(name, &alloc::format!("{value}"));
        }
    }
    if h12 {
        push("literal", "\u{202f}");
        push("dayPeriod", if hour >= 12 { "PM" } else { "AM" });
    }
    if as_parts {
        JsValue::new_array(parts)
    } else {
        JsValue::String(text.into())
    }
}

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
