//! "Your account", the last page of the guided start before the first sign-in.
//! It makes an administrator and hands over what was entered before.
use super::{intro, label, page_width};
use alloc::string::String;
use anyos_std::{account_name as names, i18n::t, process, users};
use libanyui_client as ui;
use libwifipanel::Secret;
use ui::Widget;

/// Like the installer asks it for the rescue account
const SHORTEST: usize = 4;
/// Bytes a password can have
const LONGEST: usize = 64;
const LEFT: i32 = 60;

/// What was typed, without the password. It stays when the page is left.
#[derive(Default)]
pub struct Draft {
    first: String,
    last: String,
    name: String,
    hint: String,
    /// The user name no longer follows the other names.
    own_name: bool,
    /// The account follows once the drivers are installed.
    waiting: Option<Secret>,
}

pub struct Form {
    first: ui::TextField,
    last: ui::TextField,
    name: ui::TextField,
    password: ui::TextField,
    again: ui::TextField,
    hint: ui::TextField,
    error: ui::Label,
}

fn text(field: &ui::TextField) -> String {
    let mut buf = [0u8; 256];
    let len = (field.get_text(&mut buf) as usize).min(buf.len());
    core::str::from_utf8(&buf[..len]).unwrap_or("").trim().into()
}

/// The typed password. What is not kept is wiped.
fn secret(field: &ui::TextField) -> Option<Secret> {
    let mut buf = [0u8; LONGEST + 1];
    let len = field.get_text(&mut buf) as usize;
    let mut key = Secret::new();
    let whole = len <= LONGEST && core::str::from_utf8(&buf[..len]).is_ok_and(|s| {
        s.chars().for_each(|c| key.push(c));
        key.value().len() == len
    });
    for byte in &mut buf {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
    whole.then_some(key)
}

/// Accounts and folders that have the name already. An empty folder may be the
/// rest of an attempt, about which the kernel decides.
fn taken(name: &str) -> bool {
    let mut buf = [0u8; 2048];
    let len = (users::listusers(&mut buf) as usize).min(buf.len());
    let list = core::str::from_utf8(&buf[..len]).unwrap_or("");
    let folder = || anyos_std::fs::read_dir(&alloc::format!("/Users/{name}")).is_ok_and(|mut files| files.next().is_some());
    list.lines().filter_map(|l| l.split(':').nth(1)).any(|n| n.eq_ignore_ascii_case(name)) || (names::valid(name) && folder())
}

pub fn build(page: &ui::View, draft: &Draft) -> Form {
    let tc = ui::theme::colors();
    if let Some(image) = crate::layout::symbol("user", 52) {
        image.set_position((page_width() as i32 - 52) / 2, 30);
        page.add(&image);
    }
    label(page, t("Your account"), 92, 34, 24, tc.text).set_font(1);
    label(page, t("You sign in with it and manage this computer."), 130, 22, 14, tc.text_secondary);
    let wide = page_width() - 2 * LEFT as u32;
    let half = (wide - 16) / 2;
    let right = LEFT + half as i32 + 16;
    let field = |title: &str, x: i32, y: i32, w: u32, start: &str, most: u32| {
        let title = label(page, t(title), 0, 18, 13, tc.text_secondary);
        title.set_position(x + 2, y);
        title.set_size(w - 2, 18);
        title.set_text_align(ui::TEXT_ALIGN_LEFT);
        let field = ui::TextField::new();
        field.set_position(x, y + 21);
        field.set_size(w, 32);
        field.set_font_size(14);
        field.set_max_length(most);
        field.set_text(start);
        page.add(&field);
        field
    };
    let first = field("First name", LEFT, 172, half, &draft.first, 31);
    let last = field("Last name", right, 172, half, &draft.last, 31);
    let name = field("User name", LEFT, 236, wide, &draft.name, names::NAME_MAX as u32);
    let password = field("Password", LEFT, 300, half, "", LONGEST as u32);
    let again = field("Confirm password", right, 300, half, "", LONGEST as u32);
    let hint = field("Password hint (optional)", LEFT, 364, wide, &draft.hint, 60);
    hint.set_placeholder(t("Shown after a wrong password"));
    for field in [&password, &again] {
        field.set_password_mode(true);
    }
    let error = label(page, "", 430, 40, 13, tc.text);
    for field in [&first, &last] {
        field.on_text_changed(|_| names_changed());
    }
    name.on_text_changed(|_| name_changed());
    for field in [&password, &again, &hint] {
        field.on_text_changed(|_| say(""));
    }
    for field in [&first, &last, &name, &password, &again, &hint] {
        field.on_submit(|_| submit());
    }
    first.focus();
    Form { first, last, name, password, again, hint, error }
}

fn say(problem: &str) {
    if let Some(form) = intro().and_then(|i| i.form.as_ref()) {
        form.error.set_mark(if problem.is_empty() { ui::Mark::None } else { ui::Mark::Error });
        form.error.set_text(t(problem));
    }
}

fn names_changed() {
    let Some(i) = intro() else { return };
    let Some(form) = &i.form else { return };
    let draft = &mut i.draft;
    (draft.first, draft.last) = (text(&form.first), text(&form.last));
    if !draft.own_name {
        draft.name = names::suggest(&draft.first, &draft.last, taken);
        form.name.set_text(&draft.name);
    }
    say("");
}

fn name_changed() {
    let Some(i) = intro() else { return };
    let Some(form) = &i.form else { return };
    let name = text(&form.name);
    // Filling it in reports a change as well.
    if name != i.draft.name {
        i.draft.own_name = !name.is_empty();
        i.draft.name = name;
        say("");
    }
}

/// Take over what is typed before the page goes away.
pub fn keep() {
    let Some(i) = intro() else { return };
    if let Some(form) = &i.form {
        i.draft.hint = text(&form.hint);
        for field in [&form.password, &form.again] {
            field.set_text("");
        }
    }
    i.draft.waiting = None;
}

/// What is wrong with the input
fn problem(draft: &Draft, password: Option<&Secret>, again: Option<&Secret>) -> Option<&'static str> {
    let full = full(draft);
    let Some(password) = password else { return Some("The password is too long.") };
    let plain = core::str::from_utf8(password.value()).unwrap_or("");
    Some(if draft.first.is_empty() && draft.last.is_empty() {
        "Enter your name."
    } else if !names::valid_full(&full) {
        "The name is too long or has characters that are not allowed."
    } else if !names::valid(&draft.name) {
        "The user name starts with a small letter and has only a-z, 0-9, dot, hyphen and underscore."
    } else if names::reserved(&draft.name) {
        "anyOS uses this user name itself. Choose another one."
    } else if taken(&draft.name) {
        "This user name is already taken. Choose another one."
    } else if plain.chars().count() < SHORTEST {
        "The password has at least 4 characters."
    } else if again.is_none_or(|again| again.value() != password.value()) {
        "The passwords are not the same."
    } else if names::hint_tells(&draft.hint, plain) {
        "The hint must not contain the password."
    } else {
        return None;
    })
}

