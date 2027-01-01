#![no_std]
#![no_main]

anyos_std::entry!(main);

mod directory;
mod ldaps;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use anyos_std::{fs, i18n, println, process, sys, users};
use libanyui_client as ui;
use libconf_schema::{default_string, manifest, RegistryScope, ServiceSchema};
use ui::{IconType, Widget};

const LOGIN_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] =
    &[default_string("state/last_user", "")];
const LOGIN_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const LOGIN_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "system/login",
    RegistryScope::System,
    1,
    &["state"],
    LOGIN_DEFAULTS,
    LOGIN_MIGRATIONS,
);

fn login_schema() -> ServiceSchema<'static> {
    ServiceSchema::new("login", &LOGIN_MANIFEST)
}

/// The picture that the user configured in Settings → Profile
fn read_avatar_path(uid: u32) -> Option<String> {
    accounts::setting(uid, "profiles/avatar")
}

mod accounts;
mod avatar;
mod forgotten;
mod motion;
use avatar::Portrait;
use motion::{ease, interpolate, Layout};

const PASS_H: u32 = 40;
/// The sign-in button sits inside the password field.
const SUBMIT: u32 = 30;
/// Translucent white that works on any wallpaper.
const GLASS: u32 = 0x26FFFFFF;
const ACCENT: u32 = 0xFF2F7CF6;
const HINT: &str = "profiles/password_hint";

static mut LOGIN_UID: u32 = u32::MAX;
/// Lock screen of a running session: only its user, and success is reported
/// with this code to the desktop, which keeps everything else hidden.
const UNLOCKED: u32 = 0x4C4B;
static mut LOCK: bool = false;
fn lock() -> bool {
    unsafe { LOCK }
}
static mut USERS: Option<Vec<(u32, String, String)>> = None;
static mut CURRENT_USER: usize = 0;
static mut SCREEN: Option<Screen> = None;

struct Account {
    portrait: Portrait,
    label: ui::Label,
    hit: ui::Canvas,
    origin: (i32, i32),
    hover: i32,
    start: i32,
    target: i32,
    since: u32,
}

impl Account {
    fn target(&mut self, value: i32) {
        if self.target == value {
            return;
        }
        self.start = self.hover;
        self.target = value;
        self.since = sys::uptime_ms();
    }

    fn rest(&mut self) {
        self.hover = 0;
        self.start = 0;
        self.target = 0;
        self.portrait.emphasis(0);
        self.portrait.place(self.origin.0, self.origin.1);
    }
}

struct Transition {
    index: usize,
    from: (i32, i32),
    to: (i32, i32),
    since: u32,
    back: bool,
}

struct Screen {
    layout: Layout,
    accounts: Vec<Account>,
    name: ui::Label,
    error: ui::Label,
    /// The password hint, after a failed attempt
    hint: ui::Label,
    /// Accounts to choose from. One more is root, if it is only for rescue.
    count: usize,
    field: ui::TextField,
    back: ui::IconButton,
    back_width: u32,
    /// "Forgot password?", and after a click the way to the rescue account
    forgot: ui::IconButton,
    help: forgotten::Help,
    helped: u32,
    /// The hint of the selected account
    aid: Option<String>,
    submit: ui::IconButton,
    prev: ui::IconButton,
    next: ui::IconButton,
    page: usize,
    pending: Option<ldaps::Pending>,
    selected: Option<usize>,
    focused: Option<usize>,
    transition: Option<Transition>,
    timer: u32,
}

fn screen() -> &'static mut Screen {
    // All callbacks run on the single AnyUI dispatch thread.
    unsafe { SCREEN.as_mut().unwrap() }
}

fn label(
    win: &ui::Window,
    text: &str,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    size: u32,
    font: u32,
) -> ui::Label {
    let l = ui::Label::new(text);
    l.set_position(x, y);
    l.set_size(w, h);
    l.set_font_size(size);
    l.set_font(font);
    l.set_text_color(0xFFFFFFFF);
    l.set_text_align(ui::TEXT_ALIGN_CENTER);
    win.add(&l);
    l
}

fn icon(win: &ui::Window, name: &str, x: i32, y: i32, size: u32) -> ui::IconButton {
    let button = ui::IconButton::new("");
    button.set_system_icon(name, IconType::Outline, 0xFFFFFFFF, size);
    button.set_flat_style(true);
    button.set_color(GLASS);
    button.set_position(x, y);
    button.set_size(PASS_H, PASS_H);
    win.add(&button);
    button
}

