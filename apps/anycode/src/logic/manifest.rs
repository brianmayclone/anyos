//! Reads and changes the dependencies in a Cargo.toml. Everything else in the
//! file stays as it is, also comments and features.
use alloc::{format, string::String, vec::Vec};
use core::ops::Range;

pub const SECTIONS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Registry,
    Folder,
    Git,
    /// The version is in the Cargo.toml of the workspace.
    Workspace,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    /// Name in the program.
    pub name: String,
    /// Name in the registry.
    pub package: String,
    pub version: String,
    pub source: Source,
    /// Index into `SECTIONS`.
    pub section: usize,
}

struct Item {
    name: String,
    section: usize,
    /// The whole lines.
    lines: Range<usize>,
    value: Range<usize>,
}

/// Steps through text outside of strings and comments.
fn plain(text: &str, mut each: impl FnMut(usize, u8) -> bool) {
    let bytes = text.as_bytes();
    let (mut i, mut quote) = (0, 0u8);
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == b'\\' && quote == b'"' {
                i += 1;
            } else if b == quote || b == b'\n' {
                quote = 0;
            }
        } else if b == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        } else {
            if !each(i, b) {
                return;
            }
            if b == b'"' || b == b'\'' {
                quote = b;
            }
        }
        i += 1;
    }
}

fn depth(text: &str) -> i32 {
    let mut depth = 0;
    plain(text, |_, b| {
        depth += match b {
            b'[' | b'{' => 1,
            b']' | b'}' => -1,
            _ => 0,
        };
        true
    });
    depth
}

fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(|c| c == '"' || c == '\'')
}

/// The text between the quotes at the start.
fn string(text: &str) -> Option<Range<usize>> {
    let start = text.len() - text.trim_start().len();
    let quote = text[start..].chars().next().filter(|c| "\"'".contains(*c))?;
    let end = text[start + 1..].find(quote)?;
    Some(start + 1..start + 1 + end)
}

/// The value after `key =` in a table.
fn field(text: &str, key: &str) -> Option<usize> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let (bytes, mut found) = (text.as_bytes(), None);
    plain(text, |i, _| {
        let fits = text.get(i..).is_some_and(|t| t.starts_with(key)) && (i == 0 || !word(bytes[i - 1]));
        if fits {
            let rest = &text[i + key.len()..];
            if let Some(value) = rest.trim_start_matches([' ', '\t']).strip_prefix('=') {
                found = Some(text.len() - value.len());
            }
        }
        found.is_none()
    });
    found
}

fn text_field(text: &str, key: &str) -> Option<Range<usize>> {
    let at = field(text, key)?;
    string(&text[at..]).map(|r| r.start + at..r.end + at)
}

fn items(content: &str) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let mut section = None;
    let mut table = false;
    let mut at = 0;
    while at < content.len() {
        let line_end = |from: usize| content[from..].find('\n').map_or(content.len(), |n| from + n + 1);
        let (start, mut end) = (at, line_end(at));
        let line = content[start..end].trim();
        at = end;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            let name = line.split('#').next().unwrap_or("").trim().trim_matches(['[', ']']);
            section = SECTIONS.iter().position(|s| *s == name);
            table = false;
            let part = SECTIONS.iter().enumerate().find_map(|(i, s)| Some((i, name.strip_prefix(s)?.strip_prefix('.')?)));
            if let Some((index, name)) = part {
                table = true;
                out.push(Item { name: unquoted(name).into(), section: index, lines: start..end, value: end..end });
            }
            continue;
        }
        while end < content.len() && depth(&content[start..end]) > 0 {
            end = line_end(end);
        }
        at = end;
        if table {
            if let Some(item) = out.last_mut() {
                item.lines.end = end;
                item.value.end = end;
            }
            continue;
        }
        let Some((section, eq)) = section.zip(content[start..end].find('=')) else { continue };
        let key = content[start..start + eq].trim();
        let quoted = key.starts_with(['"', '\'']);
        match key.split_once('.').filter(|_| !quoted) {
            // `name.workspace = true`, possibly more than one line.
            Some((name, rest)) => {
                let value = end - content[start..end].trim_start().len() + (key.len() - rest.len());
                match out.last_mut().filter(|i| i.name == name.trim() && i.section == section && i.lines.end == start) {
                    Some(item) => (item.lines.end, item.value.end) = (end, end),
                    None => out.push(Item { name: name.trim().into(), section, lines: start..end, value: value..end }),
                }
            }
            None => out.push(Item { name: unquoted(key).into(), section, lines: start..end, value: start + eq + 1..end }),
        }
    }
    out
}

/// Where the version is written.
fn version(content: &str, item: &Item) -> Option<Range<usize>> {
    let value = &content[item.value.clone()];
    let range = string(value).or_else(|| text_field(value, "version"))?;
    Some(range.start + item.value.start..range.end + item.value.start)
}

