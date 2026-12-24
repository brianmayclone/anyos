//! Debian creates some commands, such as freecad, emacs and gvim, only when a
//! package is configured: its postinst calls update-alternatives. LXE runs no
//! maintainer scripts, so read these calls and record them the way
//! update-alternatives does. The tool itself can change the choice later.
use alloc::{string::String, vec::Vec};
use core::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub link: String,
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Install {
    pub master: Link,
    pub priority: i32,
    pub slaves: Vec<Link>,
}

fn path(word: &str) -> bool {
    word.starts_with('/') && !word.split('/').any(|part| part == "..") && plain(word)
}

/// No part that only a shell could fill in.
fn plain(word: &str) -> bool {
    !word.is_empty() && !word.contains(['$', '`', '*', '(', ')', '\\', '"', '\''])
}

fn link(words: &[&str]) -> Option<Link> {
    let &[link, name, target] = words else { return None };
    (path(link) && plain(name) && !name.contains('/') && path(target)).then(|| Link {
        link: link.into(),
        name: name.into(),
        target: target.into(),
    })
}

/// The literal `update-alternatives --install` calls of a postinst.
pub(crate) fn installs(script: &str) -> Vec<Install> {
    let mut found = Vec::new();
    for line in script.replace("\\\n", " ").lines() {
        let words: Vec<&str> = line.split_whitespace()
            .take_while(|w| !w.starts_with('#') && !matches!(*w, "&&" | "||" | "|" | ";"))
            .map(|w| w.trim_end_matches(';').trim_matches(['"', '\'']))
            .collect();
        let Some(at) = words.iter().position(|w| *w == "update-alternatives" || w.ends_with("/update-alternatives"))
        else { continue };
        let words = &words[at + 1..];
        let Some(at) = words.iter().position(|w| *w == "--install") else { continue };
        let Some(call) = words.get(at + 1..at + 5) else { continue };
        let (Some(master), Ok(priority)) = (link(&call[..3]), call[3].parse()) else { continue };
        let rest = &words[at + 5..];
        let slaves = rest.iter().enumerate()
            .filter(|(_, w)| **w == "--slave")
            .filter_map(|(i, _)| link(rest.get(i + 1..i + 4)?))
            .collect();
        found.push(Install { master, priority, slaves });
    }
    found
}

struct Choice {
    target: String,
    priority: i32,
    /// In the order of Group::slaves. Empty where this choice has none.
    slaves: Vec<String>,
}

/// One file in /var/lib/dpkg/alternatives.
pub(crate) struct Group {
    manual: bool,
    link: String,
    /// Name and link.
    slaves: Vec<(String, String)>,
    choices: Vec<Choice>,
}

impl Group {
    pub fn new(link: &str) -> Self {
        Self { manual: false, link: link.into(), slaves: Vec::new(), choices: Vec::new() }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let manual = match lines.next()? {
            "auto" => false,
            "manual" => true,
            _ => return None,
        };
        let mut group = Self { manual, ..Self::new(lines.next()?) };
        loop {
            match lines.next()? {
                "" => break,
                name => group.slaves.push((name.into(), lines.next()?.into())),
            }
        }
        loop {
            match lines.next()? {
                "" => return Some(group),
                target => {
                    let priority = lines.next()?.parse().ok()?;
                    let slaves = (0..group.slaves.len()).map(|_| lines.next().map(String::from))
                        .collect::<Option<_>>()?;
                    group.choices.push(Choice { target: target.into(), priority, slaves });
                }
            }
        }
    }

    pub fn add(&mut self, install: &Install) {
        for slave in &install.slaves {
            if !self.slaves.iter().any(|(name, _)| *name == slave.name) {
                self.slaves.push((slave.name.clone(), slave.link.clone()));
                self.choices.iter_mut().for_each(|choice| choice.slaves.push(String::new()));
            }
        }
        let slaves = self.slaves.iter().map(|(name, _)| {
            install.slaves.iter().find(|s| s.name == *name).map_or(String::new(), |s| s.target.clone())
        }).collect();
        self.choices.retain(|choice| choice.target != install.master.target);
        self.choices.push(Choice {
            target: install.master.target.clone(),
            priority: install.priority,
            slaves,
        });
        self.choices.sort_by(|a, b| a.target.cmp(&b.target));
    }

    /// Drops the choices whose program is gone. Returns whether that changed
    /// anything. The choice of the user stays while its program does.
    pub fn prune(&mut self, there: impl Fn(&str) -> bool, current: Option<&str>) -> bool {
        let before = self.choices.len();
        self.choices.retain(|choice| there(&choice.target));
        if !self.choices.iter().any(|choice| current == Some(choice.target.as_str())) {
            self.manual = false;
        }
        self.choices.len() != before
    }

    /// Name and link of the command and everything that follows it.
    fn all_links(&self, name: &str) -> Vec<(String, String)> {
        let mut all = alloc::vec![(String::from(name), self.link.clone())];
        all.extend(self.slaves.iter().cloned());
        all
    }

