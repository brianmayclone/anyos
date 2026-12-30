//! Properties returned by an immediate MSI action or sent to AppSearch.
use super::super::options::Options;
use super::INVALID;

pub(super) fn decode_changes(line: &str) -> Result<Options, u32> {
    let mut options = Options::default();
    let mut pairs = line.split_terminator('\0');
    while let Some(key) = pairs.next() {
        let value = pairs.next().ok_or(INVALID)?;
        if key.is_empty()
            || key.encode_utf16().count() > 255
            || options.values.insert(key.into(), value.into()).is_some()
        {
            return Err(INVALID);
        }
    }
    Ok(options)
}

#[cfg(feature = "msi-snapshot-trace")]
pub(super) fn trace(db: &super::super::Streams, pool: &[&str], changes: &Options, replies: usize) {
    use super::super::{schedule, sequence};
    let Some(table) = db.get("!CustomAction") else { return };
    let Some(actions) = schedule::index(db, pool, table) else { return };
    let Some(steps) = sequence::ordered_steps(db, pool) else { return };
    // Report only a position and a fixed state. Never print package strings.
    let guards = steps.iter().filter(|step| {
        let key = step.condition;
        step.order > 0 && matches!(actions.get(step.name), Some((3137, 0, _)))
            && sequence::identifier(key) && key.as_bytes()[0].is_ascii_alphabetic()
            && key.bytes().any(|b| b.is_ascii_lowercase())
    });
    for step in guards.take(32) {
        let state = match changes.get(step.condition) {
            None => "missing",
            Some("") => "empty",
            Some(_) => "set",
        };
        let line = alloc::format!("[wxe-msi] snapshot replies={replies} position={} override={state}\n", step.order);
        anyos_std::fs::write(2, line.as_bytes());
    }
}
