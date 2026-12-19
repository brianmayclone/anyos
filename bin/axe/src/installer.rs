//! Finder entry point. The verified buffer stays with the confirmation button.
use crate::store::local::Checked;
use anyos_std::{format, process, String};
use libanyui_client as ui;
use ui::Widget;

fn label(v: &ui::View, s: &str, x: i32, y: i32, w: u32, size: u32, color: u32, bold: bool) {
    let l = ui::Label::new(s);
    l.set_position(x, y);
    l.set_size(w, size + 10);
    l.set_color(0);
    l.set_font_size(size);
    l.set_text_color(color);
    if bold {
        l.set_font(1);
    }
    v.add(&l);
}
fn button(
    v: &ui::View,
    s: &str,
    x: i32,
    primary: bool,
    click: impl FnMut(&ui::ClickEvent) + 'static,
) {
    let b = ui::Button::new(s);
    b.set_position(x, 380);
    b.set_size(118, 34);
    if primary {
        b.set_color(ui::theme::colors().accent);
    }
    b.on_click(click);
    v.add(&b);
}
fn header(v: &ui::View, icon: &str, title: &str, detail: &str, color: u32) {
    let c = ui::theme::colors();
    if let Some(i) = ui::Icon::system(icon, ui::IconType::Outline, color, 46) {
        let art = ui::ImageView::new(46, 46);
        art.set_pixels(&i.pixels, 46, 46);
        art.set_position(26, 26);
        v.add(&art);
    }
    label(v, title, 88, 21, 400, 21, c.text, true);
    label(v, detail, 88, 51, 400, 13, c.text_secondary, false);
    for y in [94, 358] {
        let line = ui::View::new();
        line.set_color(c.separator);
        line.set_position(0, y);
        line.set_size(508, 1);
        v.add(&line);
    }
}
fn failure(v: &ui::View, reason: &str) {
    anyos_std::println!("AXE_LOCAL_STOP {}", reason);
    let c = ui::theme::colors();
    v.clear();
    header(
        v,
        "alert-triangle",
        "Installation stopped",
        "Android package installer",
        c.destructive,
    );
    label(
        v,
        "AXE could not finish this installation.",
        26,
        132,
        458,
        16,
        c.text,
        true,
    );
    let split = if reason.len() > 57 {
        reason[..57].rfind(' ').unwrap_or(57)
    } else {
        reason.len()
    };
    label(v, &reason[..split], 26, 175, 458, 14, c.text, false);
    label(
        v,
        reason[split..].trim_start(),
        26,
        198,
        458,
        14,
        c.text,
        false,
    );
    label(
        v,
        "Choose a complete APK from a source you trust.",
        26,
        296,
        458,
        13,
        c.text_secondary,
        false,
    );
    button(v, "Close", 364, true, |_| ui::quit());
}
fn compact(s: &str, n: usize) -> String {
    let mut chars = s.chars().map(|ch| {
        if ch.is_ascii_graphic() || ch == ' ' {
            ch
        } else {
            '?'
        }
    });
    let mut out: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}
