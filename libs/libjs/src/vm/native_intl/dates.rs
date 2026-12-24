//! `Intl.DateTimeFormat`. Without a zone it uses the one of the system, see
//! native_zone. Other zones follow the rules in force today; earlier changes of law are not covered.
use super::{locale_name, make_part, native_fn, JsValue, String, Vec, Vm};
use crate::vm::native_date;
use crate::vm::native_zone::Rules;

/// Options in the order of the standard, with the values they accept.
const FIELDS: [(&str, &[&str]); 10] = [
    ("weekday", &["narrow", "short", "long"]),
    ("era", &["narrow", "short", "long"]),
    ("year", &["2-digit", "numeric"]),
    ("month", &["2-digit", "numeric", "narrow", "short", "long"]),
    ("day", &["2-digit", "numeric"]),
    ("dayPeriod", &["narrow", "short", "long"]),
    ("hour", &["2-digit", "numeric"]),
    ("minute", &["2-digit", "numeric"]),
    ("second", &["2-digit", "numeric"]),
    ("timeZoneName", &["short", "long", "shortOffset", "longOffset", "shortGeneric", "longGeneric"]),
];
const STYLES: [&str; 4] = ["full", "long", "medium", "short"];

pub(super) fn date_time_format(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let locale = locale_name(vm, args);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let zone = options.get_property("timeZone");
    let zone = if zone.is_undefined() { vm.local_zone().name.clone() } else { zone.to_js_string() };
    let Some(zone) = Zone::find(vm, &zone) else {
        vm.throw_native(vm.make_range_error(&alloc::format!("Invalid time zone specified: {zone}")));
        return JsValue::Undefined;
    };
    let settings = JsValue::new_object();
    let set = |name: &str, value: &str| settings.set_property(name.into(), JsValue::String(value.into()));
    set("locale", locale);
    set("calendar", "gregory");
    set("numberingSystem", "latn");
    set("timeZone", &zone.name);
    let mut fields = false;
    let mut time = false;
    for (name, allowed) in FIELDS.iter().copied().chain([("dateStyle", &STYLES[..]), ("timeStyle", &STYLES[..])]) {
        let value = options.get_property(name);
        if value.is_undefined() {
            continue;
        }
        let value = value.to_js_string();
        if !allowed.contains(&value.as_str()) {
            vm.throw_native(vm.make_range_error(&alloc::format!(
                "Value {value} out of range for Intl.DateTimeFormat options property {name}")));
            return JsValue::Undefined;
        }
        if name.ends_with("Style") && fields {
            vm.throw_native(vm.make_type_error("Can't set option dateStyle or timeStyle with other fields"));
            return JsValue::Undefined;
        }
        fields |= !matches!(name, "era" | "timeZoneName") && !name.ends_with("Style");
        time |= matches!(name, "hour" | "timeStyle");
        set(name, &value);
    }
    let fraction = options.get_property("fractionalSecondDigits");
    if !fraction.is_undefined() {
        fields = true;
        settings.set_property("fractionalSecondDigits".into(), JsValue::Number(fraction.to_number().clamp(1.0, 3.0)));
    }
    let styled = STYLED.iter().any(|name| !settings.get_property(name).is_undefined());
    if !fields && !styled {
        for name in ["year", "month", "day"] {
            set(name, "numeric");
        }
    }
    if time {
        let twelve = options.get_property("hour12");
        let cycle = options.get_property("hourCycle").to_js_string();
        let twelve = if !twelve.is_undefined() {
            twelve.to_boolean()
        } else {
            match cycle.as_str() {
                "h11" | "h12" => true,
                "h23" | "h24" => false,
                _ => locale == "en-US",
            }
        };
        settings.set_property("hour12".into(), JsValue::Bool(twelve));
        set("hourCycle", if twelve { "h12" } else { "h23" });
    }

    let out = JsValue::new_object();
    if let JsValue::Object(object) = &out {
        if let JsValue::Function(ctor) = vm.get_global("Intl").get_property("DateTimeFormat") {
            object.borrow_mut().prototype = ctor.borrow().prototype.clone();
        }
    }
    for (name, callback) in [
        ("format", native_fn("format", |vm, args| match format(vm, args.first()) {
            Some(parts) => JsValue::String(join(&parts).into()),
            None => JsValue::Undefined,
        })),
        ("formatToParts", native_fn("formatToParts", |vm, args| match format(vm, args.first()) {
            Some(parts) => JsValue::new_array(parts.iter().map(|(kind, value)| make_part(kind, value)).collect()),
            None => JsValue::Undefined,
        })),
        ("formatRange", native_fn("formatRange", |vm, args| {
            let Some(from) = format(vm, args.first()) else { return JsValue::Undefined };
            let Some(to) = format(vm, args.get(1)) else { return JsValue::Undefined };
            let (from, to) = (join(&from), join(&to));
            JsValue::String(if from == to { from } else { alloc::format!("{from} – {to}") }.into())
        })),
        ("resolvedOptions", native_fn("resolvedOptions", super::resolved_options)),
    ] {
        if let JsValue::Function(function) = &callback {
            function.borrow_mut().this_binding = Some(settings.clone());
        }
        out.set_property(name.into(), callback);
    }
    out
}

