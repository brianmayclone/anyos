//! Date objects (ES2023 §21.4) and the parser for date strings.
//!
//! Local time follows the time zone of the system, see `native_zone`.
//! Date.now() and the Date constructor use wall time. Embedders may supply
//! a deterministic native __date_now callback, e.g. for replay tests.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use super::native_math::{floor_f64, trunc_f64};
use super::native_string::arg_to_number_checked;
use super::native_zone::Rules;
use super::{native_fn_with_length, native_symbol, Vm};
use crate::value::*;

const DATE_TAG: &str = "__date__";
const MS_PER_DAY: f64 = 86_400_000.0;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// `new Date(...)`. A plain call returns the current time as text.
pub fn ctor_date(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        let now = date_now_ms(vm);
        return text_at(vm, now, date_string);
    }
    let ms = match args {
        [] => date_now_ms(vm),
        [value] => {
            let own = match value {
                JsValue::Object(date) if is_date(date) => Some(date.borrow().get("__ms").to_number()),
                _ => None,
            };
            if let Some(ms) = own {
                ms
            } else {
                let value = if value.is_object() || value.is_array() || value.is_function() {
                    let primitive = vm.to_primitive_for_op(value.clone(), "default");
                    if vm.pending_exception.is_some() {
                        return JsValue::Undefined;
                    }
                    primitive
                } else {
                    value.clone()
                };
                match &value {
                    JsValue::String(text) if !super::is_symbol_value(&value) => parse_date_string(text, vm.local_rules()),
                    _ => match arg_to_number_checked(vm, &value) {
                        Some(number) => time_clip(number),
                        None => return JsValue::Undefined,
                    },
                }
            }
        }
        _ => match time_from_args(vm, args, true) {
            Some(ms) => ms,
            None => return JsValue::Undefined,
        },
    };

    // `this` carries the prototype of the actual constructor (subclasses).
    let object = match &vm.current_this {
        JsValue::Object(this) => this.clone(),
        _ => Rc::new(RefCell::new(JsObject::new())),
    };
    {
        let mut date = object.borrow_mut();
        if date.prototype.is_none() {
            date.prototype = prototype_of(vm, "Date");
        }
        date.internal_tag = Some(String::from(DATE_TAG));
        date.set_hidden(String::from("__ms"), JsValue::Number(ms));
    }
    JsValue::Object(object)
}

/// The `prototype` of a global class.
pub(super) fn prototype_of(vm: &Vm, class: &str) -> Option<Rc<RefCell<JsObject>>> {
    let globals = vm.globals.borrow();
    let JsValue::Function(class) = globals.get(class) else { return None };
    let class = class.borrow();
    match class.own_props.get("prototype") {
        Some(JsValue::Object(proto)) => Some(proto.clone()),
        _ => None,
    }
}

/// A date without calling the constructor, which the page may have replaced.
pub(super) fn at_time(vm: &Vm, ms: f64) -> JsValue {
    let mut date = JsObject::with_tag(DATE_TAG);
    date.prototype = prototype_of(vm, "Date");
    date.set_hidden(String::from("__ms"), JsValue::Number(ms));
    JsValue::Object(Rc::new(RefCell::new(date)))
}

/// The time of a date object.
pub(super) fn time_of(value: &JsValue) -> Option<f64> {
    let JsValue::Object(object) = value else { return None };
    let object = object.borrow();
    (object.internal_tag.as_deref() == Some(DATE_TAG)).then(|| object.get("__ms").to_number())
}

