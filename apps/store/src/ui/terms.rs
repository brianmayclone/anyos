//! Show the exact Windows edition and its published conditions before download.
//! Dismissing a dialog never changes the selected edition or starts a worker.
use super::*;
use libmsstore::Product;

fn current(index: usize, shown: &Product) -> bool {
    let state = crate::app();
    if state.detail != Some(index) || state.install.is_some() {
        return false;
    }
    let Some(now) = state
        .packages
        .get(index)
        .and_then(|pkg| pkg.product.as_ref())
    else {
        return false;
    };
    let (Some(a), Some(b)) = (&shown.installer, &now.installer) else {
        return false;
    };
    now.source == shown.source
        && now.id == shown.id
        && now.version == shown.version
        && now.name == shown.name
        && now.publisher == shown.publisher
        && now.license == shown.license
        && a.sha256 == b.sha256
        && a.url == b.url
        && a.arch == b.arch
        && a.locale == b.locale
        && a.kind == b.kind
        && a.scope == b.scope
        && a.silent == b.silent
        && a.registration == b.registration
        && libmsstore::valid_installer(b)
}

// A late close or second click must not affect a newer dialog.
fn dismiss(id: u32) -> bool {
    let state = crate::app();
    if !state.terms.as_ref().is_some_and(|win| win.id() == id) {
        return false;
    }
    state.terms = None;
    ui::Window::from_id(id).destroy();
    true
}

pub(super) fn confirm(index: usize, product: &Product) {
    let shown = product.clone();
    if crate::app().terms.is_some() || !current(index, &shown) || crate::app().needs_agreement(index) {
        return;
    }
    let Some(installer) = &shown.installer else {
        return;
    };
    let source = match shown.source.as_str() {
        "msstore" => "Microsoft Store",
        "winget" => "WinGet",
        _ => return,
    };
    let (_, _, screen_w, screen_h) = ui::work_area();
    let w = screen_w.saturating_sub(34).clamp(300, 580);
    let h = screen_h.saturating_sub(55).clamp(220, 438);
    let win = ui::Window::new_with_flags(
        t("Review installation"),
        -1,
        -1,
        w,
        h,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let id = win.id();
    win.set_modal(&crate::app().win);
    let tc = ui::theme::colors();
    let inner = w - 42;
    win.add(&text(
        &fit(&shown.name, inner, 18),
        21,
        12,
        inner,
        18,
        tc.text,
        true,
    ));

    let mut body = format!(
        "{} · {}\n{} · {}\n{} · {}\n\n{}\n",
        t("Publisher"),
        shown.publisher,
        t("Version"),
        if shown.version.is_empty() || shown.version.eq_ignore_ascii_case("unknown") {
            t("Unknown")
        } else {
            &shown.version
        },
        t("Source"),
        source,
        t("Review the terms of use before installing.")
    );
    if installer.kind == "exe" && installer.silent.is_empty() {
        body.push_str(t(
            "The setup program will open and may ask you to complete more steps.",
        ));
        body.push('\n');
    }
    body.push('\n');
    body.push_str(t("License"));
    body.push('\n');
    if shown.license.trim().is_empty() {
        body.push_str(t("No license information is available in this catalog."));
    } else {
        if shown.source == "winget" || shown.license.starts_with("https://") {
            body.push_str(t("The catalog does not include the full license text."));
            body.push('\n');
        }
        body.push_str(&shown.license);
    }
    body.push_str("\n\n");
    body.push_str(t("Download"));
    body.push('\n');
    body.push_str(&installer.url);

    let area = ui::TextArea::new();
    area.set_position(21, 48);
    area.set_size(inner, h - 116);
    area.set_read_only(true);
    // Soft wrap preserves the original license links when copied.
    area.set_state(3);
    area.set_font_size(14);
    area.set_text(&body);
    area.set_cursor(0);
    win.add(&area);
    let button = |label: &str, x: i32| {
        let control = ui::Button::new(t(label));
        control.set_position(x, h as i32 - 51);
        control.set_size(120, 34);
        win.add(&control);
        control
    };
    let cancel = button("Cancel", w as i32 - 274);
    let install = button("Install", w as i32 - 141);
    install.set_color(tc.accent);
    cancel.on_click(move |_| {
        dismiss(id);
    });
    win.on_key_down(move |event| {
        if event.keycode == ui::KEY_ESCAPE {
            dismiss(id);
        }
    });
    win.on_close(move |_| {
        let state = crate::app();
        if state.terms.as_ref().is_some_and(|win| win.id() == id) {
            state.terms = None;
        }
    });
    install.on_click(move |_| {
        if dismiss(id) && current(index, &shown) {
            crate::install_package(index, false);
        }
    });
    crate::app().terms = Some(win);
}
