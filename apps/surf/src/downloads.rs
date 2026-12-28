//! Files on their way from a server to the disk.
//!
//! The bytes start flowing into a hidden file at once, while the user still
//! chooses a place. The file gets its name only when it is complete.
mod panel;
mod receive;

use crate::http::{download, Response, Url};
use crate::mailbox::Mailbox;
use alloc::{format, string::String, sync::Arc, vec::Vec};
use anyos_std::{fs, i18n::t};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use libanyui_client as ui;
use receive::{Job, Source};

/// Older finished downloads leave the list.
const KEPT: usize = 7;
const TICK_MS: u32 = 200;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
pub(crate) enum Phase {
    Running,
    Done,
    Failed,
    NoSpace,
}

/// What the receiving thread and the window know about one file.
pub(crate) struct Shared {
    phase: AtomicU32,
    pub(crate) received: AtomicU64,
    /// 0 if the server does not say.
    pub(crate) total: AtomicU64,
    /// Everything has arrived.
    pub(crate) complete: AtomicBool,
    /// Carries the chosen path. Cancelled together with the download.
    pub(crate) target: Mailbox<String>,
    /// The MIME type that the server named.
    pub(crate) kind: Mailbox<String>,
}

impl Shared {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            phase: AtomicU32::new(Phase::Running as u32),
            received: AtomicU64::new(0),
            total: AtomicU64::new(0),
            complete: AtomicBool::new(false),
            target: Mailbox::new(),
            kind: Mailbox::new(),
        })
    }

    pub(crate) fn phase(&self) -> Phase {
        match self.phase.load(Relaxed) {
            0 => Phase::Running,
            1 => Phase::Done,
            2 => Phase::Failed,
            _ => Phase::NoSpace,
        }
    }

    pub(crate) fn end(&self, phase: Phase) {
        self.phase.store(phase as u32, Relaxed);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.target.cancelled.load(Relaxed)
    }
}

struct Item {
    id: u32,
    name: String,
    /// Empty until the user chose a place.
    path: String,
    /// The hidden file with the bytes so far.
    part: String,
    /// Where it can be fetched again. Answers to forms cannot.
    again: Option<Url>,
    shared: Arc<Shared>,
    /// Bytes and time of the last look, and the speed since then.
    seen: (u64, u32),
    speed: u64,
    told: bool,
}

impl Item {
    fn running(&self) -> bool {
        self.shared.phase() == Phase::Running
    }
}

#[derive(Default)]
struct Downloads {
    items: Vec<Item>,
    next: u32,
    timer: u32,
    asking: bool,
    ask_timer: u32,
    panel: Option<panel::Panel>,
    closed_at: u32,
    /// Icon, bar and percent that the button shows.
    shown: Option<(bool, u32)>,
}

static mut DOWNLOADS: Option<Downloads> = None;

/// UI thread only.
fn all() -> &'static mut Downloads {
    unsafe { (*core::ptr::addr_of_mut!(DOWNLOADS)).get_or_insert_with(Downloads::default) }
}

fn folder() -> String {
    let mut buf = [0u8; 257];
    let n = anyos_std::process::gethomedir(anyos_std::process::getuid(), &mut buf) as usize;
    let home = buf.get(..n).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
    let home = home.trim_end_matches('/');
    let folder = format!("{home}/Downloads");
    // The user may have deleted it.
    anyos_std::user_dirs::ensure();
    if exists(&folder) {
        folder
    } else if home.is_empty() {
        "/tmp".into()
    } else {
        home.into()
    }
}

fn exists(path: &str) -> bool {
    fs::stat(path, &mut [0u32; 7]) == 0
}

/// A navigation that turned out to be a file.
pub(crate) fn from_response(mut response: Response, post: bool) {
    let Some(transfer) = response.transfer.take() else { return };
    let url = response.final_url.take();
    let name = download::file_name(&response.headers, url.as_ref().map_or("", |u| &u.path), "");
    let again = url.filter(|_| !post);
    start(name, String::new(), again, Source::Open(transfer, response.headers));
}

/// A link with a `download` attribute.
pub(crate) fn from_link(url: Url, wish: &str) {
    let name = download::file_name("", &url.path, wish);
    let (again, cookies) = (crate::http::clone_url(&url), crate::state().cookies.clone());
    start(name, String::new(), Some(again), Source::Fetch(url, cookies));
}

