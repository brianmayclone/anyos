//! iCalendar (RFC 5545) parsing and serialisation for VEVENT resources.
use crate::date::*;
use crate::model::*;
use anyos_std::timezone::Zone;
use alloc::{format, string::String, vec::Vec};

/// Unfold content lines (CRLF followed by space/tab continues the previous line).
pub fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&line[1..]);
        } else {
            lines.push(line.into());
        }
    }
    lines
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Split `NAME;PARAM=x:value` into (name uppercase, params, value).
fn split_line(line: &str) -> Option<(String, &str, &str)> {
    // The first ':' outside of a quoted parameter value separates name from value.
    let mut in_q = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ':' if !in_q => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let head = &line[..colon];
    let value = &line[colon + 1..];
    let (name, params) = match head.find(';') {
        Some(i) => (&head[..i], &head[i + 1..]),
        None => (head, ""),
    };
    Some((name.to_ascii_uppercase(), params, value))
}

fn param<'a>(params: &'a str, key: &str) -> Option<&'a str> {
    for p in params.split(';') {
        if let Some((k, v)) = p.split_once('=') {
            if k.eq_ignore_ascii_case(key) {
                return Some(v.trim_matches('"'));
            }
        }
    }
    None
}

const BYDAY: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

fn parse_rrule(value: &str, tz: Tz) -> Rule {
    let mut r = Rule::none();
    let mut approximated = false;
    for part in value.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => {
                r.freq = match v.to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    _ => {
                        approximated = true;
                        Freq::None
                    }
                }
            }
            "INTERVAL" => r.interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => r.count = v.parse().unwrap_or(0),
            "UNTIL" => {
                if let Some((m, date_only, utc)) = parse_ics(v) {
                    let local = if utc { tz.to_local(m) } else { m };
                    r.until = if date_only { day_of(m) } else { day_of(local) };
                }
            }
            "BYDAY" => {
                for d in v.split(',') {
                    let name = d.trim_start_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
                    if name.len() != d.len() {
                        approximated = true; // "1MO", "-1FR": position prefix not modelled
                    }
                    if let Some(i) = BYDAY.iter().position(|b| b.eq_ignore_ascii_case(name)) {
                        r.byday |= 1 << i;
                    }
                }
            }
            "WKST" => {}
            _ => approximated = true,
        }
    }
    if r.freq != Freq::Weekly && r.byday != 0 {
        approximated = true;
    }
    if approximated {
        r.raw = value.into();
    }
    r
}

fn write_rrule(r: &Rule, tz: Tz, all_day: bool) -> Option<String> {
    if r.freq == Freq::None {
        return None;
    }
    if !r.raw.is_empty() {
        return Some(r.raw.clone());
    }
    let f = match r.freq {
        Freq::Daily => "DAILY",
        Freq::Weekly => "WEEKLY",
        Freq::Monthly => "MONTHLY",
        Freq::Yearly => "YEARLY",
        Freq::None => return None,
    };
    let mut s = format!("FREQ={}", f);
    if r.interval > 1 {
        s.push_str(&format!(";INTERVAL={}", r.interval));
    }
    if r.freq == Freq::Weekly && r.byday != 0 {
        let days: Vec<&str> = (0..7).filter(|i| r.byday & (1 << i) != 0).map(|i| BYDAY[i]).collect();
        s.push_str(&format!(";BYDAY={}", days.join(",")));
    }
    if r.count > 0 {
        s.push_str(&format!(";COUNT={}", r.count));
    } else if r.until != i64::MAX {
        if all_day {
            s.push_str(&format!(";UNTIL={}", fmt_ics_date(r.until)));
        } else {
            // End of the last day, expressed in UTC as required for timed events.
            let utc = tz.to_utc((r.until + 1) * MIN_PER_DAY - 1);
            s.push_str(&format!(";UNTIL={}", fmt_ics_datetime(utc, true)));
        }
    }
    Some(s)
}

/// Convert a parsed date/time property into local minutes.
fn to_local(v: &str, params: &str, tz: Tz) -> Option<(i64, bool)> {
    let (m, date_only, utc) = parse_ics(v)?;
    if date_only {
        return Some((m, true));
    }
    if utc || param(params, "TZID").is_some_and(|t| t.eq_ignore_ascii_case("UTC")) {
        return Some((tz.to_local(m), false));
    }
    Some((m, false)) // floating or TZID: taken as the user's local time
}

