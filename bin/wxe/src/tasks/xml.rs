//! Task Scheduler 1.x XML definitions. Keep names and paths in the Windows
//! namespace. Only the machine scheduler may dispatch a LocalSystem action.
use super::{schedule, Result, INVALID};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{
    fs,
    json::Value,
    xml::{Document, Element},
};

const UNSUPPORTED: &str = "Unsupported XML task option";
const NS: &str = "http://schemas.microsoft.com/windows/2004/02/mit/task";

fn one<'a>(parent: &'a Element, name: &str) -> Result<&'a Element> {
    let mut matching = parent.child_elements().filter(|e| e.name() == name);
    let node = matching.next().ok_or(INVALID)?;
    if matching.next().is_some() {
        return Err(INVALID);
    }
    Ok(node)
}

fn field<'a>(parent: &'a Element, name: &str) -> Result<&'a str> {
    one(parent, name)?
        .text()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(INVALID)
}

fn flag(node: &Element, name: &str, default: bool) -> Result<bool> {
    if node.child(name).is_none() {
        return Ok(default);
    }
    match field(node, name)? {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(INVALID),
    }
}

fn duration(s: &str) -> Result<u64> {
    let (n, factor) = if let Some(days) = s.strip_prefix('P').and_then(|s| s.strip_suffix('D')) {
        (days, 1440)
    } else {
        let time = s.strip_prefix("PT").ok_or(UNSUPPORTED)?;
        if let Some(hours) = time.strip_suffix('H') {
            (hours, 60)
        } else if let Some(minutes) = time.strip_suffix('M') {
            (minutes, 1)
        } else {
            return Err(UNSUPPORTED);
        }
    };
    n.parse::<u64>()
        .ok()
        .filter(|n| *n <= 10080)
        .map(|v| v * factor)
        .ok_or(INVALID)
}

fn boundary(s: &str) -> Result<u64> {
    let (date, time) = s.split_once('T').ok_or(INVALID)?;
    let mut d = date.split('-');
    let year = d
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or(INVALID)?
        .to_le_bytes();
    let month = d.next().and_then(|s| s.parse().ok()).ok_or(INVALID)?;
    let day = d.next().and_then(|s| s.parse().ok()).ok_or(INVALID)?;
    if d.next().is_some() {
        return Err(INVALID);
    }
    let start = schedule::minutes([year[0], year[1], month, day, 0, 0, 0, 0])?;
    let time = time.strip_suffix('Z').unwrap_or(time);
    let time = time
        .strip_suffix(":00")
        .filter(|_| time.matches(':').count() == 2)
        .unwrap_or(time);
    Ok(schedule::trigger("once", None, Some(time), start)?.0)
}

fn calendar(node: &Element) -> Result<Value> {
    let start = boundary(field(node, "StartBoundary")?)?;
    let mut mask = 127u32;
    let period = if node.name() == "TimeTrigger" {
        0
    } else if let Some(day) = node.child("ScheduleByDay") {
        let days = field(day, "DaysInterval")?
            .parse::<u32>()
            .map_err(|_| INVALID)?;
        if !(1..=365).contains(&days) {
            return Err(INVALID);
        }
        days * 1440
    } else {
        let week = one(node, "ScheduleByWeek")?;
        if field(week, "WeeksInterval")? != "1" {
            return Err(UNSUPPORTED);
        }
        mask = 0;
        for day in one(week, "DaysOfWeek")?.child_elements() {
            let index = [
                "Sunday",
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
            ]
            .iter()
            .position(|&n| n == day.name())
            .ok_or(INVALID)?;
            mask |= 1 << index;
        }
        if mask == 0 {
            return Err(INVALID);
        }
        1440
    };
    let delay = node
        .child("RandomDelay")
        .map(|_| duration(field(node, "RandomDelay")?))
        .transpose()?
        .unwrap_or(0);
    if delay >= 1440 {
        return Err(UNSUPPORTED);
    }
    let mut cal = Value::new_object();
    cal.set("start", (start as i64).into());
    cal.set("days", (mask as i64).into());
    cal.set("period", (period as i64).into());
    if delay != 0 {
        let mut bytes = [0; 4];
        anyos_std::sys::random(&mut bytes);
        cal.set(
            "delay",
            ((u32::from_le_bytes(bytes) as u64 % (delay + 1)) as i64).into(),
        );
    }
    if let Some(repeat) = node.child("Repetition") {
        let interval = duration(field(repeat, "Interval")?)?;
        let span = duration(field(repeat, "Duration")?)?;
        if interval == 0 || span == 0 || (period > 0 && span > period as u64) {
            return Err(UNSUPPORTED);
        }
        cal.set("interval", (interval as i64).into());
        cal.set("span", (span as i64).into());
    }
    Ok(cal)
}

pub fn due(cal: &Value, now: u64) -> bool {
    let Some(start) = cal["start"].as_u64() else {
        return false;
    };
    let Some(elapsed) = now
        .checked_sub(cal["delay"].as_u64().unwrap_or(0))
        .and_then(|t| t.checked_sub(start))
    else {
        return false;
    };
    let period = cal["period"].as_u64().unwrap_or(0);
    let phase = elapsed.checked_rem(period).unwrap_or(elapsed);
    // Day zero of the March-based Gregorian calendar is Wednesday.
    let weekday = ((start.saturating_add(elapsed - phase) / 1440) % 7 + 3) % 7;
    if cal["days"].as_u64().unwrap_or(0) & (1 << weekday) == 0 {
        return false;
    }
    phase == 0
        || (phase < cal["span"].as_u64().unwrap_or(0)
            && phase.checked_rem(cal["interval"].as_u64().unwrap_or(0)) == Some(0))
}