/// Follow a link with a `download` attribute. False if it has to be opened
/// like any other: pages may only name files of their own origin.
pub(crate) fn from_page(tab: &crate::tab::TabState, address: &str, wish: &libwebview::js::Download) -> bool {
    let address = address.trim();
    if let Some(data) = &wish.data {
        from_data(data.clone(), &wish.name);
        return true;
    }
    if address.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:")) {
        if let Some(data) = crate::resources::data_uri_content(address) {
            from_data(data, &wish.name);
        }
        return true;
    }
    if address.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("blob:")) {
        return true; // already released
    }
    let Some(page) = tab.current_url.as_ref().filter(|b| matches!(b.scheme.as_str(), "http" | "https")) else { return false };
    let Some(base) = tab.base_url() else { return false };
    let url = crate::http::resolve_url(&base, address);
    let own = url.scheme == page.scheme && url.host.eq_ignore_ascii_case(&page.host) && url.port == page.port;
    if own {
        from_link(url, &wish.name);
    }
    own
}

/// Content that the page made itself.
pub(crate) fn from_data(data: Vec<u8>, wish: &str) {
    start(download::file_name("", "", wish), String::new(), None, Source::Data(data));
}

fn start(name: String, path: String, again: Option<Url>, source: Source) {
    let st = all();
    st.next += 1;
    let shared = Shared::new();
    let part = format!("{}/.surf-{}-{}.part", folder(), anyos_std::process::getpid(), st.next);
    let chosen = !path.is_empty();
    if chosen {
        shared.target.push(path.clone());
    }
    crate::surf_log!("[surf] download {} starts", st.next);
    if !receive::submit(Job { source, part: part.clone(), shared: shared.clone() }) {
        shared.end(Phase::Failed);
    }
    st.items.push(Item {
        id: st.next, name, path, part, again, shared, seen: (0, anyos_std::sys::uptime_ms()), speed: 0, told: false,
    });
    while st.items.len() > KEPT {
        let Some(old) = st.items.iter().position(|i| !i.running()) else { break };
        st.items.remove(old);
    }
    if st.timer == 0 {
        st.timer = ui::set_timer(TICK_MS, tick);
    }
    if !chosen {
        ask_soon();
    }
    refresh(true);
}

/// The dialog runs its own event loop, so it opens from a timer of its own
/// and never from inside the handling of a response.
fn ask_soon() {
    let st = all();
    if st.ask_timer == 0 && !st.asking {
        st.ask_timer = ui::set_timer(1, || {
            let st = all();
            if st.ask_timer != 0 {
                crate::defer_kill_timer(core::mem::take(&mut st.ask_timer));
                ask();
            }
        });
    }
}

fn ask() {
    while let Some((id, name)) = all().items.iter().find(|i| i.path.is_empty() && i.running())
        .map(|i| (i.id, i.name.clone()))
    {
        all().asking = true;
        close_panel();
        let folder = folder();
        // Others may still be on their way to the same name.
        let name = download::free_name(&name, |name| {
            let path = format!("{folder}/{name}");
            exists(&path) || all().items.iter().any(|i| i.running() && i.path == path)
        });
        let title = t("Save Download");
        let owner = ui::Widget::id(&crate::state().win);
        let chosen = ui::FilePanel { owner, files: true, save: true, folder: &folder, name: &name, title, action: t("Save"), ..Default::default() }.run();
        all().asking = false;
        match (chosen.into_iter().next(), all().items.iter_mut().find(|i| i.id == id)) {
            (Some(path), Some(item)) => {
                item.name = String::from(path.rsplit('/').next().unwrap_or(&name));
                item.path = path.clone();
                item.shared.target.push(path);
            }
            (None, Some(_)) => cancel(id),
            _ => {}
        }
        refresh(true);
    }
}

fn cancel(id: u32) {
    let st = all();
    if let Some(at) = st.items.iter().position(|i| i.id == id) {
        let item = st.items.remove(at);
        // The thread removes the hidden file.
        item.shared.target.cancelled.store(true, Relaxed);
        crate::surf_log!("[surf] download {} cancelled", id);
    }
    refresh(true);
}

fn retry(id: u32) {
    let st = all();
    let Some(at) = st.items.iter().position(|i| i.id == id && !i.running() && i.again.is_some()) else { return };
    let mut item = st.items.remove(at);
    if let Some(url) = item.again.take() {
        let again = crate::http::clone_url(&url);
        start(item.name, item.path, Some(again), Source::Fetch(url, crate::state().cookies.clone()));
    }
}

fn clear() {
    all().items.retain(Item::running);
    refresh(true);
}

/// Another window has the focus.
static BEHIND: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_behind(behind: bool) {
    BEHIND.store(behind, Relaxed);
}