fn confirm(v: &ui::View, path: &str, p: Checked) {
    let c = ui::theme::colors();
    v.clear();
    let name = compact(path.rsplit('/').next().unwrap_or(""), 37);
    let title = p
        .title
        .map(|s| format!("Install {s}?"))
        .unwrap_or_else(|| String::from("Install this APK?"));
    header(v, "package", &title, &name, c.accent);
    let id = p.manifest.package.clone();
    let version = compact(p.manifest.version.as_deref().unwrap_or("Unknown"), 18);
    let size = p.size() * 10 / 1048576;
    let row = |key: &str, val: &str, y| {
        label(v, key, 26, y, 100, 13, c.text_secondary, false);
        label(v, val, 123, y, 363, 13, c.text, true);
    };
    label(v, "Package", 26, 111, 100, 13, c.text_secondary, false);
    let package = ui::Label::new(&compact(&id, 40));
    package.set_position(123, 111);
    package.set_size(363, 23);
    package.set_font_size(13);
    package.set_font(1);
    package.set_color(0);
    package.set_text_color(c.text);
    package.set_tooltip(&id);
    v.add(&package);
    row("Version", &format!("{version} ({})", p.manifest.code), 141);
    row(
        "Contents",
        &format!("{}.{} MiB  /  {}", size / 10, size % 10, p.abi),
        171,
    );
    row("SHA-256", &p.signer[..32], 210);
    label(v, "Signer", 26, 229, 100, 13, c.text_secondary, false);
    label(v, &p.signer[32..], 123, 229, 363, 13, c.text, true);
    let supported = p.title.is_some();
    let game = supported && crate::store::game::find(&id).is_some();
    let (heading, description, color) = if game {
        (
            "Experimental game",
            "Offline, no sound. Closing the app clears all game data.",
            c.warning,
        )
    } else if supported {
        (
            "Verified release",
            "Only your account will get this app in Applications.",
            c.success,
        )
    } else {
        (
            "Valid signature, unknown publisher",
            "Storage only. AXE has no launch profile for this release.",
            c.warning,
        )
    };
    label(v, heading, 26, 280, 454, 15, color, true);
    label(v, description, 26, 307, 454, 13, c.text, false);
    anyos_std::println!("AXE_LOCAL_CONFIRM");
    button(v, "Cancel", 234, false, |_| {
        anyos_std::println!("AXE_LOCAL_CANCEL");
        ui::quit();
    });
    let mut checked = Some(p);
    let view = v.id();
    button(
        v,
        if supported { "Install" } else { "Store only" },
        364,
        true,
        move |_| {
            let Some(p) = checked.take() else {
                return;
            };
            let v = ui::View::from_id(view);
            if let Err(reason) = p.install() {
                failure(&v, reason);
                return;
            }
            anyos_std::println!("AXE_LOCAL_SAVED");
            v.clear();
            if supported {
                header(
                    &v,
                    "circle-check",
                    "App installed",
                    "Available in your Applications folder",
                    c.success,
                );
                label(
                    &v,
                    if game {
                        "Closing the app clears all game data."
                    } else {
                        "AXE is experimental. Use test accounts only."
                    },
                    26,
                    149,
                    456,
                    15,
                    c.text,
                    true,
                );
                label(
                    &v,
                    "Your original APK remains in place.",
                    26,
                    189,
                    456,
                    14,
                    c.text_secondary,
                    false,
                );
                button(&v, "Done", 234, false, |_| ui::quit());
                let command = format!("axe open {id}");
                button(&v, "Open", 364, true, move |_| {
                    let tid = process::spawn("/System/bin/axe", &command);
                    if tid == 0 || tid == u32::MAX {
                        failure(
                            &ui::View::from_id(view),
                            "App installed but could not be opened.",
                        );
                        return;
                    }
                    process::detach(tid);
                    ui::quit();
                });
            } else {
                header(
                    &v,
                    "archive",
                    "APK stored",
                    "This package cannot run in AXE yet.",
                    c.accent,
                );
                label(
                    &v,
                    "Stored in your account only. To remove it, run",
                    26,
                    149,
                    456,
                    14,
                    c.text,
                    false,
                );
                label(
                    &v,
                    &format!("axe remove-local {id}"),
                    26,
                    181,
                    456,
                    12,
                    c.text,
                    true,
                );
                button(&v, "Done", 364, true, |_| ui::quit());
            }
        },
    );
}
pub fn show(path: &str) {
    if !ui::init() {
        return;
    }
    let win = ui::Window::new("Android Package Installer", -1, -1, 508, 436);
    win.set_min_size(508, 436);
    let _dock = crate::dock_icon::publish(128, 128, &crate::play::icon_pixels(true));
    let v = ui::View::new();
    v.set_dock(ui::DOCK_FILL);
    v.set_color(ui::theme::colors().window_bg);
    win.add(&v);
    header(
        &v,
        "shield-check",
        "Checking package",
        "Reading the Android manifest and verifying the signature",
        ui::theme::colors().accent,
    );
    let mut input = Some(String::from(path));
    let timer = ui::set_timer(100, move || {
        if let Some(path) = input.take() {
            match Checked::inspect(&path) {
                Ok(p) => confirm(&v, &path, p),
                Err(message) => failure(&v, message),
            }
        }
    });
    win.on_close(|_| ui::quit());
    ui::run();
    ui::kill_timer(timer);
}
