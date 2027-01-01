//! Reads the installed programs and their icons in the background. A cold
//! disk takes seconds, and the Dock has to keep moving meanwhile.
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use anyos_std::process::Thread;

use crate::launcher_layout::{bundle_parts, fold, tell_apart};
use crate::types::Icon;

pub struct Program {
    pub path: String,
    /// Folder below /Applications, empty for most programs.
    pub folder: String,
    pub title: String,
    /// The system that a program from elsewhere was made for, else empty.
    pub made_for: &'static str,
    /// Translated and original name, folded for the search.
    pub names: [String; 2],
    pub keywords: String,
}

pub enum News { Programs(Vec<Program>), Icon(String, Option<Icon>) }

struct Job { known: Vec<String>, size: u32, scale: u32 }
struct Node { scale: u32, news: News, next: *mut Node }

static JOB: AtomicPtr<Job> = AtomicPtr::new(null_mut());
static NEWS: AtomicPtr<Node> = AtomicPtr::new(null_mut());
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Ask for the list and for every icon that is not known yet. A reader that
/// still runs picks up the latest request when it is done.
pub fn request(known: Vec<String>, size: u32, scale: u32) {
    let job = Box::into_raw(Box::new(Job { known, size, scale }));
    let old = JOB.swap(job, Ordering::AcqRel);
    if !old.is_null() { drop(unsafe { Box::from_raw(old) }); }
    start();
}

fn start() {
    if RUNNING.swap(true, Ordering::AcqRel) { return; }
    match Thread::spawn_with_stack(read, 256 * 1024, "dock-programs") {
        Ok(thread) => core::mem::forget(thread),
        Err(_) => RUNNING.store(false, Ordering::Release),
    }
}

/// Everything since the last call, oldest first, with its display scale.
pub fn news() -> Vec<(u32, News)> {
    let mut node = NEWS.swap(null_mut(), Ordering::AcqRel);
    let mut all = Vec::new();
    while !node.is_null() {
        let Node { scale, news, next } = *unsafe { Box::from_raw(node) };
        all.push((scale, news));
        node = next;
    }
    all.reverse();
    all
}

fn post(scale: u32, news: News) {
    let node = Box::into_raw(Box::new(Node { scale, news, next: null_mut() }));
    let mut head = NEWS.load(Ordering::Acquire);
    loop {
        unsafe { (*node).next = head };
        match NEWS.compare_exchange(head, node, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return,
            Err(now) => head = now,
        }
    }
}

fn read() {
    loop {
        let job = JOB.swap(null_mut(), Ordering::AcqRel);
        if job.is_null() {
            RUNNING.store(false, Ordering::Release);
            // A request between the two lines above found this thread running.
            if JOB.load(Ordering::Acquire).is_null() || RUNNING.swap(true, Ordering::AcqRel) { return; }
            continue;
        }
        let Job { known, size, scale } = *unsafe { Box::from_raw(job) };
        let mut found: Vec<Program> = anyos_std::icons::collect_app_bundles().into_iter()
            .chain(anyos_std::icons::collect_personal_app_bundles())
            .map(describe).collect();
        found.sort_by(|a, b| a.names[0].cmp(&b.names[0]));
        let names: Vec<_> = found.iter().map(|p| (p.title.as_str(), p.made_for)).collect();
        let titles = tell_apart(&names);
        for (program, title) in found.iter_mut().zip(titles) { program.title = title; }
        // Icons at the top of the panel come first.
        let mut wanted: Vec<(bool, String)> = found.iter().filter(|p| !known.contains(&p.path))
            .map(|p| (!p.folder.is_empty(), p.path.clone())).collect();
        wanted.sort_by_key(|w| w.0);
        post(scale, News::Programs(found));
        for (_, path) in wanted {
            let file = anyos_std::icons::app_icon_path(&path);
            let icon = crate::config::load_icon_at(&file, libanyui_client::dpi::scale_size(size, scale));
            post(scale, News::Icon(path, icon));
        }
    }
}

fn describe(path: String) -> Program {
    let (folder, file) = bundle_parts(&path);
    let folder = String::from(folder);
    let mut name = String::from(file.strip_suffix(".app").unwrap_or(file));
    let (mut keywords, mut made_for) = (String::new(), "");
    let info = anyos_std::fs::read_to_vec(&alloc::format!("{}/Info.conf", path)).unwrap_or_default();
    for (key, value) in core::str::from_utf8(&info).unwrap_or("").lines().filter_map(|l| l.trim().split_once('=')) {
        match key.trim() {
            "name" if !value.trim().is_empty() => name = value.trim().into(),
            "keywords" => keywords = fold(value),
            "lxe_desktop" => made_for = "Linux",
            "wxe_link" => made_for = "Windows",
            "axe_package" => made_for = "Android",
            "mxe_exec" => made_for = "Mac",
            _ => {}
        }
    }
    let title = String::from(anyos_std::i18n::t(&name));
    Program { names: [fold(&title), fold(&name)], path, folder, title, made_for, keywords }
}