    pub fn text(&self) -> String {
        let mut out = String::from(if self.manual { "manual\n" } else { "auto\n" });
        let _ = writeln!(out, "{}", self.link);
        for (name, link) in &self.slaves {
            let _ = writeln!(out, "{name}\n{link}");
        }
        out.push('\n');
        for choice in &self.choices {
            let _ = writeln!(out, "{}\n{}", choice.target, choice.priority);
            for slave in &choice.slaves {
                let _ = writeln!(out, "{slave}");
            }
        }
        out.push('\n');
        out
    }

    /// The links of the best choice, the command first. None if the user has
    /// chosen one.
    pub fn selected(&self, name: &str) -> Option<Vec<Link>> {
        if self.manual {
            return None;
        }
        let best = self.choices.iter().max_by_key(|choice| choice.priority)?;
        let mut links = alloc::vec![Link {
            link: self.link.clone(),
            name: name.into(),
            target: best.target.clone(),
        }];
        links.extend(self.slaves.iter().zip(&best.slaves).filter(|(_, target)| !target.is_empty())
            .map(|((name, link), target)| Link {
                link: link.clone(),
                name: name.clone(),
                target: target.clone(),
            }));
        Some(links)
    }
}

#[cfg(not(feature = "host"))]
mod apply {
    use super::*;
    use crate::rootfs::*;
    use anyos_std::{fs, println};

    const DIR: &str = "/var/lib/dpkg/alternatives";

    fn set(rootfs: &str, link: &str, target: &str) -> bool {
        let path = linux_path_in_rootfs(rootfs, link);
        if symlink_points_to(&path, target) {
            return true;
        }
        if path_is_symlink(&path) {
            let _ = fs::unlink(&path);
        }
        ensure_parent_dirs(&path);
        fs::symlink(target, &path) == 0
    }

    fn register(rootfs: &str, install: &Install) -> bool {
        let there = |path: &str| path_exists_no_follow(&linux_path_in_rootfs(rootfs, path));
        let name = &install.master.name;
        let chosen = alloc::format!("/etc/alternatives/{name}");
        let file = linux_path_in_rootfs(rootfs, &alloc::format!("{DIR}/{name}"));
        let known = read_text_file(&file).and_then(|text| Group::parse(&text));
        // Without a record, a file or link of that name has another origin.
        if !there(&install.master.target) || known.is_none() && there(&install.master.link) {
            return true;
        }
        let mut group = known.unwrap_or_else(|| Group::new(&install.master.link));
        group.add(install);
        ensure_parent_dirs(&file);
        if !write_bytes_atomic(&file, group.text().as_bytes()) {
            return false;
        }
        let Some(links) = group.selected(name) else { return true };
        links.iter().enumerate().all(|(i, link)| {
            let chosen = if i == 0 { chosen.clone() } else { alloc::format!("/etc/alternatives/{}", link.name) };
            // Packages without their manual pages still name them here.
            if i != 0 && !there(&link.target) {
                return true;
            }
            let path = linux_path_in_rootfs(rootfs, &link.link);
            set(rootfs, &chosen, &link.target)
                && (path_exists_no_follow(&path) && !path_is_symlink(&path) || set(rootfs, &link.link, &chosen))
        })
    }

    /// Point the links at choices that are still installed.
    pub(crate) fn prune(rootfs: &str) -> bool {
        let there = |path: &str| path_exists_no_follow(&linux_path_in_rootfs(rootfs, path));
        let Ok(files) = fs::read_dir(&linux_path_in_rootfs(rootfs, DIR)) else { return true };
        let mut ok = true;
        for name in files.map(|entry| entry.name).filter(|name| !name.starts_with('.')) {
            let file = linux_path_in_rootfs(rootfs, &alloc::format!("{DIR}/{name}"));
            let Some(mut group) = read_text_file(&file).and_then(|text| Group::parse(&text)) else {
                continue;
            };
            let chosen = alloc::format!("/etc/alternatives/{name}");
            let current = group.choices.iter().map(|choice| choice.target.clone())
                .find(|target| symlink_points_to(&linux_path_in_rootfs(rootfs, &chosen), target));
            // Linux programs can write this file.
            let valid = |(name, link): &(String, String)| {
                path(link) && plain(name) && !name.contains('/')
            };
            if !group.all_links(&name).iter().all(valid) || !group.prune(&there, current.as_deref()) {
                continue;
            }
            let links = if group.choices.is_empty() { Vec::new() } else {
                match group.selected(&name) {
                    Some(links) => links,
                    // The user's choice is still installed.
                    None => {
                        ok &= write_bytes_atomic(&file, group.text().as_bytes());
                        continue;
                    }
                }
            };
            for (name, link) in group.all_links(&name) {
                let chosen = alloc::format!("/etc/alternatives/{name}");
                let new = links.iter().find(|l| l.name == name && there(&l.target));
                if let Some(new) = new {
                    ok &= set(rootfs, &chosen, &new.target);
                    let path = linux_path_in_rootfs(rootfs, &link);
                    ok &= path_exists_no_follow(&path) && !path_is_symlink(&path)
                        || set(rootfs, &link, &chosen);
                    continue;
                }
                let path = linux_path_in_rootfs(rootfs, &link);
                if symlink_points_to(&path, &chosen) {
                    ok &= fs::unlink(&path) == 0;
                }
                let path = linux_path_in_rootfs(rootfs, &chosen);
                if path_is_symlink(&path) {
                    ok &= fs::unlink(&path) == 0;
                }
            }
            ok &= if group.choices.is_empty() {
                fs::unlink(&file) == 0
            } else {
                write_bytes_atomic(&file, group.text().as_bytes())
            };
        }
        ok
    }