/// Year, month and optional further components, as in the constructor and Date.UTC.
fn time_from_args(vm: &mut Vm, args: &[JsValue], local: bool) -> Option<f64> {
    let mut parts = [f64::NAN, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    for (part, value) in parts.iter_mut().zip(args) {
        *part = arg_to_number_checked(vm, value)?;
    }
    let year = trunc_f64(parts[0]);
    if (0.0..=99.0).contains(&year) {
        parts[0] = 1900.0 + year;
    }
    let [year, month, day, hours, minutes, seconds, ms] = parts;
    let time = compute_epoch_ms(year, month, day, hours, minutes, seconds, ms);
    Some(time_clip(if local { vm.local_rules().to_utc(time) } else { time }))
}

pub fn install_date_instance_methods(obj: &mut JsObject) {
    let methods: &[(&str, fn(&mut Vm, &[JsValue]) -> JsValue, usize)] = &[
        ("getTime", date_get_time, 0),
        ("valueOf", date_get_time, 0),
        ("getFullYear", date_get_full_year, 0),
        ("getUTCFullYear", date_get_utc_full_year, 0),
        ("getYear", date_get_year, 0),
        ("getMonth", date_get_month, 0),
        ("getUTCMonth", date_get_utc_month, 0),
        ("getDate", date_get_date, 0),
        ("getUTCDate", date_get_utc_date, 0),
        ("getDay", date_get_day, 0),
        ("getUTCDay", date_get_utc_day, 0),
        ("getHours", date_get_hours, 0),
        ("getUTCHours", date_get_utc_hours, 0),
        ("getMinutes", date_get_minutes, 0),
        ("getUTCMinutes", date_get_utc_minutes, 0),
        ("getSeconds", date_get_seconds, 0),
        ("getUTCSeconds", date_get_utc_seconds, 0),
        ("getMilliseconds", date_get_milliseconds, 0),
        ("getUTCMilliseconds", date_get_utc_milliseconds, 0),
        ("getTimezoneOffset", date_get_timezone_offset, 0),
        ("setTime", date_set_time, 1),
        ("setFullYear", date_set_full_year, 3),
        ("setUTCFullYear", date_set_utc_full_year, 3),
        ("setMonth", date_set_month, 2),
        ("setUTCMonth", date_set_utc_month, 2),
        ("setDate", date_set_date, 1),
        ("setUTCDate", date_set_utc_date, 1),
        ("setHours", date_set_hours, 4),
        ("setUTCHours", date_set_utc_hours, 4),
        ("setMinutes", date_set_minutes, 3),
        ("setUTCMinutes", date_set_utc_minutes, 3),
        ("setSeconds", date_set_seconds, 2),
        ("setUTCSeconds", date_set_utc_seconds, 2),
        ("setMilliseconds", date_set_milliseconds, 1),
        ("setUTCMilliseconds", date_set_utc_milliseconds, 1),
        ("toISOString", date_to_iso_string, 0),
        ("toJSON", date_to_json, 1),
        ("toString", date_to_string, 0),
        ("toDateString", date_to_date_string, 0),
        ("toTimeString", date_to_time_string, 0),
        ("toUTCString", date_to_utc_string, 0),
        ("toGMTString", date_to_utc_string, 0),
        ("toLocaleString", date_to_locale_string, 0),
        ("toLocaleDateString", date_to_locale_date_string, 0),
        ("toLocaleTimeString", date_to_locale_time_string, 0),
    ];
    for &(name, function, length) in methods {
        obj.set_hidden(String::from(name), native_fn_with_length(name, function, length));
    }
    let mut convert = Property::hidden(native_fn_with_length(
        "[Symbol.toPrimitive]",
        date_to_primitive,
        1,
    ));
    convert.writable = false;
    obj.define_descriptor(String::from(native_symbol::WELL_KNOWN_TO_PRIMITIVE), convert);
}

/// `Date.now()` — returns ms since epoch.
pub fn date_now(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Number(date_now_ms(vm))
}

/// `Date.parse(string)` — parse a date string.
pub fn date_parse(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().unwrap_or(&JsValue::Undefined);
    match super::native_string::arg_to_string_checked(vm, value) {
        Some(text) => JsValue::Number(parse_date_string(&text, vm.local_rules())),
        None => JsValue::Undefined,
    }
}

/// `Date.UTC(year, month, ...)` — static method
pub fn date_utc(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    time_from_args(vm, args, false).map_or(JsValue::Undefined, JsValue::Number)
}

// ═══════════════════════════════════════════════════════════
// Instance methods
// ═══════════════════════════════════════════════════════════

fn is_date(object: &Rc<RefCell<JsObject>>) -> bool {
    object.borrow().internal_tag.as_deref() == Some(DATE_TAG)
}

/// The time value of a Date receiver, otherwise a TypeError is pending.
fn this_time(vm: &mut Vm) -> Option<f64> {
    if let JsValue::Object(object) = &vm.current_this {
        if is_date(object) {
            return Some(object.borrow().get("__ms").to_number());
        }
    }
    let error = vm.make_type_error("this is not a Date object.");
    vm.throw_native(error);
    None
}

/// Decompose epoch ms into (year, month 0-11, day 1-31, hours, mins, secs, ms).
pub(super) fn decompose(epoch_ms: f64) -> (i64, u32, u32, u32, u32, u32, u32) {
    if !epoch_ms.is_finite() {
        return (1970, 0, 1, 0, 0, 0, 0);
    }
    let total = epoch_ms as i64;
    let time = total.rem_euclid(86_400_000) as u32;
    // Gregorian date from the day number, in 400-year cycles starting in March.
    let day = total.div_euclid(86_400_000) + 719_468;
    let era = day.div_euclid(146_097);
    let of_era = day.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 2 } else { month - 10 };
    (
        year + era * 400 + (month < 2) as i64,
        month as u32,
        day as u32,
        time / 3_600_000,
        time / 60_000 % 60,
        time / 1000 % 60,
        time % 1000,
    )
}

