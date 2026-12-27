//! The file dialog for `<input type="file">`.

use alloc::{string::String, vec::Vec};

use anyos_std::{fs, i18n::t};
use libanyui_client as ui;
use libwebview::file_input::ChosenFile;

/// A page may ask only shortly after the user did something.
const ACTIVATION_MS: u32 = 5000;
/// The files stay in memory until the page has sent them.
const MAX_BYTES: u64 = 256 << 20;

struct Wish {
    /// The number of the page. Another page in the same tab gets nothing.
    page: u32,
    node: usize,
    /// `None` while the user has not answered yet.
    files: Option<Vec<ChosenFile>>,
}

static mut WISH: Option<Wish> = None;
static mut TIMER: u32 = 0;

/// Only the UI thread comes here.
fn wish() -> &'static mut Option<Wish> {
    unsafe { &mut *core::ptr::addr_of_mut!(WISH) }
}

fn timer() -> &'static mut u32 {
    unsafe { &mut *core::ptr::addr_of_mut!(TIMER) }
}

fn tab_of(page: u32) -> Option<usize> {
    crate::state().tabs.iter().position(|tab| tab.load_state.generation == page)
}

/// A click on the page wants files for this field.
pub(crate) fn ask(tab_index: usize, node: usize) {
    let st = crate::state();
    let Some(tab) = st.tabs.get(tab_index) else { return };
    let recent = tab.video_activation
        .is_some_and(|time| anyos_std::sys::uptime_ms().wrapping_sub(time) < ACTIVATION_MS);
    // Files for a page that has gone are of no use any more.
    let waiting = wish().as_ref().is_some_and(|wish| wish.files.is_none() || tab_of(wish.page).is_some());
    if !recent || st.active_tab != tab_index || waiting {
        return;
    }
    *wish() = Some(Wish { page: tab.load_state.generation, node, files: None });
    // The dialog runs its own event loop, so it opens from a timer.
    *timer() = ui::set_timer(1, || {
        if *timer() != 0 {
            crate::defer_kill_timer(core::mem::take(timer()));
            choose();
        }
    });
}

fn choose() {
    let Some((page, node)) = wish().as_ref().map(|wish| (wish.page, wish.node)) else { return };
    let wanted = tab_of(page).and_then(|index| crate::state().tabs[index].webview.file_wish(node));
    let Some(wanted) = wanted else {
        *wish() = None;
        return;
    };
    let owner = ui::Widget::id(&crate::state().win);
    let paths = ui::FilePanel {
        owner, files: true, many: wanted.many, kinds: &wanted.kinds,
        title: t("Choose File"), action: t("Open"), ..Default::default()
    }.run();
    let files = read(&paths);
    match (tab_of(page), files) {
        (Some(index), Some(files)) if !files.is_empty() => {
            *wish() = Some(Wish { page, node, files: Some(files) });
            drain(index);
        }
        _ => *wish() = None,
    }
}

/// `None` after telling the user that a file cannot be used.
fn read(paths: &[String]) -> Option<Vec<ChosenFile>> {
    let mut stat = [0u32; 7];
    let size: u64 = paths.iter().map(|path| if fs::stat(path, &mut stat) == 0 { stat[1] as u64 } else { 0 }).sum();
    if size > MAX_BYTES {
        ui::MessageBox::show(ui::MessageBoxType::Info, t("These files are too large. Together they may have up to 256 MB."), None);
        return None;
    }
    let mut files = Vec::new();
    for path in paths {
        let Ok(data) = fs::read_to_vec(path) else {
            ui::MessageBox::show(ui::MessageBoxType::Info, t("The file could not be read."), None);
            return None;
        };
        let known = fs::stat(path, &mut stat) == 0 && stat[6] != 0;
        files.push(ChosenFile {
            name: String::from(path.rsplit('/').next().unwrap_or(path)),
            data,
            modified: known.then(|| stat[6] as f64 * 1000.0),
        });
    }
    Some(files)
}

/// Hand the files over once no script of the page is running.
pub(crate) fn drain(tab_index: usize) {
    let Some(tab) = crate::state().tabs.get_mut(tab_index) else { return };
    let ready = wish().as_ref().is_some_and(|wish| wish.files.is_some() && wish.page == tab.load_state.generation);
    if !ready || tab.js_worker_busy {
        return;
    }
    let Some(Wish { node, files: Some(files), .. }) = wish().take() else { return };
    tab.webview.choose_files(node, files);
    crate::callbacks::process_dom_event_side_effects(tab_index);
    crate::ensure_anim_timer();
}