    pub(crate) fn configure(rootfs: &str, script: &str) -> bool {
        installs(script).iter().all(|install| {
            let ok = register(rootfs, install);
            if !ok {
                println!("lxe pkg: could not register {} as {}", install.master.target, install.master.link);
            }
            ok
        })
    }
}
#[cfg(not(feature = "host"))]
pub(crate) use apply::{configure, prune};

#[cfg(test)]
mod tests {
    use super::*;

    const FREECAD: &str = r#"#!/bin/sh
set -e
update-alternatives --install /usr/bin/freecad freecad /usr/lib/freecad/bin/freecad-python3 30 \
                    --slave /usr/bin/freecadcmd freecadcmd /usr/lib/freecad/bin/freecadcmd-python3 \
                    --slave /usr/lib/freecad/lib freecadlib /usr/lib/freecad-python3/lib
exit 0
"#;

    #[test]
    fn reads_continued_calls_with_slaves() {
        let all = installs(FREECAD);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].master.target, "/usr/lib/freecad/bin/freecad-python3");
        assert_eq!(all[0].priority, 30);
        assert_eq!(all[0].slaves.len(), 2);
        assert_eq!(all[0].slaves[1].link, "/usr/lib/freecad/lib");
    }

    #[test]
    fn leaves_out_what_needs_a_shell() {
        let all = installs("\tupdate-alternatives --install /usr/games/wesnoth wesnoth \\\n\
            \t\t/usr/games/wesnoth-1.16 116 \\\n\t\t$slaves\n\
            for i in $tools; do update-alternatives --install /usr/bin/$i $i $dir/$i 5; done\n\
            # update-alternatives --install /usr/bin/x x /usr/bin/y 1\n\
            update-alternatives --remove x /usr/bin/y\n\
            update-alternatives --install /usr/bin/../x x /usr/bin/y 1\n\
            update-alternatives --install /usr/bin/x ../x /usr/bin/y 1\n\
            if true; then update-alternatives --quiet --install \"/usr/bin/x\" x /usr/bin/y -5; fi\n");
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].master.link.as_str(), all[0].slaves.len()), ("/usr/games/wesnoth", 0));
        assert_eq!((all[1].master.link.as_str(), all[1].priority), ("/usr/bin/x", -5));
    }

    #[test]
    fn prune_moves_to_a_program_that_is_left() {
        let text = "manual\n/usr/bin/editor\n\n/bin/nano\n40\n/usr/bin/vim\n30\n\n";
        let target = |group: &Group| group.selected("editor").map(|links| links[0].target.clone());
        let mut group = Group::parse(text).unwrap();
        assert!(!group.prune(|_| true, Some("/usr/bin/vim")));
        assert!(target(&group).is_none());
        // The choice of the user is left.
        assert!(group.prune(|p| p == "/usr/bin/vim", Some("/usr/bin/vim")));
        assert!(target(&group).is_none());
        // It is gone.
        let mut group = Group::parse(text).unwrap();
        assert!(group.prune(|p| p == "/usr/bin/vim", Some("/bin/nano")));
        assert_eq!(target(&group).unwrap(), "/usr/bin/vim");
        assert!(group.prune(|_| false, None));
        assert!(target(&group).is_none());
    }

    #[test]
    fn group_keeps_the_format_and_picks_the_best() {
        let calls = installs("update-alternatives --install /usr/bin/editor editor /usr/bin/vim 30 --slave /m/e e.1 /m/vim\n\
            update-alternatives --install /usr/bin/editor editor /bin/nano 40 --slave /m/f f.1 /m/nano\n");
        let mut group = Group::new("/usr/bin/editor");
        group.add(&calls[0]);
        assert_eq!(group.text(), "auto\n/usr/bin/editor\ne.1\n/m/e\n\n/usr/bin/vim\n30\n/m/vim\n\n");
        let mut group = Group::parse(&group.text()).unwrap();
        group.add(&calls[1]);
        group.add(&calls[1]);
        let text = group.text();
        assert_eq!(text, "auto\n/usr/bin/editor\ne.1\n/m/e\nf.1\n/m/f\n\n/bin/nano\n40\n\n/m/nano\n/usr/bin/vim\n30\n/m/vim\n\n\n");
        let links = Group::parse(&text).unwrap().selected("editor").unwrap();
        assert_eq!(links.iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), ["/bin/nano", "/m/nano"]);
        assert!(Group::parse(&text.replacen("auto", "manual", 1)).unwrap().selected("editor").is_none());
        assert!(Group::parse("auto\n/usr/bin/editor\n").is_none());
    }
}
