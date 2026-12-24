//! Slots for programs that were started but have no window yet. The session
//! host reports every start, so it does not matter where the user clicked.
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::{debug, fs, icons, process, sys};
use libanyui_client as anyui;

use crate::config::{icon_from, load_ico_icon};
use crate::starting::{self, Bounce, Look, Start, Subject};
use crate::types::DockItem;
use crate::{identity, program_start, DockApp};
use libpeinfo as pe;

const WINDOWS: &str = "/System/bin/wxeui";
/// Running programs whose appearance is kept for their later windows.
const MAX_LOOKS: usize = 64;

struct Picture {
    name: String,
    bin_path: String,
    /// Content of an .ico file, otherwise the path of one.
    data: Option<Vec<u8>>,
    path: String,
}

fn bundle(path: String) -> Picture {
    Picture { name: icons::app_bundle_name(&path), path: icons::app_icon_path(&path), bin_path: path, data: None }
}

/// The application folder AXE created for a package.
fn android(id: &str) -> Option<String> {
    let mut home = [0u8; 200];
    let len = anyos_std::env::get("HOME", &mut home);
    let home = home.get(..len as usize).and_then(|h| core::str::from_utf8(h).ok()).unwrap_or("");
    [alloc::format!("{home}/Applications"), "/Applications".into(), "/System/axe/Applications".into()].iter()
        .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().map(move |e| alloc::format!("{dir}/{}", e.name)))
        .filter(|path| path.ends_with(".app"))
        .find(|path| fs::read_to_string(&alloc::format!("{path}/Info.conf"))
            .is_ok_and(|info| info.lines().any(|l| l.strip_prefix("axe_package=") == Some(id))))
}

fn windows_program(file: &str) -> Option<pe::Details> {
    let fd = fs::open(file, 0);
    if fd == u32::MAX {
        return None;
    }
    let details = pe::details(&mut |at, len| {
        if fs::lseek64(fd, at as i64, fs::SEEK_SET) != Some(at) {
            return None;
        }
        let mut data = alloc::vec![0; len];
        let mut done = 0;
        while done < len {
            match fs::read(fd, &mut data[done..]) {
                0 | u32::MAX => break,
                n => done += n as usize,
            }
        }
        data.truncate(done);
        Some(data)
    });
    fs::close(fd);
    details
}

fn picture(path: &str, args: &str) -> Option<Picture> {
    Some(match starting::subject(path, args)? {
        Subject::Bundle(path) => bundle(path.into()),
        Subject::Package(id) => match android(id) {
            Some(path) => bundle(path),
            None => Picture {
                name: id.rsplit('.').next().unwrap_or(id).into(),
                bin_path: path.into(), data: None, path: icons::DEFAULT_APP_ICON.into(),
            },
        },
        Subject::File(runtime, file) => {
            let name = file.rsplit('/').next().unwrap_or(file);
            let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
            let details = if ext.eq_ignore_ascii_case("exe") { windows_program(file) } else { None };
            let details = details.unwrap_or_default();
            Picture {
                name: details.name.unwrap_or_else(|| stem.into()),
                bin_path: if runtime.ends_with("/wxe") { WINDOWS } else { runtime }.into(),
                data: details.icon,
                path: icons::MimeDb::load().icon_for_ext(&ext.to_ascii_lowercase()).into(),
            }
        }
    })
}

fn alive(tid: u32) -> bool {
    let mut info = debug::ThreadInfoEx::default();
    debug::thread_info_ex(tid, &mut info) && info.state != 3
}

fn bounce(hops: u32) -> Option<Bounce> {
    anyui::theme::animations_enabled().then(|| Bounce::new(sys::uptime_ms(), hops))
}

/// Two hops for a window that nobody announced.
pub fn greet(item: &mut DockItem) {
    item.bounce = bounce(2);
}

