//! Immediate actions in the executable MSI sequence. Planning is read-only. Only a new
//! MsiInstallProduct request may ask its PE caller to execute this list.
use super::{
    long,
    sequence::{identifier, ordered_steps},
    strings, word, Streams,
};
use alloc::{collections::BTreeMap, vec::Vec};

// Type 35 (SetTargetPath) is a directory change, not a string assignment.
// Allow a package-local Directory key to reference a known virtual shell
// folder. Absolute paths, environment expansions and modified standard
// directories are deliberately outside the transaction planner.
pub(super) fn directory_target(
    db: &Streams,
    pool: &[&str],
    key: &str,
    value: &str,
) -> Option<&'static str> {
    if !identifier(key) || key == "TARGETDIR" || super::folders::canonical(key).is_some() {
        return None;
    }
    let table = db.get("!Directory")?;
    let rows = table.len() / 6;
    if rows > 1024 || table.len() != 6 * rows {
        return None;
    }
    let mut found = false;
    for i in 0..rows {
        if *pool.get(word(table, 2 * i)?)? == key {
            if found || word(table, 2 * (rows + i))? == 0 {
                return None;
            }
            found = true;
        }
    }
    let target = value.strip_prefix('[')?.strip_suffix(']')?;
    if !found
        || !matches!(
            target,
            "AppDataFolder" | "CommonFilesFolder" | "ProgramFilesFolder"
        )
    {
        return None;
    }
    super::folders::canonical(target)
}

/// Whether nothing in the package lies in or below a Directory row, so that
/// moving it has no effect.
pub(super) fn unused_directory(db: &Streams, pool: &[&str], key: &str) -> Option<bool> {
    let dirs = db.get("!Directory")?;
    let n = dirs.len() / 6;
    let mut parents = BTreeMap::new();
    for i in 0..n {
        parents.insert(word(dirs, 2 * i)?, word(dirs, 2 * (n + i))?);
    }
    // Only an existing row can be moved.
    if !parents.keys().any(|&id| pool.get(id) == Some(&key)) {
        return Some(false);
    }
    // Every table that names a directory, with its width and column.
    for (name, width, column) in [
        ("!Component", 12, 2),
        ("!CreateFolder", 4, 0),
        ("!Feature", 16, 6),
        ("!Shortcut", 0, 0),
        ("!RemoveFile", 0, 0),
        ("!DuplicateFile", 0, 0),
        ("!MoveFile", 0, 0),
    ] {
        let Some(table) = db.get(name).filter(|t| !t.is_empty()) else {
            continue;
        };
        if width == 0 || table.len() % width != 0 {
            return Some(false);
        }
        let rows = table.len() / width;
        for r in 0..rows {
            let mut id = word(table, 2 * (column * rows + r))?;
            for _ in 0..64 {
                if *pool.get(id)? == key {
                    return Some(false);
                }
                match parents.get(&id) {
                    Some(&up) if up != id => id = up,
                    _ => break,
                }
            }
        }
    }
    Some(true)
}

// Only the execute sequence runs here. FirstSequence therefore sets the
// property once at its scheduled position. Preserve all other flag combinations.
pub(super) fn execute_kind(table: &[u8], offset: usize) -> Option<usize> {
    let kind = word(table, offset)? ^ 0x8000;
    Some(if kind == (51 | 0x100) { 51 } else { kind })
}

// A plain Continue action alone does not extend the required prefix.
// When it precedes a required DLL its property changes still matter.
fn prefix_dll(kind: usize) -> bool {
    kind != 65 && super::sequence::immediate_dll(kind)
}

mod conditional_tail;
mod continue_group;
type Actions<'a> = BTreeMap<&'a str, (usize, usize, usize)>;

fn index<'a>(db: &Streams, pool: &[&'a str], table: &[u8]) -> Option<Actions<'a>> {
    let width = super::action_width(db, pool)?;
    let count = table.len() / width;
    if count > 4096 || table.len() != count * width {
        return None;
    }
    let mut actions = BTreeMap::new();
    for r in 0..count {
        let name = *pool.get(word(table, 2 * r)?)?;
        let kind = execute_kind(table, 2 * (count + r))?;
        let extra = if width == 12 {
            long(table, 8 * count + 4 * r)?
        } else {
            0
        };
        if !identifier(name) || actions.insert(name, (kind, extra, r)).is_some() {
            return None;
        }
    }
    Some(actions)
}

// A literal zero cannot become true after an earlier DLL changes properties.
// Exclude these calls only from comparisons. All rows must remain visible to
// validation, including checks for a custom action shadowing a standard one.
fn disabled_dll(actions: &Actions, step: &super::sequence::Step) -> bool {
    step.order > 0 && step.condition.trim() == "0"
        && matches!(actions.get(step.name), Some(&(kind, 0, _)) if super::sequence::immediate_dll(kind))
}

// A merge module can initialize its private copies of standard folders
// immediately before one synchronous FirstSequence call. Use stable table
// order only if the DLL comes last and every assignment copies its own
// folder directly. Never reorder calls or infer dependencies from a name.
fn module_inputs(
    db: &Streams,
    pool: &[&str],
    table: &[u8],
    actions: &Actions,
    group: &[super::sequence::Step],
) -> Option<bool> {
    let Some((call, inputs)) = group.split_last() else { return Some(false) };
    let Some(&(257 | 321, 0, row)) = actions.get(call.name) else { return Some(false) };
    if inputs.is_empty() || inputs.len() >= 128 || builtin(call.name) || disabled_dll(actions, call) {
        return Some(false);
    }
    let count = actions.len();
    let mut keys = BTreeMap::new();
    for step in inputs {
        let Some(&(51, 0, r)) = actions.get(step.name) else { return Some(false) };
        let key = *pool.get(word(table, 2 * (2 * count + r))?)?;
        let text = *pool.get(word(table, 2 * (3 * count + r))?)?;
        let Some(folder) = super::folders::canonical(key) else { return Some(false) };
        // These folders are available from the live session before costing.
        if !matches!(folder, "SystemFolder" | "System64Folder" | "ProgramFilesFolder"
            | "ProgramFiles64Folder" | "CommonFilesFolder" | "CommonFiles64Folder" | "WindowsFolder")
            || !step.condition.is_empty() || builtin(step.name) || key == folder
            || text.strip_prefix('[').and_then(|v| v.strip_suffix(']')) != Some(folder)
            || keys.insert(key, ()).is_some()
        {
            return Some(false);
        }
    }
    validate_dll(db, pool, table, count, row)?;
    Some(true)
}

pub(super) fn for_order<'s, 'a>(
    db: &Streams,
    pool: &[&'a str],
    steps: &'s [super::sequence::Step<'a>],
) -> Option<Vec<&'s super::sequence::Step<'a>>> {
    let Some(table) = db.get("!CustomAction") else { return Some(steps.iter().collect()) };
    if !steps.windows(2).any(|p| p[0].order > 0 && p[0].order == p[1].order) {
        return Some(steps.iter().collect());
    }
    let actions = index(db, pool, table)?;
    order_rows(db, pool, table, &actions, steps)
}

