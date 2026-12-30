//! LaTeX works only after its packages have been set up together: lists of
//! all files, of the fonts, and a format for each program. Debian does this in
//! the scripts of tex-common, which LXE does not run.
use alloc::{collections::BTreeSet, format, string::String};

/// What `tex-common` does after a change, in its order. These are scripts, so
/// `env` starts them.
#[cfg(not(feature = "host"))]
const STEPS: &[&str] = &[
    "/usr/sbin/update-texmf",
    "/usr/sbin/update-updmap --quiet",
    "/usr/sbin/update-language --quiet",
    "/usr/sbin/update-fmtutil --quiet",
    "/usr/bin/mktexlsr /var/lib/texmf /usr/share/texmf /usr/share/texlive/texmf-dist",
    "/usr/bin/updmap-sys --nohash --quiet",
    "/usr/bin/mktexlsr /var/lib/texmf",
    "/usr/bin/fmtutil-sys --quiet --all",
];

fn belongs_to_tex(files: &str) -> bool {
    files.contains("/usr/share/texmf/") || files.contains("/usr/share/texlive/texmf-dist/")
}

/// The new note about the installed packages, one line each with a mark for
/// those of LaTeX, and whether one of these came or went. Reads the files only
/// of packages that the old note does not have. One that cannot be read is
/// looked at again the next time.
fn note<'a>(
    old: &str, installed: impl Iterator<Item = (&'a str, u64)>, files: impl Fn(&str) -> Option<String>,
) -> (String, bool) {
    let known: BTreeSet<&str> = old.lines().collect();
    let (mut lines, mut changed) = (BTreeSet::new(), false);
    for (name, size) in installed {
        let (tex, other) = (format!("tex {name} {size}"), format!("- {name} {size}"));
        if known.contains(other.as_str()) {
            lines.insert(other);
        } else if known.contains(tex.as_str()) {
            lines.insert(tex);
        } else if let Some(files) = files(name) {
            let is_tex = belongs_to_tex(&files);
            changed |= is_tex;
            lines.insert(if is_tex { tex } else { other });
        }
    }
    changed |= known.iter().any(|line| line.starts_with("tex ") && !lines.contains(*line));
    (lines.iter().flat_map(|line| [line, "\n"]).collect(), changed)
}

/// Sets LaTeX up again if its packages have changed. `run` starts a Linux
/// program. The error is the step that failed. It is tried again after the
/// next installation.
#[cfg(not(feature = "host"))]
pub(crate) fn configure(config: &crate::config::LxeConfig, run: impl Fn(&str, &str) -> bool) -> Result<(), &'static str> {
    use crate::rootfs::{file_size, give_to_root, linux_path_in_rootfs, write_bytes_atomic};
    use alloc::{string::ToString, vec::Vec};
    use anyos_std::{fs, println};

    let place = |path: &str| linux_path_in_rootfs(&config.rootfs, path);
    let there = |path: &str| file_size(&place(path)) != 0;
    if !there("/usr/sbin/update-texmf") || !there("/usr/share/texlive/texmf-dist/web2c/texmf.cnf") {
        return Ok(());
    }
    let info = place("/var/lib/dpkg/info");
    let lists: Vec<(String, u64)> = fs::read_dir(&info).into_iter().flatten()
        .filter_map(|entry| Some((entry.name.strip_suffix(".list")?.to_string(), entry.size)))
        .collect();
    let stamp = place("/var/lib/texmf/lxe-packages");
    let (text, changed) = note(
        &fs::read_to_string(&stamp).unwrap_or_default(),
        lists.iter().map(|(name, size)| (name.as_str(), *size)),
        |name| fs::read_to_string(&format!("{info}/{name}.list")).ok(),
    );
    if changed {
        println!("Setting up LaTeX. This takes about a minute.");
        for step in STEPS {
            let args = format!("PATH=/usr/sbin:/usr/bin:/sbin:/bin HOME=/root {step}");
            if !run(&place("/usr/bin/env"), &args) {
                return Err(step);
            }
        }
        give_to_root(&place("/var/lib/texmf"));
    }
    write_bytes_atomic(&stamp, text.as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_of_latex_sets_it_up() {
        let files = |name: &str| match name {
            "bash" => Some(String::from("/bin/bash\n")),
            "gone" => panic!("read again"),
            "lost" => None,
            _ => Some(String::from("/usr/share\n/usr/share/texlive/texmf-dist/tex/latex/base/article.cls\n")),
        };
        let (first, changed) = note("", [("bash", 10), ("texlive-latex-base", 20)].into_iter(), files);
        assert_eq!((first.as_str(), changed), ("- bash 10\ntex texlive-latex-base 20\n", true));
        let unread = |_: &str| files("gone");
        let same = note(&first, [("texlive-latex-base", 20), ("bash", 10)].into_iter(), unread);
        assert_eq!(same, (first.clone(), false));
        // Another package, a new version, and one that was removed
        assert!(!note(&first, [("bash", 11), ("texlive-latex-base", 20)].into_iter(), files).1);
        assert!(note(&first, [("bash", 10), ("texlive-latex-base", 21)].into_iter(), files).1);
        assert!(note(&first, [("bash", 10)].into_iter(), files).1);
        let all = [("bash", 10), ("lost", 5), ("texlive-latex-base", 20)];
        assert_eq!(note(&first, all.into_iter(), files), (first, false));
    }
}