fn tick() {
    let st = all();
    let now = anyos_std::sys::uptime_ms();
    let mut ended = false;
    for item in &mut st.items {
        let passed = now.wrapping_sub(item.seen.1);
        if passed >= 1000 {
            let received = item.shared.received.load(Relaxed);
            let speed = received.saturating_sub(item.seen.0) * 1000 / passed as u64;
            item.speed = if item.speed == 0 { speed } else { (item.speed * 2 + speed) / 3 };
            item.seen = (received, now);
        }
        if !item.running() && !item.told {
            item.told = true;
            ended = true;
            let text = match item.shared.phase() {
                Phase::Done => t("Download finished"),
                _ => t("Download failed"),
            };
            crate::surf_log!("[surf] download {} ends: {:?}", item.id, item.shared.phase());
            // In front, the button tells it. A banner would cover the button.
            if BEHIND.load(Relaxed) && st.panel.is_none() {
                ui::show_notification(text, &item.name, None, 4000);
            }
        }
    }
    if !st.items.iter().any(Item::running) {
        crate::defer_kill_timer(core::mem::take(&mut st.timer));
    }
    refresh(ended);
}

/// Share of all running downloads that has arrived, in percent.
fn percent(items: &[Item]) -> u32 {
    let (mut received, mut total) = (0u64, 0u64);
    for item in items.iter().filter(|i| i.running()) {
        let size = item.shared.total.load(Relaxed);
        if size > 0 {
            received += item.shared.received.load(Relaxed).min(size);
            total += size;
        }
    }
    if total == 0 { 0 } else { (received as u128 * 100 / total as u128) as u32 }
}

/// Bring the button and an open list up to date. `rebuild`: rows changed.
fn refresh(rebuild: bool) {
    let st = all();
    let app = crate::state();
    let busy = st.items.iter().any(Item::running);
    let now = (busy, if busy { percent(&st.items) } else { 100 });
    use ui::Widget;
    if st.shown.is_none() != st.items.is_empty() {
        // Without downloads the address bar gets the room.
        app.btn_downloads.set_visible(!st.items.is_empty());
        app.actions.set_size(if st.items.is_empty() { 76 } else { 112 }, 28);
        app.btn_bookmarks.set_position(if st.items.is_empty() { 8 } else { 44 }, 0);
        app.btn_menu.set_position(if st.items.is_empty() { 44 } else { 80 }, 0);
    }
    if st.items.is_empty() {
        st.shown = None;
        app.downloads_bar.set_visible(false);
        return close_panel();
    }
    if st.shown != Some(now) {
        st.shown = Some(now);
        app.downloads_bar.set_visible(busy);
        app.downloads_bar.set_state(now.1);
        apply_theme();
    } else if rebuild {
        apply_theme();
    }
    if let Some(panel) = &mut st.panel {
        if rebuild {
            panel.rebuild(&st.items);
        }
        panel.update(&st.items);
    }
}

/// The arrow is coloured once everything has arrived, or red if the newest
/// download failed.
pub(crate) fn apply_theme() {
    let tc = ui::theme::colors();
    let done = all().shown.is_some_and(|s| !s.0);
    let failed = all().items.last().is_some_and(|i| matches!(i.shared.phase(), Phase::Failed | Phase::NoSpace));
    let color = if !done { tc.text } else if failed { tc.destructive } else { tc.accent };
    let app = crate::state();
    use ui::Widget;
    app.btn_downloads.set_system_icon("download", ui::IconType::Outline, color, 20);
    app.downloads_bar.set_color(tc.accent);
}

pub(crate) fn toggle_panel() {
    let st = all();
    if st.panel.is_some() {
        return close_panel();
    }
    // The click on the button has just closed the list by taking its focus.
    if anyos_std::sys::uptime_ms().wrapping_sub(st.closed_at) < 250 || st.items.is_empty() {
        return;
    }
    let mut panel = panel::Panel::open();
    panel.rebuild(&st.items);
    panel.update(&st.items);
    st.panel = Some(panel);
}

fn close_panel() {
    let st = all();
    if let Some(panel) = st.panel.take() {
        st.closed_at = anyos_std::sys::uptime_ms();
        panel.close();
    }
}

/// Leave Surf, but not in the middle of a download without asking.
pub(crate) fn quit() {
    let running = all().items.iter().filter(|i| i.running()).count();
    if running == 0 {
        crate::cookie_file::finish();
        return ui::quit();
    }
    ui::MessageBox::confirm(t("Quit and cancel the downloads?"), t("Files that are not complete are deleted."), t("Quit"), || {
        for item in all().items.iter().filter(|i| i.running()) {
            item.shared.target.cancelled.store(true, Relaxed);
            fs::unlink(&item.part);
        }
        crate::cookie_file::finish();
        ui::quit();
    });
}
