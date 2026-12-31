//! Single request, caller-owned pipes. The caller supplies MSI bytes or a product
//! code, never a native path, executable, command line or installation directory.
mod type_info;
mod upgrade;
mod snapshot;
#[cfg(test)]
pub(crate) use snapshot::compare_order;
use snapshot::decode_changes;
use super::store;
use super::{scratch::{Scratch, View, PULL}, staged::cache_name, transaction::{check, read, Input, Mode, RECEIPT}};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs;

const MAX_PACKAGE: usize = super::compound::MAX_INPUT;
// Digest, feature lists and caller-selected directories.
const MAX_RECEIPT: usize = 32 + 512 * 129 + 16384 + 65536 + 2 + super::class_receipt::MARK.len() + super::ini::MAX_MARK;
const INVALID: u32 = 87;
pub(super) const FAILED: u32 = 1603;
const UNKNOWN: u32 = 1605;
pub(super) const BAD_PACKAGE: u32 = 1620;

// Packages can install assemblies below Framework[64] without providing
// a runtime. Only a matching NGen executable constitutes a generator.
// Stop on unreadable directories rather than assuming they are empty.
fn has_generator(drive: &str, jobs: [usize; 2]) -> Result<bool, u32> {
    let windows = format!("{drive}/Windows");
    let Some(runtime) = fs::read_dir(&windows)
        .map_err(|_| FAILED)?
        .find(|e| e.name.eq_ignore_ascii_case("Microsoft.NET"))
    else {
        return Ok(false);
    };
    let base = format!("{windows}/{}", runtime.name);
    for arch in fs::read_dir(&base).map_err(|_| FAILED)? {
        if !(jobs[0] != 0 && arch.name.eq_ignore_ascii_case("Framework")
            || jobs[1] != 0 && arch.name.eq_ignore_ascii_case("Framework64"))
        {
            continue;
        }
        let root = format!("{base}/{}", arch.name);
        for version in fs::read_dir(&root).map_err(|_| FAILED)? {
            if version.name.eq_ignore_ascii_case("ngen.exe") {
                return Ok(true);
            }
            if !version.is_dir() || matches!(version.name.as_str(), "." | "..") {
                continue;
            }
            let path = format!("{root}/{}", version.name);
            if fs::read_dir(&path)
                .map_err(|_| FAILED)?
                .any(|e| e.name.eq_ignore_ascii_case("ngen.exe"))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn receive(mut dst: &mut [u8]) -> Result<(), u32> {
    while !dst.is_empty() {
        let n = fs::read(0, dst) as usize;
        if n == 0 || n > dst.len() {
            return Err(INVALID);
        }
        dst = &mut dst[n..];
    }
    Ok(())
}

enum PackageSource {
    Memory(Vec<u8>),
    Large(Scratch),
    /// The cached file itself, locked while this value lives.
    Place(View),
}

impl PackageSource {
    fn with_input<T>(&self, f: impl FnOnce(Input<'_>) -> Result<T, u32>) -> Result<T, u32> {
        match self {
            Self::Memory(bytes) => f(Input::Memory(bytes)),
            Self::Large(source) => f(Input::Staged {
                at: 0,
                len: source.len().ok_or(FAILED)?,
                read_at: &|at, buf| source.read_at(at, buf),
            }),
            Self::Place(source) => f(Input::Staged {
                at: 0,
                len: source.len(),
                read_at: &|at, buf| source.read_at(at, buf),
            }),
        }
    }

    fn matches(&self, source: Input<'_>) -> bool {
        match self {
            Self::Memory(bytes) => matches!(source, Input::Memory(data) if data == bytes),
            Self::Large(file) => file.matches(source),
            Self::Place(file) => super::scratch::equal(source, file.len(), |at, buf| file.read_at(at, buf)),
        }
    }
}

/// The installed product `code`: its directory, package and receipt. A removal
/// deletes the package and needs a `snapshot` of it, all others read in place.
/// Only products of the same place count, see `store`.
fn cached(drive: &str, code: &str, snapshot: bool) -> Result<Option<(String, PackageSource, String)>, u32> {
    cached_in(store::current(), drive, code, snapshot)
}

fn cached_in(place: &str, drive: &str, code: &str, snapshot: bool) -> Result<Option<(String, PackageSource, String)>, u32> {
    let base = format!("{drive}/{place}");
    if check(&base, 1).is_none() {
        return Ok(None);
    }
    let cache = cache_name(code);
    let mut found = None;
    for entry in fs::read_dir(&base).map_err(|_| FAILED)? {
        if entry.file_type != 1 || entry.is_symlink || !super::safe(&entry.name) {
            continue;
        }
        let dir = format!("{base}/{}", entry.name);
        let path = format!("{dir}/{cache}");
        if check(&dir, 1).is_none() || check(&path, 0).is_none() {
            continue;
        }
        if found.is_some() {
            return Err(FAILED);
        }
        let data = if check(&path, 0).ok_or(FAILED)? > MAX_PACKAGE {
            if snapshot {
                PackageSource::Large(Scratch::reopen(drive, &path).ok_or(FAILED)?)
            } else {
                PackageSource::Place(View::open(&path).ok_or(FAILED)?)
            }
        } else {
            PackageSource::Memory(read(&path, MAX_PACKAGE).ok_or(FAILED)?)
        };
        let stored = read(&format!("{dir}/{RECEIPT}"), MAX_RECEIPT).ok_or(FAILED)?;
        let selection =
            core::str::from_utf8(stored.get(32..).ok_or(FAILED)?).map_err(|_| FAILED)?;
        if stored
            != data.with_input(|source| super::staged::receipt(source, selection).ok_or(FAILED))?
        {
            return Err(FAILED);
        }
        found = Some((entry.name, data, selection.into()));
    }
    Ok(found)
}

/// The choices of the installation that wrote this receipt
fn restore_options(options: &mut super::options::Options, selected: &str) -> Result<(), u32> {
    options.values.clear();
    let mut fields = selected.split(';');
    let local = fields.next().unwrap_or("");
    let advertised = fields.next().unwrap_or("");
    for field in fields {
        let (id, path) = field.split_once('=').ok_or(FAILED)?;
        if id == "ALLUSERS" {
            options.values.insert(id.into(), path.into());
            continue;
        }
        if id == "SourceDir" {
            options.source = Some(path.into());
            continue;
        }
        if id.starts_with(super::session::KEPT) {
            continue;
        }
        if id.starts_with(super::registry::Row::RECEIPT) || super::folders::is_receipt(field)
            || field == super::class_receipt::MARK || field.starts_with(super::ini::MARK) {
            continue;
        }
        options
            .values
            .insert(id.into(), format!("C:\\{}", path.replace('/', "\\")));
    }
    if !local.is_empty() {
        options.values.insert("ADDLOCAL".into(), local.into());
    }
    if !advertised.is_empty() {
        options.values.insert("ADVERTISE".into(), advertised.into());
    }
    options.rows = stored_rows(selected).ok_or(FAILED)?;
    super::live::recall(options, selected).ok_or(FAILED)?;
    Ok(())
}

// The rows that package actions added when the product was installed.
fn stored_rows(selection: &str) -> Option<Vec<super::registry::Row>> {
    use super::registry::Row;
    selection
        .split(';')
        .filter_map(|field| field.strip_prefix(Row::RECEIPT)?.split_once('='))
        .map(|(id, hex)| Row::from_receipt(id, hex))
        .collect()
}

// A request shares the existing pair of private pipes. Only the PE
// caller performs registry access, preserving WOW64 views and identity.
fn query_registry(root: u32, key: &str, name: &str) -> Result<Option<(u32, Vec<u8>)>, u32> {
    registry_message(root, key, name, None, false)
}

fn registry_message(
    root: u32,
    key: &str,
    name: &str,
    change: Option<(&super::registry::Value, bool)>,
    key_only: bool,
) -> Result<Option<(u32, Vec<u8>)>, u32> {
    let mut request = Vec::new();
    let op = match change {
        None if root >= super::appsearch::DIRECTORY => 0x52564734u32,
        None => 0x52564731u32,
        Some((_, false)) => 0x52564732u32,
        Some((_, true)) => 0x52564733u32,
    };
    for field in [
        op,
        // REG_QUERY with bit 5 checks the key itself, regardless of
        // whether its unnamed default value exists or contains bytes.
        (root & 0x1f) | if key_only { 0x20 } else { 0 },
        key.encode_utf16().count() as u32,
        name.encode_utf16().count() as u32,
    ] {
        request.extend_from_slice(&field.to_le_bytes());
    }
    for unit in key.encode_utf16().chain(name.encode_utf16()) {
        request.extend_from_slice(&unit.to_le_bytes());
    }
    if let Some((v, _)) = change {
        request.extend_from_slice(&v.kind.to_le_bytes());
        request.extend_from_slice(&(v.data.len() as u32).to_le_bytes());
        request.extend_from_slice(&v.data);
    }
    send(&request)?;
    let mut reply = [0; 12];
    receive(&mut reply)?;
    let status = u32::from_le_bytes(reply[..4].try_into().unwrap());
    let kind = u32::from_le_bytes(reply[4..8].try_into().unwrap());
    let size = u32::from_le_bytes(reply[8..].try_into().unwrap()) as usize;
    if size > 8192 || (status != 0 && size != 0) {
        return Err(FAILED);
    }
    match status {
        2 | 3 if change.is_none() => Ok(None),
        0 => {
            let mut value = vec![0; size];
            receive(&mut value)?;
            Ok(Some((kind, value)))
        }
        _ => Err(FAILED),
    }
}

fn send(mut data: &[u8]) -> Result<(), u32> {
    while !data.is_empty() {
        let n = fs::write(1, data) as usize;
        if n == 0 || n > data.len() {
            return Err(FAILED);
        }
        data = &data[n..];
    }
    Ok(())
}

// Messages carry only action names and a bounded property snapshot.
// The PE caller resolves DLLs from the original in-memory database.
// A fresh restricted session is created for each deferred request. No
// property changes are accepted back from the deferred DLL.
fn run_deferred(action: &super::deferred::Action) -> Result<u32, u32> {
    let mut request = Vec::new();
    for field in [
        0x52564736u32,
        action.kind as u32,
        action.name.len() as u32,
        action.data.encode_utf16().count() as u32,
    ] {
        request.extend_from_slice(&field.to_le_bytes());
    }
    for word in action.name.encode_utf16().chain(action.data.encode_utf16()) {
        request.extend_from_slice(&word.to_le_bytes());
    }
    send(&request)?;
    let mut reply = [0; 8];
    receive(&mut reply)?;
    let status = u32::from_le_bytes(reply[..4].try_into().unwrap());
    // Distinguish an actual DLL return code from a failed dispatch. The
    // Continue flag only applies once the requested export actually ran.
    if reply[4..] != 1u32.to_le_bytes() {
        return Err(FAILED);
    }
    Ok(status)
}

// Only a live execute session owns terminal actions. Keep just the validated
// names across the transaction, never borrowed package data or DLL paths.
#[derive(Default)]
pub(super) struct Terminal(pub [Option<String>; 4], pub Vec<String>, pub Vec<u8>);

impl Terminal {
    fn select(&self, status: u32) -> Option<&str> {
        self.0[match status {
            0 | 1641 | 3010 => 0,
            1602 => 1,
            1604 => 3,
            _ => 2,
        }]
        .as_deref()
    }
}

#[test]
fn selects_one_terminal_action_by_outcome() {
    let actions = Terminal(
        ["success", "cancel", "fatal", "suspend"].map(|s| Some(String::from(s))),
        Vec::new(),
        Vec::new(),
    );
    for (status, name) in [
        (0, "success"),
        (3010, "success"),
        (1602, "cancel"),
        (1603, "fatal"),
        (1620, "fatal"),
        (1604, "suspend"),
    ] {
        assert_eq!(actions.select(status), Some(name));
        assert_eq!(Terminal::default().select(status), None);
    }
}

pub(super) fn immediate_call(name: &str, initial: &[u8]) -> Result<super::options::Options, u32> {
    let mut request = Vec::new();
    request.extend_from_slice(&0x52564735u32.to_le_bytes());
    request.extend_from_slice(&(name.len() as u32).to_le_bytes());
    request.extend_from_slice(&((initial.len() / 2) as u32).to_le_bytes());
    for unit in name.encode_utf16() {
        request.extend_from_slice(&unit.to_le_bytes());
    }
    send(&request)?;
    send(initial)?;
    let mut reply = [0; 8];
    receive(&mut reply)?;
    let status = u32::from_le_bytes(reply[..4].try_into().unwrap());
    if status != 0 {
        fs::write(
            2,
            format!("[wxe-msi] immediate action failed status={status}\n").as_bytes(),
        );
        return Err(if matches!(status, 1602 | 1603 | 1604 | 1633) {
            status
        } else {
            FAILED
        });
    }
    let units = u32::from_le_bytes(reply[4..].try_into().unwrap()) as usize;
    if units > 512 * 1024 {
        return Err(INVALID);
    }
    let mut bytes = vec![0; 2 * units];
    receive(&mut bytes)?;
    let text = String::from_utf16(
        &bytes
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| INVALID)?;
    decode_changes(&text)
}

/// The live session evaluates a condition with what its actions have set.
pub(super) fn live_condition(text: &str, initial: &[u8]) -> Result<bool, u32> {
    let mut request = Vec::new();
    request.extend_from_slice(&0x5256473eu32.to_le_bytes());
    request.extend_from_slice(&(text.encode_utf16().count() as u32).to_le_bytes());
    request.extend_from_slice(&((initial.len() / 2) as u32).to_le_bytes());
    request.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    send(&request)?;
    send(initial)?;
    let mut reply = [0; 4];
    receive(&mut reply)?;
    match u32::from_le_bytes(reply) {
        value @ 0..=1 => Ok(value == 1),
        _ => Err(BAD_PACKAGE),
    }
}

/// Whether no plan is possible before the actions of the package have run.
fn decides_on_the_way(db: &super::Streams, pool: &[&str], options: &mut super::options::Options) -> bool {
    if super::session::steps(db, pool).is_none() {
        return false;
    }
    let mut trial = super::options::Options {
        values: options.values.clone(),
        source: options.source.clone(),
        search: options.search.clone(),
        unrelated: options.unrelated,
        ..Default::default()
    };
    !super::session::foreseeable(db, &mut trial)
}

fn run_early(
    terminal: &mut Terminal,
    db: &super::Streams,
    options: &mut super::options::Options,
    install: bool,
    drive: &str,
) -> Result<(), u32> {
    use super::deferred::Scheduled;
    // Product recovery validates the original fresh-install prefix but
    // returns below without issuing any callbacks. A new execution must
    // establish that the product is absent before a Not Installed action.
    let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
    // Repeat installs and removals replay the first plan without callbacks.
    let code = installed_code(db, &pool).ok_or(BAD_PACKAGE)?;
    let stored = if install { cached(drive, code, false)?.map(|(_, _, stored)| stored) } else { None };
    if let Some(stored) = &stored {
        options.rows = stored_rows(stored).ok_or(FAILED)?;
    }
    super::installshield::validate(db, &pool).ok_or(BAD_PACKAGE)?;
    if let Some(stored) = &stored {
        super::live::recall(options, stored).ok_or(FAILED)?;
    }
    if options.session || install && stored.is_none() && decides_on_the_way(db, &pool, options) {
        options.session = true;
        options.immediate = true;
        if !install || stored.is_some() {
            return Ok(());
        }
        super::live::supply(db, &pool, options).ok_or(FAILED)?;
        let initial = options.session_input();
        return super::live::run(terminal, db, &pool, options, initial);
    }
    let (actions, stops) = super::schedule::early_plan(db, options, |_| Some(true)).ok_or(BAD_PACKAGE)?;
    let mut cost = Vec::new();
    if let Some(last) = actions.last() {
        cost = super::schedule::cost_prefix(db, last, |_| Some(true)).ok_or(BAD_PACKAGE)?;
        options.cost_action = cost.last().map(|name| String::from(*name));
    }
    let done = [&actions[..], &cost[..]].concat();
    let (late, names) = super::schedule::before_files(db, options, &done, |_| Some(true)).ok_or(BAD_PACKAGE)?;
    let after = super::schedule::after_commit(db).ok_or(BAD_PACKAGE)?;
    if done.is_empty() && late.is_empty() && after.is_empty() {
        // Without an initial session there is no live handle for cleanup.
        // Strict planning will still reject any unhandled terminal DLL.
        return Ok(());
    }
    options.script_actions = names.into_iter().chain(after.iter().copied()).map(String::from).collect();
    if done.is_empty() {
        options.record_late_cost(&late, stored.is_some());
    }
    let mut generate = Vec::new();
    let mut finish = Vec::new();
    if !actions.is_empty() {
        [generate, finish] = super::lifecycle::callbacks(db, &pool).ok_or(BAD_PACKAGE)?;
    }
    if !generate.is_empty() {
        super::lifecycle::gap(db, &pool, cost.last().ok_or(BAD_PACKAGE)?).ok_or(BAD_PACKAGE)?;
    }
    options.immediate = true;
    if !install || stored.is_some() {
        return Ok(());
    }
    let mut initial = options.session_input();
    let mut changes = super::options::Options::default();
    let mut replies = Vec::new();
    let names = super::schedule::terminal(db).ok_or(BAD_PACKAGE)?;
    terminal.0 = names.map(|name| name.map(String::from));
    // Without InstallExecute the entire deferred script runs at
    // InstallFinalize. Both generation hooks precede its first file change.
    let early = done.len();
    for (index, name) in done.into_iter().chain(generate).enumerate() {
        if let Some(text) = stops.get(name) {
            if text.trim().is_empty() || live_condition(text, &initial)? {
                fs::write(2, b"[wxe-msi] the package ends the installation with a message\n");
                return Err(FAILED);
            }
            options.checked_stops.push(String::from(name));
            continue;
        }
        changes = immediate_call(name, &initial)?;
        replies.push(name);
        options.launch_checked |= name == "LaunchConditions" && actions.contains(&name);
        initial.clear();
        if index + 1 == early {
            let values = changes.values.clone();
            take_changes(options, super::options::Options { values, ..Default::default() }, false)?;
        }
    }
    let scheduled = |changes: &super::options::Options|
        changes.values.keys().filter(|key| key.starts_with(Scheduled::MARK)).count();
    let mut known = scheduled(&changes);
    for step in late {
        if step.check_scope {
            if !live_condition(r#"ALLUSERS="1""#, &initial)? { return Err(50); }
            initial.clear();
            continue;
        }
        if step.require_no_remove && live_condition("REMOVE", &initial)? { return Err(50); }
        if let Some(text) = step.condition.filter(|text| !text.trim().is_empty()) {
            let holds = live_condition(text, &initial)?;
            initial.clear();
            if !holds {
                continue;
            }
        }
        changes = immediate_call(step.name, &initial)?;
        if let Some(live) = options.late_location.as_mut().filter(|l| l.action == step.name) {
            live.observed = changes.get("ARPINSTALLLOCATION").map(String::from);
        }
        replies.push(step.name);
        initial.clear();
        // The numbers of the marks give their order.
        for (_, text) in changes.values.iter().filter(|(key, _)| key.starts_with(Scheduled::MARK)).skip(known) {
            options.scheduled.push(Scheduled::parse(step.name, text).ok_or(BAD_PACKAGE)?);
        }
        known = scheduled(&changes);
    }
    terminal.1 = finish.into_iter().chain(after).map(String::from).collect();
    terminal.2 = initial; // The first action received the command line.
    if !replies.is_empty() { snapshot::guards(db, &pool, &changes, &replies, options)?; }
    take_changes(options, changes, true)?;
    fs::write(2, b"[wxe-msi] pre-cost actions completed\n");
    Ok(())
}

/// Adopts what the actions of the live session have set.
pub(super) fn take_changes(
    options: &mut super::options::Options,
    changes: super::options::Options,
    costed: bool,
) -> Result<(), u32> {
    // Never reinterpret a callback property as a new installation command.
    for (key, value) in changes.values {
        use super::registry::{Row, MAX_ROWS};
        if key.starts_with(super::deferred::Scheduled::MARK) {
            continue;
        }
        if let Some(id) = key.strip_prefix(Row::MARK) {
            if options.rows.len() == MAX_ROWS {
                return Err(50);
            }
            options.rows.push(Row::parse(id, &value).ok_or(INVALID)?);
            continue;
        }
        let same = |old: &str| {
            old == value
                || (matches!(key.as_str(), "INSTALLDIR" | "TARGETDIR")
                    && old
                        .trim_end_matches('\\')
                        .eq_ignore_ascii_case(value.trim_end_matches('\\')))
        };
        if options.get(&key).is_some_and(same) {
            continue;
        }
        // Until the costing an action chooses like the command line does.
        let choice = matches!(key.as_str(), "ADDLOCAL" | "INSTALLLEVEL" | "TARGETDIR" | "INSTALLDIR" | "ALLUSERS");
        if choice && !costed {
            // A property without text does not exist.
            options.values.remove(&key);
            // Without its own value the one of the package would count again.
            if !value.is_empty() || key == "ALLUSERS" {
                options.values.insert(key, value);
            }
            continue;
        }
        if matches!(
            key.as_str(),
            "ADDLOCAL"
                | "ADVERTISE"
                | "REMOVE"
                | "INSTALLLEVEL"
                | "REINSTALL"
                | "TRANSFORMS"
                | "TARGETDIR"
                | "INSTALLDIR"
                | "ALLUSERS"
                | "VersionNT"
                | "VersionNT64"
                | "Msix64"
                | "MsiAMD64"
        ) {
            fs::write(2, format!("[wxe-msi] an action changes {key} too late\n").as_bytes());
            return Err(50);
        }
        options.values.insert(key, value);
    }
    if options.invalid_key(false).is_some() {
        fs::write(2, b"[wxe-msi] an action made an unusable choice\n");
        return Err(INVALID);
    }
    Ok(())
}

// Request only the sectors needed for database metadata. No file names,
// handles or registry writes cross this read-only session operation.
fn search_range(mut offset: usize, out: &mut [u8]) -> Option<()> {
    for chunk in out.chunks_mut(65536) {
        let mut header = [0; 12];
        header[..4].copy_from_slice(&0x52564738u32.to_le_bytes());
        header[4..8].copy_from_slice(&u32::try_from(offset).ok()?.to_le_bytes());
        header[8..].copy_from_slice(&(chunk.len() as u32).to_le_bytes());
        send(&header).ok()?;
        receive(chunk).ok()?;
        offset = offset.checked_add(chunk.len())?;
    }
    Some(())
}

fn session_search(db: super::Streams, line: &str, drive: &str, response: &mut Vec<u8>) -> Result<(), u32> {
    let mut options = decode_changes(line)?;
    let search = search(&db, &options, drive)?;
    if search.unsupported != 0 {
        return Err(50);
    }
    for (key, value) in search.values {
        if let Some(value) = value {
            options.values.insert(key, value);
        }
    }
    // Preserve all overrides, including deletions. The PE caller swaps
    // the complete response only if its snapshot is still current.
    response.extend_from_slice(&0u32.to_le_bytes());
    for (key, value) in options.values {
        if value.encode_utf16().count() > 32767 {
            return Err(INVALID);
        }
        for item in [key, value] {
            for unit in item.encode_utf16().chain(core::iter::once(0)) {
                if response.len() >= 4 + 1024 * 1024 {
                    return Err(8);
                }
                response.extend_from_slice(&unit.to_le_bytes());
            }
        }
    }
    let units = ((response.len() - 4) / 2) as u32;
    response[..4].copy_from_slice(&units.to_le_bytes());
    Ok(())
}

fn request(terminal: &mut Terminal, response: &mut Vec<u8>) -> Result<(), u32> {
    let mut header = [0; 8];
    receive(&mut header)?;
    let op = u16::from_le_bytes(header[..2].try_into().unwrap());
    let units = u16::from_le_bytes(header[2..4].try_into().unwrap()) as usize;
    if units > 8192 || (matches!(op, 3 | 12..=16) && units != 0) {
        return Err(INVALID);
    }
    let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if matches!(op, 6 | 7 | 11..=16) && units == 0 {
        return type_info::automation(response, size, op);
    }
    let drive = crate::config::WxeConfig::defaults().drive_c;
    let mut large = None;
    let legacy_stream = op == 8;
    if matches!(op, 8 | 10) {
        if size <= MAX_PACKAGE || size > super::scratch::MAX {
            return Err(INVALID);
        }
        large = Some(
            Scratch::capture(&drive, size, |chunk| {
                send(&PULL.to_le_bytes()).is_ok() && receive(chunk).is_ok()
            })
            .ok_or(FAILED)?,
        );
    } else if op == 9 {
        if size <= MAX_PACKAGE || size > super::scratch::MAX {
            return Err(INVALID);
        }
    } else if !matches!((op, size), (1 | 5, 512..=MAX_PACKAGE) | (2 | 3 | 4, 38)) {
        return Err(INVALID);
    }
    let op = if matches!(op, 8 | 10) { 1 } else { op };
    let mut bytes = vec![0; if large.is_some() || op == 9 { 0 } else { size }];
    receive(&mut bytes)?;
    let mut raw = vec![0; units * 2];
    receive(&mut raw)?;
    let line = String::from_utf16(
        &raw.chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| {
        fs::write(2, b"[wxe-msi] invalid UTF-16 properties\n");
        1639u32
    })?;
    if matches!(op, 5 | 9) {
        let db = if op == 9 {
            super::compound::decode_metadata(size, search_range)
        } else {
            super::compound::decode(&bytes)
        }
        .ok_or(BAD_PACKAGE)?;
        return session_search(db, &line, &drive, response);
    }
    let mut options = if op == 4 {
        if !super::sequence::identifier(&line) {
            return Err(INVALID);
        }
        super::options::Options::default()
    } else {
        super::options::Options::parse_detailed(&line).map_err(|reason| {
            fs::write(
                2,
                format!("[wxe-msi] syntax rejected units={units} reason={reason}\n").as_bytes(),
            );
            1639u32
        })?
    };
    options.validate_install(op == 2).inspect_err(|_| {
        // Never log arbitrary property names, values, product codes or paths.
        for reason in options.rejections(op == 2) {
            fs::write(
                2,
                format!("[wxe-msi] validation rejected op={op} units={units} key={reason}\n")
                    .as_bytes(),
            );
        }
    })?;
    if check(&drive, 1).is_none() || check(&format!("{drive}/Program Files (x86)"), 1).is_none() {
        return Err(FAILED);
    }
    let mut previous = None;
    let existing = if op != 1 {
        let code = core::str::from_utf8(&bytes).map_err(|_| INVALID)?;
        if !super::product_code(code) {
            return Err(INVALID);
        }
        // The own product counts before one with the same code for everybody.
        let mut found = None;
        for place in store::all() {
            found = cached_in(place, &drive, code, op == 2)?;
            if found.is_some() {
                store::choose(place);
                break;
            }
        }
        let (dir, data, selected) = found.ok_or(UNKNOWN)?;
        super::folders::choose(Some(&selected));
        if op != 2 {
            let db = data.with_input(|source| super::query::tables(source, code))?;
            if op == 3 {
                return package_path(&dir, code, context(&db, &selected)?, response);
            }
            match super::query::feature(&db, &selected, &line) {
                Some(0) => return Ok(()),
                Some(status) => return Err(status),
                None => {}
            }
        }
        restore_options(&mut options, &selected)?;
        let existing = (dir, code.to_ascii_uppercase(), selected);
        match data {
            PackageSource::Memory(data) => bytes = data,
            PackageSource::Large(data) => large = Some(data),
            PackageSource::Place(_) => {
                // The receipt leaves the answer to the complete plan.
                let path = format!("{drive}/{}/{}/{}", store::current(), existing.0, cache_name(code));
                large = Some(Scratch::reopen(&drive, &path).ok_or(FAILED)?);
            }
        }
        Some(existing)
    } else {
        None
    };
    if let Some(file) = &large {
        let size = file.len().ok_or(FAILED)?;
        let spool = Scratch::new(&drive).ok_or(FAILED)?;
        let read = |at, buf: &mut [u8]| file.read_at(at, buf);
        let staged = |at, buf: &mut [u8]| spool.read_at(at, buf);
        let package = super::stream::plan_staged(
            size,
            |at, buf| read(at, buf).then_some(()),
            super::scratch::MAX,
            |chunk| spool.append(chunk),
            |n| {
                spool.seal(n)?;
                Some(&staged)
            },
            |db| {
                // Older clients cannot host scheduled actions. Recovering a
                // product for queries/removal never executes an install script.
                if legacy_stream && db.get("!Binary").is_some_and(|t| !t.is_empty()) {
                    return Err(BAD_PACKAGE);
                }
                prepare(terminal, db, options, op, &drive, &mut previous)
            },
        )?;
        if legacy_stream && !package.script.is_empty() {
            return Err(BAD_PACKAGE);
        }
        let source = Input::Staged {
            at: 0,
            len: size,
            read_at: &read,
        };
        return upgrade::replace(&drive, previous, || {
            complete(package, source, op, existing, &drive, line, response)
        });
    }
    let db = super::compound::decode(&bytes).ok_or(BAD_PACKAGE)?;
    let options = prepare(terminal, &db, options, op, &drive, &mut previous)?;
    let rejected = || {
        if op == 1 && db.contains_key("!CustomAction") {
            if let Some(preview) = super::sequence::with_options(&db, &options) {
                let d = preview.deferred;
                fs::write(2, format!("[wxe-msi] deferred preview execute={} rollback={} commit={} inactive={} unresolved={}\n",
                    d.execute, d.rollback, d.commit, d.inactive, d.unresolved).as_bytes());
            }
        }
        fs::write(2, b"[wxe-msi] package plan rejected\n");
        BAD_PACKAGE
    };
    let pool = super::strings(&db).ok_or(BAD_PACKAGE)?;
    if super::media::table(&db, &pool).is_some_and(|m| super::media::external(&m)) {
        let directory = match &existing {
            Some((directory, _, _)) => Some(directory.clone()),
            None => installed_code(&db, &pool)
                .map(|code| cached(drive.as_str(), code, false))
                .transpose()?
                .flatten()
                .map(|(directory, _, _)| directory),
        };
        let payload = external(&db, op, &drive, directory.as_deref())?;
        let mut package =
            super::plan_with(&db, &options, |_| Some(payload.inputs())).ok_or_else(rejected)?;
        package.files.sort_by(|a, b| payload.order(&a.1).cmp(&payload.order(&b.1)));
        return upgrade::replace(&drive, previous, || {
            complete(package, Input::Memory(&bytes), op, existing, &drive, line, response)
        });
    }
    let package = super::plan(&db, &options).ok_or_else(rejected)?;
    drop(db);
    upgrade::replace(&drive, previous, || {
        complete(package, Input::Memory(&bytes), op, existing, &drive, line, response)
    })
}

/// Visits the tables of every product with a cached package in one place.
fn each_product(
    drive: &str,
    place: &str,
    mut visit: impl FnMut(&super::Streams, &[&str]) -> Result<(), u32>,
) -> Result<(), u32> {
    let base = format!("{drive}/{place}");
    if check(&base, 1).is_none() {
        return Ok(());
    }
    for entry in fs::read_dir(&base).map_err(|_| FAILED)? {
        if entry.file_type != 1 || entry.is_symlink || !super::safe(&entry.name) {
            continue;
        }
        let dir = format!("{base}/{}", entry.name);
        for file in fs::read_dir(&dir).map_err(|_| FAILED)? {
            if file.file_type != 0 || !file.name.starts_with("wxe-") || !file.name.ends_with(".msi") {
                continue;
            }
            let path = format!("{dir}/{}", file.name);
            let db = if check(&path, 0).ok_or(FAILED)? > MAX_PACKAGE {
                let source = View::open(&path).ok_or(FAILED)?;
                super::compound::decode_metadata(source.len(), |at, out| {
                    source.read_at(at, out).then_some(())
                })
            } else {
                let bytes = read(&path, MAX_PACKAGE).ok_or(FAILED)?;
                super::compound::decode_metadata(bytes.len(), |at, out| {
                    out.copy_from_slice(bytes.get(at..at.checked_add(out.len())?)?);
                    Some(())
                })
            }
            .ok_or(FAILED)?;
            visit(&db, &super::strings(&db).ok_or(FAILED)?)?;
        }
    }
    Ok(())
}

// Every product with a cached package. One of this user replaces no product for
// everybody, and the other way round.
fn products(drive: &str) -> Result<Vec<super::related::Product>, u32> {
    let mut result = Vec::new();
    each_product(drive, store::current(), |db, pool| {
        result.push(
            ["ProductCode", "UpgradeCode", "ProductVersion"]
                .map(|key| property(db, pool, key).unwrap_or("").into()),
        );
        Ok(())
    })?;
    Ok(result)
}

type Related = alloc::collections::BTreeMap<String, String>;

/// Properties for the products that the Upgrade table names
fn related(db: &super::Streams, drive: &str) -> Result<Related, u32> {
    if db.get("!Upgrade").is_none_or(|table| table.is_empty()) {
        return Ok(Related::new());
    }
    let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
    let own = installed_code(db, &pool).ok_or(BAD_PACKAGE)?;
    super::related::detect(db, &pool, own, &products(drive)?).ok_or(BAD_PACKAGE)
}

/// The key path of a component of another product than `own`, or its folder.
/// Without its receipt and tables the path stays empty.
fn component_path(drive: &str, own: &str, id: &str, folder: bool) -> Result<Option<String>, u32> {
    for place in store::all() {
        let found = component_path_in(place, drive, own, id, folder)?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

fn component_path_in(place: &str, drive: &str, own: &str, id: &str, folder: bool) -> Result<Option<String>, u32> {
    let mut product = None;
    each_product(drive, place, |db, pool| {
        let table = db.get("!Component").map_or(&[][..], |t| &t[..]);
        let rows = table.len() / 12;
        let known = |code: &&str| {
            !code.eq_ignore_ascii_case(own)
                && (0..rows).any(|r| {
                    super::word(table, 2 * (rows + r))
                        .and_then(|i| pool.get(i))
                        .is_some_and(|other| other.eq_ignore_ascii_case(id))
                })
        };
        if let Some(code) = installed_code(db, pool).filter(known) {
            product = Some(String::from(code));
        }
        Ok(())
    })?;
    let Some(code) = product else { return Ok(None) };
    let Some((_, data, selected)) = cached_in(place, drive, &code, false)? else { return Ok(None) };
    let db = data.with_input(|source| super::query::tables(source, &code))?;
    let mut options = super::options::Options::default();
    restore_options(&mut options, &selected)?;
    // Its shortcuts and settings are where that product has them.
    let path = super::folders::with_product(place, &selected, || super::component::key_path(&db, &options, id));
    let Some(mut path) = path else { return Ok(Some(String::new())) };
    // A feature that was not chosen leaves no file.
    let Some(host) = path.strip_prefix(r"C:\").map(|rel| format!("{drive}/{}", rel.replace('\\', "/"))) else {
        return Ok(Some(String::new()));
    };
    if check(host.trim_end_matches('/'), path.ends_with('\\') as u32).is_none() {
        return Ok(None);
    }
    if folder {
        path.truncate(path.rfind('\\').map_or(0, |at| at + 1));
    }
    Ok(Some(path))
}

/// The searches of the AppSearch table. A repetition or a removal finds what
/// the first installation found, so the product itself does not count.
fn search(
    db: &super::Streams,
    options: &super::options::Options,
    drive: &str,
) -> Result<super::appsearch::Search, u32> {
    let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
    let own = installed_code(db, &pool).ok_or(BAD_PACKAGE)?;
    super::appsearch::query(db, options, |root, key, name| {
        if root == super::appsearch::COMPONENT {
            let path = component_path(drive, own, key, !name.is_empty())?;
            return Ok(path.map(|path| match path.as_str() {
                "" => (0, Vec::new()),
                path => (1, path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()),
            }));
        }
        if root == super::appsearch::TREE {
            return Ok(super::live::find_file(drive, key, name).map(|path| (1, path)));
        }
        query_registry(root, key, name)
    })
}

/// A search may find the directory of an earlier installation. It counts like
/// one that the user has chosen, so the receipt names it for the removal.
fn found_directories(
    db: &super::Streams,
    search: &super::appsearch::Search,
    options: &mut super::options::Options,
    drive: &str,
) -> Result<(), u32> {
    let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
    let found = super::folders::found(db, &pool, &search.values).ok_or(BAD_PACKAGE)?;
    if found.is_empty() {
        return Ok(());
    }
    // A repetition finds what the first installation has written itself. The
    // product stays where it is.
    let code = installed_code(db, &pool).ok_or(BAD_PACKAGE)?;
    let stored = cached(drive, code, false)?.map(|(_, _, stored)| stored);
    for (id, path) in found {
        let path = match &stored {
            None => path.into(),
            Some(stored) => {
                let known = stored.split(';').find_map(|f| f.strip_prefix(id)?.strip_prefix('='));
                let Some(known) = known else { continue };
                format!("C:\\{}", known.replace('/', "\\"))
            }
        };
        options.values.insert(id.into(), path);
    }
    Ok(())
}

/// An installed product stays where its records are.
fn taken(
    db: &super::Streams,
    drive: &str,
    previous: Option<&upgrade::Previous>,
) -> Result<super::options::Taken, u32> {
    use super::options::Taken;
    // The files of a personal product are wherever the package puts them, and
    // only the records have a folder of their own.
    if store::personal() {
        return Ok(Taken::Every);
    }
    let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
    let known = installed_code(db, &pool).map(|code| cached(drive, code, false)).transpose()?.flatten();
    Ok(match known {
        Some((dir, ..)) if dir.starts_with("MSI-") => Taken::Every,
        Some(_) => Taken::Nothing,
        None => {
            let folders = fs::read_dir(&format!("{drive}/Program Files (x86)")).map_err(|_| FAILED)?;
            // The product that this one replaces leaves its folder.
            let left = previous.map(|old| cached(drive, old.code(), false)).transpose()?.flatten();
            let left = left.map(|(dir, ..)| dir);
            Taken::Folders(folders.map(|entry| entry.name).filter(|name| Some(name) != left.as_ref()).collect())
        }
    })
}

fn choose_scope(db: &super::Streams, pool: &[&str], options: &super::options::Options) {
    let scope = options.get("ALLUSERS").or(property(db, pool, "ALLUSERS"));
    store::choose_scope(scope);
}

fn prepare(
    terminal: &mut Terminal,
    db: &super::Streams,
    mut options: super::options::Options,
    op: u16,
    drive: &str,
    previous: &mut Option<upgrade::Previous>,
) -> Result<super::options::Options, u32> {
    if op == 1 {
        let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
        choose_scope(db, &pool, &options);
        let known = installed_code(db, &pool).map(|code| cached(drive, code, false)).transpose()?.flatten();
        super::folders::choose(known.as_ref().map(|(_, _, stored)| stored.as_str()));
    }
    if db.get("!AppSearch").is_some_and(|table| !table.is_empty()) {
        let search = search(db, &options, drive)?;
        if op == 1 {
            found_directories(db, &search, &mut options, drive)?;
        }
        options.search = Some(search);
    }
    if op == 1 {
        let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
        if super::folders::overrides(db, &pool, &options.values).is_none() {
            fs::write(2, b"[wxe-msi] unusable target directory\n");
            return Err(1639);
        }
    }
    if op == 1 {
        options.values.extend(related(db, drive)?);
        *previous = upgrade::related(db, drive, &mut options)?;
    }
    options.unrelated = true;
    if op == 1 && db.get("!LockPermissions").is_some_and(|t| !t.is_empty()) {
        fs::write(2, b"[wxe-msi] drive C has no access control lists, permissions of folders are not set\n");
    }
    if op == 1 {
        let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
        if super::properties::reads_source(db, &pool).ok_or(BAD_PACKAGE)? {
            // A repetition from another place still is the same product.
            let code = installed_code(db, &pool).ok_or(BAD_PACKAGE)?;
            let known = cached(drive, code, false)?.and_then(|(_, _, stored)| {
                stored.split(';').find_map(|f| f.strip_prefix("SourceDir=")).map(String::from)
            });
            let path = match known {
                Some(path) => path,
                None => package_directory()?,
            };
            if path.len() > 512 || path.contains(';') || path.chars().any(char::is_control) {
                return Err(1612);
            }
            options.source = Some(path);
        }
    }
    if op == 1 && super::sequence::with_options(db, &options).is_some_and(|p| p.refused) {
        fs::write(2, b"[wxe-msi] the package refuses to install in this state\n");
        return Err(FAILED);
    }
    if op == 1 && !options.values.is_empty() {
        let selection = super::sequence::with_options(db, &options).ok_or(BAD_PACKAGE)?;
        for key in ["ADDLOCAL", "ADVERTISE"] {
            let Some(add) = options.get(key).filter(|s| !s.is_empty()) else {
                continue;
            };
            if !add.eq_ignore_ascii_case("ALL")
                && add
                    .split(',')
                    .any(|name| !selection.features.iter().any(|(id, _)| *id == name))
            {
                return Err(1606);
            }
        }
    }
    if db.get("!Binary").is_some_and(|t| !t.is_empty()) {
        run_early(terminal, db, &mut options, op == 1, drive)?;
        // Folders and an earlier version were looked up for the first choice.
        if op == 1 {
            let personal = store::personal();
            choose_scope(db, &super::strings(db).ok_or(BAD_PACKAGE)?, &options);
            if store::personal() != personal {
                fs::write(2, b"[wxe-msi] an action changes for whom the product is, this is not supported\n");
                return Err(50);
            }
        }
    }
    if op == 1 && store::personal() {
        // Shared by all products of the user, so none of them owns it.
        let parts = store::current().split('/');
        parts.fold(String::from(drive), |mut path, part| {
            path = format!("{path}/{part}");
            fs::mkdir(&path);
            path
        });
    }
    options.taken = taken(db, drive, previous.as_ref())?;
    // A callback after publication can still fail outside both file journals.
    if previous.is_some() && !terminal.1.is_empty() {
        return Err(1638);
    }
    options.registry = true;
    options.deferred = true;
    options.replay = op != 1;
    if super::native_image::wanted(db) {
        let jobs = super::native_image::requests(db, &options).ok_or_else(|| {
            fs::write(
                2,
                b"[wxe-msi] invalid or unsupported native image schedule\n",
            );
            BAD_PACKAGE
        })?;
        if jobs != [0, 0] && has_generator(drive, jobs)? {
            // They only make programs start faster. The runtime compiles the
            // assemblies while they run, and "ngen" can still be called later.
            fs::write(2, b"[wxe-msi] native images are not generated, the assemblies are installed without them\n");
        }
        options.empty_native_schedule = true;
        fs::write(
            2,
            format!(
                "[wxe-msi] native images x86={} x64={} scheduled=0\n",
                jobs[0], jobs[1]
            )
            .as_bytes(),
        );
    }
    Ok(options)
}

fn file_request(path: &str, opcode: u32, mode: u32) -> Result<(), u32> {
    let len = path.encode_utf16().count();
    if !(1..=255).contains(&len) {
        return Err(BAD_PACKAGE);
    }
    let mut request = Vec::with_capacity(12 + len * 2);
    for value in [opcode, mode, len as u32] {
        request.extend_from_slice(&value.to_le_bytes());
    }
    for unit in path.encode_utf16() {
        request.extend_from_slice(&unit.to_le_bytes());
    }
    send(&request)?;
    let mut reply = [0; 4];
    receive(&mut reply)?;
    match u32::from_le_bytes(reply) {
        0 => Ok(()),
        status => Err(status),
    }
}

fn installed_code<'a>(db: &super::Streams, pool: &[&'a str]) -> Option<&'a str> {
    property(db, pool, "ProductCode").filter(|code| super::product_code(code))
}

fn property<'a>(db: &super::Streams, pool: &[&'a str], key: &str) -> Option<&'a str> {
    let table = db.get("!Property")?;
    let n = table.len() / 4;
    let text = |i: usize| pool.get(super::word(table, 2 * i)?).copied();
    let row = (0..n).find(|&r| text(r) == Some(key))?;
    text(n + row)
}

const READONLY: u32 = 0x5256473a;
const LOCATION: u32 = 0x5256473b;
const SIGNATURE: u32 = 0x5256473c;
const STOP: u32 = 0x5256473d;
const START: u32 = 0x5256473f;
const CLEAR: u32 = 0x52564740;

/// The directory of the package on the guest drive. Its cabinets are read
/// with the identity of the caller, which already holds the package open.
struct Media {
    root: String,
    open: core::cell::RefCell<Option<(String, u32, usize)>>,
}

impl Drop for Media {
    fn drop(&mut self) {
        if let Some((_, fd, _)) = self.open.borrow_mut().take() {
            fs::close(fd);
        }
    }
}

/// The directory of the package on drive C, as the caller names it.
fn package_directory() -> Result<String, u32> {
    send(&LOCATION.to_le_bytes())?;
    let mut units = [0; 4];
    receive(&mut units)?;
    let units = u32::from_le_bytes(units) as usize;
    if units > 260 {
        return Err(INVALID);
    }
    let mut raw = vec![0; 2 * units];
    receive(&mut raw)?;
    let words: Vec<_> = raw.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    String::from_utf16(&words).map_err(|_| INVALID)
}

impl Media {
    fn request(drive: &str) -> Result<Self, u32> {
        let path = package_directory()?;
        let path = super::folders::source_path(&path).ok_or_else(|| {
            fs::write(2, b"[wxe-msi] package has no usable media directory\n");
            1612u32
        })?;
        let root = format!("{drive}/{path}");
        Ok(Self { root: root.trim_end_matches('/').into(), open: Default::default() })
    }

    // Packages and discs disagree about the case of names.
    fn resolve(&self, path: &str) -> Option<String> {
        let mut full = self.root.clone();
        for part in path.split('/') {
            let direct = format!("{full}/{part}");
            if fs::lstat(&direct, &mut [0; 7]) == 0 {
                full = direct;
                continue;
            }
            let entry = fs::read_dir(&full).ok()?.find(|e| e.name.eq_ignore_ascii_case(part))?;
            full = format!("{full}/{}", entry.name);
        }
        Some(full)
    }
}

impl super::external::Source for Media {
    fn size(&self, path: &str) -> Option<usize> {
        check(&self.resolve(path)?, 0)
    }

    fn read(&self, path: &str, at: usize, mut out: &mut [u8]) -> Option<()> {
        let mut open = self.open.borrow_mut();
        if open.as_ref().is_none_or(|(name, _, _)| name != path) {
            if let Some((_, fd, _)) = open.take() {
                fs::close(fd);
            }
            let fd = fs::open(&self.resolve(path)?, 0);
            if fd == u32::MAX {
                return None;
            }
            *open = Some((path.into(), fd, 0));
        }
        let (_, fd, position) = open.as_mut()?;
        if *position != at && fs::lseek64(*fd, at as i64, 0)? != at as u64 {
            return None;
        }
        *position = at;
        while !out.is_empty() {
            let n = fs::read(*fd, out) as usize;
            if n == 0 || n > out.len() {
                return None;
            }
            *position += n;
            out = &mut out[n..];
        }
        Some(())
    }
}

// The cache directory of a product holds the digests of its payloads.
fn external(
    db: &super::Streams,
    op: u16,
    drive: &str,
    directory: Option<&str>,
) -> Result<super::external::Payload<Media>, u32> {
    let pool = super::strings(db).ok_or(BAD_PACKAGE)?;
    if let Some(directory) = directory {
        let path = format!("{drive}/{}/{directory}/{}", store::current(), super::staged::MANIFEST);
        let manifest = read(&path, 4 * 1024 * 1024).ok_or(FAILED)?;
        return super::external::Payload::installed(db, &pool, &manifest, drive).ok_or(FAILED);
    }
    if op != 1 {
        return Err(FAILED);
    }
    let media = Media::request(drive)?;
    for (name, certificate) in super::signature::cabinets(db, &pool).ok_or(BAD_PACKAGE)? {
        // The caller verifies the file that the worker is going to read.
        if media.resolve(name).is_none() {
            return Err(1612);
        }
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut request = Vec::with_capacity(12 + 2 * units.len() + certificate.len());
        for value in [SIGNATURE, units.len() as u32, certificate.len() as u32] {
            request.extend_from_slice(&value.to_le_bytes());
        }
        for unit in units {
            request.extend_from_slice(&unit.to_le_bytes());
        }
        request.extend_from_slice(certificate);
        send(&request)?;
        let mut reply = [0; 4];
        receive(&mut reply)?;
        if reply != [0; 4] {
            fs::write(2, b"[wxe-msi] the signature of a cabinet does not match the package\n");
            return Err(FAILED);
        }
    }
    super::external::Payload::open(db, &pool, media).ok_or_else(|| {
        fs::write(2, b"[wxe-msi] package media are missing or do not match\n");
        1612u32
    })
}

/// The registration of fonts that are on the disk already.
fn font_values(fonts: &[super::font::Font], drive: &str) -> Result<Vec<super::registry::Value>, u32> {
    fonts
        .iter()
        .map(|font| {
            let path = format!("{drive}/{}", super::folders::guest_path(&font.path).ok_or(FAILED)?);
            let bytes = read(&path, 64 * 1024 * 1024).ok_or(FAILED)?;
            super::font::value(font, &bytes).ok_or_else(|| {
                fs::write(2, b"[wxe-msi] a font has no usable name\n");
                FAILED
            })
        })
        .collect()
}

/// Ask the caller to remove an older entry. It keeps the contents and puts
/// them back when the installation fails.
fn clear_registry(old: &super::cleanup::Obsolete) -> Result<(), u32> {
    let name = old.name.as_deref().unwrap_or("");
    let tree = if old.name.is_none() { 0x20 } else { 0 };
    let mut request = Vec::new();
    for field in [CLEAR, old.root | tree, old.key.len() as u32, name.len() as u32] {
        request.extend_from_slice(&field.to_le_bytes());
    }
    for unit in old.key.encode_utf16().chain(name.encode_utf16()) {
        request.extend_from_slice(&unit.to_le_bytes());
    }
    send(&request)?;
    let mut reply = [0; 4];
    receive(&mut reply)?;
    if reply != [0; 4] {
        fs::write(2, format!("[wxe-msi] the old key {} stays: {}\n", old.key, u32::from_le_bytes(reply)).as_bytes());
        return Err(FAILED);
    }
    Ok(())
}

/// Ask the caller to start or stop a service of the product and wait for it.
fn switch_service(name: &str, event: u32) -> Result<(), u32> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut request = event.to_le_bytes().to_vec();
    request.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for unit in units {
        request.extend_from_slice(&unit.to_le_bytes());
    }
    send(&request)?;
    let mut reply = [0; 4];
    receive(&mut reply)?;
    match u32::from_le_bytes(reply) {
        0 => Ok(()),
        status => Err(status),
    }
}