fn fitted(text: &str, width: u32, font: u16, size: u16) -> String {
    if ui::measure_text(text, font, size).0 <= width {
        return text.into();
    }
    let mut fitted = String::new();
    let limit = width.saturating_sub(ui::measure_text("…", font, size).0);
    for c in text.chars() {
        fitted.push(c);
        if ui::measure_text(&fitted, font, size).0 > limit {
            fitted.pop();
            break;
        }
    }
    fitted.push('…');
    fitted
}
fn user_list() -> &'static mut Vec<(u32, String, String)> {
    unsafe { USERS.as_mut().unwrap() }
}

fn main() -> u32 {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    unsafe { LOCK = process::args(&mut args).split_ascii_whitespace().any(|a| a == "lock") };
    match login_schema().register() {
        Ok(_) => println!("login: schema register OK"),
        Err(err) => println!("login: schema register FAILED: {:?}", err),
    }
    if !lock() && live_sign_in() {
        return process::getuid() as u32;
    }
    if !ui::init() {
        return u32::MAX;
    }
    i18n::init();

    let (mut list, everybody) = accounts::all();
    if lock() {
        let own = process::getuid() as u32;
        list.retain(|u| u.0 == own);
        if list.is_empty() {
            let mut name = [0u8; 64];
            let len = process::getusername(own as u16, &mut name) as usize;
            let name = name.get(..len).and_then(|n| core::str::from_utf8(n).ok()).unwrap_or("");
            list.push((own, name.to_string(), name.to_string()));
        }
    }
    if list.is_empty() {
        // Fallback so we can still try to authenticate manually if needed.
        list.push((1000, "user".to_string(), "User".to_string()));
    }
    // Root is behind the others if it is only for rescue.
    let count = list.len() - usize::from(!everybody && !lock());

    // Pick last_user from confd. Without a persisted last user, start in picker mode.
    let mut current: usize = 0;
    let mut has_last_user = false;
    if let Some(name) = login_schema().read_string("state/last_user") {
        let name = name.trim();
        if !name.is_empty() {
            if let Some(idx) = list[..count].iter().position(|(_, u, _)| u == name) {
                current = idx;
                has_last_user = true;
            }
        }
    }

    // Nobody has to choose from one account.
    has_last_user |= lock() || count == 1;

    unsafe {
        USERS = Some(list);
        CURRENT_USER = current;
    }

    // ── Full-screen overlay ─────────────────────────────────────────────
    let (sw, sh) = ui::screen_size();
    let flags = ui::WIN_FLAG_BORDERLESS
        | ui::WIN_FLAG_ALWAYS_ON_TOP
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_NO_CLOSE
        | ui::WIN_FLAG_NO_MINIMIZE
        | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags(i18n::t("Login"), 0, 0, sw, sh, flags);
    // Keep the horizon visible under a dark neutral tint. A single window
    // fill also avoids allocating and repainting a second full-screen bitmap.
    win.set_color(0x50090B19);
    ui::set_blur_behind(&win, 9);
    let layout = Layout::new(sw, sh, count);
    let date = label(&win, "", 0, 0, sw, 24, 15, 1);
    let time = label(&win, "", 0, 0, sw, 68, 56, 0);
    let mut shown = [0u8; 6];
    update_clock(&date, &time, &mut shown);
    ui::set_timer(1000, move || update_clock(&date, &time, &mut shown));

    let power = icon(&win, "power", sw as i32 - 60, 18, 21);
    let choices = [i18n::t("Sleep"), i18n::t("Restart"), i18n::t("Shut Down"), i18n::t("Use rescue account")];
    let choices = choices[..if count < user_list().len() { 4 } else { 3 }].join("|");
    let menu = ui::ContextMenu::new(&choices);
    menu.on_item_click(|e| match e.index {
        0 => {
            anyos_std::power::sleep();
        }
        1 => process::reboot(),
        2 => process::shutdown(),
        3 => screen().rescue(),
        _ => {}
    });
    win.add(&menu);
    power.set_context_menu(&menu);
    power.set_tooltip(i18n::t("Power"));
    power.on_click(move |_| power.open_popup());
    power.set_visible(!lock());

    let mut accounts = Vec::new();
    for (idx, (uid, username, display)) in user_list().iter().enumerate() {
        let portrait = Portrait::new(layout.diameter, *uid, username, display);
        win.add(&portrait.canvas);
        let name = label(&win, "", 0, 0, layout.cell, 24, 14, 1);

        // A stable hit region includes the name. Lifting a portrait on
        // hover cannot cause spurious enter/leave pairs at its edge.
        let hit = ui::Canvas::new(layout.cell.saturating_sub(8), layout.diameter + 54);
        hit.set_pixel_size(1, 1);
        hit.on_mouse_enter(move |_| screen().highlight(idx, 255));
        hit.on_mouse_leave(move |_| screen().highlight(idx, 0));
        hit.on_mouse_down(move |_, _, _| screen().highlight(idx, 120));
        hit.on_mouse_up(move |_, _, _| screen().highlight(idx, 255));
        hit.on_click(move |_| screen().open(idx, true));
        win.add(&hit);

        accounts.push(Account {
            portrait,
            label: name,
            hit,
            origin: (0, 0),
            hover: 0,
            start: 0,
            target: 0,
            since: 0,
        });
    }
    let prev = icon(&win, "chevron-left", 8, 0, 23);
    let next = icon(&win, "chevron-right", 0, 0, 23);
    prev.on_click(|_| screen().page_by(-1));
    next.on_click(|_| screen().page_by(1));

    let name = label(&win, "", 0, 0, sw, 30, 20, 1);
    let field = ui::TextField::new();
    field.set_password_mode(true);
    field.set_placeholder(i18n::t("Enter password"));
    field.set_font_size(15);
    field.set_color(0x33FFFFFF);
    field.set_text_color(0xFFFFFFFF);
    field.set_style(ui::STYLE_INACTIVE_TEXT, 0xD0FFFFFF);
    field.set_style(ui::STYLE_BORDER, 0x2AFFFFFF);
    field.set_style(ui::STYLE_ACCENT, 0x70FFFFFF);
    field.set_style(ui::STYLE_RADIUS, PASS_H / 2);
    field.set_padding(10, 0, SUBMIT as i32 + 4, 0);
    win.add(&field);
    let submit = icon(&win, "arrow-right", 0, 0, 18);
    submit.set_size(SUBMIT, SUBMIT);
    submit.set_tooltip(i18n::t(if lock() { "Unlock" } else { "Sign in" }));
    let other = i18n::t("Other user");
    let back = ui::IconButton::new(other);
    back.set_system_icon("chevron-left", IconType::Outline, 0xFFFFFFFF, 16);
    back.set_flat_style(true);
    back.set_color(GLASS);
    back.set_font_size(13);
    back.set_text_color(0xFFFFFFFF);
    let back_width = ui::measure_text(other, 0, 13).0 + 42;
    back.set_size(back_width, 28);
    win.add(&back);
    let forgot = forgotten::button(&win);
    let error = label(&win, "", 0, 0, sw, 24, 14, 1);
    error.set_mark(ui::Mark::Error);
    let hint = label(&win, "", 0, 0, sw, 22, 13, 0);

    unsafe {
        SCREEN = Some(Screen {
            layout,
            accounts,
            name,
            error,
            hint,
            count,
            field,
            back,
            back_width,
            forgot,
            help: forgotten::Help::None,
            helped: 0,
            aid: None,
            submit,
            prev,
            next,
            page: current / layout.visible,
            pending: None,
            selected: None,
            focused: None,
            transition: None,
            timer: 0,
        });
    }
    screen().arrange(sw, sh, date, time, power);
    let pf_id = field.id();
    let submitted = move || {
        if screen().selected.is_some() && attempt_login(pf_id) {
            ui::quit();
        }
    };
    ui::set_timer(100, move || {
        let Some(ok) = screen().pending.as_mut().and_then(ldaps::Pending::poll) else { return };
        screen().pending = None;
        if ok {
            unsafe { LOGIN_UID = process::getuid() as u32; }
            ui::quit();
        } else {
            screen().field.set_enabled(true);
            screen().submit.set_enabled(true);
            screen().back.set_enabled(true);
            screen().forgot.set_enabled(true);
            set_login_error(i18n::t("Directory login failed"));
            screen().field.focus();
        }
    });
    submit.on_click(move |_| submitted());
    field.on_submit(move |_| submitted());
    field.on_text_changed(|_| {
        set_login_error("");
    });
    back.on_click(|_| screen().close());
    forgot.on_click(|_| screen().forgotten());
    win.on_key_down(move |key| {
        if key.keycode != ui::KEY_POWER {
            screen().key(key);
        } else if !lock() {
            power.open_popup();
        }
    });
    // Typing always goes to the password. A click on the background leaves
    // the text cursor there, too.
    win.on_click(|_| {
        let s = screen();
        if s.selected.is_some() && s.pending.is_none() {
            s.field.focus();
        }
    });
    if has_last_user {
        screen().open(current, false);
    }

    // A saved mode can become active after the first frame. Keep the
    // controls and pending sign-in alive when replacing the window surface.
    let mut dimensions = (sw, sh);
    ui::set_timer(250, move || {
        let (w, h) = ui::screen_size();
        if w == 0 || h == 0 || dimensions == (w, h) {
            return;
        }
        win.resize(w, h);
        if win.get_size() == (w, h) {
            dimensions = (w, h);
            screen().arrange(w, h, date, time, power);
        }
    });
    println!("login: ui ready");
    ui::run();

    let login_uid = unsafe { LOGIN_UID };
    if lock() {
        return if login_uid == u32::from(list_uid()) { UNLOCKED } else { 1 };
    }
    login_uid
}