const STYLED: [&str; 2] = ["dateStyle", "timeStyle"];

type Parts = Vec<(&'static str, String)>;

fn join(parts: &Parts) -> String {
    parts.iter().map(|(_, value)| value.as_str()).collect()
}

struct Names {
    months: [&'static str; 12],
    /// Next to a day, then standing alone.
    short: [&'static str; 12],
    days: [&'static str; 7],
    short_days: [&'static str; 7],
}

const GERMAN: Names = Names {
    months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    short: ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
    days: ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"],
    short_days: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
};
const ENGLISH: Names = Names {
    months: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    short: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    days: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    short_days: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
};
const FRENCH: Names = Names {
    months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    short: ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    days: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
    short_days: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
};
const SPANISH: Names = Names {
    months: ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
    short: ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
    days: ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
    short_days: ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
};

fn format(vm: &mut Vm, date: Option<&JsValue>) -> Option<Parts> {
    let ms = match date {
        None | Some(JsValue::Undefined) => native_date::date_now(vm, &[]).to_number(),
        Some(JsValue::Object(date)) if date.borrow().internal_tag.as_deref() == Some("__date__") => {
            date.borrow().get("__ms").to_number()
        }
        Some(value) => super::super::native_string::arg_to_number_checked(vm, value)?,
    };
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        vm.throw_native(vm.make_range_error("Invalid time value"));
        return None;
    }
    let settings = vm.current_this.clone();
    let locale = settings.get_property("locale").to_js_string();
    let zone = Zone::find(vm, &settings.get_property("timeZone").to_js_string())?;
    let (offset, summer) = zone.offset(ms);
    let local = ms + offset as f64 * 60_000.0;
    let (year, month, day, hour, minute, second, millis) = native_date::decompose(local);
    let weekday = ((local as i64).div_euclid(86_400_000) + 4).rem_euclid(7) as usize;
    let shown_year = if year <= 0 { 1 - year } else { year };

    let get = |name: &str| match settings.get_property(name) {
        JsValue::String(value) => Some(String::from(value.as_str())),
        _ => None,
    };
    // A style is a fixed choice of fields.
    let own = |text: &str| Some(String::from(text));
    let (mut w, mut y, mut mo, mut d) = (get("weekday"), get("year"), get("month"), get("day"));
    let (mut h, mut mi, mut s, mut z) = (get("hour"), get("minute"), get("second"), get("timeZoneName"));
    let date_style = get("dateStyle");
    if let Some(style) = date_style.as_deref() {
        let two = locale != "en-US" && locale != "es-ES";
        let digits = if two { "2-digit" } else { "numeric" };
        (w, d, mo, y) = match style {
            "full" => (own("long"), own("numeric"), own("long"), own("numeric")),
            "long" => (None, own("numeric"), own("long"), own("numeric")),
            "medium" if locale == "de-DE" => (None, own("2-digit"), own("2-digit"), own("numeric")),
            "medium" => (None, own("numeric"), own("short"), own("numeric")),
            _ if matches!(locale.as_str(), "fr-FR" | "en-GB") => (None, own(digits), own(digits), own("numeric")),
            _ => (None, own(digits), own(digits), own("2-digit")),
        };
    }
    if let Some(style) = get("timeStyle").as_deref() {
        h = own("numeric");
        mi = own("2-digit");
        s = (style != "short").then(|| String::from("2-digit"));
        z = match style { "full" => own("long"), "long" => own("short"), _ => None };
    }

    let names = match locale.as_str() {
        "de-DE" => &GERMAN,
        "fr-FR" => &FRENCH,
        "es-ES" => &SPANISH,
        _ => &ENGLISH,
    };
    let number = |format: &Option<String>, value: i64| match format.as_deref() {
        Some("2-digit") => alloc::format!("{:02}", value % 100),
        _ => alloc::format!("{value}"),
    };
    let mut out: Parts = Vec::new();
    let textual = matches!(mo.as_deref(), Some("narrow" | "short" | "long"));
    let month_name = |with_day: bool| {
        let name = match mo.as_deref() {
            Some("long") => names.months[month as usize],
            Some("short") => names.short[month as usize],
            _ => return names.months[month as usize].chars().take(1).flat_map(char::to_uppercase).collect(),
        };
        // Abbreviations standing alone drop the period and March its rest.
        if locale == "de-DE" && !with_day && mo.as_deref() == Some("short") {
            return String::from(match month { 2 => "Mär", 5 => "Jun", 6 => "Jul", 8 => "Sep", _ => name.trim_end_matches('.') });
        }
        String::from(name)
    };
    let has_date = d.is_some() || mo.is_some() || y.is_some();
    if let Some(format) = w.as_deref() {
        let mut name = String::from(match format {
            "long" => names.days[weekday],
            "short" => names.short_days[weekday],
            _ => &names.days[weekday][..names.days[weekday].chars().next().map_or(1, char::len_utf8)],
        });
        if locale == "de-DE" && format == "short" && has_date {
            name.push('.');
        }
        out.push(("weekday", name));
        if has_date {
            let plain = textual && locale == "en-GB" && date_style.is_none() || locale == "fr-FR";
            out.push(("literal", String::from(if plain { " " } else { ", " })));
        }
    }
    if textual {
        let named = month_name(d.is_some() || y.is_some());
        let day_part = d.as_ref().map(|_| ("day", number(&d, day as i64)));
        let year_part = y.as_ref().map(|_| ("year", number(&y, shown_year)));
        let spanish = locale == "es-ES" && mo.as_deref() == Some("long");
        if locale == "en-US" {
            out.push(("month", named));
            if let Some(part) = day_part {
                out.push(("literal", " ".into()));
                out.push(part);
            }
            if let Some(part) = year_part {
                out.push(("literal", if d.is_some() { ", " } else { " " }.into()));
                out.push(part);
            }
        } else {
            if let Some(part) = day_part {
                out.push(part);
                out.push(("literal", if locale == "de-DE" { ". " } else if spanish { " de " } else { " " }.into()));
            }
            out.push(("month", named));
            if let Some(part) = year_part {
                out.push(("literal", if spanish { " de " } else { " " }.into()));
                out.push(part);
            }
        }
    } else {
        let padded = matches!(locale.as_str(), "fr-FR" | "en-GB") && mo.is_some() && (d.is_some() || y.is_some());
        let show = |format: &Option<String>, value: u32| {
            if padded { alloc::format!("{value:02}") } else { number(format, value as i64) }
        };
        let mut fields = [
            d.as_ref().map(|_| ("day", show(&d, day))),
            mo.as_ref().map(|_| ("month", show(&mo, month + 1))),
            y.as_ref().map(|_| ("year", number(&y, shown_year))),
        ];
        if locale == "en-US" {
            fields.swap(0, 1);
        }
        let separator = if locale == "de-DE" && d.is_some() { "." } else { "/" };
        let mut any = false;
        for field in fields.into_iter().flatten() {
            if any {
                out.push(("literal", separator.into()));
            }
            any = true;
            out.push(field);
        }
        if locale == "de-DE" && d.is_some() && mo.is_some() && y.is_none() {
            out.push(("literal", ".".into()));
        }
    }
    if get("era").is_some() {
        let after = year > 0;
        out.push(("literal", " ".into()));
        out.push(("era", match (locale.as_str(), after) {
            ("de-DE", true) => "n. Chr.", ("de-DE", false) => "v. Chr.",
            ("fr-FR", true) => "ap. J.-C.", ("fr-FR", false) => "av. J.-C.",
            ("es-ES", true) => "d. C.", ("es-ES", false) => "a. C.",
            (_, true) => "AD", _ => "BC",
        }.into()));
    }

    let digits = settings.get_property("fractionalSecondDigits");
    if h.is_some() || mi.is_some() || s.is_some() || !digits.is_undefined() {
        if !out.is_empty() {
            let long = mo.as_deref() == Some("long");
            out.push(("literal", match locale.as_str() {
                "de-DE" if long => " um ",
                "en-US" | "en-GB" if long => " at ",
                "fr-FR" if long => " à ",
                "fr-FR" => " ",
                _ => ", ",
            }.into()));
        }
        let twelve = settings.get_property("hour12").to_boolean();
        let mut any = false;
        if h.is_some() {
            let value = if twelve { (hour + 11) % 12 + 1 } else { hour };
            let bare = locale == "es-ES" || locale == "de-DE" && get("minute").as_deref() == Some("2-digit");
            let two = h.as_deref() == Some("2-digit") || !twelve && !bare;
            out.push(("hour", if two { alloc::format!("{value:02}") } else { alloc::format!("{value}") }));
            any = true;
        }
        for (name, format, value) in [("minute", &mi, minute), ("second", &s, second)] {
            if format.is_none() {
                continue;
            }
            let combined = any || name == "minute" && s.is_some();
            if any {
                out.push(("literal", ":".into()));
            }
            any = true;
            out.push((name, if combined { alloc::format!("{value:02}") } else { alloc::format!("{value}") }));
        }
        if !digits.is_undefined() {
            if any {
                out.push(("literal", if locale.starts_with("en") { "." } else { "," }.into()));
            }
            let text = alloc::format!("{millis:03}");
            out.push(("fractionalSecond", text[..(digits.to_number() as usize).clamp(1, 3)].into()));
        }
        if h.is_some() && twelve {
            out.push(("literal", " ".into()));
            out.push(("dayPeriod", match (locale.as_str(), hour >= 12) {
                ("es-ES", true) => "p.\u{a0}m.", ("es-ES", false) => "a.\u{a0}m.",
                ("en-GB", true) => "pm", ("en-GB", false) => "am",
                (_, true) => "PM", _ => "AM",
            }.into()));
        } else if h.is_some() && mi.is_none() {
            match locale.as_str() {
                "de-DE" => out.push(("literal", " Uhr".into())),
                "fr-FR" => out.push(("literal", " h".into())),
                _ => {}
            }
        }
    }
    if let Some(style) = z {
        if !out.is_empty() {
            out.push(("literal", if h.is_none() && has_date { ", " } else { " " }.into()));
        }
        out.push(("timeZoneName", zone.label(&locale, &style, offset, summer)));
    }
    Some(out)
}

#[derive(Clone, Copy)]
enum Summer {
    None,
    Europe,
    America,
    Australia,
    /// The zone of the system, if the table does not have it.
    System(Rules),
}

/// The English name of the local zone at a time, as dates show it.
pub(in crate::vm) fn zone_name(vm: &mut Vm, ms: f64) -> String {
    let name = vm.local_zone().name.clone();
    let Some(zone) = Zone::find(vm, &name) else { return name };
    let (offset, summer) = zone.offset(ms);
    zone.label("en-US", "long", offset, summer)
}

struct Zone {
    name: String,
    standard: i32,
    summer: Summer,
}

/// Standard offset in minutes and summer time rule.
const ZONES: &[(i32, Summer, &str)] = &[
    (0, Summer::Europe, "Europe/London Europe/Dublin Europe/Lisbon Atlantic/Canary"),
    (60, Summer::Europe, "Europe/Berlin Europe/Vienna Europe/Zurich Europe/Paris Europe/Madrid Europe/Rome Europe/Amsterdam Europe/Brussels Europe/Luxembourg Europe/Copenhagen Europe/Stockholm Europe/Oslo Europe/Prague Europe/Warsaw Europe/Budapest Europe/Belgrade Europe/Zagreb Europe/Ljubljana Europe/Bratislava Europe/Monaco Europe/Malta Europe/Andorra Europe/Vaduz Europe/San_Marino Europe/Vatican Europe/Sarajevo Europe/Skopje Europe/Tirane Europe/Podgorica Europe/Busingen Arctic/Longyearbyen CET"),
    (120, Summer::Europe, "Europe/Athens Europe/Helsinki Europe/Kiev Europe/Kyiv Europe/Bucharest Europe/Sofia Europe/Riga Europe/Tallinn Europe/Vilnius Europe/Chisinau Asia/Nicosia EET"),
    (180, Summer::None, "Europe/Istanbul Europe/Moscow Europe/Minsk Asia/Riyadh Asia/Baghdad Asia/Qatar Asia/Kuwait Africa/Nairobi"),
    (0, Summer::None, "Africa/Abidjan Africa/Accra Africa/Dakar Atlantic/Reykjavik"),
    (60, Summer::None, "Africa/Lagos Africa/Algiers Africa/Tunis"),
    (120, Summer::None, "Africa/Johannesburg Africa/Maputo Africa/Tripoli Europe/Kaliningrad"),
    (240, Summer::None, "Asia/Dubai Asia/Tbilisi Asia/Yerevan Asia/Baku"),
    (210, Summer::None, "Asia/Tehran"),
    (270, Summer::None, "Asia/Kabul"),
    (300, Summer::None, "Asia/Karachi Asia/Tashkent Asia/Yekaterinburg Asia/Almaty"),
    (330, Summer::None, "Asia/Kolkata Asia/Calcutta Asia/Colombo"),
    (345, Summer::None, "Asia/Kathmandu Asia/Katmandu"),
    (360, Summer::None, "Asia/Dhaka"),
    (420, Summer::None, "Asia/Bangkok Asia/Jakarta Asia/Ho_Chi_Minh Asia/Saigon Asia/Novosibirsk"),
    (480, Summer::None, "Asia/Shanghai Asia/Hong_Kong Asia/Singapore Asia/Taipei Asia/Manila Asia/Kuala_Lumpur Australia/Perth"),
    (540, Summer::None, "Asia/Tokyo Asia/Seoul"),
    (570, Summer::None, "Australia/Darwin"),
    (600, Summer::None, "Australia/Brisbane Asia/Vladivostok"),
    (570, Summer::Australia, "Australia/Adelaide"),
    (600, Summer::Australia, "Australia/Sydney Australia/Melbourne Australia/Hobart Australia/Canberra"),
    (-600, Summer::None, "Pacific/Honolulu US/Hawaii"),
    (-540, Summer::America, "America/Anchorage"),
    (-480, Summer::America, "America/Los_Angeles America/Vancouver America/Tijuana US/Pacific"),
    (-420, Summer::America, "America/Denver America/Edmonton America/Boise US/Mountain"),
    (-420, Summer::None, "America/Phoenix"),
    (-360, Summer::America, "America/Chicago America/Winnipeg US/Central"),
    (-360, Summer::None, "America/Mexico_City America/Costa_Rica America/Guatemala"),
    (-300, Summer::America, "America/New_York America/Toronto America/Detroit US/Eastern"),
    (-300, Summer::None, "America/Bogota America/Lima America/Panama America/Jamaica"),
    (-240, Summer::America, "America/Halifax"),
    (-240, Summer::None, "America/Caracas America/La_Paz America/Puerto_Rico"),
    (-180, Summer::None, "America/Sao_Paulo America/Argentina/Buenos_Aires America/Buenos_Aires America/Montevideo"),
];

/// Time of a weekday rule in UTC minutes: the `nth` Sunday of the month, or
/// the last one for zero.
fn sunday(year: i64, month: u32, nth: i64, minutes: i64) -> f64 {
    let first = native_date::compute_epoch_ms(year as f64, month as f64, 1.0, 0.0, 0.0, 0.0, 0.0);
    let weekday = ((first as i64).div_euclid(86_400_000) + 4).rem_euclid(7);
    let mut day = (7 - weekday) % 7;
    if nth > 0 {
        day += (nth - 1) * 7;
    } else {
        // March and October have 31 days.
        while day + 7 < 31 {
            day += 7;
        }
    }
    first + (day * 1440 + minutes) as f64 * 60_000.0
}

impl Zone {
    fn find(vm: &mut Vm, name: &str) -> Option<Self> {
        if ["UTC", "GMT", "Etc/UTC", "Etc/GMT", "Etc/UCT", "Z"].iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Some(Self { name: "UTC".into(), standard: 0, summer: Summer::None });
        }
        if let Some(rest) = name.strip_prefix(['+', '-']) {
            let digits: String = rest.chars().filter(|c| *c != ':').collect();
            if !matches!(digits.len(), 2 | 4) || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let minutes = digits[..2].parse::<i32>().ok()? * 60 + digits[2..].parse::<i32>().unwrap_or(0);
            let standard = if name.starts_with('-') { -minutes } else { minutes };
            return Some(Self { name: gmt_offset(standard, true)[3..].into(), standard, summer: Summer::None });
        }
        ZONES.iter().find_map(|(standard, summer, names)| {
            let name = names.split(' ').find(|n| n.eq_ignore_ascii_case(name))?;
            Some(Self { name: name.into(), standard: *standard, summer: *summer })
        }).or_else(|| {
            let local = vm.local_zone();
            let known = local.name.eq_ignore_ascii_case(name);
            known.then(|| Self {
                name: local.name.clone(),
                standard: (local.rules.standard() / 60_000.0) as i32,
                summer: Summer::System(local.rules),
            })
        })
    }

    fn offset(&self, ms: f64) -> (i32, bool) {
        if let Summer::System(rules) = self.summer {
            let offset = rules.offset(ms);
            return ((offset / 60_000.0) as i32, offset != rules.standard());
        }
        let year = native_date::decompose(ms).0;
        let standard = self.standard as i64;
        let summer = year >= 1981 && match self.summer {
            Summer::None | Summer::System(_) => false,
            Summer::Europe => ms >= sunday(year, 2, 0, 60) && ms < sunday(year, 9, 0, 60),
            Summer::America => ms >= sunday(year, 2, 2, 120 - standard) && ms < sunday(year, 10, 1, 60 - standard),
            Summer::Australia => ms < sunday(year, 3, 1, 120 - standard) || ms >= sunday(year, 9, 1, 120 - standard),
        };
        (self.standard + summer as i32 * 60, summer)
    }

    fn label(&self, locale: &str, style: &str, offset: i32, summer: bool) -> String {
        if style.ends_with("Offset") {
            return gmt_offset(offset, style == "longOffset");
        }
        let long = style.starts_with("long");
        if self.name == "UTC" {
            return String::from(match (long, locale) {
                (false, _) => "UTC",
                (_, "de-DE") => "Koordinierte Weltzeit",
                (_, "fr-FR") => "temps universel coordonné",
                (_, "es-ES") => "tiempo universal coordinado",
                _ => "Coordinated Universal Time",
            });
        }
        let central = self.standard == 60 && matches!(self.summer, Summer::Europe);
        if central && locale == "de-DE" {
            return String::from(match (long, summer) {
                (true, true) => "Mitteleuropäische Sommerzeit",
                (true, false) => "Mitteleuropäische Normalzeit",
                (false, true) => "MESZ",
                (false, false) => "MEZ",
            });
        }
        if central && locale.starts_with("en") && (long || locale == "en-GB") {
            return String::from(match (long, summer) {
                (true, true) => "Central European Summer Time",
                (true, false) => "Central European Standard Time",
                (false, true) => "CEST",
                (false, false) => "CET",
            });
        }
        if matches!(self.summer, Summer::America) && locale == "en-US" {
            let (letter, name) = match self.standard {
                -300 => ('E', "Eastern"), -360 => ('C', "Central"), -420 => ('M', "Mountain"), -480 => ('P', "Pacific"),
                _ => return gmt_offset(offset, false),
            };
            return if long {
                alloc::format!("{name} {} Time", if summer { "Daylight" } else { "Standard" })
            } else {
                alloc::format!("{letter}{}T", if summer { 'D' } else { 'S' })
            };
        }
        gmt_offset(offset, long)
    }
}

fn gmt_offset(minutes: i32, long: bool) -> String {
    if minutes == 0 && !long {
        return "GMT".into();
    }
    let sign = if minutes < 0 { '-' } else { '+' };
    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
    match (long, rest) {
        (true, _) => alloc::format!("GMT{sign}{hours:02}:{rest:02}"),
        (false, 0) => alloc::format!("GMT{sign}{hours}"),
        _ => alloc::format!("GMT{sign}{hours}:{rest:02}"),
    }
}