fn order_rows<'s, 'a>(
    db: &Streams,
    pool: &[&'a str],
    table: &[u8],
    actions: &Actions,
    steps: &'s [super::sequence::Step<'a>],
) -> Option<Vec<&'s super::sequence::Step<'a>>> {
    let cost = steps.iter().find(|s| s.order > 0 && s.name == "CostFinalize");
    let groups = continue_group::orders(db, pool, table, actions, steps)?;
    let mut rows = Vec::new();
    for group in steps.chunk_by(|a, b| a.order == b.order) {
        let order = group[0].order;
        if groups.contains(&order) || (group.len() > 1 && order > 0 && cost.is_some_and(|c| order < c.order)
            && module_inputs(db, pool, table, actions, group)?)
        {
            // Only the comparison view collapses the group. The dispatcher
            // and the transaction validator still receive every original row.
            rows.push(group.last()?);
        } else {
            rows.extend(group.iter().filter(|s| !disabled_dll(actions, s)));
        }
    }
    Some(rows)
}

fn validate_dll(db: &Streams, pool: &[&str], table: &[u8], count: usize, row: usize) -> Option<()> {
    let source = *pool.get(word(table, 2 * (2 * count + row))?)?;
    let target = *pool.get(word(table, 2 * (3 * count + row))?)?;
    let binary = db.get("!Binary")?;
    if source.is_empty()
        || source.encode_utf16().count() >= 128
        || target.is_empty()
        || target.len() >= 256
        || !target.bytes().all(|b| b.is_ascii_graphic())
        || binary.len() % 4 != 0
        || binary.len() / 4 > 4096
    {
        return None;
    }
    let mut matches = 0;
    for i in 0..binary.len() / 4 {
        if *pool.get(word(binary, i * 2)?)? == source {
            matches += 1;
        }
    }
    if matches != 1 {
        return None;
    }
    Some(())
}

// MsiDoActionW dispatches these built-ins before consulting CustomAction.
fn builtin(name: &str) -> bool {
    matches!(
        name,
        "ResolveSource"
            | "CostInitialize"
            | "FileCost"
            | "CostFinalize"
            | "AppSearch"
            | "LaunchConditions"
            | "FindRelatedProducts"
            | "MigrateFeatureStates"
            | "IsolateComponents"
            | "ValidateProductID"
    )
}

fn product_code<'a>(db: &Streams, pool: &[&'a str]) -> Option<&'a str> {
    let table = db.get("!Property")?;
    let rows = table.len() / 4;
    if table.len() != 4 * rows {
        return None;
    }
    let mut code = None;
    for row in 0..rows {
        if *pool.get(word(table, 2 * row)?)? == "ProductCode" {
            let value = *pool.get(word(table, 2 * (rows + row))?)?;
            if !super::product_code(value) || code.replace(value).is_some() {
                return None;
            }
        }
    }
    code
}

// Cost the live session only when the package actually needs its resolved
// directory for an ARP property. Never replay a DLL action while bridging
// from the early sequence to CostFinalize.
pub(super) fn cost_prefix<'a>(
    db: &'a Streams,
    last_early: &str,
    fresh: impl FnOnce(&str) -> Option<bool>,
) -> Option<Vec<&'a str>> {
    let Some(table) = db.get("!CustomAction") else {
        return Some(Vec::new());
    };
    let pool = strings(db)?;
    let actions = index(db, &pool, table)?;
    let count = actions.len();
    let field = |row, col| pool.get(word(table, 2 * (col * count + row))?).copied();
    let steps = ordered_steps(db, &pool)?;
    let at = |name| steps.iter().position(|s| s.order > 0 && s.name == name);
    let mut target = None;
    for (i, step) in steps.iter().enumerate() {
        let Some(&(51, extra, row)) = actions.get(step.name) else {
            continue;
        };
        if step.order <= 0 || field(row, 2)? != "ARPINSTALLLOCATION" {
            continue;
        }
        let (Some(cost), Some(init)) = (at("CostFinalize"), at("InstallInitialize")) else {
            return Some(Vec::new());
        };
        if i <= cost || i >= init {
            continue;
        }
        if extra != 0
            || !step.condition.trim().eq_ignore_ascii_case("Not Installed")
            || target.replace(i).is_some()
            || builtin(step.name)
        {
            return None;
        }
        let dir = field(row, 3)?.strip_prefix('[')?.strip_suffix(']')?;
        let dirs = db.get("!Directory")?;
        let rows = dirs.len() / 6;
        if !identifier(dir) || rows > 4096 || rows * 6 != dirs.len() {
            return None;
        }
        let mut found = false;
        for r in 0..rows {
            if *pool.get(word(dirs, 2 * r)?)? == dir {
                if found {
                    return None;
                }
                found = true;
            }
        }
        if !found {
            return None;
        }
    }
    let Some(end) = target else {
        return Some(Vec::new());
    };
    if !fresh(product_code(db, &pool)?)? {
        return None;
    }
    let start = at(last_early)?;
    // Include the full last group, even if a disabled DLL separates two active rows.
    let boundary = steps.partition_point(|s| s.order <= steps[end].order);
    if start >= end
        || !matches!(actions.get(last_early), Some(&(kind, 0, _)) if prefix_dll(kind))
        || order_rows(db, &pool, table, &actions, &steps[..boundary])?
            .windows(2)
            .any(|p| p[0].order > 0 && p[0].order == p[1].order)
    {
        return None;
    }
    let empty = |key: &str| db.get(key).is_none_or(|t| t.is_empty());
    let mut plan = Vec::new();
    let mut phase = 0;
    for step in &steps[start + 1..end] {
        if actions.contains_key(step.name) {
            return None;
        }
        let cond = step.condition.trim();
        let always = cond.is_empty() || cond == "1";
        match step.name {
            "AppSearch" | "ValidateProductID" if always && phase == 0 => (),
            "LaunchConditions"
                if phase == 0 && (always || cond.eq_ignore_ascii_case("Not Installed")) =>
            {
                ()
            }
            // This prefix only runs for a product that is not installed.
            "DisableRollback" if cond == "Installed" => continue,
            "FindRelatedProducts"
                if phase == 0
                    && empty("!Upgrade")
                    && (always || cond.eq_ignore_ascii_case("NOT ISSETUPDRIVEN")) =>
            {
                continue
            }
            "CCPSearch" if phase == 0 && empty("!CCPSearch") && (always || cond == "CCP_TEST") => {
                continue
            }
            "RMCCPSearch"
                if phase == 0
                    && empty("!CCPSearch")
                    && (always || cond.eq_ignore_ascii_case("Not CCP_SUCCESS And CCP_TEST")) =>
            {
                continue
            }
            "CostInitialize" if always && phase == 0 => phase = 1,
            "FileCost" if always && phase == 1 => phase = 2,
            "IsolateComponents" if always && phase == 2 && empty("!IsolatedComponent") => (),
            "CostFinalize" if always && phase == 2 => phase = 3,
            _ => return None,
        }
        plan.push(step.name);
    }
    if phase != 3 {
        return None;
    }
    plan.push(steps[end].name);
    Some(plan)
}

