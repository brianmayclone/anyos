//! Which entry below `CurrentVersion\Uninstall` belongs to a program. A name
//! proves nothing: the entry has to name the program itself, or a folder of
//! its own in which the program lies.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Paths and names of keys and values as in registry.c, with their mark.
pub trait Registry {
    fn keys(&self, path: &str) -> Vec<String>;
    fn text(&self, path: &str) -> Option<String>;
    fn number(&self, path: &str) -> Option<u32>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uninstaller {
    /// What the installer calls the program
    pub name: String,
    /// Windows path
    pub program: String,
    pub arguments: String,
}

/// What is known about the uninstaller of a program
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Found(Uninstaller),
    /// Nobody claims the program, so another source may know it.
    Nobody,
    /// Something claims it that must not be removed, or several do. Then no
    /// other source counts, since it could name the uninstaller of a neighbor.
    Unclear,
}

impl Answer {
    fn or_ask(self, next: impl FnOnce() -> Self) -> Self {
        if self == Self::Nobody { next() } else { self }
    }
}

/// For all users in both views of the registry
const MACHINE: [&str; 2] = ["800000026", "800000023"];
const LIST: &str = "KSOFTWARE/KMICROSOFT/KWINDOWS/KCURRENTVERSION/KUNINSTALL";
const MSIEXEC: &str = r"C:\Windows\System32\msiexec.exe";

/// An absolute path on drive C without quotes and with the two folders for
/// programs in place of their variables
fn path(text: &str) -> Option<String> {
    let mut text = text.trim().trim_matches('"').replace('/', "\\");
    for (name, folder) in [
        ("%programfiles%", r"C:\Program Files"),
        ("%programfiles(x86)%", r"C:\Program Files (x86)"),
        ("%programw6432%", r"C:\Program Files"),
    ] {
        if text.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name)) {
            text.replace_range(..name.len(), folder);
        }
    }
    let text = text.trim_end_matches('\\');
    let rest = text.strip_prefix(r"C:\").or_else(|| text.strip_prefix(r"c:\"))?;
    let clean = !rest.is_empty()
        && rest.split('\\').all(|part| !matches!(part, "" | "." | ".."))
        && !rest.contains(|c: char| c.is_control() || matches!(c, ':' | '"' | '%' | '*' | '?' | '<' | '>' | '|'));
    clean.then(|| text.into())
}

/// The same for comparisons
fn small(text: &str) -> Option<String> {
    path(text).map(|path| path.to_lowercase())
}

fn folder(path: &str) -> &str {
    path.rsplit_once('\\').map_or("", |(folder, _)| folder)
}

fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('\\'))
}

/// Whether a folder can belong to one program. Those that Windows shares
/// between all programs cannot.
fn own(folder: &str) -> bool {
    let parts: Vec<&str> = folder.split('\\').skip(1).collect();
    match parts.as_slice() {
        ["windows", ..] => false,
        ["program files" | "program files (x86)", name, ..] => *name != "common files",
        ["programdata", name, ..] => !matches!(*name, "microsoft" | "package cache"),
        ["users", _, "appdata", "local", "programs", _, ..] => true,
        ["users", _, "appdata", "local" | "roaming", name, ..] => !matches!(*name, "microsoft" | "temp" | "programs" | "package cache"),
        ["program files" | "program files (x86)" | "programdata"] | ["users", ..] | [] => false,
        _ => true,
    }
}

/// `{8 4 4 4 12}` out of the command line of Windows Installer
fn product(arguments: &str) -> Option<&str> {
    let from = arguments.find('{')?;
    let code = arguments.get(from..from + 38)?;
    let plain = code.ends_with('}')
        && code[1..37].bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() });
    plain.then_some(code)
}

/// Takes the command of an entry apart. Some installers leave out the quotes
/// around a path with spaces, so the first file that is there counts.
fn command(line: &str, there: &dyn Fn(&str) -> bool) -> Option<(String, String)> {
    let line = line.trim();
    let (program, arguments) = match line.strip_prefix('"') {
        Some(line) => line.split_once('"')?,
        None => {
            let lower = line.to_ascii_lowercase();
            let mut ends = lower.match_indices(".exe").map(|(at, _)| at + 4).filter(|end| matches!(lower.as_bytes().get(*end), None | Some(b' ')));
            let end = ends.find(|end| lower[..*end].ends_with("msiexec.exe") || path(&line[..*end]).is_some_and(|file| there(&file)))?;
            line.split_at(end)
        }
    };
    let lower = program.to_ascii_lowercase();
    if matches!(lower.as_str(), "msiexec.exe" | r"c:\windows\system32\msiexec.exe" | r"c:\windows\syswow64\msiexec.exe") {
        // Some entries name /I, which offers a choice that WXE does not have.
        return Some((MSIEXEC.into(), format!("/x {}", product(arguments)?)));
    }
    let program = path(program).filter(|file| {
        let small = file.to_lowercase();
        small.ends_with(".exe") && own(folder(&small)) && there(file)
    })?;
    Some((program, arguments.trim().into()))
}