fn decode(bytes: &[u8]) -> Result<String> {
    if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[60, 0]) {
        let data = bytes.strip_prefix(&[255, 254]).unwrap_or(bytes);
        if data.len() % 2 != 0 {
            return Err(INVALID);
        }
        let units = data
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&units).map_err(|_| INVALID)
    } else {
        core::str::from_utf8(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
            .map(String::from)
            .map_err(|_| INVALID)
    }
}

pub fn load(path: &str, name: &str) -> Result<Value> {
    let relative = path
        .strip_prefix("C:\\")
        .or_else(|| path.strip_prefix("c:\\"))
        .ok_or(INVALID)?;
    schedule::name(relative)?;
    if !relative.to_ascii_lowercase().ends_with(".xml") {
        return Err(INVALID);
    }
    let drive = libwxecore::config::WxeConfig::defaults().drive_c;
    let mut path = drive;
    for part in relative.split('\\') {
        path.push('/');
        path.push_str(part);
        let mut info = [0; 7];
        if path.len() > 255 || fs::lstat(&path, &mut info) != 0 || info[2] & 1 != 0 {
            return Err("Missing or linked task XML");
        }
    }
    let mut stat = [0; 7];
    if fs::lstat(&path, &mut stat) != 0
        || stat[0] != 0
        || stat[2] & 1 != 0
        || !(1..=65536).contains(&stat[1])
    {
        return Err("Cannot read task XML");
    }
    let mut bytes = vec![0; stat[1] as usize];
    let fd = fs::open(&path, 0);
    if fd == u32::MAX {
        return Err("Cannot open task XML");
    }
    let mut at = 0;
    while at < bytes.len() {
        let n = fs::read(fd, &mut bytes[at..]) as usize;
        if n == 0 || n > bytes.len() - at {
            break;
        }
        at += n;
    }
    fs::close(fd);
    if at != bytes.len() {
        return Err(INVALID);
    }
    let xml = decode(&bytes)?;
    let xml = xml.trim_end_matches('\0');
    // Bound recursion in the shared tree parser before building a document.
    if xml.contains("<!DOCTYPE") || xml.contains('\0') || xml.matches('<').count() > 512 {
        return Err(INVALID);
    }
    let doc = Document::parse(xml).map_err(|_| INVALID)?;
    let root = &doc.root;
    if root.name() != "Task" || root.attr("xmlns") != Some(NS) {
        return Err(INVALID);
    }
    let principal = one(one(root, "Principals")?, "Principal")?;
    if principal.child("GroupId").is_some() {
        return Err(UNSUPPORTED);
    }
    if !matches!(
        field(principal, "UserId")?,
        "S-1-5-18" | "SYSTEM" | "NT AUTHORITY\\SYSTEM"
    ) {
        return Err("Only LocalSystem XML principals are supported");
    }
    let actions = one(root, "Actions")?;
    if actions
        .attr("Context")
        .is_some_and(|ctx| Some(ctx) != principal.attr("id"))
    {
        return Err(INVALID);
    }
    if actions.child_elements().count() != 1 {
        return Err(UNSUPPORTED);
    }
    let exec = one(actions, "Exec")?;
    if exec
        .child_elements()
        .any(|e| !matches!(e.name(), "Command" | "Arguments"))
    {
        return Err(UNSUPPORTED);
    }
    let exe = field(exec, "Command")?.trim_matches('"');
    let args = exec
        .child("Arguments")
        .and_then(Element::text)
        .unwrap_or("");
    let cmd = format!("\"{exe}\" {args}");
    super::check_machine_action(&cmd)?;
    let mut task = Value::new_object();
    task.set("name", name.into());
    task.set("command", cmd.into());
    let settings = root.child("Settings");
    task.set(
        "enabled",
        settings
            .map(|s| flag(s, "Enabled", true))
            .transpose()?
            .unwrap_or(true)
            .into(),
    );
    if let Some(s) = settings {
        if flag(s, "RunOnlyIfIdle", false)? || flag(s, "RunOnlyIfNetworkAvailable", false)? {
            return Err(UNSUPPORTED);
        }
        task.set("demand", flag(s, "AllowStartOnDemand", true)?.into());
    }
    let mut triggers = Value::new_array();
    for node in one(root, "Triggers")?.child_elements() {
        if !flag(node, "Enabled", true)? {
            continue;
        }
        if node.child("EndBoundary").is_some() {
            return Err(UNSUPPORTED);
        }
        match node.name() {
            "CalendarTrigger" | "TimeTrigger" => triggers.push(calendar(node)?),
            "LogonTrigger" if node.child("UserId").is_none() => {
                let wait = node
                    .child("Delay")
                    .map(|_| duration(field(node, "Delay")?))
                    .transpose()?
                    .unwrap_or(0);
                task.set("logon", (wait as i64).into());
            }
            "IdleTrigger" => task.set("idle", true.into()),
            _ => return Err(UNSUPPORTED),
        }
    }
    task.set("calendar", triggers);
    if task.to_json_string().len() > 1800 {
        return Err("Task definition too large");
    }
    Ok(task)
}