/// Parse every VEVENT in `text`. Events get `cal`, `href` and `etag` assigned by the caller.
pub fn parse(text: &str, tz: Tz) -> Vec<Event> {
    let lines = unfold(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].eq_ignore_ascii_case("BEGIN:VEVENT") {
            i += 1;
            continue;
        }
        i += 1;
        let mut ev = Event::new(String::new(), 0, 0, 0, false);
        ev.dirty = false;
        let (mut start, mut end, mut all_day) = (None::<i64>, None::<i64>, false);
        let mut duration: Option<i64> = None;
        let mut depth = 0;
        let mut ok = false;
        while i < lines.len() {
            let line = &lines[i];
            i += 1;
            if depth == 0 && line.eq_ignore_ascii_case("END:VEVENT") {
                ok = true;
                break;
            }
            let upper = line.to_ascii_uppercase();
            if upper.starts_with("BEGIN:") {
                depth += 1;
                ev.extra.push(line.clone());
                continue;
            }
            if upper.starts_with("END:") {
                depth -= 1;
                ev.extra.push(line.clone());
                continue;
            }
            if depth > 0 {
                ev.extra.push(line.clone());
                continue;
            }
            let Some((name, params, value)) = split_line(line) else { continue };
            match name.as_str() {
                "UID" => ev.uid = value.trim().into(),
                "SUMMARY" => ev.title = unescape(value),
                "LOCATION" => ev.location = unescape(value),
                "DESCRIPTION" => ev.notes = unescape(value),
                "DTSTART" => {
                    if let Some(z) = param(params, "TZID") {
                        if !z.eq_ignore_ascii_case("UTC") {
                            ev.tzid = z.into();
                        }
                    }
                    if let Some((m, d)) = to_local(value, params, tz) {
                        start = Some(m);
                        all_day = d;
                    }
                }
                "DTEND" => {
                    if let Some((m, _)) = to_local(value, params, tz) {
                        end = Some(m);
                    }
                }
                "DURATION" => duration = parse_duration(value),
                "RRULE" => ev.rule = parse_rrule(value, tz),
                "EXDATE" => {
                    for v in value.split(',') {
                        if let Some((m, _)) = to_local(v, params, tz) {
                            ev.exdates.push(day_of(m));
                        }
                    }
                }
                "RECURRENCE-ID" => {
                    if let Some((m, _)) = to_local(value, params, tz) {
                        ev.rid = Some(day_of(m));
                    }
                }
                "TRIGGER" => {}
                "DTSTAMP" | "LAST-MODIFIED" | "CREATED" | "SEQUENCE" | "PRODID" => {}
                _ => ev.extra.push(line.clone()),
            }
        }
        let Some(s) = start else { continue };
        if !ok || ev.uid.is_empty() {
            continue;
        }
        let e = match (end, duration) {
            (Some(e), _) if e > s => e,
            (_, Some(d)) if d > 0 => s + d,
            _ => s + if all_day { MIN_PER_DAY } else { 60 },
        };
        ev.start = s;
        ev.end = e;
        ev.all_day = all_day;
        out.push(ev);
    }
    out
}

fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim();
    let (neg, v) = match v.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let mut total = 0i64;
    let mut num = 0i64;
    let mut time = false;
    for c in v.chars() {
        match c {
            '0'..='9' => num = num * 10 + (c as i64 - '0' as i64),
            'T' => time = true,
            'W' => { total += num * 7 * MIN_PER_DAY; num = 0 }
            'D' => { total += num * MIN_PER_DAY; num = 0 }
            'H' if time => { total += num * 60; num = 0 }
            'M' if time => { total += num; num = 0 }
            'S' => num = 0,
            _ => return None,
        }
    }
    Some(if neg { -total } else { total })
}

fn fold(out: &mut String, line: &str) {
    let mut count = 0;
    for c in line.chars() {
        let w = c.len_utf8();
        if count + w > 74 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(c);
        count += w;
    }
    out.push_str("\r\n");
}