// If a later action fails, clear the DOS attribute before file rollback.
// Compensation must include a failed readback after a successful write.
#[derive(Default)]
struct Attributes<'a>(&'a [String]);

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        for path in self.0.iter().rev() {
            if file_request(path, READONLY, 2).is_err() {
                fs::write(
                    2,
                    b"[wxe-msi] failed to clear read-only attribute on rollback\n",
                );
            }
        }
    }
}

/// Answers with the Windows path of the cached package.
/// Whom an installed product belongs to, as MSIINSTALLCONTEXT. The command line
/// of the installation counts before the package.
fn context(db: &super::Streams, receipt: &str) -> Result<u8, u32> {
    const USER: u8 = 2;
    const MACHINE: u8 = 4;
    if store::personal() {
        return Ok(USER);
    }
    let pool = super::strings(db).ok_or(FAILED)?;
    let given = receipt.split(';').find_map(|field| field.strip_prefix("ALLUSERS="));
    Ok(match given.or(property(db, &pool, "ALLUSERS")) {
        None | Some("") => USER,
        Some("2") if property(db, &pool, "MSIINSTALLPERUSER") == Some("1") => USER,
        _ => MACHINE,
    })
}

/// Byte 254 of the answer is the context.
fn package_path(directory: &str, code: &str, context: u8, response: &mut Vec<u8>) -> Result<(), u32> {
    let path = format!("C:\\{}\\{directory}\\{}", store::current().replace('/', "\\"), cache_name(code));
    if path.len() >= 254 {
        return Err(FAILED);
    }
    response.resize(256, 0);
    response[254] = context;
    response[..path.len()].copy_from_slice(path.as_bytes());
    Ok(())
}