fn weekday(ms: f64) -> usize {
    ((ms as i64).div_euclid(86_400_000) + 4).rem_euclid(7) as usize
}

fn field(vm: &mut Vm, read: impl Fn(f64) -> f64) -> JsValue {
    match this_time(vm) {
        Some(ms) if ms.is_nan() => JsValue::Number(f64::NAN),
        Some(ms) => JsValue::Number(read(ms)),
        None => JsValue::Undefined,
    }
}

/// The same for a component of the local time.
fn local_field(vm: &mut Vm, read: fn(f64) -> f64) -> JsValue {
    let zone = vm.local_rules();
    field(vm, |ms| read(zone.to_local(ms)))
}

pub fn date_get_time(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| ms)
}
pub fn date_get_full_year(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).0 as f64)
}
pub fn date_get_utc_full_year(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).0 as f64)
}
pub fn date_get_year(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).0 as f64 - 1900.0)
}
pub fn date_get_month(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).1 as f64)
}
pub fn date_get_utc_month(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).1 as f64)
}
pub fn date_get_date(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).2 as f64)
}
pub fn date_get_utc_date(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).2 as f64)
}
pub fn date_get_day(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| weekday(ms) as f64)
}
pub fn date_get_utc_day(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| weekday(ms) as f64)
}
pub fn date_get_hours(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).3 as f64)
}
pub fn date_get_utc_hours(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).3 as f64)
}
pub fn date_get_minutes(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).4 as f64)
}
pub fn date_get_utc_minutes(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).4 as f64)
}
pub fn date_get_seconds(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).5 as f64)
}
pub fn date_get_utc_seconds(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).5 as f64)
}
pub fn date_get_milliseconds(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    local_field(vm, |ms| decompose(ms).6 as f64)
}
pub fn date_get_utc_milliseconds(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    field(vm, |ms| decompose(ms).6 as f64)
}
pub fn date_get_timezone_offset(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let zone = vm.local_rules();
    // Minutes west of UTC, without a negative zero.
    field(vm, |ms| 0.0 - zone.offset(ms) / 60_000.0)
}

/// Replace consecutive components, starting at `first` (0 = year). The first
/// argument is required, further ones keep the current component when absent.
fn set_fields(vm: &mut Vm, args: &[JsValue], first: usize, count: usize, local: bool) -> JsValue {
    let Some(ms) = this_time(vm) else { return JsValue::Undefined };
    let zone = local.then(|| vm.local_rules());
    let (year, month, day, hours, minutes, seconds, millis) =
        decompose(if ms.is_nan() { 0.0 } else { zone.map_or(ms, |zone| zone.to_local(ms)) });
    let mut parts = [
        year as f64, month as f64, day as f64, hours as f64, minutes as f64, seconds as f64,
        millis as f64,
    ];
    let given = args.len().clamp(1, count);
    for index in 0..given {
        let Some(number) = arg_to_number_checked(vm, args.get(index).unwrap_or(&JsValue::Undefined))
        else {
            return JsValue::Undefined;
        };
        parts[first + index] = number;
    }
    // Only setFullYear revives an invalid date.
    let ms = if ms.is_nan() && first != 0 {
        f64::NAN
    } else {
        let [year, month, day, hours, minutes, seconds, millis] = parts;
        let time = compute_epoch_ms(year, month, day, hours, minutes, seconds, millis);
        time_clip(zone.map_or(time, |zone| zone.to_utc(time)))
    };
    set_time(vm, ms)
}