pub fn entries(content: &str) -> Vec<Entry> {
    let read = |item: &Item| {
        let value = &content[item.value.clone()];
        let simple = string(value).is_some();
        let has = |key| !simple && field(value, key).is_some();
        let source = match () {
            _ if has("path") => Source::Folder,
            _ if has("git") => Source::Git,
            _ if has("workspace") => Source::Workspace,
            _ => Source::Registry,
        };
        let package = (!simple).then(|| text_field(value, "package")).flatten().map(|r| String::from(&value[r]));
        Entry {
            name: item.name.clone(),
            package: package.unwrap_or_else(|| item.name.clone()),
            version: version(content, item).map(|r| String::from(&content[r])).unwrap_or_default(),
            source,
            section: item.section,
        }
    };
    items(content).iter().map(read).collect()
}

/// None if it is there already.
pub fn add(content: &str, section: usize, name: &str, version: &str) -> Option<String> {
    let all = items(content);
    if all.iter().any(|i| i.section == section && i.name == name) {
        return None;
    }
    let line = format!("{name} = \"{version}\"\n");
    let title = format!("[{}]", SECTIONS[section]);
    let (mut at, mut place, mut inside) = (0, None, false);
    for text in content.split_inclusive('\n') {
        at += text.len();
        let text = text.trim();
        if text.starts_with('[') && !text.starts_with("[\"") {
            inside = text.split('#').next().unwrap_or("").trim() == title;
        }
        if inside && !text.is_empty() {
            place = Some(at);
        }
    }
    let mut out = String::from(content);
    let place = place.unwrap_or_else(|| {
        let gap = if out.is_empty() || out.ends_with("\n\n") { "" } else if out.ends_with('\n') { "\n" } else { "\n\n" };
        out.push_str(&format!("{gap}{title}\n"));
        out.len()
    });
    if !out[..place].ends_with('\n') {
        out.insert(place, '\n');
        out.insert_str(place + 1, &line);
    } else {
        out.insert_str(place, &line);
    }
    Some(out)
}

pub fn set_version(content: &str, section: usize, name: &str, new: &str) -> Option<String> {
    let all = items(content);
    let item = all.iter().find(|i| i.section == section && i.name == name)?;
    let mut out = String::from(content);
    out.replace_range(version(content, item)?, new);
    Some(out)
}

pub fn remove(content: &str, section: usize, name: &str) -> Option<String> {
    let all = items(content);
    let item = all.iter().find(|i| i.section == section && i.name == name)?;
    let mut out = String::from(content);
    out.replace_range(item.lines.clone(), "");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "[package]\nname = \"x\"\nversion = \"0.1.0\"\n\n[dependencies]\n# kept\nserde = { version = \"1.0\", features = [\n  \"derive\", # version = \"9\"\n] }\nlog = \"0.4\" # note\nlocal = { path = \"../local\", version = \"2\" }\nshared.workspace = true\nre = { package = \"regex\", version = \"1\" }\n\n[dependencies.tokio]\nversion = \"1.2\"\nfeatures = [\"full\"]\n\n[dev-dependencies]\nlog = \"0.3\"\n\n[profile.release]\nopt-level = 3\n";

    #[test]
    fn all_forms_are_read() {
        let all = entries(FILE);
        let short: Vec<_> = all.iter().map(|e| (e.name.as_str(), e.package.as_str(), e.version.as_str(), e.source, e.section)).collect();
        assert_eq!(
            short,
            [
                ("serde", "serde", "1.0", Source::Registry, 0),
                ("log", "log", "0.4", Source::Registry, 0),
                ("local", "local", "2", Source::Folder, 0),
                ("shared", "shared", "", Source::Workspace, 0),
                ("re", "regex", "1", Source::Registry, 0),
                ("tokio", "tokio", "1.2", Source::Registry, 0),
                ("log", "log", "0.3", Source::Registry, 1),
            ]
        );
    }

    #[test]
    fn a_new_version_keeps_the_rest() {
        let new = set_version(FILE, 0, "serde", "2.0").unwrap();
        assert_eq!(new, FILE.replace("version = \"1.0\"", "version = \"2.0\""));
        assert_eq!(set_version(FILE, 0, "tokio", "3").unwrap(), FILE.replace("\"1.2\"", "\"3\""));
        assert_eq!(set_version(FILE, 1, "log", "0.4").unwrap(), FILE.replace("\"0.3\"", "\"0.4\""));
        assert!(set_version(FILE, 0, "shared", "1").is_none());
    }

    #[test]
    fn removing_takes_all_lines() {
        let new = remove(FILE, 0, "serde").unwrap();
        assert!(new.contains("# kept\nlog = \"0.4\" # note\n") && !new.contains("derive"));
        let new = remove(FILE, 0, "tokio").unwrap();
        assert!(new.contains("version = \"1\" }\n\n\n[dev-dependencies]") && !new.contains("full"));
        assert!(remove(FILE, 2, "log").is_none());
    }

    #[test]
    fn new_ones_go_to_their_section() {
        assert!(add(FILE, 0, "log", "1").is_none());
        let new = add(FILE, 0, "rand", "0.9").unwrap();
        assert!(new.contains("version = \"1\" }\nrand = \"0.9\"\n\n[dependencies.tokio]"));
        let new = add(FILE, 2, "cc", "1").unwrap();
        assert!(new.ends_with("opt-level = 3\n\n[build-dependencies]\ncc = \"1\"\n"));
        assert_eq!(add("[dependencies]", 0, "a", "1").unwrap(), "[dependencies]\na = \"1\"\n");
    }
}
