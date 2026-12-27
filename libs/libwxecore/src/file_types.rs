//! Which files a Windows program opens, as its installer has written it into
//! the registry: endings with their classes, `RegisteredApplications` and
//! `Applications\NAME.exe\SupportedTypes`.
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Names of keys and values come and go as in registry.c, with their mark.
pub trait Registry {
    fn keys(&self, path: &str) -> Vec<String>;
    fn values(&self, path: &str) -> Vec<String>;
    /// The text of a value
    fn text(&self, path: &str) -> Option<String>;
}

pub struct FileType {
    /// Windows path of the program, in small letters
    pub program: String,
    /// With its dot, in small letters
    pub ending: String,
    pub mime: String,
    /// What follows the program on its command line, such as `"%1"`
    pub arguments: String,
}

const MACHINE: &str = "800000026";
/// These always go to WXE itself.
const FIXED: [&str; 14] =
    [".exe", ".dll", ".msi", ".msp", ".msix", ".appx", ".lnk", ".bat", ".cmd", ".com", ".scr", ".sys", ".reg", ".cpl"];

/// See component() in registry.c
fn encode(name: &str) -> String {
    let mut out = String::new();
    for unit in name.encode_utf16() {
        match u8::try_from(unit).ok().map(|c| c.to_ascii_uppercase()) {
            Some(c) if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-') => out.push(c as char),
            Some(c) => out.push_str(&format!("~{c:04X}")),
            None => out.push_str(&format!("~{unit:04X}")),
        }
    }
    out
}

fn decode(name: &str) -> Option<String> {
    let mut units = Vec::new();
    let mut rest = name.get(1..)?;
    while let Some(c) = rest.chars().next() {
        let digits = match c {
            '~' => 4,
            '!' => 2,
            _ => {
                units.extend(c.encode_utf16(&mut [0; 2]).iter());
                rest = &rest[c.len_utf8()..];
                continue;
            }
        };
        units.push(u16::from_str_radix(rest.get(1..1 + digits)?, 16).ok()?);
        rest = &rest[1 + digits..];
    }
    String::from_utf16(&units).ok()
}

/// Takes a command line apart into the program and the rest. The installers of
/// some programs leave out the quotes around a path with spaces.
fn command(line: &str) -> Option<(String, &str)> {
    let line = line.trim();
    let (program, rest) = match line.strip_prefix('"') {
        Some(line) => line.split_once('"')?,
        None => line.split_at(line.to_ascii_lowercase().find(".exe")? + 4),
    };
    let mut program = program.to_lowercase();
    for (name, folder) in [
        ("%systemroot%", r"c:\windows"),
        ("%windir%", r"c:\windows"),
        ("%programfiles%", r"c:\program files"),
        ("%programfiles(x86)%", r"c:\program files (x86)"),
    ] {
        program = program.replace(name, folder);
    }
    program.ends_with(".exe").then_some((program, rest.trim()))
}

struct Reader<'a> {
    registry: &'a dyn Registry,
    classes: [String; 2],
    commands: BTreeMap<String, Option<(String, String)>>,
    found: Vec<FileType>,
}

impl Reader<'_> {
    /// The command that opens documents of a class, or files with a program
    fn command(&mut self, class: &str) -> Option<(String, String)> {
        if let Some(known) = self.commands.get(class) {
            return known.clone();
        }
        let result = self.classes.iter().find_map(|root| {
            let shell = format!("{root}/{class}/KSHELL");
            let verb = self.registry.text(&format!("{shell}/V")).unwrap_or_default();
            let verb = verb.split(',').next().unwrap_or("").trim();
            [verb, "open"].iter().filter(|verb| !verb.is_empty()).find_map(|verb| {
                let line = self.registry.text(&format!("{shell}/K{}/KCOMMAND/V", encode(verb)))?;
                command(&line).map(|(program, arguments)| (program, arguments.into()))
            })
        });
        self.commands.insert(class.into(), result.clone());
        result
    }

    fn add(&mut self, ending: &str, class: &str) {
        let ending = ending.to_lowercase();
        let plain = ending.strip_prefix('.').is_some_and(|name| {
            (1..=32).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+'))
        });
        if !plain || FIXED.contains(&ending.as_str()) {
            return;
        }
        let Some((program, arguments)) = self.command(class) else { return };
        if self.found.iter().any(|known| known.program == program && known.ending == ending) {
            return;
        }
        let mime = self
            .classes
            .iter()
            .find_map(|root| self.registry.text(&format!("{root}/K{}/VCONTENT~0020TYPE", encode(&ending))))
            .filter(|mime| mime.split_once('/').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) && !mime.contains([' ', '=', ';']))
            .unwrap_or_default();
        self.found.push(FileType { program, ending, mime, arguments });
    }
}

