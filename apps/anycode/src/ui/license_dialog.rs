//! Shows the license of tools that are not free software. Nothing is loaded
//! before the user has agreed, and nothing is chosen beforehand.
use alloc::{boxed::Box, string::String};
use anyos_std::{i18n::t, process};
use core::sync::atomic::{AtomicPtr, Ordering};
use libanyui_client as ui;
use ui::Widget;

use crate::logic::android;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 520;

struct State {
    window: u32,
    text: u32,
    note: u32,
    check: u32,
    accept: u32,
    timer: u32,
    loaded: bool,
    agreed: fn(),
}

static mut STATE: Option<State> = None;
/// What the thread found: the license, or nothing.
static RESULT: AtomicPtr<Option<String>> = AtomicPtr::new(core::ptr::null_mut());
/// Dropping a thread waits for its end, so it is kept until the next one.
static mut WORKER: Option<process::Thread> = None;

fn state() -> &'static mut Option<State> {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

fn take() -> Option<Option<String>> {
    let found = RESULT.swap(core::ptr::null_mut(), Ordering::AcqRel);
    (!found.is_null()).then(|| *unsafe { Box::from_raw(found) })
}

fn load() {
    let list = if libhttp_client::init() { libhttp_client::get(android::LIST) } else { None };
    let text = list.and_then(|list| android::license(&String::from_utf8_lossy(&list)));
    drop(take());
    RESULT.store(Box::into_raw(Box::new(text)), Ordering::Release);
}

/// Asks for the license of the Android SDK. `agreed` is called when the user
/// accepts it.
pub fn ask(agreed: fn()) {
    if let Some(open) = state() {
        return ui::Control::from_id(open.window).focus();
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("License of the Android SDK"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);
    let label = |text: &str, y: i32, height: u32| {
        let label = ui::Label::new(text);
        label.set_position(24, y);
        label.set_size(WIDTH - 48, height);
        label.set_text_color(tc.text_secondary);
        content.add(&label);
        label
    };
    label(t("The Android SDK comes from Google and has its own license. Please read it."), 18, 20);
    let text = ui::TextArea::new();
    text.set_position(24, 46);
    text.set_size(WIDTH - 48, 344);
    text.set_color(tc.control_bg);
    text.set_text_color(tc.text);
    text.set_read_only(true);
    // Breaks long lines.
    text.set_state(3);
    text.set_text(t("Loading the license..."));
    content.add(&text);
    let check = ui::Checkbox::new(t("I have read the license and agree to it"));
    check.set_position(24, 400);
    check.set_size(WIDTH - 48, 24);
    check.set_enabled(false);
    content.add(&check);
    let note = label("", 432, 20);
    let button = |text: &str, x: i32, color: u32| {
        let button = ui::Button::new(text);
        button.set_position(x, HEIGHT as i32 - 50);
        button.set_size(116, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), WIDTH as i32 - 24 - 116 - 10 - 116, tc.control_bg);
    let accept = button(t("Accept"), WIDTH as i32 - 24 - 116, tc.accent);
    accept.set_enabled(false);
    let accept_id = accept.id();
    check.on_checked_changed(move |e| {
        let ready = state().as_ref().is_some_and(|s| s.loaded);
        ui::Control::from_id(accept_id).set_enabled(e.checked && ready);
    });
    accept.on_click(|_| {
        let ready = state().as_ref().is_some_and(|s| s.loaded && ui::Control::from_id(s.check).get_state() != 0);
        if ready {
            if let Some(agreed) = close() {
                agreed();
            }
        }
    });
    cancel.on_click(|_| drop(close()));
    win.on_close(|_| drop(forget()));
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    let timer = ui::set_timer(120, tick);
    *state() = Some(State { window: id, text: text.id(), note: note.id(), check: check.id(), accept: accept_id, timer, loaded: false, agreed });
    drop(take());
    let thread = process::Thread::spawn_with_stack(load, 256 * 1024, "anycode-license").ok();
    if thread.is_none() {
        show(None);
    }
    unsafe { *core::ptr::addr_of_mut!(WORKER) = thread };
}

fn tick() {
    if let Some(found) = take() {
        show(found);
    }
}

fn show(found: Option<String>) {
    let Some(s) = state() else { return };
    ui::kill_timer(core::mem::take(&mut s.timer));
    let Some(text) = found else {
        ui::Control::from_id(s.text).set_text("");
        ui::Control::from_id(s.note).set_text(t("The license could not be loaded, so nothing can be installed. Please check the network connection."));
        return;
    };
    s.loaded = true;
    ui::Control::from_id(s.text).set_text(&text);
    ui::TextArea::from_id(s.text).set_cursor(0);
    ui::Control::from_id(s.check).set_enabled(true);
    ui::Control::from_id(s.accept).set_enabled(false);
}

/// The dialog is gone. Gives what was to be done after agreeing.
fn forget() -> Option<fn()> {
    let s = state().take()?;
    if s.timer != 0 {
        ui::kill_timer(s.timer);
    }
    Some(s.agreed)
}

fn close() -> Option<fn()> {
    let window = state().as_ref()?.window;
    let agreed = forget();
    ui::Window::from_id(window).destroy();
    agreed
}