fn set_time(vm: &mut Vm, ms: f64) -> JsValue {
    if let JsValue::Object(object) = &vm.current_this {
        object.borrow_mut().set_hidden(String::from("__ms"), JsValue::Number(ms));
    }
    JsValue::Number(ms)
}

pub fn date_set_time(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if this_time(vm).is_none() {
        return JsValue::Undefined;
    }
    match arg_to_number_checked(vm, args.first().unwrap_or(&JsValue::Undefined)) {
        Some(ms) => set_time(vm, time_clip(ms)),
        None => JsValue::Undefined,
    }
}
pub fn date_set_full_year(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 0, 3, true)
}
pub fn date_set_utc_full_year(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 0, 3, false)
}
pub fn date_set_month(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 1, 2, true)
}
pub fn date_set_utc_month(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 1, 2, false)
}
pub fn date_set_date(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 2, 1, true)
}
pub fn date_set_utc_date(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 2, 1, false)
}
pub fn date_set_hours(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 3, 4, true)
}
pub fn date_set_utc_hours(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 3, 4, false)
}
pub fn date_set_minutes(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 4, 3, true)
}
pub fn date_set_utc_minutes(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 4, 3, false)
}
pub fn date_set_seconds(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 5, 2, true)
}
pub fn date_set_utc_seconds(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 5, 2, false)
}
pub fn date_set_milliseconds(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 6, 1, true)
}
pub fn date_set_utc_milliseconds(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    set_fields(vm, args, 6, 1, false)
}

// ═══════════════════════════════════════════════════════════
// Text
// ═══════════════════════════════════════════════════════════

pub fn date_to_iso_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let Some(time) = this_time(vm) else { return JsValue::Undefined };
    if time.is_nan() {
        let error = vm.make_range_error("Invalid time value");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let (y, mo, d, h, mi, s, ms) = decompose(time);
    let year = match y {
        0..=9999 => format!("{y:04}"),
        _ => format!("{}{:06}", if y < 0 { '-' } else { '+' }, y.abs()),
    };
    JsValue::String((format!("{year}-{:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{ms:03}Z", mo + 1)).into())
}

/// Generic: calls toISOString of the receiver, invalid dates become null.
pub fn date_to_json(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let primitive = vm.to_primitive_for_op(this.clone(), "number");
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if matches!(primitive, JsValue::Number(n) if !n.is_finite()) {
        return JsValue::Null;
    }
    let method = vm.get_property_invoking_getter(&this, "toISOString");
    if !method.is_function() {
        let error = vm.make_type_error("toISOString is not a function");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let result = vm.call_value(&method, &[], this);
    if let Some(error) = vm.last_exception.take() {
        vm.pending_exception = Some(error);
    }
    result
}

fn text(vm: &mut Vm, write: fn(&mut Vm, f64) -> String) -> JsValue {
    match this_time(vm) {
        Some(ms) => text_at(vm, ms, write),
        None => JsValue::Undefined,
    }
}

fn text_at(vm: &mut Vm, ms: f64, write: fn(&mut Vm, f64) -> String) -> JsValue {
    JsValue::String(if ms.is_nan() { String::from("Invalid Date") } else { write(vm, ms) }.into())
}

fn year_text(year: i64) -> String {
    if year < 0 { format!("-{:06}", -year) } else { format!("{year:04}") }
}

fn date_part(vm: &mut Vm, ms: f64) -> String {
    let local = vm.local_rules().to_local(ms);
    let (year, month, day, ..) = decompose(local);
    format!("{} {} {day:02} {}", DAYS[weekday(local)], MONTHS[month as usize], year_text(year))
}

fn time_part(vm: &mut Vm, ms: f64) -> String {
    let offset = vm.local_rules().offset(ms);
    let (_, _, _, hours, minutes, seconds, _) = decompose(ms + offset);
    let (sign, east) = (if offset < 0.0 { '-' } else { '+' }, offset.abs() as u32 / 60_000);
    let name = super::native_intl::zone_name(vm, ms);
    format!("{hours:02}:{minutes:02}:{seconds:02} GMT{sign}{:02}{:02} ({name})", east / 60, east % 60)
}

fn date_string(vm: &mut Vm, ms: f64) -> String {
    format!("{} {}", date_part(vm, ms), time_part(vm, ms))
}

pub fn date_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    text(vm, date_string)
}
pub fn date_to_date_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    text(vm, date_part)
}
pub fn date_to_time_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    text(vm, time_part)
}
pub fn date_to_utc_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    text(vm, |_, ms| {
        let (year, month, day, hours, minutes, seconds, _) = decompose(ms);
        format!(
            "{}, {day:02} {} {} {hours:02}:{minutes:02}:{seconds:02} GMT",
            DAYS[weekday(ms)], MONTHS[month as usize], year_text(year)
        )
    })
}

