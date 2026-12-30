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
    super::super::schedule::diagnostic::guards(db, pool, |order, slot, key| {
        // Never print package strings.
        let state = match changes.get(key) {
            None => "missing",
            Some("") => "empty",
            Some(_) => "set",
        };
        let line = alloc::format!("[wxe-msi] snapshot replies={replies} position={order} slot={slot} override={state}\n");
        anyos_std::fs::write(2, line.as_bytes());
    });
}
