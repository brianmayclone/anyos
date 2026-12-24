//! Which packages go when an application is removed.
//!
//! LXE remembers the packages that it installed only because others depend on
//! them. These go with the last package that needs them. Everything else,
//! such as the base system and packages asked for by name, stays.
use alloc::{collections::BTreeMap, collections::BTreeSet, string::String, vec::Vec};

pub(crate) struct Installed {
    pub name: String,
    /// One entry per dependency, with its alternatives.
    pub needs: Vec<Vec<String>>,
    pub provides: Vec<String>,
    /// Installed only as a dependency.
    pub auto: bool,
}

/// Packages that programs need in LXE without naming them. `uses` tells
/// whether a package is or will be installed.
pub(crate) fn support(uses: impl Fn(&str) -> bool) -> Vec<&'static str> {
    // Minimal roots lack Debian's Essential packages and the recommended
    // helper packages that supply GTK loaders and the Mesa GLX vendor.
    let mut support = Vec::new();
    if uses("libx11-6") {
        support.extend([
            "base-files",
            "libc-bin",
            "coreutils",
            "sed",
            "dash",
            "bash",
            "fontconfig",
            "fonts-dejavu-core",
        ]);
    }
    let gtk2 = uses("libgtk2.0-0");
    let gtk = gtk2 || uses("libgtk-3-0") || uses("libgtk-4-1");
    let qt = uses("libqt5gui5") || uses("libqt6gui6");
    if gtk || qt {
        support.push("adwaita-icon-theme");
    }
    // A session bus is needed for Qt applications that register their
    // main instance before showing a window. The user launcher already
    // starts one per display when the daemon is present.
    if qt && (uses("libqt5dbus5") || uses("libqt6dbus6")) {
        support.push("dbus-daemon");
    }
    if gtk {
        support.extend([
            "libgdk-pixbuf2.0-bin",
            "shared-mime-info",
            "librsvg2-common",
            "libglib2.0-bin",
            // Settings of the desktop that programs read without naming
            // this package, for example GNOME Text Editor.
            "gsettings-desktop-schemas",
        ]);
    }
    if gtk2 {
        support.push("gtk2-engines-pixbuf");
    }
    if uses("libgl1") || uses("libglx0") {
        support.extend(["libgl1-mesa-dri", "libglx-mesa0"]);
    }
    // Kdenlive reports these at every start if they are missing.
    if uses("kdenlive") {
        support.extend(["mediainfo", "frei0r-plugins"]);
    }
    support
}

/// The packages to remove for `targets`. Fails with the name of a package
/// that still needs the first target. Further targets stay if needed.
pub(crate) fn plan<'a>(
    installed: &'a [Installed],
    targets: &[&str],
) -> Result<BTreeSet<&'a str>, String> {
    let mut providers: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, package) in installed.iter().enumerate() {
        providers.entry(&package.name).or_default().push(i);
        for name in package.provides.iter().filter(|name| **name != package.name) {
            providers.entry(name).or_default().push(i);
        }
    }
    let find = |name: &str| installed.iter().position(|p| p.name == name);
    let matching = |group: &[String]| -> Vec<usize> {
        group.iter().filter_map(|name| providers.get(name.as_str())).flatten().copied().collect()
    };
    let first = targets.first().and_then(|name| find(name)).ok_or_else(String::new)?;

    // Everything below the targets that came as a dependency.
    let mut removed = alloc::vec![false; installed.len()];
    let mut open: Vec<usize> = targets.iter().filter_map(|name| find(name)).collect();
    open.extend(
        support(|name| find(name).is_some())
            .into_iter()
            .filter_map(find)
            .filter(|&i| installed[i].auto),
    );
    while let Some(i) = open.pop() {
        if core::mem::replace(&mut removed[i], true) {
            continue;
        }
        for group in &installed[i].needs {
            open.extend(matching(group).into_iter().filter(|&j| installed[j].auto && !removed[j]));
        }
    }

    // Take back what a remaining package needs.
    loop {
        let mut back: Vec<(usize, &str)> = Vec::new();
        for (i, package) in installed.iter().enumerate().filter(|(i, _)| !removed[*i]) {
            for group in &package.needs {
                let found = matching(group);
                if found.iter().all(|&j| removed[j]) {
                    back.extend(found.into_iter().map(|j| (j, installed[i].name.as_str())));
                }
            }
        }
        for name in support(|name| find(name).is_some_and(|i| !removed[i])) {
            if let Some(i) = find(name).filter(|&i| removed[i]) {
                back.push((i, "other Linux apps"));
            }
        }
        if let Some((_, name)) = back.iter().find(|(i, _)| *i == first) {
            return Err((*name).into());
        }
        if back.is_empty() {
            break;
        }
        for (i, _) in back {
            removed[i] = false;
        }
    }
    Ok(installed.iter().zip(removed).filter(|(_, gone)| *gone).map(|(p, _)| p.name.as_str()).collect())
}