/// The live system starts with its only user, who has no password. Whoever
/// signs out gets the usual choice.
fn live_sign_in() -> bool {
    const DONE: &str = "/tmp/.live-signed-in";
    let exists = |path| fs::stat(path, &mut [0; 7]) == 0;
    if process::getuid() != 0 || !exists("/System/live") || exists(DONE) {
        return false;
    }
    // Before the rights of root are gone
    fs::write_bytes(DONE, b"").is_ok() && process::authenticate("live", "")
}

fn list_uid() -> u16 {
    user_list()[0].0 as u16
}
fn current_username() -> &'static str {
    let users = user_list();
    let idx = unsafe { CURRENT_USER };
    users.get(idx).map(|(_, u, _)| u.as_str()).unwrap_or("")
}

fn current_displayname() -> &'static str {
    let users = user_list();
    let idx = unsafe { CURRENT_USER };
    users.get(idx).map(|(_, _, d)| d.as_str()).unwrap_or("")
}

fn set_login_error(message: &str) {
    screen().hint.set_text("");
    screen().error.set_mark(ui::Mark::Error);
    screen().error.set_text(message);
    if message.is_empty() {
        screen().show_help();
    }
    screen().mark_submit();
}

extern "C" fn animate(_: u32, _: u32, _: u64) {
    screen().tick();
}