/// Serialise events sharing one UID (master + overrides) into a VCALENDAR resource.
pub fn write(events: &[&Event], tz: Tz, tzid: &str, stamp_utc: i64) -> String {
    let mut s = String::new();
    s.push_str("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//anyOS//Calendar 1.0//EN\r\nCALSCALE:GREGORIAN\r\n");
    for ev in events {
        s.push_str("BEGIN:VEVENT\r\n");
        fold(&mut s, &format!("UID:{}", ev.uid));
        s.push_str(&format!("DTSTAMP:{}\r\n", fmt_ics_datetime(stamp_utc, true)));
        let dt = |min: i64| -> String {
            if !ev.tzid.is_empty() {
                // Keep the server's own zone instead of rewriting everything as UTC.
                return format!(";TZID={}:{}", ev.tzid, fmt_ics_datetime(min, false));
            }
            if tz.0 == Zone::UTC {
                format!(":{}", fmt_ics_datetime(min, true))
            } else {
                format!(";TZID={}:{}", tzid, fmt_ics_datetime(min, false))
            }
        };
        if ev.all_day {
            s.push_str(&format!("DTSTART;VALUE=DATE:{}\r\n", fmt_ics_date(day_of(ev.start))));
            s.push_str(&format!("DTEND;VALUE=DATE:{}\r\n", fmt_ics_date(day_of(ev.end))));
        } else {
            s.push_str(&format!("DTSTART{}\r\n", dt(ev.start)));
            s.push_str(&format!("DTEND{}\r\n", dt(ev.end)));
        }
        if let Some(rid) = ev.rid {
            if ev.all_day {
                s.push_str(&format!("RECURRENCE-ID;VALUE=DATE:{}\r\n", fmt_ics_date(rid)));
            } else {
                // The original instance time is the master's, not the moved override's.
                let tod = events.iter().find(|m| m.rid.is_none()).map(|m| minute_of_day(m.start)).unwrap_or(minute_of_day(ev.start));
                let t = rid * MIN_PER_DAY + tod;
                s.push_str(&format!("RECURRENCE-ID{}\r\n", dt(t)));
            }
        }
        if !ev.title.is_empty() {
            fold(&mut s, &format!("SUMMARY:{}", escape(&ev.title)));
        }
        if !ev.location.is_empty() {
            fold(&mut s, &format!("LOCATION:{}", escape(&ev.location)));
        }
        if !ev.notes.is_empty() {
            fold(&mut s, &format!("DESCRIPTION:{}", escape(&ev.notes)));
        }
        if let Some(r) = write_rrule(&ev.rule, tz, ev.all_day) {
            fold(&mut s, &format!("RRULE:{}", r));
        }
        for d in &ev.exdates {
            if ev.all_day {
                s.push_str(&format!("EXDATE;VALUE=DATE:{}\r\n", fmt_ics_date(*d)));
            } else {
                let t = d * MIN_PER_DAY + minute_of_day(ev.start);
                s.push_str(&format!("EXDATE{}\r\n", dt(t)));
            }
        }
        for l in &ev.extra {
            fold(&mut s, l);
        }
        if ev.reminder >= 0 && !ev.extra.iter().any(|l| l.eq_ignore_ascii_case("BEGIN:VALARM")) {
            s.push_str(&format!(
                "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-PT{}M\r\nEND:VALARM\r\n",
                ev.reminder
            ));
        }
        s.push_str("END:VEVENT\r\n");
    }
    s.push_str("END:VCALENDAR\r\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    fn berlin() -> Tz {
        Tz(Zone::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap())
    }
    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Zurich\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:abc-1\r\nDTSTART;TZID=Europe/Zurich:20261218T093000\r\nDTEND;TZID=Europe/Zurich:20261218T103000\r\n\
SUMMARY:Team\\, Sync\r\nDESCRIPTION:Line1\\nLine2 that is long enough to need\r\n  folding somewhere\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO,FR;COUNT=5\r\nATTENDEE;CN=Max:mailto:max@example.org\r\n\
BEGIN:VALARM\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:abc-2\r\nDTSTART;VALUE=DATE:20261224\r\nDTEND;VALUE=DATE:20261227\r\nSUMMARY:Weihnachten\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn parses_sample() {
        let evs = parse(SAMPLE, berlin());
        assert_eq!(evs.len(), 2);
        let a = &evs[0];
        assert_eq!(a.title, "Team, Sync");
        assert_eq!(split(a.start), (2026, 12, 18, 9, 30));
        assert_eq!(a.end - a.start, 60);
        assert_eq!(a.rule.freq, Freq::Weekly);
        assert_eq!(a.rule.byday, 0b0010001);
        assert_eq!(a.rule.count, 5);
        assert!(a.notes.starts_with("Line1\nLine2"));
        assert!(a.extra.iter().any(|l| l.starts_with("ATTENDEE")));
        assert!(a.extra.iter().any(|l| l == "BEGIN:VALARM"));
        let b = &evs[1];
        assert!(b.all_day);
        assert_eq!(b.end - b.start, 3 * MIN_PER_DAY);
    }

    #[test]
    fn roundtrip_keeps_data() {
        let evs = parse(SAMPLE, berlin());
        let text = write(&[&evs[0]], berlin(), "Europe/Zurich", make(2026, 12, 1, 0, 0));
        assert!(text.contains("DTSTART;TZID=Europe/Zurich:20261218T093000"));
        assert!(text.contains("ATTENDEE;CN=Max:mailto:max@example.org"));
        assert!(text.contains("BEGIN:VALARM"));
        let again = parse(&text, berlin());
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].start, evs[0].start);
        assert_eq!(again[0].title, evs[0].title);
        assert_eq!(again[0].notes, evs[0].notes);
        assert_eq!(again[0].rule.byday, evs[0].rule.byday);
        for l in text.split("\r\n") {
            assert!(l.len() <= 75, "unfolded line too long: {}", l);
        }
    }

    #[test]
    fn utc_converted_to_local() {
        let t = "BEGIN:VEVENT\r\nUID:x\r\nDTSTART:20260701T120000Z\r\nDTEND:20260701T130000Z\r\nEND:VEVENT\r\n";
        let e = parse(t, berlin());
        assert_eq!(split(e[0].start), (2026, 7, 1, 14, 0));
        let w = write(&[&e[0]], Tz(Zone::UTC), "UTC", 0);
        assert!(w.contains("DTSTART:20260701T140000Z"));
    }

    #[test]
    fn approximated_rrule_is_preserved() {
        let t = "BEGIN:VEVENT\r\nUID:m\r\nDTSTART:20261201T090000\r\nRRULE:FREQ=MONTHLY;BYDAY=1MO\r\nEND:VEVENT\r\n";
        let e = parse(t, Tz(Zone::UTC));
        assert_eq!(e[0].rule.raw, "FREQ=MONTHLY;BYDAY=1MO");
        let w = write(&[&e[0]], Tz(Zone::UTC), "UTC", 0);
        assert!(w.contains("RRULE:FREQ=MONTHLY;BYDAY=1MO"));
    }

    #[test]
    fn duration_and_default_end() {
        let t = "BEGIN:VEVENT\r\nUID:d\r\nDTSTART:20261201T090000\r\nDURATION:PT90M\r\nEND:VEVENT\r\n";
        let e = parse(t, Tz(Zone::UTC));
        assert_eq!(e[0].duration(), 90);
    }

    #[test]
    fn override_recurrence_id_uses_series_time() {
        let t = "BEGIN:VEVENT\r\nUID:s\r\nDTSTART:20261214T090000Z\r\nDTEND:20261214T100000Z\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n";
        let m = parse(t, Tz(Zone::UTC)).remove(0);
        let mut o = make_override(&m, days_from_civil(2026, 12, 15));
        o.start += 300; // moved from 09:00 to 14:00
        o.end += 300;
        let w = write(&[&m, &o], Tz(Zone::UTC), "UTC", 0);
        assert!(w.contains("RECURRENCE-ID:20261215T090000Z"), "{}", w);
        assert!(w.contains("DTSTART:20261215T140000Z"));
        let back = parse(&w, Tz(Zone::UTC));
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].rid, Some(days_from_civil(2026, 12, 15)));
    }

    #[test]
    fn server_tzid_is_preserved() {
        let t = "BEGIN:VEVENT\r\nUID:z\r\nDTSTART;TZID=Europe/Zurich:20261216T100000\r\nDTEND;TZID=Europe/Zurich:20261216T113000\r\nEND:VEVENT\r\n";
        let e = parse(t, Tz(Zone::UTC));
        assert_eq!(e[0].tzid, "Europe/Zurich");
        let w = write(&[&e[0]], Tz(Zone::UTC), "UTC", 0);
        assert!(w.contains("DTSTART;TZID=Europe/Zurich:20261216T100000"), "{}", w);
    }
}