/// Packages can name the same file in another way: the disk ignores letter
/// case, and /lib can be a link to /usr/lib.
pub(crate) fn same_file(path: &str) -> String {
    let path = path.trim_start_matches('.').trim_start_matches('/');
    let path = match path.strip_prefix("usr/") {
        Some(rest) if matches!(rest.split('/').next(), Some("bin" | "sbin" | "lib" | "lib64")) => rest,
        _ => path,
    };
    path.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, needs: &str, provides: &str, auto: bool) -> Installed {
        let split = |s: &str, by: char| -> Vec<String> {
            s.split(by).filter(|s| !s.is_empty()).map(String::from).collect()
        };
        Installed {
            name: name.into(),
            needs: split(needs, ',').iter().map(|group| split(group, '|')).collect(),
            provides: split(provides, ','),
            auto,
        }
    }

    fn removed(installed: &[Installed], targets: &[&str]) -> String {
        match plan(installed, targets) {
            Ok(set) => set.into_iter().collect::<Vec<_>>().join(" "),
            Err(name) => alloc::format!("needed by {name}"),
        }
    }

    #[test]
    fn shared_libraries_stay_until_the_last_program_goes() {
        let mut all = alloc::vec![
            package("a", "libshared,liba", "", false),
            package("b", "libshared", "", false),
            package("liba", "libdeep,libc6", "", true),
            package("libdeep", "", "", true),
            package("libshared", "libc6", "", true),
            package("libc6", "", "", false),
        ];
        assert_eq!(removed(&all, &["a"]), "a liba libdeep");
        assert_eq!(removed(&all, &["liba"]), "needed by a");
        all.remove(0);
        assert_eq!(removed(&all, &["b"]), "b libshared");
        assert_eq!(removed(&all, &["missing"]), "needed by ");
    }

    #[test]
    fn packages_asked_for_by_name_stay() {
        let all = [
            package("a", "tool,data", "", false),
            package("tool", "libtool", "", false),
            package("libtool", "", "", true),
            package("data", "a", "", true),
        ];
        // data and a need each other.
        assert_eq!(removed(&all, &["a"]), "a data");
    }

    #[test]
    fn alternatives_and_provided_names_count() {
        let all = [
            package("a", "mawk|awk", "", false),
            package("b", "awk", "", false),
            package("c", "gone|other", "", false),
            package("mawk", "", "awk", true),
            package("other", "", "", true),
        ];
        assert_eq!(removed(&all, &["a"]), "a");
        assert_eq!(removed(&all, &["mawk"]), "needed by a");
        assert_eq!(removed(&all, &["c"]), "c other");
        // Dependencies that never were satisfied do not matter.
        let all = [package("x", "none", "", false), package("y", "", "", false)];
        assert_eq!(removed(&all, &["y"]), "y");
    }

    #[test]
    fn helpers_stay_while_another_program_uses_them() {
        let mut all = alloc::vec![
            package("a", "libgtk-3-0,shared-mime-info", "", false),
            package("b", "libgtk-3-0", "", false),
            package("libgtk-3-0", "", "", true),
            package("shared-mime-info", "", "", true),
            package("librsvg2-common", "librsvg2-2", "", true),
            package("librsvg2-2", "", "", true),
        ];
        assert_eq!(removed(&all, &["a"]), "a");
        all.remove(1);
        assert_eq!(removed(&all, &["a"]), "a libgtk-3-0 librsvg2-2 librsvg2-common shared-mime-info");
    }

    #[test]
    fn further_targets_stay_if_needed() {
        let all = [
            package("app", "", "", false),
            package("extra", "", "", false),
            package("style", "", "", false),
            package("other", "extra", "", false),
        ];
        assert_eq!(removed(&all, &["app", "extra", "style"]), "app style");
    }

    #[test]
    fn one_file_under_two_names() {
        assert_eq!(same_file("/usr/lib/x/A.so"), same_file("lib/x/a.so"));
        assert_eq!(same_file("./usr/bin/vi"), "bin/vi");
        assert_eq!(same_file("usr/share/lib/a"), "usr/share/lib/a");
        assert_ne!(same_file("usr/lib/a"), same_file("usr/libexec/a"));
    }
}
