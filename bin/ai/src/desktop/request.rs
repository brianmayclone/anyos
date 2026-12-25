//! Validate structured MCP arguments before opening any app pipe.
use alloc::{format, string::String};
use anyos_std::json::{Number, Value};
type Result<T> = core::result::Result<T, &'static str>;

pub(super) fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    let map = v.as_object().ok_or("Expected arguments")?;
    if map.keys().any(|k| !allowed.contains(&k)) {
        return Err("Unknown desktop argument");
    }
    Ok(())
}

pub(super) fn id(v: &Value, key: &str, optional: bool) -> Result<u32> {
    match v.as_object().and_then(|o| o.get(key)) {
        Some(Value::Number(Number::Int(n))) if (1..=u32::MAX as i64).contains(n) => Ok(*n as u32),
        None if optional => Ok(0),
        _ => Err("Invalid or missing integer identifier"),
    }
}

fn field(text: &Value, limit: usize) -> Result<&str> {
    text.as_str()
        .filter(|s| s.len() <= limit && !s.chars().any(char::is_control))
        .ok_or("Expected a bounded single-line string")
}

pub(super) fn invoke_body(v: &Value) -> Result<String> {
    keys(
        v,
        &["pid", "window", "role", "name", "id", "action", "value"],
    )?;
    let window = id(v, "window", false)?;
    let control = id(v, "id", true)?;
    let role = field(&v["role"], 256)?;
    let name = field(&v["name"], 256)?;
    let action = field(&v["action"], 32)?;
    let value = match action {
        "click" | "submit" if v.as_object().unwrap().get("value").is_none() => "",
        "set_text" => field(&v["value"], 1024)?,
        "set_checked" => match v["value"].as_bool() {
            Some(true) => "true",
            Some(false) => "false",
            None => return Err("Expected boolean value for set_checked"),
        },
        _ => return Err("Unsupported action or unexpected value"),
    };
    Ok(format!(
        "invoke\t{window}\t{control}\t{role}\t{name}\t{action}\t{value}"
    ))
}

// Recheck the live UID on every operation. A missing process table is
// an error and never permission to probe arbitrary pipe names.
pub(super) fn eligible(record: &[u8], uid: u16) -> bool {
    if record.len() != 80 || record[5] > 2 || u16::from_le_bytes([record[56], record[57]]) != uid {
        return false;
    }
    let bytes = record[8..32].split(|b| *b == 0).next().unwrap_or(&[]);
    let Ok(name) = core::str::from_utf8(bytes) else {
        return false;
    };
    let name = name.rsplit('/').next().unwrap_or("");
    !name.is_empty()
        && !["login", "permdialog", "certdialog", "lockscreen"]
            .iter()
            .any(|blocked| name.trim_end_matches(".app").eq_ignore_ascii_case(blocked))
}