fn update_value(v: &super::registry::Value, remove: bool, uninstall: bool) -> Option<Option<(u32, Vec<u8>)>> {
    // A "+" row creates a persistent key. Never delete a possibly pre-existing key.
    if v.kind == 0 && (remove || uninstall) {
        return Some(None);
    }
    registry_message(v.root, &v.key, &v.name, Some((v, remove)), false)
        .ok()
        .map(|previous| previous.filter(|(kind, _)| *kind != 0))
}

fn selection<T>(package: &super::Package<T>) -> Result<String, u32> {
    let mut selected = String::new();
    if package.features.len() > 1 {
        for (id, active) in &package.features {
            if *active {
                if !selected.is_empty() {
                    selected.push(',');
                }
                selected.push_str(id);
            }
        }
    }
    if !package.advertised.is_empty() {
        selected.push(';');
        selected.push_str(&package.advertised.join(","));
    } else if !package.overrides.is_empty()
        || package.scope.is_some()
        || package.source.is_some()
        || !package.rows.is_empty()
        || super::folders::receipt().is_some()
    {
        selected.push(';');
    }
    if let Some(places) = super::folders::receipt() {
        selected.push_str(&format!(";{places}"));
    }
    // Repair, queries and removal have to find the same destination.
    for (id, path) in &package.overrides {
        selected.push_str(&format!(";{id}={path}"));
    }
    if let Some(scope) = &package.scope {
        selected.push_str(&format!(";ALLUSERS={scope}"));
    }
    if let Some(source) = &package.source {
        selected.push_str(&format!(";SourceDir={source}"));
    }
    let selection = selected.len();
    for row in &package.rows {
        selected.push(';');
        selected.push_str(&row.receipt());
    }
    selected.push_str(&super::live::receipt(&package.kept));
    if selected.len() - selection > 65536 {
        return Err(BAD_PACKAGE);
    }
    Ok(selected)
}