impl Screen {
    fn wake(&mut self) {
        if self.timer == 0 {
            self.timer = ui::set_timer_raw(16, animate, 0);
        }
    }

    fn arrange(&mut self, w: u32, h: u32, date: ui::Label, time: ui::Label, power: ui::IconButton) {
        let count = self.count;
        let layout = Layout::new(w, h, count);
        let anchor = self.selected.or(self.focused)
            .unwrap_or(self.page * self.layout.visible);
        self.page = anchor / layout.visible;
        self.transition = None;

        let date_y = (h / 10).clamp(16, 158) as i32;
        let date_h = (h / 28).clamp(24, 36);
        date.set_position(0, date_y);
        date.set_size(w, date_h);
        date.set_font_size((h / 43).clamp(15, 24));
        time.set_position(0, date_y + date_h as i32);
        time.set_size(w, (h / 7).clamp(68, 160));
        time.set_font_size((h / 8).clamp(56, 130));
        power.set_position(w as i32 - 60, 18);

        for (i, account) in self.accounts.iter_mut().enumerate() {
            let (uid, username, display) = &user_list()[i];
            if self.layout.diameter != layout.diameter {
                account.portrait = Portrait::render(
                    account.portrait.canvas, layout.diameter, *uid, username, display,
                );
            }
            // The rescue account comes from the middle.
            let middle = (layout.center - layout.diameter as i32 / 2, layout.picker_y);
            let (left, y) = if i < count { layout.origin(i, count) } else { middle };
            account.origin = (left, y);
            let x = left + layout.diameter as i32 / 2 - layout.cell as i32 / 2;
            let size = if layout.cell < 150 { 12 } else { 14 };
            account.label.set_text(&fitted(display, layout.cell.saturating_sub(12), 1, size));
            account.label.set_font_size(size as u32);
            account.label.set_position(x, y + layout.diameter as i32 + 12);
            account.label.set_size(layout.cell, 24);
            account.hit.set_position(x + 4, y - 12);
            account.hit.set_size(layout.cell.saturating_sub(8), layout.diameter + 54);
        }
        let pager_y = layout.picker_y + layout.diameter as i32 / 2 - 20;
        self.prev.set_position(8, pager_y);
        self.next.set_position(w as i32 - 48, pager_y);
        let name_y = layout.form_y + layout.diameter as i32 + 12;
        self.name.set_position(0, name_y);
        self.name.set_size(w, 30);
        let x = layout.center - layout.field_width as i32 / 2;
        let y = name_y + 46;
        let inset = (PASS_H - SUBMIT) as i32 / 2;
        self.submit.set_position(x + layout.field_width as i32 - SUBMIT as i32 - inset, y + inset);
        self.field.set_position(x, y);
        self.field.set_size(layout.field_width, PASS_H);
        self.error.set_position(0, y + PASS_H as i32 + 46);
        self.error.set_size(w, 24);
        self.hint.set_position(0, y + PASS_H as i32 + 70);
        self.hint.set_size(w, 22);
        self.layout = layout;
        self.below_field();
        if let Some(i) = self.selected {
            self.name.set_text(&fitted(current_displayname(), layout.field_width + 60, 1, 20));
            let portrait = &mut self.accounts[i].portrait;
            portrait.emphasis(165);
            portrait.place(layout.center - layout.diameter as i32 / 2, layout.form_y);
        } else {
            self.show_picker();
        }
    }

