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

pub(super) fn guards(
    db: &super::super::Streams,
    pool: &[&str],
    changes: &Options,
    replies: &[&str],
    options: &mut Options,
) -> Result<(), u32> {
    let mut status = Ok(());
    super::super::schedule::guards::inspect(db, pool, replies, |order, slot, key, pair| {
        // A transport failure leaves the reply stream unusable.
        if status.is_err() || (!pair && !cfg!(feature = "msi-snapshot-trace")) {
            return;
        }
        // Never print package strings.
        let state = match changes.get(key) {
            // The session already exists. Observe defaults as well as overrides,
            // without treating the answer as an assignment or replay input.
            None => match super::live_condition(key, &[]) {
                Ok(false) => {
                    if pair {
                        options.inactive_pairs.push(key.into());
                    }
                    "missing live=false"
                },
                Ok(true) => "missing live=true",
                Err(super::BAD_PACKAGE) => "missing live=unknown",
                Err(error) => {
                    status = Err(error);
                    return;
                }
            },
            Some("") => "empty",
            Some(_) => "set",
        };
        if !cfg!(feature = "msi-snapshot-trace") { return; }
        let replies = replies.len();
        let line = alloc::format!("[wxe-msi] snapshot replies={replies} position={order} slot={slot} override={state}\n");
        anyos_std::fs::write(2, line.as_bytes());
    });
    status
}

/// Inspect a single-feature host fixture without running the file transaction.
/// Replay drops the private callback values and keeps the default selection.
#[cfg(test)]
pub(crate) fn compare_order(input: &[u8], reply: &str, expected_live: &[&str], expected_replay: &[&str]) {
    use super::super::{compound, sequence, strings};
    let db = compound::decode(input).unwrap();
    let pool = strings(&db).unwrap();
    let mut options = decode_changes(reply).unwrap();
    options.registry = true;
    options.immediate = true;
    options.deferred = true;
    let live = sequence::cost(&db, &options, true).unwrap();
    assert_eq!(live.features.len(), 1);
    assert!(live.advertised.is_empty() && live.overrides.is_empty());
    options.values.clear();
    options.replay = true;
    let replay = sequence::cost(&db, &options, true).unwrap();
    assert_eq!(live.features, replay.features);
    assert_eq!(live.components, replay.components);
    assert_eq!(live.aliases, replay.aliases);
    assert_eq!(live.overrides, replay.overrides);
    assert_eq!(live.advertised, replay.advertised);
    assert!(live.inactive_deferred.iter().copied().eq(expected_live.iter().copied()));
    assert!(replay.inactive_deferred.iter().copied().eq(expected_replay.iter().copied()));
    let ordered = |preview: &sequence::Preview<'_>| {
        sequence::transaction_steps(&db, &pool, &preview.assignments, &preview.inactive_deferred).is_some()
    };
    assert!(ordered(&live));
    // Independent check. The installer itself compares the inactive sets.
    assert_eq!(ordered(&replay), expected_live == expected_replay);
}
