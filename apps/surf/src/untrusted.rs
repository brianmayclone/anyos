//! Shown instead of a page whose server could not prove its identity.
//!
//! The view belongs to Surf, not to a web page: no page can imitate the
//! button or press it.

use alloc::string::String;
use anyos_std::i18n::{t, tf};
use anyos_std::process::Thread;
use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as ui;
use ui::Widget;

/// Why a page was not opened.
pub(crate) struct Refusal {
    /// The server that was refused. After a redirect it is not the one in `url`.
    pub(crate) host: String,
    pub(crate) code: i32,
    pub(crate) url: String,
    /// What a form sent, to send it again.
    pub(crate) body: Option<String>,
    pub(crate) replace: bool,
    /// The question of the system was answered; the warning may be shown.
    pub(crate) asked: bool,
    /// The user has decided to trust the server.
    pub(crate) allowed: bool,
}

struct Shown {
    view: ui::View,
    tab: usize,
    generation: u32,
    light: bool,
}

static mut SHOWN: Option<Shown> = None;

const IDLE: u32 = 0;
const ASKING: u32 = 1;
const TRUSTED: u32 = 2;
const REFUSED: u32 = 3;
static ANSWER: AtomicU32 = AtomicU32::new(IDLE);
/// Written before the thread starts, read by it and by the timer.
static mut HOST: String = String::new();
static TIMER: AtomicU32 = AtomicU32::new(0);

fn reason(code: i32) -> &'static str {
    t(match code {
        -16 => "The certificate of this server has expired.",
        -17 => "The certificate of this server is not valid yet. Check whether the date of this computer is right.",
        -18 => "The certificate of this server belongs to a different server name.",
        -19 => "anyOS does not know who issued the certificate of this server.",
        -20 => "This server issued its certificate itself. Nobody else has confirmed it.",
        -21 => "The certificate of this server was revoked. There is no exception for this.",
        _ => "The certificate of this server is unusable or does not belong to it. There is no exception for this.",
    })
}

/// Bring the view in line with the active tab.
pub(crate) fn update() {
    let st = crate::state();
    let index = st.active_tab;
    if st.tabs[index].untrusted.as_ref().is_some_and(|refusal| refusal.allowed) {
        return open_again();
    }
    // The system asks first. Its dialog stands over the page that was open.
    if st.tabs[index].untrusted.as_ref().is_some_and(|refusal| !refusal.asked) {
        ask();
    }
    let light = ui::theme::is_light();
    let shown = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    let tab = &st.tabs[index];
    let refused = tab.untrusted.as_ref().filter(|refusal| refusal.asked);
    let generation = tab.load_state.generation;
    if let Some(old) = shown {
        if refused.is_some() && (old.tab, old.generation, old.light) == (index, generation, light) {
            return;
        }
        old.view.remove();
        *shown = None;
        if refused.is_none() {
            let player = tab.media.as_ref().is_some_and(|p| p.full_tab());
            tab.webview.scroll_view().set_visible(!player);
        }
    }
    if let Some(refusal) = refused {
        tab.webview.scroll_view().set_visible(false);
        let view = build(refusal);
        st.content_view.add(&view);
        *shown = Some(Shown { view, tab: index, generation, light });
    }
}

fn build(refusal: &Refusal) -> ui::View {
    let tc = ui::theme::colors();
    let page = ui::View::new();
    page.set_dock(ui::DOCK_FILL);
    page.set_color(tc.window_bg);

    let top = ui::View::new();
    top.set_dock(ui::DOCK_TOP);
    top.set_size(400, 64);
    top.set_margin(48, 48, 48, 12);
    let sign = ui::ImageView::new(56, 56);
    let pixels = ui::dpi::scale_size(56, ui::theme::get_scale_factor());
    if let Some(image) = ui::Icon::load_scaled("/System/media/icons/system/certificate.ico", pixels) {
        sign.set_pixels(&image.pixels, image.width, image.height);
    }
    top.add(&sign);
    page.add(&top);

    let server = tf("Server: {}", &[&refusal.host]);
    for (text, h, size, bold, color) in [
        (t("This connection is not private"), 32, 22, true, tc.text),
        (server.as_str(), 28, 14, true, tc.text),
        (reason(refusal.code), 24, 13, false, tc.text),
        (t("Someone could pretend to be this server and read passwords or messages you send."), 40, 13, false, tc.text_secondary),
    ] {
        let label = ui::Label::new(text);
        label.set_dock(ui::DOCK_TOP);
        label.set_size(400, h);
        label.set_margin(48, 0, 48, 6);
        label.set_font_size(size);
        if bold {
            label.set_font(1);
        }
        label.set_text_color(color);
        page.add(&label);
    }

    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_TOP);
    bar.set_size(400, 34);
    bar.set_margin(48, 10, 48, 0);
    let back = ui::Button::new(t("Back"));
    back.set_position(0, 0);
    back.set_size(130, 32);
    ui::form::primary(&back);
    back.on_click(|_| leave());
    bar.add(&back);
    if libtls::may_be_trusted(refusal.code) {
        let open = ui::Button::new(t("Open anyway…"));
        open.set_position(142, 0);
        open.set_size(170, 32);
        open.on_click(|_| ask());
        bar.add(&open);
    }
    page.add(&bar);
    page
}

/// Return to the page that was open before.
fn leave() {
    let index = crate::state().active_tab;
    if crate::state().tabs[index].untrusted.take().is_some() {
        crate::tab::stay(index);
        crate::resize_active_webview_now();
    }
}

/// The question of the system blocks, so it runs beside the window.
fn ask() {
    let st = crate::state();
    let Some(refusal) = &mut st.tabs[st.active_tab].untrusted else { return };
    if ANSWER.compare_exchange(IDLE, ASKING, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        // One question at a time. The answer to this one shows the page.
        return;
    }
    unsafe { *core::ptr::addr_of_mut!(HOST) = refusal.host.clone() };
    let work = || {
        let host = unsafe { &*core::ptr::addr_of!(HOST) };
        let answer = if libtls::ask(host) { TRUSTED } else { REFUSED };
        ANSWER.store(answer, Ordering::SeqCst);
    };
    match Thread::spawn_with_stack(work, 256 * 1024, "surf-trust") {
        // The answer is a number, nobody has to join the thread.
        Ok(thread) => core::mem::forget(thread),
        Err(_) => {
            refusal.asked = true;
            return ANSWER.store(IDLE, Ordering::SeqCst);
        }
    }
    TIMER.store(ui::set_timer(100, answered), Ordering::SeqCst);
}

fn answered() {
    let answer = ANSWER.load(Ordering::SeqCst);
    if answer == ASKING {
        return;
    }
    ui::kill_timer(TIMER.swap(0, Ordering::SeqCst));
    let host = core::mem::take(unsafe { &mut *core::ptr::addr_of_mut!(HOST) });
    ANSWER.store(IDLE, Ordering::SeqCst);
    for refusal in crate::state().tabs.iter_mut().filter_map(|tab| tab.untrusted.as_mut()) {
        if refusal.host == host {
            refusal.asked = true;
            refusal.allowed |= answer == TRUSTED;
        }
    }
    update();
}

fn open_again() {
    let st = crate::state();
    let Some(refusal) = st.tabs[st.active_tab].untrusted.take() else { return };
    match refusal.body {
        Some(body) => crate::tab::navigate_post(&refusal.url, &body),
        None => crate::tab::navigate_with_history(&refusal.url, refusal.replace),
    }
}