/// Format through Intl.DateTimeFormat with the default fields of the method.
fn localize(vm: &mut Vm, args: &[JsValue], date: bool, time: bool) -> JsValue {
    let Some(ms) = this_time(vm) else { return JsValue::Undefined };
    if ms.is_nan() {
        return JsValue::String(String::from("Invalid Date").into());
    }
    let options = JsValue::new_object();
    let given = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let mut has_fields = false;
    for key in vm.own_property_keys(&given) {
        let value = vm.get_property_invoking_getter(&given, &key);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        let is_date = matches!(key.as_str(), "weekday" | "year" | "month" | "day" | "dateStyle");
        let is_time = matches!(key.as_str(), "hour" | "minute" | "second" | "timeStyle"
            | "dayPeriod" | "fractionalSecondDigits");
        has_fields |= !value.is_undefined() && (is_date && date || is_time && time);
        options.set_property(key.into(), value);
    }
    if !has_fields {
        let fields = [("year", date), ("month", date), ("day", date),
            ("hour", time), ("minute", time), ("second", time)];
        for (name, _) in fields.into_iter().filter(|(_, wanted)| *wanted) {
            options.set_property(String::from(name), JsValue::String(String::from("numeric").into()));
        }
    }
    let formatter = vm.get_global("Intl").get_property("DateTimeFormat");
    let locale = args.first().cloned().unwrap_or(JsValue::Undefined);
    let Some(formatter) = vm.construct_value(&formatter, &[locale, options], &formatter) else {
        return JsValue::Undefined;
    };
    let format = vm.get_property_invoking_getter(&formatter, "format");
    vm.call_value(&format, &[JsValue::Number(ms)], formatter)
}

pub fn date_to_locale_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    localize(vm, args, true, true)
}
pub fn date_to_locale_date_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    localize(vm, args, true, false)
}
pub fn date_to_locale_time_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    localize(vm, args, false, true)
}

/// `Date.prototype[Symbol.toPrimitive](hint)`: text unless a number is wanted.
pub fn date_to_primitive(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let order = match args.first() {
        Some(JsValue::String(hint)) if hint == "number" => ["valueOf", "toString"],
        Some(JsValue::String(hint)) if hint == "string" || hint == "default" => ["toString", "valueOf"],
        _ => {
            let error = vm.make_type_error("Invalid hint");
            vm.throw_native(error);
            return JsValue::Undefined;
        }
    };
    for name in order {
        let method = vm.get_property_invoking_getter(&this, name);
        if vm.pending_exception.is_some() {
            return JsValue::Undefined;
        }
        if method.is_function() {
            let result = vm.call_value(&method, &[], this.clone());
            if let Some(error) = vm.last_exception.take() {
                vm.pending_exception = Some(error);
            }
            if vm.pending_exception.is_some()
                || !(result.is_object() || result.is_array() || result.is_function())
            {
                return result;
            }
        }
    }
    let error = vm.make_type_error("Cannot convert object to primitive value");
    vm.throw_native(error);
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// Helpers
// ═══════════════════════════════════════════════════════════

fn date_now_ms(vm: &mut Vm) -> f64 {
    let now = current_ms(vm);
    vm.refresh_zone(now);
    now
}

fn current_ms(vm: &mut Vm) -> f64 {
    // Check if the host provided a __date_now function
    let val = vm.get_global("__date_now");
    if let JsValue::Function(f) = val {
        let kind = f.borrow().kind.clone();
        if let FnKind::Native(native) = kind {
            let result = native(vm, &[]);
            return result.to_number();
        }
    }
    wall_clock_ms()
}

#[cfg(feature = "host")]
fn wall_clock_ms() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}

