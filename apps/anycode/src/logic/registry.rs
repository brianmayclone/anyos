//! What the public registries for Rust and Node.js answer.
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Registry {
    Crates,
    Npm,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub name: String,
    pub version: String,
    pub about: String,
    pub downloads: u64,
}

fn encoded(words: &str) -> String {
    let mut out = String::new();
    for b in words.trim().bytes().take(100) {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// One line without control characters.
fn line(value: &Value) -> String {
    let text = value.as_str().unwrap_or("");
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ")
}

impl Registry {
    pub fn title(self) -> &'static str {
        match self {
            Self::Crates => "crates.io",
            Self::Npm => "npm",
        }
    }

    pub fn search(self, words: &str) -> String {
        let words = encoded(words);
        match self {
            Self::Crates => format!("https://crates.io/api/v1/crates?per_page=25&q={words}"),
            Self::Npm => format!("https://registry.npmjs.org/-/v1/search?size=25&text={words}"),
        }
    }

    /// None if the answer is not one of the registry.
    pub fn found(self, text: &str) -> Option<Vec<Found>> {
        let answer = Value::parse(text).ok()?;
        let read = |entry: &Value| {
            let (package, downloads) = match self {
                Self::Crates => (entry, &entry["recent_downloads"]),
                Self::Npm => (&entry["package"], &entry["downloads"]["monthly"]),
            };
            let version = match self {
                Self::Crates => newest(entry),
                Self::Npm => line(&package["version"]),
            };
            let name = line(&package["name"]);
            let safe = valid(&name) && numbers(&version).is_some();
            safe.then(|| Found { name, version, about: line(&package["description"]), downloads: downloads.as_i64().unwrap_or(0).max(0) as u64 })
        };
        let list = answer[if self == Self::Crates { "crates" } else { "objects" }].as_array()?;
        Some(list.iter().filter_map(read).collect())
    }

    /// Requests for the newest versions, each with the names it answers.
    pub fn newest(self, names: &[String]) -> Vec<(String, Vec<String>)> {
        match self {
            Self::Crates => names
                .chunks(20)
                .map(|names| {
                    let mut address = String::from("https://crates.io/api/v1/crates?per_page=20");
                    for name in names {
                        address.push_str(&format!("&ids%5B%5D={}", encoded(name)));
                    }
                    (address, names.to_vec())
                })
                .collect(),
            Self::Npm => names
                .iter()
                .map(|name| (format!("https://registry.npmjs.org/-/package/{}/dist-tags", encoded(name)), [name.clone()].into()))
                .collect(),
        }
    }

    pub fn versions(self, names: &[String], text: &str) -> Vec<(String, String)> {
        let Ok(answer) = Value::parse(text) else { return Vec::new() };
        let all: Vec<(String, String)> = match self {
            Self::Crates => answer["crates"].as_array().map_or(Vec::new(), |l| l.iter().map(|c| (line(&c["name"]), newest(c))).collect()),
            Self::Npm => names.iter().take(1).map(|n| (n.clone(), line(&answer["latest"]))).collect(),
        };
        all.into_iter().filter(|(_, v)| numbers(v).is_some()).collect()
    }
}

fn newest(entry: &Value) -> String {
    let stable = line(&entry["max_stable_version"]);
    if stable.is_empty() { line(&entry["newest_version"]) } else { stable }
}

/// Names go into project files, so they must not hold anything else.
pub fn valid(name: &str) -> bool {
    !name.is_empty() && name.len() <= 214 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.@/~".contains(&b))
}

/// The numbers of a version and how many were given.
fn numbers(version: &str) -> Option<([u64; 3], usize)> {
    let core = version.split(['-', '+']).next()?;
    let mut out = [0; 3];
    let mut count = 0;
    for part in core.split('.') {
        *out.get_mut(count)? = part.parse().ok()?;
        count += 1;
    }
    version.bytes().all(|b| b.is_ascii_alphanumeric() || b"-+.".contains(&b)).then_some((out, count))
}

/// Whether `newest` is newer than all that `wanted` allows. Ranges that are
/// more complicated count as wanted that way.
pub fn outdated(registry: Registry, wanted: &str, newest: &str) -> bool {
    let wanted = wanted.trim();
    let mark = wanted.chars().next().filter(|c| "^~=".contains(*c));
    let Some((from, count)) = numbers(wanted.trim_start_matches(['^', '~', '=', 'v', ' '])) else { return false };
    let Some((new, _)) = numbers(newest) else { return false };
    if new <= from {
        return false;
    }
    // How many of the numbers have to be the same.
    let same = match mark {
        Some('~') => count.min(2),
        Some('=') => count,
        None if registry == Registry::Npm => count,
        _ => (from.iter().position(|n| *n != 0).unwrap_or(2) + 1).min(count),
    };
    new[..same] != from[..same]
}

/// The new version, written the way the old one was.
pub fn renewed(wanted: &str, newest: &str) -> String {
    let mark: String = wanted.trim().chars().take_while(|c| "^~=".contains(*c)).collect();
    format!("{mark}{newest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_count_only_outside_the_range() {
        for (wanted, newest, crates, npm) in [
            ("1.0", "1.9.3", false, true),
            ("1.0.5", "1.9.3", false, true),
            ("^1.0.5", "1.9.3", false, false),
            ("^1.0.5", "2.0.0", true, true),
            ("0.4", "0.5.1", true, true),
            ("0.0.3", "0.0.4", true, true),
            ("~1.2.3", "1.3.0", true, true),
            ("~1.2.3", "1.2.9", false, false),
            ("=1.2.3", "1.2.4", true, true),
            ("2.0.0", "1.9.0", false, false),
            ("*", "3.0.0", false, false),
            ("latest", "3.0.0", false, false),
            (">=1, <3", "4.0.0", false, false),
        ] {
            assert_eq!(outdated(Registry::Crates, wanted, newest), crates, "{wanted} {newest}");
            assert_eq!(outdated(Registry::Npm, wanted, newest), npm, "{wanted} {newest}");
        }
        assert_eq!(renewed("^1.0.5", "2.0.0"), "^2.0.0");
        assert_eq!(renewed("0.4", "0.5.1"), "0.5.1");
    }

    #[test]
    fn answers_are_read() {
        let text = r#"{"crates":[{"name":"json","max_stable_version":"0.12.4","newest_version":"0.13.0-a","recent_downloads":25,"description":"JSON\n in Rust"},{"name":"bad\"name","newest_version":"1.0.0"}]}"#;
        let found = Registry::Crates.found(text).unwrap();
        assert_eq!(found, [Found { name: "json".into(), version: "0.12.4".into(), about: "JSON in Rust".into(), downloads: 25 }]);
        assert_eq!(Registry::Crates.versions(&[], text)[0], ("json".into(), "0.12.4".into()));
        let text = r#"{"objects":[{"downloads":{"monthly":943584265},"package":{"name":"@types/express","version":"5.0.6"}}]}"#;
        let found = Registry::Npm.found(text).unwrap();
        assert_eq!((found[0].name.as_str(), found[0].downloads), ("@types/express", 943584265));
        assert!(Registry::Npm.found("<html>").is_none());
        let names = ["@a/b".into()];
        assert_eq!(Registry::Npm.newest(&names)[0].0, "https://registry.npmjs.org/-/package/%40a%2Fb/dist-tags");
        assert_eq!(Registry::Npm.versions(&names, r#"{"latest":"2.1.0"}"#), [("@a/b".into(), "2.1.0".into())]);
    }
}
