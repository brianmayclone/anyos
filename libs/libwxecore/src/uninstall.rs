//! Removes a Windows program from its application in anyOS, with the
//! uninstaller that belongs to it. Nothing is deleted here: what goes and what
//! stays is up to that uninstaller, and the question for an administrator is
//! the one of every Windows program.
use crate::{config::WxeConfig, registry_store, start_menu};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, process};

mod matching;
use matching::{Answer, Uninstaller};

/// Uninstallers of NSIS go on as a copy of themselves and end at once.
const PATIENCE: u32 = 10 * 60_000;
/// Many delete the shortcuts well after the program, some never do.
const LINKS: u32 = 60_000;

struct Store<'a>(&'a str);

impl Store<'_> {
    fn record(&self, path: &str, kinds: &[u8]) -> Option<Vec<u8>> {
        let record = registry_store::read(self.0, path)?;
        (record.len() >= 4 && kinds.contains(&record[0])).then(|| record[4..].into())
    }
}

impl matching::Registry for Store<'_> {
    fn keys(&self, path: &str) -> Vec<String> {
        registry_store::keys(self.0, path)
    }
    fn text(&self, path: &str) -> Option<String> {
        let units: Vec<u16> = self.record(path, &[1, 2])?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        String::from_utf16(&units).ok()
    }
    fn number(&self, path: &str) -> Option<u32> {
        Some(u32::from_le_bytes(self.record(path, &[4])?.get(..4)?.try_into().ok()?))
    }
}

fn size(path: &str) -> Option<u32> {
    let mut stat = [0u32; 7];
    (path.len() < 256 && fs::stat(path, &mut stat) == 0 && stat[0] == 0).then_some(stat[1])
}

/// The program that a shortcut below drive C starts, as a path of anyOS, and
/// its uninstaller.
fn find(config: &WxeConfig, path: &str) -> Option<(String, Uninstaller)> {
    let link = start_menu::read(&format!("{}/{path}", config.drive_c))?;
    let program = start_menu::program(config, &link)?;
    let there = |file: &str| start_menu::native(config, file).is_some_and(|file| size(&file).is_some());
    let user = format!("80000001-{:08X}", process::getuid());
    let name = path.rsplit('/').next()?.rsplit_once('.')?.0;
    let found = matching::choose(&Store(&config.drive_c), &user, &link.target, name, &there, || package(config, &program))?;
    Some((program, found))
}

/// Packages of Windows Installer have no entry. The package that WXE keeps
/// for the removal knows its files.
fn package(config: &WxeConfig, program: &str) -> Answer {
    // Packages of this account alone are in its profile.
    crate::msi::use_profile(&crate::profile::folder());
    let Some(size) = size(program) else { return Answer::Unclear };
    match crate::msi::worker::owner_of_file(&config.drive_c, program, size) {
        Ok(Some((name, code, engine))) => {
            Answer::Found(Uninstaller { name, program: format!("C:\\{}", engine.replace('/', "\\")), arguments: format!("/x {code}") })
        }
        Ok(None) => Answer::Nobody,
        Err(_) => Answer::Unclear,
    }
}

/// Starts the uninstaller and waits until the program is gone. Returns none if
/// the uninstaller did not start.
fn run(config: &WxeConfig, link: &str, launch: impl FnOnce(&str, &str) -> Option<u32>) -> Option<()> {
    let (program, found) = find(config, link)?;
    if launch(&start_menu::native(config, &found.program)?, &found.arguments)? == crate::approval::ERROR_CANCELLED {
        return Some(());
    }
    let started = anyos_std::sys::uptime_ms();
    while size(&program).is_some() && anyos_std::sys::uptime_ms().wrapping_sub(started) < PATIENCE {
        process::sleep(500);
    }
    let gone = anyos_std::sys::uptime_ms();
    while start_menu::leads_to(config, &program) && anyos_std::sys::uptime_ms().wrapping_sub(gone) < LINKS {
        process::sleep(500);
    }
    start_menu::sync(config, false);
    Some(())
}

/// `wxe uninstall [--name] <shortcut below drive C>`. The settings remove the
/// application of a shortcut this way.
pub(crate) fn command(config: &WxeConfig, raw: &str, ready: fn(&WxeConfig) -> bool, launch: fn(&str, &[&str]) -> Option<u32>, complain: fn(&str)) {
    let rest = raw.split_once("uninstall ").map_or("", |(_, rest)| rest.trim());
    let (ask, link) = rest.strip_prefix("--name ").map_or((false, rest), |link| (true, link.trim()));
    let link = link.trim_matches('"');
    if link.starts_with('/') || link.split('/').any(|part| part == "..") || !link.to_ascii_lowercase().ends_with(".lnk") || !ready(config) {
        process::exit(1);
    }
    let done = if ask {
        find(config, link).map(|(_, found)| println!("{}", found.name))
    } else {
        run(config, link, |program, arguments| launch(program, &[arguments]))
    };
    if done.is_none() {
        if !ask {
            complain("The uninstaller of this program could not be started.");
        }
        process::exit(1);
    }
}
