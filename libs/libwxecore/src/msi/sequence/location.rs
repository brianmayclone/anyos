//! Resolve MSI directory references and check a late live install location.
use super::super::options::Options;
use super::{identifier, immediate_dll, word, BTreeMap, Preview, Step, Streams, String};

pub(super) fn directory_path(
    db: &Streams,
    pool: &[&str],
    costed: &Preview,
    id: &str,
) -> Option<String> {
    let dirs = db.get("!Directory")?;
    let n = dirs.len() / 6;
    let mut tree = BTreeMap::new();
    for i in 0..n {
        let field = |col: usize| pool.get(word(dirs, 2 * (col * n + i))?).copied();
        if tree.insert(field(0)?, (field(1)?, field(2)?)).is_some() {
            return None;
        }
    }
    let path = super::super::drive_dir(&tree, &costed.aliases, &costed.overrides, id)?;
    let mut full = alloc::format!("C:\\{}", path.replace('/', "\\"));
    if !full.ends_with('\\') {
        full.push('\\');
    }
    Some(full)
}

pub(super) fn verify(
    db: &Streams,
    pool: &[&str],
    result: &Preview,
    options: &Options,
    actions: &[Step],
    custom: &BTreeMap<&str, (usize, &str, &str)>,
    step: &Step,
) -> Option<String> {
    // Only the unconditional directory assignment immediately
    // after CostFinalize, before the next live DLL. The worker
    // runs neither action during receipt verification.
    let cost = actions.iter().position(|a| a.name == "CostFinalize")?;
    let live = options.late_location.as_ref()?;
    let key = "ARPINSTALLLOCATION";
    let value = custom.get(step.name)?.2;
    let next = actions.iter().find(|a| a.name == live.dll)?;
    if !options.immediate
        || !step.condition.trim().is_empty()
        || !actions[cost].condition.trim().is_empty()
        || actions.get(cost + 1)?.name != step.name
        || actions[cost].order >= step.order
        || step.order >= actions.get(cost + 2)?.order
        || step.order >= next.order
        || !matches!(custom.get(next.name), Some((kind, _, _)) if immediate_dll(*kind))
        || !options.script_actions.iter().any(|name| name == next.name)
        || custom
            .values()
            .filter(|(kind, name, _)| *kind == 51 && *name == key)
            .count()
            != 1
    {
        return None;
    }
    let id = value.strip_prefix('[')?.strip_suffix(']')?;
    let path = directory_path(db, pool, result, id)?;
    if !identifier(id) || (!options.replay && !live.existing && live.observed.as_deref()? != path) {
        return None;
    }
    if match options.get(key) {
        Some(actual) => actual != path,
        None => !options.replay && !live.existing,
    } {
        return None;
    }
    Some(path)
}