/// Everything the machine and this user (`80000001-…`) have
pub fn all(registry: &dyn Registry, user: &str) -> Vec<FileType> {
    let hives = [user, MACHINE];
    let classes = hives.map(|hive| format!("{hive}/KSOFTWARE/KCLASSES"));
    let mut reader = Reader { registry, classes: classes.clone(), commands: BTreeMap::new(), found: Vec::new() };
    for root in &classes {
        for key in registry.keys(root) {
            let Some(ending) = decode(&key).filter(|name| name.starts_with('.')) else { continue };
            let mut names: Vec<String> = registry.text(&format!("{root}/{key}/V")).into_iter().collect();
            names.extend(registry.values(&format!("{root}/{key}/KOPENWITHPROGIDS")).iter().filter_map(|name| decode(name)));
            for name in names.iter().filter(|name| !name.is_empty()) {
                reader.add(&ending, &format!("K{}", encode(name)));
            }
        }
        for key in registry.keys(&format!("{root}/KAPPLICATIONS")) {
            for ending in registry.values(&format!("{root}/KAPPLICATIONS/{key}/KSUPPORTEDTYPES")) {
                if let Some(ending) = decode(&ending) {
                    reader.add(&ending, &format!("KAPPLICATIONS/{key}"));
                }
            }
        }
    }
    for hive in hives {
        let list = format!("{hive}/KSOFTWARE/KREGISTEREDAPPLICATIONS");
        for name in registry.values(&list) {
            let Some(place) = registry.text(&format!("{list}/{name}")) else { continue };
            let place: Vec<String> = place.split('\\').filter(|part| !part.is_empty()).map(|part| format!("K{}", encode(part))).collect();
            let types = format!("{hive}/{}/KFILEASSOCIATIONS", place.join("/"));
            for value in registry.values(&types) {
                let class = registry.text(&format!("{types}/{value}")).filter(|class| !class.is_empty());
                if let (Some(ending), Some(class)) = (decode(&value), class) {
                    reader.add(&ending, &format!("K{}", encode(&class)));
                }
            }
        }
    }
    reader.found
}

/// The line `opens=` of a bundle without its name, see docs/file-types.md
pub fn opens(types: &[FileType], program: &str) -> String {
    const MOST: usize = 16 * 1024;
    let program = program.to_lowercase();
    let mut entries: Vec<String> = types
        .iter()
        .filter(|known| known.program == program)
        .map(|known| if known.mime.is_empty() { known.ending.clone() } else { format!("{}={}", known.ending, known.mime) })
        .collect();
    entries.sort();
    let mut out = String::new();
    for entry in &entries {
        if out.len() + entry.len() + 1 > MOST {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(entry);
    }
    out
}

/// The arguments that open `file` with `program`
pub fn arguments(types: &[FileType], program: &str, file: &str) -> String {
    let program = program.to_lowercase();
    let ending = file.rsplit(['/', '\\']).next().and_then(|name| name.rfind('.').map(|at| name[at..].to_lowercase())).unwrap_or_default();
    let known = types.iter().find(|known| known.program == program && known.ending == ending);
    let pattern = known.map_or("", |known| known.arguments.as_str());
    let mut out = String::new();
    let (mut rest, mut named) = (pattern, false);
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let sign = rest[at + 1..].chars().next();
        rest = &rest[at + 1 + sign.map_or(0, char::len_utf8)..];
        match sign {
            Some('1' | 'l' | 'L' | 'v' | 'V') => {
                let quoted = out.ends_with('"');
                out.push_str(&if quoted || !file.contains(' ') { String::from(file) } else { format!("\"{file}\"") });
                named = true;
            }
            Some('%') => out.push('%'),
            _ => {}
        }
    }
    out.push_str(rest);
    if !named {
        if !out.trim().is_empty() {
            out.push(' ');
        }
        out.push_str(&format!("\"{file}\""));
    }
    out.trim().into()
}
