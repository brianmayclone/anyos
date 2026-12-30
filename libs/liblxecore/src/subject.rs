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

/// Parse the same whole path for the question and for the installer.
/// Only the operation may be named before the file has been read.
pub fn local_file<'a>(argv: &[&str], raw: &'a str) -> Option<&'a str> {
    if !matches!(argv, ["pkg", "install", ..]) {
        return None;
    }
    let path = raw.split_once(" install ")?.1.trim().trim_matches('"');
    (!path.is_empty()).then_some(path)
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
        assert_eq!(local_file(&args, "pkg install /tmp/my file.deb"), Some("/tmp/my file.deb"));
        assert_eq!(local_file(&args, r#"--with-setup pkg install "/tmp/my file.deb""#), Some("/tmp/my file.deb"));
        assert_eq!(local_file(&["pkg", "install"], "pkg install "), None);
        assert_eq!(local_file(&["pkg", "install", "\"\""], "pkg install \"\""), None);
        assert_eq!(local_file(&["pkg", "remove"], "pkg remove install file"), None);
        let apt = ["apt", "install", "local", "deb"];
        assert_eq!(local_file(&apt, "apt install local deb"), None);
        assert_eq!(of(&apt), "install local deb");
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