fn complete<T: super::staged::Source>(
    mut package: super::Package<T>,
    source: Input<'_>,
    op: u16,
    existing: Option<(String, String, String)>,
    drive: &str,
    line: String,
    response: &mut Vec<u8>,
) -> Result<(), u32> {
    let mut selected = selection(&package)?;
    let mut verify = false;
    let mut undo = Vec::new();
    if let Some((dir, code, whole)) = existing {
        let (stored, digits) = super::ini::split(&whole);
        undo = super::ini::undo(&package.ini, digits).ok_or(FAILED)?;
        if !package.code.eq_ignore_ascii_case(&code)
            || dir != package.directory
            || !super::class_receipt::select(&mut selected, &mut package.registry, Some(stored))
        {
            return Err(FAILED);
        }
        selected = whole;
    } else if let Some((dir, cached_source, whole)) = cached(drive, &package.code, false)? {
        // ProductCode alone does not distinguish an identical repeat from a
        // different package. Keep conflicting versions and feature changes
        // out of the read-only maintenance path.
        if !cached_source.matches(source) || dir != package.directory {
            return Err(1638);
        }
        let stored = super::ini::split(&whole).0;
        if !super::class_receipt::select(&mut selected, &mut package.registry, Some(stored)) {
            fs::write(2, b"[wxe-msi] maintenance requires feature changes\n");
            return Err(1638);
        }
        selected = whole;
        verify = true;
    } else {
        super::class_receipt::select(&mut selected, &mut package.registry, None);
        super::ini::record(&mut selected, drive, &package.ini).ok_or(FAILED)?;
    }
    if op == 4 {
        if package.advertised.contains(&line) {
            return Err(1); // INSTALLSTATE_ADVERTISED, feature query only.
        }
        return match package.features.iter().find(|(id, _)| id == &line) {
            Some((_, true)) => Ok(()),
            Some((_, false)) => Err(1611),
            None => Err(1606),
        };
    }
    super::registry::shared_assignments(&mut package.registry);
    if op == 2 {
        let stays = |v: &super::registry::Value| package.lasting.iter().any(|l| l.same_place(v));
        package.registry.retain(|v| !stays(v));
    }
    if verify {
        super::staged::apply(&package, &drive, &selected, source, Mode::Verify, || false)
            .map_err(|_| FAILED)?;
        for path in &package.readonly {
            file_request(path, READONLY, 0)?;
        }
        for v in package.registry.iter().chain(&font_values(&package.fonts, drive)?) {
            let (kind, data) =
                registry_message(v.root, &v.key, &v.name, None, v.kind == 0)?.ok_or(FAILED)?;
            if !super::environment::holds(v, kind, &data) {
                return Err(FAILED);
            }
        }
        fs::write(2, b"[wxe-msi] verified unchanged installation\n");
        return Ok(());
    }
    let mut fonts = if op == 2 { font_values(&package.fonts, drive)? } else { Vec::new() };
    if op == 2 {
        for name in &package.services {
            switch_service(name, STOP)?;
        }
    }
    let mut failure = FAILED;
    use super::{deferred, staged};
    let mut script = deferred::Script::new(&package.script);
    // A previous callback or partial rollback may have modified an image.
    // Recheck the selected file against its staged bytes before every call.
    let dispatch = |path: &str, remove| {
        let local = path
            .strip_prefix("C:\\")
            .ok_or(BAD_PACKAGE)?
            .replace('\\', "/");
        let prefix = format!("Program Files (x86)/{}/", package.directory);
        let relative = if package.multi_root {
            local.as_str()
        } else {
            local.strip_prefix(&prefix).ok_or(BAD_PACKAGE)?
        };
        let (_, file) = package
            .files
            .iter()
            .find(|f| f.0 == relative)
            .ok_or(BAD_PACKAGE)?;
        if !file.input().matches(&format!("{drive}/{local}")) {
            return Err(FAILED);
        }
        file_request(path, 0x52564739, remove as u32)
    };
    if op == 2 && (!package.selfreg.is_empty() || !package.readonly.is_empty()) {
        staged::apply(&package, drive, &selected, source, Mode::Verify, || false)
            .map_err(|_| FAILED)?;
        for path in &package.readonly {
            file_request(path, READONLY, 0)?;
        }
        super::selfreg::apply(&package.selfreg, true, dispatch)?;
    }
    let mut ini = super::ini::Originals::default();
    let result = (|| {
        if op == 2 {
            for path in &package.readonly {
                file_request(path, READONLY, 2)?;
            }
            for change in &undo {
                ini.change(drive, change).ok_or(FAILED)?;
            }
        }
        staged::apply_phased(
            &package,
            &drive,
            &selected,
            source,
            if op == 2 { Mode::Remove } else { Mode::Install },
            |boundary| {
                let mut attributes = Attributes::default();
                if op == 1 {
                    if boundary == staged::Phase::AfterFiles {
                        for (i, path) in package.readonly.iter().enumerate() {
                            attributes.0 = &package.readonly[..=i];
                            if let Err(status) = file_request(path, READONLY, 1) {
                                failure = status;
                                return false;
                            }
                        }
                    }
                    let phase = match boundary {
                        staged::Phase::BeforeFolders => deferred::Phase::BeforeFolders,
                        staged::Phase::BeforeFiles => deferred::Phase::BeforeFiles,
                        staged::Phase::AfterFiles => deferred::Phase::BeforeRegistry,
                    };
                    if let Err(status) = script.advance(phase, &mut run_deferred) {
                        failure = status;
                        return false;
                    }
                    if boundary != staged::Phase::AfterFiles {
                        return true;
                    }
                }
                let mut update = |v: &super::registry::Value, remove| {
                    update_value(v, remove, op == 2)
                };
                if op == 1 {
                    match font_values(&package.fonts, drive) {
                        Ok(values) => fonts = values,
                        Err(_) => return false,
                    }
                }
                let mut edits = super::ini::Pending::default();
                if op == 1 {
                    if package.obsolete.iter().any(|old| clear_registry(old).is_err()) {
                        return false;
                    }
                    for change in &package.ini {
                        if edits.0.change(drive, change).is_none() {
                            fs::write(2, format!("[wxe-msi] could not change {}\n", change.path).as_bytes());
                            return false;
                        }
                    }
                }
                let mut journal = super::registry::Journal::default();
                if !journal.apply(&package.registry, op == 2, &mut update)
                    || !journal.apply(&fonts, op == 2, &mut update)
                {
                    return false;
                }
                if op == 1 {
                    let mut started = 0;
                    let registered = super::selfreg::apply(&package.selfreg, false, dispatch);
                    let actions = registered.and_then(|_| {
                        script.advance(deferred::Phase::Late, &mut run_deferred)?;
                        for (i, name) in package.started.iter().enumerate() {
                            started = i + 1;
                            switch_service(name, START).inspect_err(|_| {
                                fs::write(2, format!("[wxe-msi] the service {name} does not start\n").as_bytes());
                            })?;
                        }
                        script.finish(&mut run_deferred)
                    });
                    if let Err(status) = actions {
                        // Its files are in use until it ends.
                        for name in package.started[..started].iter().rev() {
                            let _ = switch_service(name, STOP);
                        }
                        if registered.is_ok() {
                            for path in package.selfreg.iter().rev() {
                                let _ = dispatch(path, true);
                            }
                        }
                        failure = status;
                        journal.undo(&mut update);
                        return false;
                    }
                }
                attributes.0 = &[];
                edits.keep();
                true
            },
        )
        .map_err(|reason| {
            fs::write(2, format!("[wxe-msi] the files were not changed: {reason}\n").as_bytes());
            failure
        })
    })();
    if result.is_err() {
        ini.restore();
        script.rollback(&mut run_deferred);
    }
    if op == 2 && result.is_err() {
        for path in &package.readonly {
            if file_request(path, READONLY, 1).is_err() {
                fs::write(2, b"[wxe-msi] failed to restore read-only attribute\n");
            }
        }
        for path in &package.selfreg {
            let _ = dispatch(path, false);
        }
    }
    result
}

