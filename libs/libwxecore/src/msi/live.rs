//! Runs an installation that decides on the way, see `session`.
use super::{
    options::Options,
    session::{self, Kind, States},
    worker::{immediate_call, live_condition, take_changes, Terminal, BAD_PACKAGE, FAILED},
};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use anyos_std::fs;

/// Reads the decisions of an earlier installation from its receipt.
pub(super) fn recall(options: &mut Options, receipt: &str) -> Option<()> {
    for field in receipt.split(';').skip(2) {
        let (id, text) = field.split_once('=')?;
        if let Some(name) = id.strip_prefix(session::KEPT) {
            options.session = true;
            if !name.is_empty() {
                options.kept.insert(name.into(), unhex(text)?);
            }
        }
    }
    Some(())
}

pub(super) fn receipt(kept: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (name, value) in kept {
        out.push_str(&format!(";{}{name}=", session::KEPT));
        for byte in value.bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

fn unhex(text: &str) -> Option<String> {
    let byte = |pair: &[u8]| u8::from_str_radix(core::str::from_utf8(pair).ok()?, 16).ok();
    let bytes = text.as_bytes().chunks(2).map(|pair| (pair.len() == 2).then(|| byte(pair))?);
    String::from_utf8(bytes.collect::<Option<Vec<_>>>()?).ok()
}

fn name_from(read: impl Fn(&mut [u8]) -> u32) -> Option<String> {
    let mut name = [0; 256];
    let n = read(&mut name) as usize;
    let text = core::str::from_utf8(name.get(..n)?).ok()?.trim_end_matches('\0');
    (!text.is_empty()).then(|| text.into())
}

/// Supplies what only the installer knows, for texts that name it.
pub(super) fn supply(db: &super::Streams, pool: &[&str], options: &mut Options) -> Option<()> {
    let now = anyos_std::timezone::now();
    for name in session::wanted(db, pool)? {
        let value = match name {
            "Date" => format!("{}/{}/{}", now.month, now.day, now.year),
            "Time" => format!("{}:{:02}:{:02}", now.hour, now.minute, now.second),
            "ComputerName" | "COMPUTERNAME" => name_from(anyos_std::sys::get_hostname)?.to_ascii_uppercase(),
            "LogonUser" => name_from(|out| anyos_std::process::getusername(anyos_std::process::getuid(), out))?,
            "UserLanguageID" | "SystemLanguageID" => "1033".into(),
            _ => continue,
        };
        options.values.entry(name.into()).or_insert(value);
    }
    Some(())
}

/// Runs every step in front of the script. Afterwards `options` has the values
/// and the actions of the script.
pub(super) fn run(
    terminal: &mut Terminal,
    db: &super::Streams,
    pool: &[&str],
    options: &mut Options,
    mut initial: Vec<u8>,
) -> Result<(), u32> {
    use super::deferred::Scheduled;
    let steps = session::steps(db, pool).ok_or(BAD_PACKAGE)?;
    let after = super::schedule::after_commit(db).ok_or(BAD_PACKAGE)?;
    terminal.0 = super::schedule::terminal(db).ok_or(BAD_PACKAGE)?.map(|name| name.map(String::from));
    fs::write(2, format!("[wxe-msi] the package decides on the way, steps={}\n", steps.len()).as_bytes());
    let mut states: Option<States> = None;
    let mut defaults = BTreeMap::new();
    let mut values = Options::default();
    let mut known = 0;
    let mut moved: Vec<&str> = Vec::new();
    for step in steps {
        if step.costed && states.is_none() {
            // Components are chosen now. What an action changes later cannot
            // move them any more.
            take_changes(options, core::mem::take(&mut values), false)?;
            let preview = super::sequence::cost(db, options, true).ok_or(BAD_PACKAGE)?;
            states = Some(States::new(&preview));
            defaults = super::sequence::directories(db, pool, &preview).ok_or(BAD_PACKAGE)?;
        }
        if !step.condition.trim().is_empty() {
            let text = match &states {
                Some(states) => states.resolve(step.condition).ok_or(BAD_PACKAGE)?,
                None if session::names_state(step.condition) => return Err(BAD_PACKAGE),
                None => step.condition.into(),
            };
            let holds = live_condition(&text, &initial)?;
            initial.clear();
            if !holds {
                continue;
            }
        }
        match step.kind {
            Kind::Live | Kind::Folder(_) => {
                values = immediate_call(step.name, &initial)?;
                initial.clear();
                let marks: Vec<_> = values.values.iter().filter(|(key, _)| key.starts_with(Scheduled::MARK)).collect();
                for (_, text) in marks.iter().skip(known) {
                    options.scheduled.push(Scheduled::parse(step.name, text).ok_or(BAD_PACKAGE)?);
                }
                known = marks.len();
                if let Kind::Folder(row) = step.kind {
                    moved.push(session::folder(db, pool, row).ok_or(BAD_PACKAGE)?);
                }
            }
            Kind::Script(kind) => {
                if !super::deferred::supported(kind) {
                    return Err(refused(step.name));
                }
                let data = values.get(step.name).or(options.get(step.name)).unwrap_or("");
                options.running.push((step.name.into(), data.into()));
            }
            Kind::Refused => return Err(refused(step.name)),
        }
    }
    // A place that an action has given counts like a choice of the caller.
    // Directories below follow it.
    if !moved.is_empty() {
        for id in moved {
            if let Some(path) = values.values.remove(id).filter(|path| !path.is_empty()) {
                options.values.insert(id.into(), path);
            }
        }
        let preview = super::sequence::cost(db, options, true).ok_or(BAD_PACKAGE)?;
        defaults = super::sequence::directories(db, pool, &preview).ok_or(BAD_PACKAGE)?;
    }
    // The planner knows the directories that nothing has changed.
    // Without its property a directory still has the place from the costing.
    values.values.retain(|key, value| {
        defaults.get(key).is_none_or(|path| {
            !value.is_empty() && !path.trim_end_matches('\\').eq_ignore_ascii_case(value.trim_end_matches('\\'))
        })
    });
    if let Some(key) = values.values.keys().find(|key| defaults.contains_key(*key)) {
        fs::write(2, format!("[wxe-msi] an action moves {key} after the costing\n").as_bytes());
        return Err(FAILED);
    }
    take_changes(options, values, states.is_some())?;
    terminal.1 = after.into_iter().map(String::from).collect();
    terminal.2 = initial;
    fs::write(2, b"[wxe-msi] the decisions are made\n");
    Ok(())
}

fn refused(name: &str) -> u32 {
    fs::write(2, format!("[wxe-msi] this kind of action is not supported: {name}\n").as_bytes());
    FAILED
}

/// Searches a file for an AppSearch row, see `appsearch::TREE`. The answer is
/// its Windows path as a registry string.
pub(super) fn find_file(drive: &str, base: &str, wanted: &str) -> Option<Vec<u8>> {
    use super::versioning::{file_version, parse};
    let mut parts = wanted.split('|');
    let (depth, name) = (parts.next()?.parse::<usize>().ok()?, parts.next()?);
    let [oldest, newest] = [parts.next()?, parts.next()?].map(parse);
    let fits = |path: &str| {
        if oldest.is_none() && newest.is_none() {
            return true;
        }
        file_version(path).is_some_and(|v| {
            oldest.is_none_or(|min| v >= min) && newest.is_none_or(|max| v <= max)
        })
    };
    let mut folders = Vec::from([(String::from(base.trim_end_matches('\\')), 0)]);
    // One look at a crowded disk must not take minutes.
    let mut left = 20000usize;
    let mut next = 0;
    while let Some((folder, level)) = folders.get(next).cloned() {
        next += 1;
        let host = format!("{drive}/{}", folder.strip_prefix("C:\\")?.replace('\\', "/"));
        let Ok(entries) = fs::read_dir(&host) else { continue };
        for entry in entries {
            left = left.checked_sub(1)?;
            if entry.is_symlink || matches!(entry.name.as_str(), "." | "..") {
                continue;
            }
            let path = format!("{folder}\\{}", entry.name);
            if entry.file_type == 1 {
                if level < depth {
                    folders.push((path, level + 1));
                }
            } else if entry.name.eq_ignore_ascii_case(name) && fits(&format!("{host}/{}", entry.name)) {
                return Some(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect());
            }
        }
    }
    None
}