#[cfg(not(feature = "host"))]
fn wall_clock_ms() -> f64 {
    use core::sync::atomic::{AtomicU64, Ordering};
    // The RTC has second precision and reads multiple hardware registers.
    // Take one coherent sample and interpolate using uptime between samples.
    // The upper word holds UTC seconds, the lower one the matching tick.
    static SAMPLE: AtomicU64 = AtomicU64::new(0);
    let sample = SAMPLE.load(Ordering::Acquire);
    let now = anyos_std::sys::uptime_ms();
    let elapsed = now.wrapping_sub(sample as u32);
    if sample != 0 && elapsed < 60_000 {
        return ((sample >> 32) * 1000 + elapsed as u64) as f64;
    }
    let mut time = [0; 8];
    if anyos_std::sys::time(&mut time) != 0 || !(1..=12).contains(&time[2]) {
        return ((sample >> 32) * 1000 + elapsed as u64) as f64;
    }
    let epoch = compute_epoch_ms(
        u16::from_le_bytes([time[0], time[1]]) as f64, (time[2] - 1) as f64, time[3] as f64,
        time[4] as f64, time[5] as f64, time[6] as f64, 0.0,
    );
    let seconds = (epoch / 1000.0) as u64;
    if seconds != 0 && seconds <= u32::MAX as u64 {
        SAMPLE.store((seconds << 32) | now as u64, Ordering::Release);
    }
    epoch
}

#[test]
#[cfg(feature = "host")]
fn date_uses_current_epoch_milliseconds() {
    let mut engine = crate::JsEngine::new();
    let before = wall_clock_ms();
    let now = engine.eval("Date.now()").to_number();
    let constructed = engine.eval("new Date().getTime()").to_number();
    assert!(before > 0.0 && before <= now && now <= constructed && constructed <= wall_clock_ms());
}

/// Date.parse: the interchange format of the specification, then the looser
/// forms every browser accepts, such as RFC 7231 and toString() output.
fn parse_date_string(text: &str, zone: Rules) -> f64 {
    let text = text.trim();
    parse_iso(text.as_bytes(), zone).or_else(|| parse_loose(text.as_bytes(), zone)).map_or(f64::NAN, time_clip)
}

struct Scan<'a> {
    text: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    fn peek(&self) -> u8 {
        self.text.get(self.at).copied().unwrap_or(0)
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == byte && self.at < self.text.len();
        self.at += found as usize;
        found
    }

    /// Exactly `count` digits.
    fn fixed(&mut self, count: usize) -> Option<f64> {
        let digits = self.text.get(self.at..self.at + count)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.at += count;
        Some(digits.iter().fold(0.0, |value, digit| value * 10.0 + (digit - b'0') as f64))
    }

    /// Any number of digits, with their count.
    fn number(&mut self) -> (f64, usize) {
        let start = self.at;
        let mut value = 0.0;
        while self.peek().is_ascii_digit() {
            value = value * 10.0 + (self.peek() - b'0') as f64;
            self.at += 1;
        }
        (value, self.at - start)
    }

    /// Digits of a decimal fraction as whole milliseconds.
    fn fraction(&mut self) -> Option<f64> {
        let start = self.at;
        let mut ms = 0.0;
        let mut unit = 100.0;
        while self.peek().is_ascii_digit() {
            if self.at - start < 3 {
                ms += (self.peek() - b'0') as f64 * unit;
                unit /= 10.0;
            }
            self.at += 1;
        }
        (self.at > start).then_some(floor_f64(ms + 0.5))
    }
}

