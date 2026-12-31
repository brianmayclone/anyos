//! What a question for an administrator is about: the packages a command of
//! `lxe` changes, after the word `install` or `remove`. The kernel lets only
//! plain package names through.
use alloc::{format, string::String, vec::Vec};

/// The kernel takes 63 characters.
const LIMIT: usize = 63;

fn package(name: &str) -> bool {
    name.len() > 1
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
}

#[derive(Debug, PartialEq, Eq)]
pub struct LocalFile<'a> {
    pub path: &'a str,
    pub expected: Option<&'a str>,
}

/// The dialog and installer use the same path. A requested package name
/// is a constraint on the file, never a verified identity for the dialog.
pub fn local_file<'a>(argv: &[&str], raw: &'a str) -> Option<LocalFile<'a>> {
    if !matches!(argv, ["pkg", "install" | "install-for", ..]) {
        return None;
    }
    // Count only leading options. Repeated command words inside a path
    // are part of the filename, including any consecutive spaces.
    let mut path = raw.trim_start();
    for _ in 0..raw.split_ascii_whitespace().count().checked_sub(argv.len())? + 2 {
        path = path.split_once(|c: char| c.is_ascii_whitespace())?.1.trim_start();
    }
    let expected = if argv[1] == "install-for" {
        let (name, rest) = path.split_once(|c: char| c.is_ascii_whitespace())?;
        if !package(name) || name.len() > 128 {
            return None;
        }
        path = rest;
        Some(name)
    } else {
        None
    };
    let path = path.trim().trim_matches('"');
    (!path.is_empty()).then_some(LocalFile { path, expected })
}

/// Empty if the names would not tell everything.
/// The question is then a general one.
pub fn of(argv: &[&str]) -> String {
    let (verb, named): (&str, Vec<&str>) = match argv {
        // `lxe apt` reads options the same way: it passes over all of them.
        ["apt", rest @ ..] => {
            let mut words = rest.iter().copied().filter(|arg| !arg.starts_with('-'));
            match words.next() {
                Some(verb @ ("install" | "remove")) => (verb, words.collect()),
                _ => return String::new(),
            }
        }
        ["desktop-install", name] => ("install", [*name].into()),
        ["desktop-remove", name] => ("remove", [*name].into()),
        [name @ ("blender" | "libreoffice" | "gimp"), "--setup"] => ("install", [*name].into()),
        _ => return String::new(),
    };
    if named.is_empty() || !named.iter().all(|name| package(name)) {
        return String::new();
    }
    let mut text = String::from(verb);
    for (i, name) in named.iter().enumerate() {
        let left = named.len() - i - 1;
        let more = if left > 0 { format!(" +{left}") } else { String::new() };
        if text.len() + 1 + name.len() + more.len() > LIMIT {
            return if i > 0 { format!("{text} +{}", left + 1) } else { String::new() };
        }
        text.push(' ');
        text.push_str(name);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_package_paths_are_separate_from_package_names() {
        let args = ["pkg", "install", "/tmp/my", "file.deb"];
        assert_eq!(local_file(&args, "pkg install /tmp/my file.deb"), Some(LocalFile { path: "/tmp/my file.deb", expected: None }));
        assert_eq!(local_file(&args, r#"--with-setup pkg install "/tmp/my file.deb""#), Some(LocalFile { path: "/tmp/my file.deb", expected: None }));
        assert_eq!(local_file(&["pkg", "install"], "pkg install "), None);
        assert_eq!(local_file(&["pkg", "install", "\"\""], "pkg install \"\""), None);
        assert_eq!(local_file(&["pkg", "remove"], "pkg remove install file"), None);
        let apt = ["apt", "install", "local", "deb"];
        assert_eq!(local_file(&apt, "apt install local deb"), None);
        assert_eq!(of(&apt), "install local deb");
    }

    #[test]
    fn selected_package_keeps_the_whole_path() {
        let raw = "--progress pkg\tinstall-for\texample.app /tmp/my  install-for file.deb";
        let args: Vec<_> = raw.split_ascii_whitespace().skip(1).collect();
        assert_eq!(local_file(&args, raw), Some(LocalFile {
            expected: Some("example.app"), path: "/tmp/my  install-for file.deb",
        }));
        for raw in ["pkg install-for wrong/name /tmp/a.deb", "pkg install-for example.app",
                    "pkg install-for /tmp/a.deb", "pkg install-for example.app \"\""] {
            let args: Vec<_> = raw.split_ascii_whitespace().collect();
            assert_eq!(local_file(&args, raw), None);
        }
    }

    #[test]
    fn names_the_packages() {
        assert_eq!(of(&["apt", "install", "-y", "krita"]), "install krita");
        assert_eq!(of(&["apt", "remove", "-y", "blender", "python3-numpy"]), "remove blender python3-numpy");
        assert_eq!(of(&["apt", "-q", "install", "krita", "--yes"]), "install krita");
        assert_eq!(of(&["desktop-install", "code"]), "install code");
        assert_eq!(of(&["desktop-remove", "code"]), "remove code");
        assert_eq!(of(&["gimp", "--setup"]), "install gimp");
    }

    #[test]
    fn stays_general_when_a_name_says_too_little() {
        for argv in [
            &["apt", "install", "-y", "krita", "/tmp/other.deb"][..],
            &["apt", "install", "Krita is safe"],
            &["apt", "upgrade"],
            &["toolchain", "install"],
            &["gimp"],
            &["apt", "remove"],
            &[],
        ] {
            assert_eq!(of(argv), "", "{argv:?}");
        }
        let long = "a".repeat(64);
        assert_eq!(of(&["apt", "install", &long]), "");
    }

    #[test]
    fn counts_what_does_not_fit() {
        let names: Vec<String> = (10..40).map(|i| format!("package-{i}")).collect();
        let mut argv: Vec<&str> = ["apt", "install"].into();
        argv.extend(names.iter().map(String::as_str));
        let text = of(&argv);
        assert!(text.len() <= LIMIT && text.starts_with("install package-10 package-11 "), "{text}");
        let shown = text.split(' ').filter(|word| word.starts_with("package-")).count();
        assert!(text.ends_with(&format!(" +{}", 30 - shown)), "{text}");
    }
}