    /// The button turns blue as soon as there is something to submit.
    fn mark_submit(&self) {
        let mut text = [0u8; 4];
        let empty = self.field.get_text(&mut text) == 0;
        text.fill(0);
        self.submit.set_color(if empty { GLASS } else { ACCENT });
    }

    fn set_form(&self, visible: bool) {
        self.name.set_visible(visible);
        self.field.set_visible(visible);
        self.back.set_visible(visible && self.others());
        self.forgot.set_visible(visible && self.can_help());
        self.below_field();
        self.submit.set_visible(visible);
        self.error.set_visible(visible);
        self.hint.set_visible(visible);
    }

    fn show_picker(&mut self) {
        self.transition = None;
        self.selected = None;
        self.set_form(false);
        self.prev.set_visible(self.page > 0);
        self.next
            .set_visible((self.page + 1) * self.layout.visible < self.count);
        for (i, p) in self.accounts.iter_mut().enumerate() {
            let on_page = i < self.count && i / self.layout.visible == self.page;
            p.portrait.canvas.set_visible(on_page);
            p.hit.set_visible(on_page);
            p.label.set_visible(on_page);
            p.rest();
        }
        let index = self.focused.unwrap_or(self.page * self.layout.visible);
        self.accounts[index].hit.focus();
        if self.focused.is_some() {
            self.highlight(index, 255);
        }
    }

    fn page_by(&mut self, step: i32) {
        self.page = (self.page as i32 + step)
            .clamp(0, ((self.count - 1) / self.layout.visible) as i32)
            as usize;
        self.focused = None;
        self.show_picker();
    }

    fn key(&mut self, key: &ui::KeyEvent) {
        if self.selected.is_some() {
            if key.keycode == ui::KEY_ESCAPE {
                self.close();
            } else {
                self.type_ahead(key);
            }
            return;
        }
        let count = self.count;
        let first = self.page * self.layout.visible;
        let active = self.focused.unwrap_or(first);
        match key.keycode {
            ui::KEY_TAB | ui::KEY_UP | ui::KEY_DOWN => {
                let reverse = key.keycode == ui::KEY_UP || key.shift();
                let idx = if reverse {
                    (active + count - 1) % count
                } else if self.focused.is_none() {
                    first
                } else {
                    (active + 1) % count
                };
                self.page = idx / self.layout.visible;
                self.focused = Some(idx);
                self.show_picker();
            }
            // The first horizontal key opens the default account. Nothing
            // can be typed or submitted until its field is actually visible.
            ui::KEY_LEFT | ui::KEY_RIGHT | ui::KEY_ENTER => self.open(active, true),
            _ => {}
        }
    }