pub fn announced(a: &mut DockApp, event: [u32; 5]) {
    let Some((tid, path, args)) = program_start::receive(event) else { return };
    // It may have failed already.
    if !alive(tid) || a.looks.iter().any(|l| l.tid == tid) {
        return;
    }
    let Some(found) = picture(&path, &args) else { return };
    let records = crate::events::processes().unwrap_or_default();
    // A runtime names its application as well, after the start from the desktop.
    if a.looks.iter().any(|l| l.bin_path == found.bin_path && identity::descends(&records, tid, l.tid)) {
        return;
    }
    let load = |size| {
        found.data.as_ref().and_then(|d| icon_from(d, size)).or_else(|| load_ico_icon(&found.path, size))
    };
    let icon = load(a.settings.icon_size);
    let icon_hires = if a.settings.magnification { load(a.settings.mag_size) } else { None };
    if a.looks.len() == MAX_LOOKS {
        a.looks.remove(0);
    }
    a.looks.push(Look {
        tid, name: found.name.clone(), bin_path: found.bin_path.clone(),
        file: found.data.as_ref().and_then(|d| Some((args.rsplit('/').next()?.into(), pe::largest(d)))),
        icon: icon.clone(), icon_hires: icon_hires.clone(),
    });
    // The window can be faster than this message.
    if a.items.iter().flat_map(DockItem::owners).any(|t| identity::descends(&records, t, tid)) {
        return;
    }
    let start = Some(Start { tid, since: sys::uptime_ms() });
    if let Some(index) = starting::slot(&a.items, &found.bin_path) {
        a.items[index].start = start;
        a.items[index].bounce = bounce(0);
    } else {
        a.items.push(DockItem {
            name: found.name, bin_path: found.bin_path, icon, icon_hires,
            start, bounce: bounce(0), ..DockItem::default()
        });
    }
    a.needs_redraw = true;
    crate::ensure_fast_timer();
}

/// Give a new window to the program that was started for it. False if the
/// window has another origin.
pub fn adopt(a: &mut DockApp, owner: u32, records: &[u8]) -> bool {
    let Some(look) = a.looks.iter().find(|l| {
        identity::descends(records, owner, l.tid)
            && starting::may_own(owner, l.tid, a.items.iter().flat_map(DockItem::owners))
    }) else {
        return false;
    };
    let start = look.tid;
    // Another program behind a start file brings its own icon.
    let own_edge = look.file.as_ref().map_or(0, |(file, edge)| {
        if identity::hosted_by(records, owner, file) { *edge } else { 0 }
    });
    let waiting = a.items.iter().position(|i| i.start.is_some_and(|s| s.tid == start));
    let index = waiting.or_else(|| {
        a.items.iter().position(|i| i.pinned && i.tid == 0 && i.start.is_none() && i.bin_path == look.bin_path)
    }).unwrap_or_else(|| {
        a.items.push(DockItem {
            name: look.name.clone(), bin_path: look.bin_path.clone(),
            icon: look.icon.clone(), icon_hires: look.icon_hires.clone(), ..DockItem::default()
        });
        a.items.len() - 1
    });
    let item = &mut a.items[index];
    if item.tid == 0 {
        item.tid = owner;
    } else {
        item.others.push(owner);
    }
    item.running = true;
    item.start = None;
    item.own_edge = own_edge;
    if let Some(b) = &mut item.bounce {
        b.settle(sys::uptime_ms());
    }
    a.needs_redraw = true;
    true
}

fn stop_waiting(a: &mut DockApp, tid: u32) {
    let Some(index) = a.items.iter().position(|i| i.start.is_some_and(|s| s.tid == tid)) else { return };
    let item = &mut a.items[index];
    item.start = None;
    if let Some(b) = &mut item.bounce {
        b.settle(sys::uptime_ms());
    }
    if !item.running && !item.pinned {
        crate::remove_item(a, index);
    }
    crate::regroup(a);
    a.needs_redraw = true;
}

/// The program has ended or crashed, with or without a window.
pub fn ended(a: &mut DockApp, tid: u32) {
    if a.looks.iter().any(|l| l.tid == tid) {
        a.looks.retain(|l| l.tid != tid);
        stop_waiting(a, tid);
    }
}

/// Once per second, in case an exit was missed or no window ever comes.
pub fn review(a: &mut DockApp) {
    let gone: Vec<u32> = a.looks.iter().map(|l| l.tid).filter(|t| !alive(*t)).collect();
    for tid in gone {
        ended(a, tid);
    }
    let now = sys::uptime_ms();
    while let Some(start) = a.items.iter().filter_map(|i| i.start)
        .find(|s| now.wrapping_sub(s.since) >= starting::GIVE_UP_MS)
    {
        stop_waiting(a, start.tid);
    }
}

/// Move the icons. True if something has to be drawn.
pub fn animate(a: &mut DockApp) -> bool {
    let now = sys::uptime_ms();
    let enabled = anyui::theme::animations_enabled();
    let mut changed = false;
    for item in &mut a.items {
        let Some(b) = &mut item.bounce else { continue };
        changed |= b.advance(now);
        if !enabled || b.ended(now) {
            item.bounce = None;
            changed = true;
        }
    }
    changed
}

/// A slow start brings an auto-hidden Dock out for a moment.
pub fn wants_attention(a: &DockApp) -> bool {
    let now = sys::uptime_ms();
    a.items.iter().filter_map(|i| i.start).any(|s| {
        (starting::SHOW_AFTER_MS..starting::SHOW_UNTIL_MS).contains(&now.wrapping_sub(s.since))
    })
}
