//! Projects that Gradle builds. Its files are programs, so only what everybody
//! writes in the same way is read here. Nothing touches the window or runs.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::json::Value;

use super::{java::Read, lsp, workspace::LINUX};
use crate::util::path;

const ROOT: &str = "/opt/gradle";
/// Mark a project. The first two name it and its modules.
pub const MANIFESTS: [&str; 4] = ["settings.gradle", "settings.gradle.kts", "build.gradle", "build.gradle.kts"];

pub fn installed() -> bool {
    path::exists(&format!("{LINUX}{ROOT}/bin/gradle"))
}

/// What the language server is told about Gradle. It would load another one.
pub fn options(allowed: bool, android: bool) -> Value {
    // Its server would stay for hours.
    let mut arguments = String::from("-Dorg.gradle.daemon.idletimeout=180000");
    if android {
        // The language server asks the plugin for Android in the old way, which
        // version 9 only offers on request.
        arguments.push_str(" -Pandroid.newDsl=false -Pandroid.builder.sdkDownload=false");
    }
    lsp::object(&[
        ("enabled", Value::Bool(allowed)),
        ("wrapper", lsp::object(&[("enabled", Value::Bool(false))])),
        ("home", ROOT.into()),
        ("java", lsp::object(&[("home", format!("{}/jdk", super::java::ROOT).as_str().into())])),
        ("arguments", arguments.as_str().into()),
    ])
}

/// The file that names the project and its modules.
pub fn settings(root: &str, read: Read) -> Option<String> {
    MANIFESTS[..2].iter().find_map(|name| read(&path::join(root, name)))
}

/// The text without comments. Texts in quotes can hold their marks.
fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && rest.starts_with("//") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
            continue;
        }
        if quote.is_none() && rest.starts_with("/*") {
            rest = rest.find("*/").map_or("", |end| &rest[end + 2..]);
            continue;
        }
        match quote {
            Some(open) if c == open || c == '\n' => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// A text in quotes at the start and what follows.
fn quoted(text: &str) -> Option<(&str, &str)> {
    let mark = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    text[1..].split_once(mark)
}

/// `rootProject.name = "shop"`.
pub fn name(settings: &str) -> Option<String> {
    let text = without_comments(settings);
    let rest = text.split_once("rootProject.name")?.1.trim_start().strip_prefix('=')?;
    quoted(rest.trim_start()).map(|(name, _)| String::from(name)).filter(|name| !name.is_empty())
}

/// The folders in `include 'core', ':app:web'`. Every folder on the way to a
/// module is one, too.
pub fn modules(settings: &str) -> Vec<String> {
    let text = without_comments(settings);
    let mut found: Vec<String> = Vec::new();
    for (at, word) in text.match_indices("include") {
        let part_of_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        let rest = &text[at + word.len()..];
        if text[..at].ends_with(part_of_word) || rest.starts_with(part_of_word) {
            continue;
        }
        let mut rest = rest.trim_start().trim_start_matches('(').trim_start();
        while let Some((name, after)) = quoted(rest) {
            let parts: Vec<&str> = name.trim_matches(':').split([':', '/']).collect();
            // Others would lie outside of the project or are only known to Gradle.
            if !parts.iter().any(|p| matches!(*p, "" | "." | "..") || p.contains(['$', '\\'])) {
                for end in 1..=parts.len() {
                    let folder = parts[..end].join("/");
                    if !found.contains(&folder) {
                        found.push(folder);
                    }
                }
            }
            let Some(next) = after.trim_start().strip_prefix(',') else { break };
            rest = next.trim_start();
        }
    }
    found
}

/// Whether one of these texts builds something for Android.
pub fn for_android<'a>(mut texts: impl Iterator<Item = &'a str>) -> bool {
    texts.any(|text| {
        let text = without_comments(text);
        ["com.android.application", "com.android.library", "libs.plugins.android"].iter().any(|id| text.contains(id))
    })
}

pub fn is_android(root: &str) -> bool {
    let read = super::java::read;
    let modules = super::java::modules(root, &read);
    let files = modules.iter().flat_map(|module| {
        let folder = if module.is_empty() { String::from(root) } else { path::join(root, module) };
        MANIFESTS.map(|name| path::join(&folder, name))
    });
    let texts: Vec<String> = files.filter_map(|file| read(&file)).collect();
    for_android(texts.iter().map(String::as_str))
}

/// "/p/A.java:13: error: cannot find symbol". Files of Gradle can have a
/// column, too.
pub fn problem(line: &str) -> Option<(&str, u32, u32, &str, bool)> {
    let (place, message, warning) = match line.split_once(": error: ") {
        Some((place, message)) => (place, message, false),
        None => line.split_once(": warning: ").map(|(place, message)| (place, message, true))?,
    };
    let end = [".java:", ".gradle:", ".gradle.kts:"].iter().find_map(|ending| Some(place.find(ending)? + ending.len() - 1))?;
    let mut numbers = place[end + 1..].split(':').map(str::parse);
    let number = numbers.next()?.ok()?;
    let column = numbers.next().map_or(Some(1), Result::ok)?;
    Some((&place[..end], number, column, message.trim(), warning))
}

/// Files that build a new program.
pub fn new_manifests(name: &str) -> Vec<(&'static str, String)> {
    vec![
        ("build.gradle", include_str!("../../templates/java/build.gradle").into()),
        ("settings.gradle", format!("rootProject.name = '{name}'\n")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_settings() {
        let groovy = "// include 'no'\nrootProject.name = 'shop' /* x */\ninclude 'core', ':app:web',\n  \"tools\"\nincludeBuild '../other'\nsettings.include ':x$y', ':..:up'\n";
        assert_eq!(name(groovy).as_deref(), Some("shop"));
        assert_eq!(modules(groovy), ["core", "app", "app/web", "tools"]);
        let kotlin = "dependencyResolutionManagement { repositories { maven(\"https://a.b/c\") } }\nrootProject.name = \"my-shop\"\ninclude(\":core\", \"app\")\ninclude(\"last\")\n";
        assert_eq!(name(kotlin).as_deref(), Some("my-shop"));
        assert_eq!(modules(kotlin), ["core", "app", "last"]);
        assert_eq!((name(""), modules("include")), (None, vec![]));
    }

    #[test]
    fn knows_android() {
        assert!(for_android(["plugins { id 'com.android.application' version '9.0' }"].into_iter()));
        assert!(!for_android(["plugins { id 'java' }", "// com.android.library"].into_iter()));
    }

    #[test]
    fn reads_problems() {
        assert_eq!(problem("/p/A.java:5: error: ';' expected"), Some(("/p/A.java", 5, 1, "';' expected", false)));
        assert_eq!(problem("/p/A.java:5: warning: [removal] x"), Some(("/p/A.java", 5, 1, "[removal] x", true)));
        assert_eq!(problem("/p/build.gradle.kts:9:3: error: Unresolved"), Some(("/p/build.gradle.kts", 9, 3, "Unresolved", false)));
        assert_eq!(problem("/p/build.gradle:7: error: Could not"), Some(("/p/build.gradle", 7, 1, "Could not", false)));
        assert_eq!(problem("a.cpp:5:3: error: x"), None);
        assert_eq!(problem("Main.java: error: x"), None);
    }
}