/// How well an entry fits to a program, none if nothing connects the two
fn fits(target: &str, location: Option<String>, icon: Option<String>, uninstaller: &str) -> Option<usize> {
    if icon.as_deref() == Some(target) {
        return Some(usize::MAX);
    }
    // A place that the entry names counts more than that of its uninstaller:
    // games of Steam all name steam.exe.
    let place = match location {
        Some(place) => place,
        None if uninstaller.eq_ignore_ascii_case(MSIEXEC) => return None,
        None => folder(&uninstaller.to_lowercase()).into(),
    };
    (own(&place) && inside(target, &place)).then_some(place.len())
}

/// The entry for the program with this Windows path. `user` is the hive of the
/// account (`80000001-…`). Two entries that fit equally well are unclear.
pub fn find(registry: &dyn Registry, user: &str, target: &str, there: &dyn Fn(&str) -> bool) -> Answer {
    let Some(target) = small(target) else { return Answer::Unclear };
    // The best entry, none in place of one that cannot be used
    let mut best: Option<(usize, Option<Uninstaller>)> = None;
    let mut claimed = false;
    for hive in [user, MACHINE[0], MACHINE[1]] {
        let list = format!("{hive}/{LIST}");
        for key in registry.keys(&list) {
            let text = |name: &str| registry.text(&format!("{list}/{key}/V{name}")).filter(|text| !text.trim().is_empty());
            let set = |name: &str| registry.number(&format!("{list}/{key}/V{name}")).is_some_and(|value| value != 0);
            let line = text("UNINSTALLSTRING");
            let started = line.as_deref().and_then(|line| command(line, there));
            let program = started.as_ref().map_or("", |(program, _)| program);
            let icon = text("DISPLAYICON").and_then(|icon| small(icon.rsplit_once(',').filter(|(_, n)| n.trim().parse::<i32>().is_ok()).map_or(&icon, |(file, _)| file)));
            let score = fits(&target, text("INSTALLLOCATION").and_then(|place| small(&place)), icon, program);
            claimed |= score.is_some() || folder(&target) == folder(&program.to_lowercase());
            // Hidden parts of a program that has an entry of its own
            if set("SYSTEMCOMPONENT") || text("PARENTKEYNAME").is_some() {
                continue;
            }
            let Some(score) = score else { continue };
            let found = match (text("DISPLAYNAME"), started) {
                (Some(name), Some((program, arguments))) if !set("NOREMOVE") => Some(Uninstaller { name: name.trim().into(), program, arguments }),
                _ => None,
            };
            match &mut best {
                Some((known, _)) if *known > score => {}
                Some((known, other)) if *known == score => {
                    // The same entry shows up in both views of the registry.
                    let same = matches!((&*other, &found), (Some(a), Some(b)) if (&a.program, &a.arguments) == (&b.program, &b.arguments));
                    if !same {
                        *other = None;
                    }
                }
                _ => best = Some((score, found)),
            }
        }
    }
    match best {
        Some((_, Some(found))) => Answer::Found(found),
        Some(_) => Answer::Unclear,
        None if claimed => Answer::Unclear,
        None => Answer::Nobody,
    }
}

/// Asks the entries, then `package` for the product of Windows Installer, then
/// looks into the folder of the program. `name` is that of its shortcut.
pub fn choose(registry: &dyn Registry, user: &str, target: &str, name: &str, there: &dyn Fn(&str) -> bool, package: impl FnOnce() -> Answer) -> Option<Uninstaller> {
    let beside = || beside(target, there).map_or(Answer::Nobody, |program| Answer::Found(Uninstaller { name: name.into(), program, arguments: String::new() }));
    match find(registry, user, target, there).or_ask(package).or_ask(beside) {
        Answer::Found(found) => Some(found),
        _ => None,
    }
}

/// The uninstaller in the folder of the program, for one that made no entry.
/// The names are those of NSIS and Inno Setup.
fn beside(target: &str, there: &dyn Fn(&str) -> bool) -> Option<String> {
    let target = path(target)?;
    let place = folder(&target);
    if !own(&place.to_lowercase()) {
        return None;
    }
    ["uninstall.exe", "uninst.exe", "unins000.exe"].iter().map(|name| format!("{place}\\{name}")).find(|file| there(file))
}
