//! Read a bounded view of the primary Exchange Online calendar. Graph expands
//! recurrences. The UI swaps its cache only after receiving every page.
use crate::date::*;
use crate::model::Event;
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

const GRAPH: &str = "https://graph.microsoft.com/v1.0/";
const BAD: &str = "Invalid Microsoft calendar response";

fn timestamp(v: &Value, tz: Tz, all_day: bool) -> Option<i64> {
    let s = v["dateTime"].as_str()?;
    if v["timeZone"].as_str()? != "UTC"
        || !s.is_ascii()
        || s.len() < 19
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || &s[10..11] != "T"
        || &s[13..14] != ":"
        || &s[16..17] != ":"
    {
        return None;
    }
    let suffix = s[19..].strip_suffix('Z').unwrap_or(&s[19..]);
    if !suffix.is_empty()
        && !suffix
            .strip_prefix('.')
            .is_some_and(|s| (1..=7).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let y: i32 = s[..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    let h: u32 = s[11..13].parse().ok()?;
    let min: u32 = s[14..16].parse().ok()?;
    let seconds: u32 = s[17..19].parse().ok()?;
    if y < 1
        || seconds > 59
        || !(1..=12).contains(&m)
        || !(1..=days_in_month(y, m)).contains(&d)
        || h > 23
        || min > 59
    {
        return None;
    }
    let time = tz.to_local(make(y, m, d, h, min));
    Some(if all_day {
        day_of(time) * MIN_PER_DAY
    } else {
        time
    })
}

fn page(body: &str, cal: u32, tz: Tz, events: &mut Vec<Event>) -> Result<Option<String>, String> {
    let json = Value::parse(body).map_err(|_| BAD)?;
    for item in json["value"].as_array().ok_or(BAD)? {
        if item["isCancelled"].as_bool() == Some(true) {
            continue;
        }
        let id = item["id"].as_str().filter(|s| !s.is_empty()).ok_or(BAD)?;
        let all_day = item["isAllDay"].as_bool().ok_or(BAD)?;
        let start = timestamp(&item["start"], tz, all_day).ok_or(BAD)?;
        let end = timestamp(&item["end"], tz, all_day).ok_or(BAD)?;
        let mut event = Event::new(
            format!("graph-{cal}-{id}"),
            cal,
            start,
            end.max(start + if all_day { MIN_PER_DAY } else { 1 }),
            all_day,
        );
        event.title = item["subject"].as_str().unwrap_or("").into();
        event.location = item["location"]["displayName"]
            .as_str()
            .unwrap_or("")
            .into();
        event.dirty = false;
        events.push(event);
        if events.len() > 20000 {
            return Err("Microsoft calendar is too large".into());
        }
    }
    let next = &json["@odata.nextLink"];
    if next.is_null() {
        return Ok(None);
    }
    let url = next.as_str().ok_or(BAD)?;
    if !url.starts_with(GRAPH) || url.bytes().any(|b| b <= 32 || b >= 127) {
        return Err(BAD.into());
    }
    Ok(Some(url.into()))
}

pub fn fetch(cal: u32, tz: Tz, today: i64, token: &str) -> Result<Vec<Event>, String> {
    if token.is_empty() || token.bytes().any(|b| b <= 32 || b >= 127) {
        return Err("Sign in again".into());
    }
    let date = |day| {
        let (y, m, d) = civil_from_days(day);
        format!("{y:04}-{m:02}-{d:02}T00:00:00Z")
    };
    let mut url = format!("{GRAPH}me/calendar/calendarView?startDateTime={}&endDateTime={}&$select=id,subject,start,end,location,isAllDay,isCancelled&$top=200",date(today-90),date(today+366));
    let headers = format!("Authorization: Bearer {token}\r\nAccept: application/json");
    let mut events = Vec::new();
    for _ in 0..100 {
        let body = libhttp_client::request_with_headers(&url, "GET", &[], "", &headers);
        let status = libhttp_client::last_status();
        if status != 200 {
            return Err(format!("Calendar sync failed (HTTP {status})"));
        }
        let bytes = body.ok_or(BAD)?;
        let text = core::str::from_utf8(&bytes).map_err(|_| BAD)?;
        match page(text, cal, tz, &mut events)? {
            Some(next) if next != url => url = next,
            Some(_) => return Err(BAD.into()),
            None => return Ok(events),
        }
    }
    Err("Too many Microsoft calendar pages".into())
}