    /// A click beside the field takes the focus away. What is typed next is
    /// still the password, so it goes there and the field gets the focus back.
    fn type_ahead(&mut self, key: &ui::KeyEvent) {
        let shortcut = (key.ctrl() || key.alt()) && !key.altgr();
        let typed = char::from_u32(key.char_code).filter(|c| !c.is_control());
        let Some(typed) = typed.filter(|_| !shortcut && self.pending.is_none()) else {
            return;
        };
        let mut text = [0u8; 514];
        let len = (self.field.get_text(&mut text) as usize).min(text.len());
        let end = len + typed.len_utf8();
        if end <= text.len() {
            typed.encode_utf8(&mut text[len..]);
            if let Ok(password) = core::str::from_utf8(&text[..end]) {
                self.field.set_text(password);
            }
        }
        directory::wipe(&mut text);
        self.field.focus();
        self.field.set_cursor(end as u32);
        set_login_error("");
    }

    fn highlight(&mut self, idx: usize, strength: i32) {
        if self.selected.is_some()
            || self.transition.is_some()
            || idx / self.layout.visible != self.page
        {
            return;
        }
        if strength > 0 {
            if let Some(old) = self.focused {
                if old != idx {
                    self.accounts[old].target(0);
                }
            }
            self.focused = Some(idx);
        } else if self.focused == Some(idx) {
            self.focused = None;
        }
        self.accounts[idx].target(strength);
        self.wake();
    }

    fn open(&mut self, idx: usize, animated: bool) {
        if self.selected.is_some() || idx >= self.accounts.len() {
            return;
        }
        self.selected = Some(idx);
        self.focused = Some(idx);
        unsafe {
            CURRENT_USER = idx;
        }
        let full = current_displayname();
        let name = fitted(full, self.layout.field_width + 60, 1, 20);
        self.name.set_text(&name);
        self.help = forgotten::Help::None;
        self.aid = accounts::setting(user_list()[idx].0, HINT);
        self.error.set_text("");
        self.hint.set_text("");
        self.field.set_text("");
        self.prev.set_visible(false);
        self.next.set_visible(false);
        for (i, p) in self.accounts.iter_mut().enumerate() {
            p.portrait.canvas.set_visible(i == idx);
            p.label.set_visible(false);
            p.hit.set_visible(false);
        }
        self.set_form(true);
        self.mark_submit();
        self.field.focus();
        let active = &mut self.accounts[idx];
        active.portrait.emphasis(165);
        let to = (
            self.layout.center - self.layout.diameter as i32 / 2,
            self.layout.form_y,
        );
        if animated {
            let (x, y) = active.portrait.canvas.get_position();
            self.transition = Some(Transition {
                index: idx,
                from: (x + avatar::PAD, y + avatar::PAD),
                to,
                since: sys::uptime_ms(),
                back: false,
            });
            self.wake();
        } else {
            active.portrait.place(to.0, to.1);
        }
    }

    /// Sign in as root although another account manages the computer.
    fn rescue(&mut self) {
        if self.pending.is_some() || self.count == self.accounts.len() || self.selected == Some(self.count) {
            return;
        }
        self.transition = None;
        self.selected = None;
        self.open(self.count, false);
    }

    fn close(&mut self) {
        if self.pending.is_some() || lock() { return; }
        let Some(idx) = self.selected.take() else {
            return;
        };
        self.help = forgotten::Help::None;
        self.set_form(false);
        let active = &self.accounts[idx];
        let (x, y) = active.portrait.canvas.get_position();
        active.hit.focus();
        self.field.set_text("");
        set_login_error("");
        if idx >= self.count {
            self.focused = None;
        }
        self.transition = Some(Transition {
            index: idx,
            from: (x + avatar::PAD, y + avatar::PAD),
            to: active.origin,
            since: sys::uptime_ms(),
            back: true,
        });
        self.wake();
    }

    fn tick(&mut self) {
        let now = sys::uptime_ms();
        let mut running = false;
        if let Some(m) = &self.transition {
            let progress = ease(now, m.since, 190);
            let x = interpolate(m.from.0, m.to.0, progress);
            let y = interpolate(m.from.1, m.to.1, progress);
            self.accounts[m.index].portrait.place(x, y);
            if progress < 1024 {
                return;
            }
            let back = m.back;
            self.transition = None;
            if back {
                self.show_picker();
            }
        }
        if self.selected.is_none() {
            for p in &mut self.accounts {
                if p.hover == p.target {
                    continue;
                }
                let progress = ease(now, p.since, 126);
                p.hover = interpolate(p.start, p.target, progress);
                p.portrait.emphasis(p.hover as u32);
                p.portrait
                    .place(p.origin.0, p.origin.1 - (p.hover * 4 + 127) / 255);
                running |= p.hover != p.target;
            }
        }
        if !running {
            ui::kill_timer(self.timer);
            self.timer = 0;
        }
    }
}