fn full(draft: &Draft) -> String {
    [draft.first.as_str(), draft.last.as_str()].join(" ").trim().into()
}

pub fn submit() {
    let Some(i) = intro() else { return };
    let Some(form) = &i.form else { return };
    if i.draft.waiting.is_some() {
        return;
    }
    i.draft.hint = text(&form.hint);
    let (password, again) = (secret(&form.password), secret(&form.again));
    if let Some(problem) = problem(&i.draft, password.as_ref(), again.as_ref()) {
        return say(problem);
    }
    i.draft.waiting = password;
    i.next.set_enabled(false);
    i.back.set_visible(false);
    form.error.set_mark(ui::Mark::None);
    form.error.set_text(t("Your account is being set up…"));
}

/// Make the account as soon as nothing needs root any more.
pub fn poll() {
    use crate::page_update::new_devices;
    let Some(i) = intro() else { return };
    if i.draft.waiting.is_none() {
        return;
    }
    if new_devices::working() {
        if let Some(form) = &i.form {
            form.error.set_text(t("One moment, the drivers are still being installed…"));
        }
        return;
    }
    let Some(password) = i.draft.waiting.take() else { return };
    match create(&i.draft, &password) {
        Some(uid) => {
            i.wifi.keep();
            finish(&i.draft.hint);
            i.account = Some(uid);
            super::close();
        }
        None => {
            i.next.set_enabled(true);
            i.back.set_visible(true);
            say("The account could not be created. Nothing was changed. Try again.");
        }
    }
}

/// Afterwards this process belongs to the new account.
fn create(draft: &Draft, password: &Secret) -> Option<u16> {
    let password = core::str::from_utf8(password.value()).ok()?;
    let uid = users::create_first(&draft.name, password, &full(draft))?;
    // The rescue account needs no guided start.
    let _ = libconf_schema::profile("settings").write_bool("introduced", true);
    if process::authenticate(&draft.name, password) && process::getuid() == uid {
        return Some(uid);
    }
    // The account is there. The sign-in screen goes on.
    process::exit(1)
}

/// What belongs to the account: the look and the hint. The Wi-Fi password is
/// stored by its panel, and the time zone is one of the computer.
fn finish(hint: &str) {
    let settings = libconf_schema::profile("settings");
    if !hint.is_empty() {
        let _ = settings.write_string("password_hint", hint);
    }
    let look = if ui::theme::is_light() { "light" } else { "dark" };
    let _ = libconf_schema::profile("compositor").write_string("theme_mode", look);
}
