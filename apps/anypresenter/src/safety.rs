// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Keeps a copy of what is not saved yet, in case the program or the computer stops.

use alloc::format;
use alloc::string::String;

use anyos_std::i18n::{t, tf};
use anyos_std::{fs, ipc, process, sys};
use libanyui_client as ui;

use crate::{app, files};

/// Milliseconds between two copies, at least.
const PAUSE: u32 = 10_000;
/// Bytes of shared memory that show others that this window is still there.
const SIGN: u32 = 4096;

#[derive(Default)]
pub struct Safety {
    /// The state that is in the copy. 0 without one.
    kept: u64,
    last: u32,
    /// Grows for presentations that take long to write.
    pause: u32,
    /// The name of the copy of this window. Numbers of programs come back, this does not.
    name: String,
}

fn folder() -> Option<String> {
    Some(format!("{}/.config/anypresenter/unsaved", anyos_std::user_dirs::home()?))
}

/// The copy of this window, and the path that belongs to it.
fn own() -> Option<(String, String)> {
    let (folder, name) = (folder()?, &mut app().safety.name);
    while name.is_empty() {
        // Without a sign another window would take the copy for a forgotten one.
        // The next tick tries again.
        let sign = ipc::shm_create(SIGN);
        if sign == 0 {
            return None;
        }
        let mut random = [0u8; 8];
        sys::random(&mut random);
        let fresh = format!("{}-{}-{:016x}", process::getpid(), sign, u64::from_le_bytes(random));
        let mut about = [0u32; 7];
        if fs::stat(&format!("{folder}/{fresh}.pptx"), &mut about) != 0 {
            *name = fresh;
        }
    }
    let stem = format!("{folder}/{name}");
    Some((format!("{stem}.pptx"), format!("{stem}.path")))
}

fn prepare(folder: &str) {
    let mut place = String::new();
    for part in folder.split('/').filter(|p| !p.is_empty()) {
        place = format!("{place}/{part}");
        let mut about = [0u32; 7];
        if fs::stat(&place, &mut about) != 0 {
            fs::mkdir(&place);
            fs::chmod_unix(&place, 0o700);
        }
    }
}

/// Called again and again. Writes only after a change.
pub fn tick() {
    let a = app();
    let now = sys::uptime_ms();
    let version = a.desk.version();
    if !files::is_changed() || version == a.safety.kept || now.wrapping_sub(a.safety.last) < a.safety.pause.max(PAUSE) {
        return;
    }
    a.safety.last = now;
    let (Some(folder), Some((copy, path))) = (folder(), own()) else { return };
    let Ok(data) = libpptx::write(a.desk.deck(), None) else { return };
    prepare(&folder);
    // Nothing is lost if this fails, only not kept.
    if fs::write_bytes(&path, a.file.path.as_bytes()).is_ok() && fs::write_bytes(&copy, &data).is_ok() {
        fs::chmod_unix(&copy, 0o600);
        fs::chmod_unix(&path, 0o600);
        a.safety.kept = version;
    }
    a.safety.pause = sys::uptime_ms().wrapping_sub(now).saturating_mul(30);
}

/// Everything is saved, or the user does not want it.
pub fn clear() {
    if core::mem::take(&mut app().safety.kept) == 0 {
        return;
    }
    if let Some((copy, path)) = own() {
        fs::unlink(&copy);
        fs::unlink(&path);
    }
}

pub fn quit() {
    clear();
    ui::quit();
}

/// Another window still works on this copy. Its sign of life goes with it, whatever
/// ends it, and the system checks the owner.
fn in_use(name: &str) -> bool {
    let mut parts = name.split('-');
    let (owner, sign) = (parts.next().and_then(|p| p.parse().ok()), parts.next().and_then(|p| p.parse().ok()));
    let (Some(owner), Some(sign)) = (owner, sign) else { return false };
    if owner == process::getpid() && name == app().safety.name {
        return true;
    }
    // The number may belong to something else by now, even to a surface of this window.
    // So only what was mapped here is released.
    let alive = ipc::shm_map_transfer(sign, owner, SIGN) != 0;
    if alive {
        ipc::shm_unmap(sign);
    }
    alive
}

/// Asks about a copy that was left behind. Says whether there is one.
pub fn offer() -> bool {
    let Some(folder) = folder() else { return false };
    let Ok(all) = fs::read_dir(&folder) else { return false };
    // A copy that cannot be read stays where it is, somebody may still rescue it.
    let found = all
        .filter_map(|item| item.name.strip_suffix(".pptx").map(String::from))
        .filter(|name| !in_use(name))
        .find_map(|name| {
            let data = fs::read_to_vec(&format!("{folder}/{name}.pptx")).ok()?;
            let (deck, _) = libpptx::read(&data).ok()?;
            (!deck.slides.is_empty()).then_some((name, deck))
        });
    let Some((left, deck)) = found else { return false };
    let stem = format!("{folder}/{left}");
    let (copy, note) = (format!("{stem}.pptx"), format!("{stem}.path"));
    let forget = move || {
        fs::unlink(&copy);
        fs::unlink(&note);
    };
    let path = fs::read_to_vec(&format!("{stem}.path")).ok().and_then(|p| String::from_utf8(p).ok()).unwrap_or_default();
    let name = if path.is_empty() { String::from(t("Untitled")) } else { String::from(anyos_std::path::basename(&path)) };
    let question = tf("Restore the unsaved changes in {}?", &[&name]);
    let answers = [t("Restore"), t("Discard")];
    ui::QuestionBox::show(&app().win, t("Restore"), &question, t("anyPresenter was not closed properly the last time."), &answers, move |answer| {
        match answer {
            0 => {
                files::restore(deck, path);
                // The new copy comes first, so that there is always one.
                app().safety = Safety { last: sys::uptime_ms().wrapping_sub(PAUSE), ..Default::default() };
                tick();
                if app().safety.kept != 0 {
                    forget();
                }
            }
            1 => forget(),
            _ => {}
        }
        app().focus();
    });
    true
}