fn update_clock(date_label: &ui::Label, time_label: &ui::Label, shown: &mut [u8; 6]) {
    let mut b = [0u8; 8];
    anyos_std::timezone::local_time(&mut b);
    if b[..6] == *shown {
        return;
    }
    let hour = b[4];
    let minute = b[5];
    time_label.set_text(&format!("{:02}:{:02}", hour, minute));
    if b[..4] != shown[..4] {
        let year = u16::from_le_bytes([b[0], b[1]]).max(1) as u32;
        let month = b[2].clamp(1, 12) as u32;
        let day = b[3].clamp(1, 31) as u32;
        let weekday=i18n::t(weekday_name(year, month, day));
        let month_num = month;
        let month=i18n::t(month_name(month));
        let date=match i18n::lang() {
            "de"|"gsw"=>format!("{}, {}. {}",weekday,day,month),
            "es" => format!("{}, {} de {}", weekday, day, month.to_lowercase()),
            "pl" => format!("{}, {} {}", weekday, day, i18n::polish_month(month_num)),
            "fr" | "it" => format!("{} {} {}", weekday, i18n::day_of_month(day), month.to_lowercase()),
            _=>format!("{}, {} {}",weekday,month,day),
        };
        date_label.set_text(&date);
    }
    shown.copy_from_slice(&b[..6]);
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

fn weekday_name(year: u32, month: u32, day: u32) -> &'static str {
    let (y, m) = if month < 3 {
        (year - 1, month + 12)
    } else {
        (year, month)
    };
    let k = y % 100;
    let j = y / 100;
    let h = (day + (13 * (m + 1)) / 5 + k + k / 4 + j / 4 + 5 * j) % 7;
    match h {
        0 => "Saturday",
        1 => "Sunday",
        2 => "Monday",
        3 => "Tuesday",
        4 => "Wednesday",
        5 => "Thursday",
        _ => "Friday",
    }
}

fn attempt_login(pf_id: u32) -> bool {
    let username = current_username();
    if username.is_empty() {
        return false;
    }

    if screen().pending.is_some() { return false; }
    let field = ui::Control::from_id(pf_id);
    let mut pbuf = [0u8; 514];
    let len = field.get_text(&mut pbuf) as usize;
    if len > 512 || pbuf[..len].contains(&0) {
        directory::wipe(&mut pbuf);
        field.set_text("");
        return false;
    }
    let uid = user_list()[unsafe { CURRENT_USER }].0;
    if process::is_directory_user(uid as u16) {
        if len > 0 && (1000..65535).contains(&uid) && (process::getuid() == 0 || lock()) {
            screen().pending = ldaps::Pending::begin(uid as u16, username, &pbuf[..len]);
        }
        directory::wipe(&mut pbuf);
        field.set_text("");
        if screen().pending.is_some() {
            field.set_enabled(false);
            screen().submit.set_enabled(false);
            screen().back.set_enabled(false);
            screen().forgot.set_enabled(false);
            set_login_error(i18n::t("Checking directory account…"));
        } else {
            set_login_error(i18n::t("Directory login failed"));
        }
        return false;
    }
    let ok = len <= 64 && core::str::from_utf8(&pbuf[..len]).is_ok_and(|pass| process::authenticate(username, pass));
    directory::wipe(&mut pbuf);
    if ok {
        // The compositor persists the system-wide last_user exactly once
        // before switching to this user's identity.
        unsafe {
            LOGIN_UID = process::getuid() as u32;
        }
        true
    } else {
        ui::Control::from_id(pf_id).set_text("");
        set_login_error(i18n::t("Invalid password. Please try again."));
        if let Some(hint) = accounts::setting(uid, HINT) {
            let text = format!("{} {hint}", i18n::t("Hint:"));
            screen().hint.set_text(&fitted(&text, ui::screen_size().0.saturating_sub(40), 0, 13));
        }
        ui::Control::from_id(pf_id).focus();
        false
    }
}