/// `YYYY[-MM[-DD]][THH:mm[:ss[.sss]][Z|±HH:mm]]`, also with six-digit years.
fn parse_iso(text: &[u8], zone: Rules) -> Option<f64> {
    let mut scan = Scan { text, at: 0 };
    let year = match scan.peek() {
        sign @ (b'+' | b'-') => {
            scan.at += 1;
            let year = scan.fixed(6)?;
            if sign == b'-' && year == 0.0 {
                return None;
            }
            if sign == b'-' { -year } else { year }
        }
        _ => scan.fixed(4)?,
    };
    let (mut month, mut day) = (1.0, 1.0);
    if scan.eat(b'-') {
        month = scan.fixed(2)?;
        if scan.eat(b'-') {
            day = scan.fixed(2)?;
        }
    }
    let (mut hours, mut minutes, mut seconds, mut ms) = (0.0, 0.0, 0.0, 0.0);
    // A date alone means UTC, with a time of day it is local.
    let mut offset = Some(0.0);
    if scan.eat(b'T') || scan.eat(b't') {
        hours = scan.fixed(2)?;
        if !scan.eat(b':') {
            return None;
        }
        minutes = scan.fixed(2)?;
        if scan.eat(b':') {
            seconds = scan.fixed(2)?;
            if scan.eat(b'.') {
                ms = scan.fraction()?;
            }
        }
        match scan.peek() {
            b'Z' | b'z' => scan.at += 1,
            sign @ (b'+' | b'-') => {
                scan.at += 1;
                let hour = scan.fixed(2)?;
                if !scan.eat(b':') {
                    return None;
                }
                let minute = scan.fixed(2)?;
                if hour > 23.0 || minute > 59.0 {
                    return None;
                }
                offset = Some((hour * 60.0 + minute) * if sign == b'-' { -1.0 } else { 1.0 });
            }
            _ => offset = None,
        }
    }
    if scan.at != text.len() {
        return None;
    }
    finish(year, month, day, [hours, minutes, seconds, ms], offset, zone)
}

fn days_in_month(year: f64, month: f64) -> f64 {
    let start = |month| compute_epoch_ms(year, month, 1.0, 0.0, 0.0, 0.0, 0.0);
    (start(month) - start(month - 1.0)) / MS_PER_DAY
}

/// `offset` in minutes east of UTC, None for local time.
fn finish(year: f64, month: f64, day: f64, time: [f64; 4], offset: Option<f64>, zone: Rules) -> Option<f64> {
    let [hours, minutes, seconds, ms] = time;
    let midnight = hours == 24.0 && minutes == 0.0 && seconds == 0.0 && ms == 0.0;
    if !(1.0..=12.0).contains(&month)
        || day < 1.0
        || day > days_in_month(year, month)
        || (hours > 23.0 && !midnight)
        || minutes > 59.0
        || seconds > 59.0
    {
        return None;
    }
    let time = compute_epoch_ms(year, month - 1.0, day, hours, minutes, seconds, ms);
    Some(offset.map_or_else(|| zone.to_utc(time), |offset| time - offset * 60_000.0))
}