/// Immediate DLL actions behind the end of the script. They run after the
/// commit and cannot undo it.
pub(super) fn after_commit<'a>(db: &'a Streams) -> Option<Vec<&'a str>> {
    let Some(table) = db.get("!CustomAction") else {
        return Some(Vec::new());
    };
    let pool = strings(db)?;
    let actions = index(db, &pool, table)?;
    let steps = ordered_steps(db, &pool)?;
    let end = steps.iter().position(|s| s.name == "InstallFinalize" && s.order > 0);
    let mut names = Vec::new();
    for step in steps.iter().skip(end.map_or(steps.len(), |i| i + 1)) {
        let Some(&(kind, 0, row)) = actions.get(step.name) else {
            continue;
        };
        if !super::sequence::immediate_dll(kind)
            || super::lifecycle::hook(step.name)
            || super::sequence::first_condition(db, &pool, step.condition) != Some(true)
        {
            continue;
        }
        validate_dll(db, &pool, table, actions.len(), row)?;
        names.push(step.name);
    }
    (names.len() <= 128).then_some(names)
}

/// A step of the live session. The session itself has to evaluate a condition
/// that depends on what an earlier DLL action has done.
#[derive(Debug, PartialEq)]
pub(super) struct Live<'a> {
    pub name: &'a str,
    pub condition: Option<&'a str>,
    pub require_no_remove: bool,
}

/// Standard actions that only add operations to the script. Nothing of it
/// happens before the script runs. The planner checks their conditions.
fn writes_script(name: &str) -> bool {
    matches!(
        name,
        "ProcessComponents" | "UnpublishComponents" | "MsiUnpublishAssemblies" | "UnpublishFeatures"
            | "StopServices" | "DeleteServices" | "UnregisterComPlus" | "SelfUnregModules"
            | "UnregisterTypeLibraries" | "RemoveODBC" | "UnregisterFonts" | "RemoveRegistryValues"
            | "UnregisterClassInfo" | "UnregisterExtensionInfo" | "UnregisterProgIdInfo"
            | "UnregisterMIMEInfo" | "RemoveIniValues" | "RemoveShortcuts" | "RemoveEnvironmentStrings"
            | "RemoveDuplicateFiles" | "RemoveFiles" | "RemoveFolders" | "CreateFolders" | "MoveFiles"
            | "InstallFiles" | "PatchFiles" | "DuplicateFiles" | "BindImage" | "CreateShortcuts"
            | "RegisterClassInfo" | "RegisterExtensionInfo" | "RegisterProgIdInfo" | "RegisterMIMEInfo"
            | "WriteRegistryValues" | "WriteIniValues" | "WriteEnvironmentStrings" | "RegisterFonts"
            | "InstallODBC" | "RegisterTypeLibraries" | "SelfRegModules" | "RegisterComPlus"
            | "InstallServices" | "MsiConfigureServices" | "StartServices" | "RegisterUser"
            | "RegisterProduct" | "PublishComponents" | "MsiPublishAssemblies" | "PublishFeatures"
            | "PublishProduct"
    )
}

/// Live steps up to the last immediate DLL action before the script runs,
/// without those in `done`, and the names of the actions among them that the
/// session decides about. Everything in between has to be known to change
/// nothing yet.
///
/// Not every package allows that for the whole script: a condition can depend
/// on what a search found. The steps before the first change remain then, and
/// the planner deals with the actions behind it.
pub(super) fn before_files<'a>(
    db: &'a Streams,
    options: &super::options::Options,
    done: &[&str],
    fresh: impl Fn(&str) -> Option<bool>,
) -> Option<(Vec<Live<'a>>, Vec<&'a str>)> {
    live_steps(db, options, done, &fresh, true).or_else(|| live_steps(db, options, done, &fresh, false))
}

fn live_steps<'a>(
    db: &'a Streams,
    options: &super::options::Options,
    done: &[&str],
    fresh: &impl Fn(&str) -> Option<bool>,
    whole: bool,
) -> Option<(Vec<Live<'a>>, Vec<&'a str>)> {
    let none = Some((Vec::new(), Vec::new()));
    let Some(table) = db.get("!CustomAction") else {
        return none;
    };
    let pool = strings(db)?;
    let actions = index(db, &pool, table)?;
    let steps = ordered_steps(db, &pool)?;
    let count = actions.len();
    let field = |row, col| pool.get(word(table, 2 * (col * count + row))?).copied();
    let at = |name| steps.iter().position(|s| s.name == name && s.order > 0);
    let first = if whole { at("CostFinalize") } else { None };
    let Some(start) = first.or_else(|| at("InstallInitialize")) else {
        return none;
    };
    // The script runs at the first of these actions, or a part of it changes something.
    let runs = |name: &str| matches!(name, "InstallExecute" | "InstallExecuteAgain" | "InstallFinalize");
    let changes = |name: &str| {
        matches!(name, "ProcessComponents" | "CreateFolders" | "InstallFiles"
            | "RemoveFiles" | "RemoveRegistryValues" | "WriteRegistryValues")
    };
    let end = steps[start..]
        .iter()
        .position(|s| runs(s.name) || !whole && changes(s.name))
        .map_or(steps.len(), |i| start + i);
    let is_dll = |s: &super::sequence::Step| {
        matches!(actions.get(s.name), Some(&(kind, 0, _))
            if prefix_dll(kind) || (whole && kind == 65))
            && !super::lifecycle::hook(s.name)
            && !super::native_image::action(s.name)
    };
    let known = |s: &super::sequence::Step| super::sequence::first_condition(db, &pool, s.condition);
    let Some(last) = steps[..end]
        .iter()
        .enumerate()
        .rposition(|(i, s)| i >= start && is_dll(s) && known(s) == Some(true))
    else {
        return none;
    };
    if !fresh(product_code(db, &pool)?)? {
        return None;
    }
    let empty = |key: &str| db.get(key).is_none_or(|t| t.is_empty());
    let (mut plan, mut names) = (Vec::new(), Vec::new());
    // Whether a DLL action may have changed any property.
    let mut touched = steps[..start].iter().any(|s| is_dll(s) && done.contains(&s.name));
    let cost = at("CostFinalize");
    let groups = continue_group::orders(db, &pool, table, &actions, &steps)?;
    if conditional_tail::conflict(&steps, &groups, options) { return None; }
    let last = if let Some(cost) = first {
        conditional_tail::extend(db, &steps[..end], &actions, cost, last, &groups, known)
    } else { last };
    let mut completed = 0;
    for (i, step) in steps[..=last].iter().enumerate() {
        if i < completed { continue; }
        // A later live call must not replay an earlier, fully dispatched
        // group. Partial completion is still subject to the normal checks.
        if cost.is_some_and(|end| i < end) && step.order > 0
            && (i == 0 || steps[i - 1].order != step.order)
            && steps.get(i + 1).is_some_and(|s| s.order == step.order)
        {
            let end = steps.partition_point(|s| s.order <= step.order);
            let group = &steps[i..end];
            if group.iter().all(|s| done.contains(&s.name))
                && module_inputs(db, &pool, table, &actions, group)?
            {
                completed = end;
                continue;
            }
        }
        if step.order <= 0 || super::native_image::action(step.name) {
            continue;
        }
        let action = actions.get(step.name);
        if action.is_none() && writes_script(step.name) {
            continue;
        }
        let active = known(step).or_else(|| {
            (!touched).then(|| super::sequence::given_condition(db, &pool, options, step.condition))?
        });
        if active == Some(false) {
            continue;
        }
        for other in steps[i + 1..].iter().take_while(|s| s.order == step.order) {
            let standard = action.is_none() && !actions.contains_key(other.name);
            if !standard && !groups.contains(&step.order)
                && known(other) != Some(false)
                && !independent(&pool, table, &actions, step, other)?
            {
                return None;
            }
        }
        if done.contains(&step.name) {
            continue;
        }
        let live = conditional_tail::live(step, active, &groups);
        match (step.name, action) {
            // The planner adds deferred actions to the script.
            (_, Some(&(kind, 0, _))) if kind & 1024 != 0 => (),
            (_, Some(&(19, 0, _))) if i < start => (),
            (_, Some(&(19, 0, _))) => {
                names.push(step.name);
                plan.push(live);
            }
            // The planner needs to know the value of an assignment.
            (_, Some(_)) if active.is_none() && !is_dll(step) => return None,
            (_, Some((51, 0, _))) => plan.push(live),
            (_, Some(&(35, 0, row))) if unused_directory(db, &pool, field(row, 2)?)? => (),
            (_, Some(&(kind, 0, row))) if super::sequence::immediate_dll(kind) => {
                validate_dll(db, &pool, table, count, row)?;
                if i >= start {
                    names.push(step.name);
                }
                touched = true;
                plan.push(live);
            }
            _ if active.is_none() => return None,
            (
                "AppSearch" | "LaunchConditions" | "ValidateProductID" | "CostInitialize"
                | "FileCost" | "CostFinalize",
                None,
            ) => plan.push(live),
            ("IsolateComponents", None) if empty("!IsolatedComponent") => (),
            ("CCPSearch" | "RMCCPSearch", None) if empty("!CCPSearch") => (),
            ("SetODBCFolders", None) if empty("!ODBCDriver") => (),
            // The worker has already dealt with the source and with related products.
            (
                "FindRelatedProducts" | "RemoveExistingProducts" | "MigrateFeatureStates"
                | "ResolveSource" | "InstallValidate" | "InstallInitialize"
                | "AllocateRegistrySpace",
                None,
            ) => (),
            _ => return None,
        }
    }
    (plan.len() <= 128).then_some((plan, names))
}

