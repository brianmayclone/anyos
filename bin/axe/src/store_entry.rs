//! Only accept the metadata written by AXE. A previous capabilities line
//! may be renewed before the first launch with the new system.
pub(super) const PREVIOUS: &str = "capabilities=filesystem,display,dll,event,thread,pipe,shm,process";

pub(super) fn claims(text: &str, id: &str) -> bool {
    text.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else { return false };
        match key.trim() {
            "id" => value.trim().strip_prefix("org.anyos.axe.") == Some(id),
            "axe_package" => value.trim() == id,
            _ => false,
        }
    })
}

/// A title collision is harmless only if the other app identifies itself
/// unambiguously. Never interpret unreadable metadata as a free name.
pub(super) fn other_app(text: &str, id: &str) -> bool {
    let (mut owner, mut package, mut exec) = (None, None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let field = match key.trim() {
            "id" => &mut owner,
            "axe_package" => &mut package,
            "exec" => &mut exec,
            _ => continue,
        };
        let value = value.trim();
        if value.is_empty() || field.replace(value).is_some() {
            return false;
        }
    }
    let (Some(owner), Some(_)) = (owner, exec) else { return false };
    match owner.strip_prefix("org.anyos.axe.") {
        Some(other) => other != id && package == Some(other),
        None => package.is_none(),
    }
}

/// Return the capabilities line only if the rest matches the installed app.
pub(super) fn rights<'a>(text: &'a str, expected: &str) -> Option<&'a str> {
    let mut lines = text.lines();
    let mut rights = None;
    for field in expected.lines() {
        let line = lines.next()?;
        if field.starts_with("capabilities=") {
            if line != field && line != PREVIOUS {
                return None;
            }
            rights = Some(line);
        } else if line != field {
            return None;
        }
    }
    if let Some(line) = lines.next() {
        line.strip_prefix("opens=")?;
        if lines.next().is_some() {
            return None;
        }
    }
    rights
}