fn parse_loose(text: &[u8], local: Rules) -> Option<f64> {
    let mut scan = Scan { text, at: 0 };
    let mut numbers = [0.0; 3];
    let mut count = 0;
    let mut month = None;
    let mut time: Option<[f64; 4]> = None;
    let mut afternoon = None;
    let mut zone: Option<f64> = None;
    while scan.at < text.len() {
        let byte = scan.peek();
        if byte == b'(' {
            let mut depth = 0;
            while scan.at < text.len() {
                match scan.peek() {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                scan.at += 1;
                if depth == 0 {
                    break;
                }
            }
        } else if byte.is_ascii_alphabetic() {
            let start = scan.at;
            while scan.peek().is_ascii_alphabetic() {
                scan.at += 1;
            }
            let word = &text[start..scan.at];
            let is = |name: &str| word.eq_ignore_ascii_case(name.as_bytes());
            let named = MONTHS.iter().position(|name| {
                word.len() >= 3 && word[..3].eq_ignore_ascii_case(name.as_bytes())
            });
            if let Some(index) = named {
                month = Some(index as f64 + 1.0);
            } else if is("AM") || is("PM") {
                afternoon = Some(is("PM"));
            } else if is("Z") || is("GMT") || is("UTC") || is("UT") {
                zone = Some(0.0);
            } else if let Some(hours) = [("EST", -5.0), ("EDT", -4.0), ("CST", -6.0), ("CDT", -5.0),
                ("MST", -7.0), ("MDT", -6.0), ("PST", -8.0), ("PDT", -7.0)]
                .iter().find(|(name, _)| is(name)).map(|(_, hours)| *hours)
            {
                zone = Some(hours * 60.0);
            } else if count > 0 && !is("T") {
                // Weekdays and other words may only precede the first number.
                if !DAYS.iter().any(|day| word.len() >= 3 && word[..3].eq_ignore_ascii_case(day.as_bytes())) {
                    return None;
                }
            }
        } else if matches!(byte, b'+' | b'-')
            && (time.is_some() || zone.is_some())
            && text.get(scan.at + 1).is_some_and(u8::is_ascii_digit)
        {
            scan.at += 1;
            let (value, digits) = scan.number();
            let minutes = if scan.eat(b':') {
                value * 60.0 + scan.fixed(2)?
            } else if digits <= 2 {
                value * 60.0
            } else {
                floor_f64(value / 100.0) * 60.0 + value % 100.0
            };
            zone = Some(if byte == b'-' { -minutes } else { minutes });
        } else if byte.is_ascii_digit() {
            let (value, _) = scan.number();
            if time.is_none() && scan.eat(b':') {
                let mut parts = [value, scan.number().0, 0.0, 0.0];
                if scan.eat(b':') {
                    parts[2] = scan.number().0;
                    if scan.eat(b'.') {
                        parts[3] = scan.fraction()?;
                    }
                }
                time = Some(parts);
            } else {
                if count == 3 {
                    return None;
                }
                numbers[count] = value;
                count += 1;
            }
        } else {
            scan.at += 1;
        }
    }
    let [a, b, c] = numbers;
    let (year, month, day) = match (month, count) {
        (Some(month), 1) if a > 31.0 => (a, month, 1.0),
        (Some(month), 1) => (2001.0, month, a),
        // The number that cannot be a day is the year.
        (Some(month), 2) if a > 31.0 => (a, month, b),
        (Some(month), 2) => (b, month, a),
        (None, 3) if a > 31.0 => (a, b, c),
        (None, 3) => (c, a, b),
        (None, 2) if a <= 31.0 => (2001.0, a, b),
        (None, 2) => (a, b, 1.0),
        _ => return None,
    };
    let year = match year {
        y if y < 50.0 => 2000.0 + y,
        y if y < 100.0 => 1900.0 + y,
        y => y,
    };
    let mut time = time.unwrap_or_default();
    if let Some(afternoon) = afternoon {
        if !(1.0..=12.0).contains(&time[0]) {
            return None;
        }
        time[0] = time[0] % 12.0 + if afternoon { 12.0 } else { 0.0 };
    }
    finish(year, month, day, time, zone, local)
}

/// TimeClip (ES2023 §21.4.1.31).
fn time_clip(ms: f64) -> f64 {
    if ms.is_nan() || ms.abs() > 8.64e15 { f64::NAN } else { trunc_f64(ms) + 0.0 }
}

/// MakeDate of MakeDay and MakeTime. Components may be out of range.
pub(super) fn compute_epoch_ms(
    year: f64,
    month: f64,
    day: f64,
    hours: f64,
    minutes: f64,
    seconds: f64,
    ms: f64,
) -> f64 {
    let parts = [year, month, day, hours, minutes, seconds, ms];
    // Beyond this no combination is a valid time, and i64 stays exact.
    if parts.iter().any(|part| !part.is_finite() || part.abs() > 1e16) || year.abs() > 1e9 || month.abs() > 1e9 {
        return f64::NAN;
    }
    let [year, month, day, hours, minutes, seconds, ms] = parts.map(trunc_f64);
    let months = year as i64 * 12 + month as i64;
    // Days before the month, counted from March of year 0.
    let shifted = months - 2;
    let (year, month) = (shifted.div_euclid(12), shifted.rem_euclid(12));
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400)
        + (153 * month + 2) / 5
        - 719_468;
    (days as f64 + day - 1.0) * MS_PER_DAY
        + hours * 3_600_000.0
        + minutes * 60_000.0
        + seconds * 1000.0
        + ms
}