// A terminal callback belongs to one outcome, never to the ordinary
// prefix or deferred script. The PE host selects that outcome on exit.
pub(super) fn terminal(db: &Streams) -> Option<[Option<&str>; 4]> {
    let pool = strings(db)?;
    let steps = ordered_steps(db, &pool)?;
    terminals(db, &pool, &steps)
}

pub(super) fn terminals<'a>(
    db: &Streams,
    pool: &[&'a str],
    steps: &[super::sequence::Step<'a>],
) -> Option<[Option<&'a str>; 4]> {
    let mut result = [None; 4];
    if !steps.iter().any(|s| s.order <= 0) {
        return Some(result);
    }
    let table = db.get("!CustomAction")?;
    let actions = index(db, pool, table)?;
    for step in steps.iter().filter(|s| s.order <= 0) {
        if !(-4..=-1).contains(&step.order) || !step.condition.is_empty() {
            return None;
        }
        if builtin(step.name) {
            return None;
        }
        let slot = &mut result[(-step.order - 1) as usize];
        if slot.replace(step.name).is_some() {
            return None;
        }
        let &(1, 0, row) = actions.get(step.name)? else {
            return None;
        };
        validate_dll(db, pool, table, actions.len(), row)?;
    }
    Some(result)
}

// Two unconditional property assignments with the same sequence number give
// one result in either order unless one of them reads or sets the other's.
fn independent(
    pool: &[&str],
    table: &[u8],
    actions: &Actions,
    a: &super::sequence::Step,
    b: &super::sequence::Step,
) -> Option<bool> {
    let count = actions.len();
    let field = |row, col| pool.get(word(table, 2 * (col * count + row))?).copied();
    let mut sides = [("", ""); 2];
    for (side, step) in sides.iter_mut().zip([a, b]) {
        let Some(&(51, 0, row)) = actions.get(step.name) else {
            return Some(false);
        };
        if !matches!(step.condition.trim(), "" | "1") {
            return Some(false);
        }
        *side = (field(row, 2)?, field(row, 3)?);
    }
    let [(key, value), (other, text)] = sides;
    // A nested reference could spell any name.
    let reads = |text: &str, key: &str| {
        text.split('[').skip(1).any(|part| match part.split_once(']') {
            Some((name, _)) => name == key,
            None => true,
        })
    };
    Some(key != other && !reads(value, other) && !reads(text, key))
}

#[cfg(test)]
pub(super) fn early(db: &Streams) -> Option<Vec<&str>> {
    early_for(db, &Default::default(), |_| None)
}

#[cfg(test)]
pub(super) fn early_for<'a>(
    db: &'a Streams,
    options: &super::options::Options,
    fresh: impl FnOnce(&str) -> Option<bool>,
) -> Option<Vec<&'a str>> {
    early_plan(db, options, fresh).map(|(names, _)| names)
}

pub(super) fn early_plan<'a>(
    db: &'a Streams,
    options: &super::options::Options,
    fresh: impl FnOnce(&str) -> Option<bool>,
) -> Option<(Vec<&'a str>, BTreeMap<&'a str, &'a str>)> {
    let mut stops = BTreeMap::new();
    let Some(table) = db.get("!CustomAction") else {
        return Some((Vec::new(), stops));
    };
    let pool = strings(db)?;
    let actions = index(db, &pool, table)?;
    let ordered = ordered_steps(db, &pool)?;
    let end = ordered
        .iter()
        .position(|s| s.name == "CostFinalize" && s.order > 0)?;
    let Some(last) = ordered[..end]
        .iter()
        .rposition(|s| {
            s.order > 0
                && matches!(actions.get(s.name), Some(&(kind, 0, _)) if prefix_dll(kind))
                // Actions for maintenance do not extend the prefix.
                && super::sequence::given_condition(db, &pool, options, s.condition) != Some(false)
        })
    else {
        return Some((Vec::new(), stops));
    };
    // No action may be dispatched while its order relative to costing
    // or another prefix action is ambiguous, including at the boundary.
    // Assignments that do not depend on each other have no order to lose.
    let rows = order_rows(db, &pool, table, &actions, &ordered)?;
    for (i, step) in rows.iter().enumerate() {
        if step.order > ordered[last].order { break; }
        if step.order <= 0 { continue; }
        for other in rows[i + 1..].iter().take_while(|s| s.order == step.order) {
            if !independent(&pool, table, &actions, step, other)? {
                return None;
            }
        }
    }
    let mut plan = Vec::new();
    let mut is_new = Some(fresh);
    let mut called_dll = false;
    for step in &ordered[..=last] {
        if step.order <= 0 {
            continue;
        }
        // Product validation reads ProductID and PIDKEY from the live
        // session. Leave key handling to the standard MSI action.
        if step.name == "ValidateProductID" {
            if actions.contains_key(step.name) || !step.condition.is_empty() {
                return None;
            }
            plan.push(step.name);
            continue;
        }
        // A DLL can change the input of an error action. Evaluate it at
        // its original position, even when the initial value was false.
        if called_dll && matches!(actions.get(step.name), Some((19, 0, _))) {
            if step.name == "LaunchConditions" { return None; }
            stops.insert(step.name, step.condition);
            plan.push(step.name);
            continue;
        }
        // Only resolve installation state against the local product cache.
        // Never infer it from a caller-supplied property.
        match step.condition.trim() {
            "0" => continue,
            "" | "1" => (),
            condition
                if condition.eq_ignore_ascii_case("Not Installed")
                    || condition == "Installed" =>
            {
                if let Some(check) = is_new.take() {
                    if !check(product_code(db, &pool)?)? {
                        return None;
                    }
                }
                // An action for maintenance only.
                if condition == "Installed" {
                    continue;
                }
            }
            condition => {
                let active = super::sequence::first_condition(db, &pool, condition)?;
                if let Some(check) = is_new.take() {
                    if !check(product_code(db, &pool)?)? {
                        return None;
                    }
                }
                if !active {
                    continue;
                }
            }
        }
        let empty = |key: &str| db.get(key).is_none_or(|t| t.is_empty());
        match (step.name, actions.get(step.name)) {
            // The worker refuses packages with related products beforehand.
            ("FindRelatedProducts", None) => (),
            // The worker records this name as a successful standard action.
            ("LaunchConditions", Some(_)) => return None,
            ("LaunchConditions", None) if empty("!LaunchCondition") => (),
            // The preview has no DLL writes. Run the same check in the live
            // session before any DLL can change its inputs.
            ("LaunchConditions", None) if step.condition.is_empty() && !called_dll => {
                plan.push(step.name);
            }
            ("AppSearch", None) => plan.push(step.name),
            // MsiInstallProduct starts a fresh execute-only session. Each
            // FirstSequence action occurs once in this ordered sequence.
            (_, Some((51, 0, _))) => plan.push(step.name),
            (_, Some(&(kind, 0, row))) if super::sequence::immediate_dll(kind) => {
                // Check the whole prefix before starting an asynchronous
                // server. The PE host resolves the actual export at load time.
                validate_dll(db, &pool, table, actions.len(), row)?;
                called_dll = true;
                plan.push(step.name);
            }
            _ => return None,
        }
    }
    (plan.len() <= 128).then_some((plan, stops))
}