pub(crate) fn run() {
    // This process starts without a place for its messages. A file of the
    // package that got the free number would receive them.
    let notes = fs::open("/dev/console", fs::O_WRITE);
    if notes > 2 && notes != u32::MAX {
        fs::close(notes);
    }
    let mut response = Vec::new();
    let mut terminal = Terminal::default();
    let mut status = request(&mut terminal, &mut response).err().unwrap_or(0);
    // A cached product may have selected the legacy layout for this request.
    super::folders::choose(None);
    // Post-finalize failures cannot undo an already committed installation.
    if status == 0 {
        for name in &core::mem::take(&mut terminal.1) {
            if let Err(error) = immediate_call(name, &core::mem::take(&mut terminal.2)) {
                // Still run the setup-file cleanup after a failed reboot hook.
                if status == 0 {
                    status = error;
                }
            }
        }
    }
    // The transaction has already committed or rolled back. Dispatch just
    // one exit action in the caller's original session, preserving its result.
    if let Some(name) = terminal.select(status).map(String::from) {
        if immediate_call(&name, &core::mem::take(&mut terminal.2)).is_err() {
            fs::write(2, b"[wxe-msi] terminal action failed\n");
        }
    }
    if send(&status.to_le_bytes()).is_ok() && status == 0 {
        let _ = send(&response);
    }
}

#[cfg(test)]
#[test]
fn class_receipt_is_not_a_directory_override() {
    let mut options = super::options::Options::default();
    restore_options(&mut options, "Main;;INSTALLDIR=Example;!ClassViews=2").unwrap();
    assert_eq!(options.get("ADDLOCAL"), Some("Main"));
    assert_eq!(options.get("INSTALLDIR"), Some(r"C:\Example"));
    assert!(options.get("!ClassViews").is_none());
}