#[cfg(test)]
mod tests {
    use super::*;
    // Tables are given as columns of texts, numbers follow a "#".
    pub(super) fn sample(tables: &[(&str, &[&[&str]])]) -> Streams {
        let mut db = Streams::new();
        let (mut pool, mut data, mut ids) = (vec![0; 4], Vec::new(), Vec::new());
        for (name, columns) in tables {
            let mut out = Vec::new();
            for text in columns.iter().flat_map(|c| c.iter()) {
                let word = if let Some(n) = text.strip_prefix('#') {
                    n.parse::<u16>().unwrap() ^ 0x8000
                } else if text.is_empty() {
                    0
                } else {
                    if !ids.contains(text) {
                        pool.extend_from_slice(&(text.len() as u16).to_le_bytes());
                        pool.extend_from_slice(&1u16.to_le_bytes());
                        data.extend_from_slice(text.as_bytes());
                        ids.push(*text);
                    }
                    ids.iter().position(|t| t == text).unwrap() as u16 + 1
                };
                out.extend_from_slice(&word.to_le_bytes());
            }
            db.insert(String::from("!") + name, out);
        }
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db
    }

    #[test]
    fn module_inputs_are_not_replayed_by_a_later_live_call() {
        let package = |source: &str, active: &str| sample(&[
            ("Property", &[&["ProductCode"], &["{11111111-2222-3333-4444-555555555555}"]]),
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["Alias", "Call", "Later"], &["#51", "#321", "#1"],
                &["SystemFolder.11111111_1111_1111_1111_111111111111", source, "Lib"],
                &["[SystemFolder]", "Entry", "Next"], &["", "", "", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &["Alias", "Call", "CostFinalize", "Later"], &["", active, "", ""],
                &["#31", "#31", "#1000", "#1100"],
            ]),
        ]);
        let db = package("Lib", "1");
        let done = early(&db).unwrap();
        assert_eq!(done, ["Alias", "Call"]);
        let live = |done: &[&str]| live_steps(&db, &Default::default(), done, &|_| Some(true), true);
        let (plan, names) = live(&done).unwrap();
        assert_eq!(names, ["Later"]);
        assert_eq!(plan.iter().map(|s| s.name).collect::<Vec<_>>(), ["CostFinalize", "Later"]);
        assert!(live(&["Alias"]).is_none());
        let disabled = package("Missing", "0");
        let pool = strings(&disabled).unwrap();
        assert!(super::super::sequence::steps(&disabled, &pool, &Default::default()).is_some());
        assert!(early(&package("Missing", "1")).is_none());
    }

    #[test]
    fn module_inputs_preserve_table_order_before_one_call() {
        let first = "SystemFolder.11111111_1111_1111_1111_111111111111";
        let second = "System64Folder.22222222_2222_2222_2222_222222222222";
        let package = |names: [&str; 4], key: &str, value: &str, kind: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["A", "B", "Run"], &["#51", "#51", kind], &[first, key, "Lib"],
                &["[SystemFolder]", value, "Entry"], &["", "", "", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &names, &["", "", "", ""], &["#31", "#31", "#31", "#1000"],
            ]),
        ]);
        let order = ["B", "A", "Run", "CostFinalize"];
        let value = "[System64Folder]";
        let db = package(order, second, value, "#321");
        assert_eq!(early(&db).unwrap(), ["B", "A", "Run"]);
        let pool = strings(&db).unwrap();
        let plan = super::super::sequence::steps(&db, &pool, &Default::default()).unwrap();
        assert_eq!(plan.iter().map(|s| s.name).collect::<Vec<_>>(), order);
        for bad in [
            package(["Run", "A", "B", "CostFinalize"], second, value, "#321"),
            package(order, first, "[SystemFolder]", "#321"),
            package(order, second, "[SystemFolder]", "#321"),
            package(order, "System64Folder", value, "#321"),
            package(order, second, value, "#193"),
            package(order, second, value, "#1"),
        ] {
            assert!(early(&bad).is_none());
            assert!(super::super::sequence::steps(&bad, &strings(&bad).unwrap(), &Default::default()).is_none());
        }
    }

    #[test]
    fn disabled_dll_does_not_hide_an_active_sequence_tie() {
        let package = |left: &str, middle: &str, right: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["A", "B", "C"], &["#321", "#1", "#1"], &["Lib", "Lib", "Lib"],
                &["Set", "Cancel", "Verify"], &["", "", "", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &["A", "B", "C", "CostFinalize"], &[left, middle, right, ""],
                &["#31", "#31", "#31", "#1000"],
            ]),
        ]);
        for (conds, expected) in [(("1", "0", "0"), "A"), (("0", "0", "1"), "C")] {
            let db = package(conds.0, conds.1, conds.2);
            let pool = strings(&db).unwrap();
            assert_eq!(ordered_steps(&db, &pool).unwrap().len(), 4);
            assert_eq!(early(&db).unwrap(), [expected]);
            let plan = super::super::sequence::steps(&db, &pool, &Default::default()).unwrap();
            assert_eq!(plan.len(), 4);
        }
        let db = package("1", "0", "0");
        let mut pool = strings(&db).unwrap();
        let hidden = pool.iter().position(|name| *name == "B").unwrap();
        pool[hidden] = "InstallInitialize";
        let plan = super::super::sequence::steps(&db, &pool, &Default::default()).unwrap();
        assert_eq!(plan[1].name, "InstallInitialize");
        for right in ["1", "UNKNOWN"] {
            let db = package("1", "0", right);
            assert!(early(&db).is_none());
            assert!(super::super::sequence::steps(&db, &strings(&db).unwrap(), &Default::default()).is_none());
        }
    }

    #[test]
    fn early_product_validation_preserves_call_order() {
        let package = |order: &str, condition: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["Set", "Check"], &["#1", "#1"], &["Lib", "Lib"],
                &["Set", "Verify"], &["", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &["Set", "ValidateProductID", "Check", "CostFinalize"],
                &["", condition, "", ""], &["#31", order, "#33", "#1000"],
            ]),
        ]);
        assert_eq!(early(&package("#32", "")).unwrap(), ["Set", "ValidateProductID", "Check"]);
        assert_eq!(early(&package("#34", "")).unwrap(), ["Set", "Check"]);
        assert!(early(&package("#31", "")).is_none());
        assert!(early(&package("#32", "Flag")).is_none());
        let collision = sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[&["ValidateProductID"], &["#1"], &["Lib"], &["Set"], &["", ""]]),
            ("InstallExecuteSequence", &[
                &["ValidateProductID", "CostFinalize"], &["", ""], &["#30", "#1000"],
            ]),
        ]);
        assert!(early(&collision).is_none());
    }

    #[test]
    fn early_stop_uses_live_properties_only_after_a_dll() {
        let package = |order: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["Set", "Stop", "Verify"], &["#1", "#19", "#1"],
                &["Lib", "", "Lib"], &["Set", "Blocked", "Verify"], &["", "", "", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &["Set", "Stop", "Verify", "CostFinalize"],
                &["", "Flag = 7", "", ""], &["#31", order, "#33", "#1000"],
            ]),
        ]);
        let db = package("#32");
        let (names, stops) = early_plan(&db, &Default::default(), |_| None).unwrap();
        assert_eq!(names, ["Set", "Stop", "Verify"]);
        assert_eq!(stops.get("Stop"), Some(&"Flag = 7"));
        assert!(early(&package("#30")).is_none());
        assert!(early(&package("#31")).is_none());
        assert_eq!(early(&package("#34")).unwrap(), ["Set", "Verify"]);
    }

    #[test]
    fn early_launch_checks_run_before_dll_property_changes() {
        let package = |order: &str, condition: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["Produce", "Consume"], &["#1", "#1"], &["Lib", "Lib"],
                &["Set", "Verify"], &["", "", "", ""],
            ]),
            ("LaunchCondition", &[&["NOT Flag"], &["Blocked"]]),
            ("InstallExecuteSequence", &[
                &["Produce", "Consume", "LaunchConditions", "CostFinalize"],
                &["", "", condition, ""], &["#31", "#33", order, "#1000"],
            ]),
        ]);
        let db = package("#30", "");
        assert_eq!(early(&db).unwrap(), ["LaunchConditions", "Produce", "Consume"]);
        assert!(early(&package("#32", "")).is_none());
        assert!(early(&package("#30", "1")).is_none());
        assert!(early(&package("#31", "")).is_none());
        let collision = sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[&["LaunchConditions"], &["#1"], &["Lib"], &["Set"], &["", ""]]),
            ("InstallExecuteSequence", &[
                &["LaunchConditions", "CostFinalize"], &["", ""], &["#30", "#1000"],
            ]),
        ]);
        assert!(early(&collision).is_none());
    }

    #[test]
    fn continue_before_a_required_dll_preserves_the_property_producer() {
        let package = |source: &str, condition: &str, order: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["Produce", "Consume"], &["#65", "#1"], &[source, "Lib"],
                &["Set", "Verify"], &["", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &["Consume", "Produce", "CostFinalize"], &["", condition, ""],
                &["#32", order, "#1000"],
            ]),
        ]);
        assert_eq!(early(&package("Lib", "1", "#31")).unwrap(), ["Produce", "Consume"]);
        assert_eq!(early(&package("Lib", "0", "#31")).unwrap(), ["Consume"]);
        assert_eq!(early(&package("Lib", "1", "#33")).unwrap(), ["Consume"]);
        assert!(early(&package("Missing", "1", "#31")).is_none());
        assert!(early(&package("Lib", "UNKNOWN", "#31")).is_none());
        assert!(early(&package("Lib", "1", "#32")).is_none());
    }

    #[test]
    fn first_sequence_continue_preserves_dll_order_and_validation() {
        let package = |kind: &str, source: &str, condition: &str| sample(&[
            ("Binary", &[&["Lib"], &[""]]),
            ("CustomAction", &[
                &["Set", "Run"], &["#307", kind], &["PROP", source],
                &["text", "Entry"], &["", "", "", ""],
            ]),
            ("InstallExecuteSequence", &[
                &["Set", "Run", "CostFinalize"], &["", condition, ""], &["#50", "#60", "#1000"],
            ]),
        ]);
        assert_eq!(early(&package("#321", "Lib", "1")).unwrap(), ["Set", "Run"]);
        assert!(early(&package("#321", "Lib", "0")).unwrap().is_empty());
        assert!(early(&package("#321", "Missing", "1")).is_none());
        assert!(!super::super::sequence::immediate_dll(449)); // Async + FirstSequence + Continue
    }

    #[test]
    fn first_sequence_property_precedes_costing() {
        use super::super::sequence::{cost, preview};
        let package = |kind: &str, position: &str, condition: &str, extra: &str| sample(&[
            ("Directory", &[&["TARGETDIR"], &[""], &["SourceDir"]]),
            ("CustomAction", &[&["Set"], &[kind], &["MODERN"], &["TRUE"], &[extra, ""]]),
            ("Component", &[&["Test"], &[""], &["TARGETDIR"], &["#0"], &["NOT MODERN"], &[""]]),
            ("InstallExecuteSequence", &[
                &["Set", "CostFinalize"], &[condition, ""], &[position, "#1000"],
            ]),
        ]);
        let options = Default::default();
        for kind in ["#51", "#307"] {
            let db = package(kind, "#797", "VersionNT>=602", "");
            assert_eq!(preview(&db).unwrap().components, [("Test", Some(false))]);
            assert_eq!(cost(&db, &options, true).unwrap().components, [("Test", Some(false))]);
            let skipped = package(kind, "#797", "VersionNT<602", "");
            assert_eq!(cost(&skipped, &options, true).unwrap().components, [("Test", None)]);
            let late = package(kind, "#1001", "VersionNT>=602", "");
            assert_eq!(preview(&late).unwrap().components, [("Test", None)]);
        }
        // OncePerProcess, combined flags and non-null ExtendedType remain unsupported.
        for (kind, extra) in [("#563", ""), ("#371", ""), ("#307", "#1")] {
            assert!(cost(&package(kind, "#797", "1", extra), &options, true).is_none());
        }
    }

    #[test]
    fn actions_before_the_first_change() {
        const CODE: &str = "{11111111-2222-3333-4444-555555555555}";
        let steps = ["InstallInitialize", "Set", "Skip", "Run", "InstallFiles", "After"];
        let sample = |second: &str, kind: &str| {
            sample(&[
                ("Property", &[&["ProductCode"], &[CODE]]),
                ("Binary", &[&["Lib"], &[""]]),
                (
                    "CustomAction",
                    &[
                        &["Set", "Skip", "Run", "After"],
                        &[kind, "#1", "#1", "#1"],
                        &["PROP", "Lib", "Lib", "Lib"],
                        &["text", "Entry", "Entry", "Entry"],
                        &["", "", "", "", "", "", "", ""],
                    ],
                ),
                (
                    "InstallExecuteSequence",
                    &[
                        &[steps[0], second, steps[2], steps[3], steps[4], steps[5]],
                        &["", "", "Installed", "Not Installed", "", ""],
                        &["#1500", "#1501", "#1502", "#1503", "#4000", "#4100"],
                    ],
                ),
            ])
        };
        let db = sample("Set", "#51");
        let options = Default::default();
        let live = |name| Live { name, condition: None, require_no_remove: false };
        // The files of "After" are not there before the script runs either.
        let expected = || (vec![live("Set"), live("Run"), live("After")], vec!["Run", "After"]);
        assert_eq!(before_files(&db, &options, &[], |_| Some(true)), Some(expected()));
        let db = sample("Set", "#307");
        assert_eq!(before_files(&db, &options, &[], |_| Some(true)), Some(expected()));
        let rest = before_files(&db, &options, &["Set"], |_| Some(true)).unwrap().0;
        assert_eq!(rest, [live("Run"), live("After")]);
        assert!(before_files(&db, &options, &[], |_| Some(false)).is_none());
        // An unknown step in front of the action could change something.
        assert!(before_files(&sample("Unknown", "#51"), &options, &[], |_| Some(true)).is_none());
    }

    #[test]
    fn a_search_leaves_the_steps_before_the_first_change() {
        const CODE: &str = "{11111111-2222-3333-4444-555555555555}";
        let sample = |change: &str, kind: &str| {
            sample(&[
                ("Property", &[&["ProductCode"], &[CODE]]),
                ("AppSearch", &[&["FOUND"], &["Sig"]]),
                ("Binary", &[&["Lib"], &[""]]),
                ("CustomAction", &[
                    &["Set", "Late"], &["#51", kind], &["PROP", "Lib"], &["[FOUND]", "Entry"], &["", "", "", ""],
                ]),
                ("InstallExecuteSequence", &[
                    &["AppSearch", "Set", "CostFinalize", "InstallInitialize", change, "Late", "InstallFinalize"],
                    &["", "FOUND AND NOT PROP", "", "", "", "", ""],
                    &["#50", "#51", "#1000", "#1500", "#4000", "#4100", "#6600"],
                ]),
            ])
        };
        let options = Default::default();
        // Nothing has to run before the files, so nobody needs to know FOUND.
        let db = sample("InstallFiles", "#1");
        assert_eq!(before_files(&db, &options, &[], |_| Some(true)), Some((vec![], vec![])));
        // One whose result does not matter can wait as well.
        let free = sample("InstallValidate", "#65");
        assert_eq!(before_files(&free, &options, &[], |_| Some(true)), Some((vec![], vec![])));
        // The action runs before any change here and "Set" may matter to it.
        assert!(before_files(&sample("InstallValidate", "#1"), &options, &[], |_| Some(true)).is_none());
    }

    #[test]
    fn only_unreferenced_directories_can_move() {
        let db = sample(&[
            ("Directory", &[&["TARGETDIR", "Used", "Child", "Free"], &["", "TARGETDIR", "Used", "TARGETDIR"], &["a", "b", "c", "d"]]),
            ("Component", &[&["Cmp"], &["id"], &["Child"], &["#0"], &[""], &[""]]),
        ]);
        let pool = strings(&db).unwrap();
        for (key, free) in [("Child", false), ("Used", false), ("Free", true), ("Missing", false)] {
            assert_eq!(unused_directory(&db, &pool, key), Some(free), "{key}");
        }
    }

    #[test]
    fn conditions_of_a_first_installation() {
        let db = sample(&[("Property", &[&["PATCH"], &["set"]])]);
        let pool = strings(&db).unwrap();
        for (text, result) in [
            ("Not Installed", Some(true)),
            ("REMOVE=\"ALL\"", Some(false)),
            ("NOT REINSTALL AND NOT CCP_TEST", Some(true)),
            // The package itself gives the property a value.
            ("PATCH", None),
            ("OTHER", None),
        ] {
            assert_eq!(super::super::sequence::fresh_condition(&db, &pool, text), result, "{text}");
        }
    }

    #[test]
    fn terminal_callbacks_are_distinct_unconditional_dll_actions() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        for s in [
            "Success",
            "Cancel",
            "Fatal",
            "Suspend",
            "CostFinalize",
            "Bridge",
            "CleanUp",
            "AppSearch",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert("!Binary".into(), words(&[6, 0]));
        db.insert(
            "!CustomAction".into(),
            words(&[
                1, 2, 3, 4, 0x8001, 0x8001, 0x8001, 0x8001, 6, 6, 6, 6, 7, 7, 7, 7, 0, 0, 0, 0, 0,
                0, 0, 0,
            ]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[
                3, 1, 2, 4, 5, 0, 0, 0, 0, 0, 0x7ffd, 0x7fff, 0x7ffe, 0x7ffc, 0x8001,
            ]),
        );
        assert_eq!(
            terminal(&db).unwrap(),
            [
                Some("Success"),
                Some("Cancel"),
                Some("Fatal"),
                Some("Suspend")
            ]
        );
        assert!(early(&db).unwrap().is_empty());
        let mut shadow = db.clone();
        for table in ["!InstallExecuteSequence", "!CustomAction"] {
            shadow.get_mut(table).unwrap()[..2].copy_from_slice(&8u16.to_le_bytes());
        }
        assert!(terminal(&shadow).is_none());
        for (table, offset, value) in [
            ("!InstallExecuteSequence", 10, 0x7fff), // duplicate outcome
            ("!InstallExecuteSequence", 10, 0x7ffb), // -5
            ("!InstallExecuteSequence", 10, 0x8000), // zero
            ("!InstallExecuteSequence", 5, 1),       // condition
            ("!CustomAction", 4, 0x80c1),            // asynchronous
            ("!CustomAction", 4, 0x8101),            // FirstSequence
            ("!CustomAction", 4, 0x8033),            // property
            ("!CustomAction", 16, 1),                // extended type
            ("!CustomAction", 12, 0),                // missing export
            ("!Binary", 0, 1),                       // missing source
        ] {
            let mut bad = db.clone();
            bad.get_mut(table).unwrap()[2 * offset..2 * offset + 2]
                .copy_from_slice(&(value as u16).to_le_bytes());
            assert!(terminal(&bad).is_none(), "{table} {offset} {value}");
        }
    }

    #[test]
    fn equal_sequence_numbers_need_independent_assignments() {
        let step = |name, condition| super::super::sequence::Step { name, condition, order: 1 };
        let check = |key: usize, value: usize, condition| {
            let pool = ["", "A", "B", "KeyA", "KeyB", "[Root]", "[Root][KeyA]", "[[Root]]"];
            // Action, Type, Source and Target columns of two rows.
            let words = [1u16, 2, 0x8033, 0x8033, 3, key as u16, 5, value as u16, 0, 0, 0, 0];
            let table: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            let actions = [("A", (51, 0, 0)), ("B", (51, 0, 1))].into_iter().collect();
            let (a, b) = (step("A", ""), step("B", condition));
            let result = independent(&pool, &table, &actions, &a, &b);
            assert_eq!(result, independent(&pool, &table, &actions, &b, &a));
            result.unwrap()
        };
        assert!(check(4, 5, "") && check(4, 5, "1"));
        assert!(!check(3, 5, "")); // the same property
        assert!(!check(4, 6, "")); // reads the other one
        assert!(!check(4, 7, "")); // computed name
        assert!(!check(4, 5, "KeyA"));
    }

    #[test]
    #[ignore = "WXE_STREAM_MSI must be the trial MSI requiring InstallShield actions"]
    fn trial_cleanup_is_separate_from_startup() {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode_metadata(
            file.metadata().unwrap().len() as usize,
            |offset, buf| {
                file.seek(SeekFrom::Start(offset as u64)).ok()?;
                file.read_exact(buf).ok()
            },
        )
        .unwrap();
        assert_eq!(
            terminal(&db).unwrap(),
            [
                Some("ISCleanUpSuccess"),
                Some("ISCleanUpUserTerminate"),
                Some("ISCleanUpFatalExit"),
                Some("ISCleanUpSuspend"),
            ]
        );
        let prefix = early_for(&db, &Default::default(), |_| Some(true)).unwrap();
        assert!(prefix.contains(&"ISMsiServerStartup"));
        assert!(!prefix.iter().any(|a| a.starts_with("ISCleanUp")));
        assert_eq!(
            cost_prefix(&db, prefix.last().unwrap(), |_| Some(true)).unwrap(),
            [
                "AppSearch",
                "LaunchConditions",
                "ValidateProductID",
                "CostInitialize",
                "FileCost",
                "IsolateComponents",
                "CostFinalize",
                "SetARPINSTALLLOCATION",
            ]
        );
        assert!(cost_prefix(&db, prefix.last().unwrap(), |_| Some(false)).is_none());
    }

    #[test]
    fn cost_prefix_preserves_the_live_sequence_boundary() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        let code = "{11111111-2222-3333-4444-555555555555}";
        for s in [
            "Start",
            "FindRelatedProducts",
            "CCPSearch",
            "CostInitialize",
            "FileCost",
            "IsolateComponents",
            "CostFinalize",
            "SetLocation",
            "InstallInitialize",
            "ARPINSTALLLOCATION",
            "[Folder]",
            "Folder",
            "Not Installed",
            "ProductCode",
            code,
            "Other",
            "0",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert("!Property".into(), words(&[14, 15]));
        db.insert("!Directory".into(), words(&[12, 0, 12]));
        db.insert(
            "!CustomAction".into(),
            words(&[1, 8, 0x8001, 0x8033, 1, 10, 1, 11, 0, 0, 0, 0]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[
                1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0, 0, 0, 0, 0, 13, 0, 0x8001, 0x8002, 0x8003,
                0x8004, 0x8005, 0x8006, 0x8007, 0x8008, 0x8009,
            ]),
        );
        let fresh = |id: &str| Some(id == code);
        assert_eq!(
            cost_prefix(&db, "Start", fresh).unwrap(),
            [
                "CostInitialize",
                "FileCost",
                "IsolateComponents",
                "CostFinalize",
                "SetLocation"
            ]
        );
        let mut tied = db.clone();
        tied.insert("!CustomAction".into(), words(&[
            1, 8, 16, 0x8001, 0x8033, 0x8001, 1, 10, 1, 1, 11, 1, 0, 0, 0, 0, 0, 0,
        ]));
        for (init, allowed) in [(0x8009, true), (0x8008, false)] {
            tied.insert("!InstallExecuteSequence".into(), words(&[
                1, 2, 3, 4, 5, 6, 7, 8, 16, 9, 0, 0, 0, 0, 0, 0, 0, 13, 17, 0,
                0x8001, 0x8002, 0x8003, 0x8004, 0x8005, 0x8006, 0x8007, 0x8008, 0x8008, init,
            ]));
            assert_eq!(cost_prefix(&tied, "Start", fresh).is_some(), allowed);
        }
        assert!(cost_prefix(&db, "Start", |_| None).is_none());
        assert!(cost_prefix(&db, "Start", |_| Some(false)).is_none());
        assert!(cost_prefix(&db, "Other", fresh).is_none());
        for table in ["!Upgrade", "!CCPSearch", "!IsolatedComponent"] {
            let mut bad = db.clone();
            bad.insert(table.into(), vec![1]);
            assert!(cost_prefix(&bad, "Start", fresh).is_none(), "{table}");
        }
        for (table, offset, value) in [
            ("!InstallExecuteSequence", 16, 0),      // missing fresh condition
            ("!InstallExecuteSequence", 4, 16),      // unknown predecessor
            ("!InstallExecuteSequence", 26, 0x8008), // tie at end
            ("!InstallExecuteSequence", 21, 0x8006), // ambiguous cost order
            ("!Directory", 0, 16),                   // missing directory
            ("!CustomAction", 7, 12),                // literal instead of [key]
            ("!CustomAction", 10, 1),                // extended action type
            ("!Property", 1, 16),                    // invalid product code
        ] {
            let mut bad = db.clone();
            bad.get_mut(table).unwrap()[2 * offset..2 * offset + 2]
                .copy_from_slice(&(value as u16).to_le_bytes());
            assert!(
                cost_prefix(&bad, "Start", fresh).is_none(),
                "{table} {offset}"
            );
        }
        db.remove("!Property");
        db.get_mut("!CustomAction").unwrap()[10] = 16;
        assert!(cost_prefix(&db, "Start", |_| panic!()).unwrap().is_empty());
    }

    #[test]
    fn preflight_rejects_an_unsupported_predecessor() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        let code = "{11111111-2222-3333-4444-555555555555}";
        for s in [
            "First",
            "Second",
            "CostFinalize",
            "UnknownCondition",
            "ProductCode",
            code,
            "NOT Installed",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert("!Binary".into(), words(&[1, 0]));
        db.insert(
            "!CustomAction".into(),
            words(&[1, 2, 0x8033, 0x8001, 0, 1, 0, 2, 0, 0, 0, 0]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[2, 1, 3, 0, 0, 0, 0x8002, 0x8001, 0x8003]),
        );
        assert_eq!(early(&db).unwrap(), ["First", "Second"]);
        for order in [0x8001, 0x8003] {
            db.insert(
                "!InstallExecuteSequence".into(),
                words(&[2, 1, 3, 0, 0, 0, order, 0x8001, 0x8003]),
            );
            assert!(early(&db).is_none());
        }
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[2, 1, 3, 0, 4, 0, 0x8002, 0x8001, 0x8003]),
        );
        assert!(early(&db).is_none());
        db.insert("!Property".into(), words(&[5, 6]));
        db.insert(
            "!CustomAction".into(),
            words(&[1, 2, 0x80c1, 0x8101, 1, 1, 1, 2, 0, 0, 0, 0]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[2, 1, 3, 7, 0, 0, 0x8002, 0x8001, 0x8003]),
        );
        // A later condition must be settled before dispatching the server.
        assert!(early_for(&db, &Default::default(), |_| None).is_none());
        assert!(early_for(&db, &Default::default(), |_| Some(false)).is_none());
        assert_eq!(
            early_for(&db, &Default::default(), |id| Some(id == code)).unwrap(),
            ["First", "Second"]
        );
        db.get_mut("!CustomAction").unwrap()[10] = 2;
        assert!(early_for(&db, &Default::default(), |_| Some(true)).is_none());
        db.get_mut("!CustomAction").unwrap()[10] = 1;
        // Async without Continue requires waiting for a return code.
        db.get_mut("!CustomAction").unwrap()[4] = 0x81;
        assert!(early_for(&db, &Default::default(), |_| Some(true)).is_none());
    }
}

#[cfg(test)]
mod diagnostic;
