//! Native window host for the WXE USER32 and GDI32 routes.
//! For a message box the exit status is the Win32 button ID.
#![no_std]
#![no_main]

mod draw_text;
mod focus;
use libdesktop::dock_icon;
mod clipboard;
mod combo;
mod controls;
mod keys;
mod palette;
mod pointer;
mod shade;
mod syslink;
mod tray;
mod virgl;
mod window;
use anyos_std::process;
use anyui::Widget;
use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as anyui;

anyos_std::entry!(main);

static RESULT: AtomicU32 = AtomicU32::new(0);

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if let Some(args) = raw.strip_prefix("virgl ") {
        return virgl::run(args);
    }
    // Tray, clipboard and dialog requests can arrive without a window.
    if process::desktop() == 0 {
        return;
    }
    if let Some(colors) = raw.strip_prefix("colors ") {
        return palette::run(colors);
    }
    if let Some(transfer) = raw.strip_prefix("clipboard ") {
        return clipboard::run(transfer);
    }
    if let Some(tray) = raw.strip_prefix("tray ") {
        return tray::run(tray);
    }
    if let Some(window) = raw.strip_prefix("window ") {
        return window::run(window);
    }
    let mut args = raw.splitn(3, ' ');
    let Some(flags) = args.next().and_then(|s| s.parse::<u32>().ok()) else {
        return;
    };
    let Some(len) = args.next().and_then(|s| s.parse::<usize>().ok()) else {
        return;
    };
    let Some((caption, text)) = args.next().and_then(|s| s.split_at_checked(len)) else {
        return;
    };
    if anyui::init() {
        if show_dialog(flags, caption, text, None) {
            anyui::run();
        }
    }
    process::exit(RESULT.load(Ordering::Relaxed));
}

fn show_dialog(
    flags: u32,
    caption: &str,
    text: &str,
    owner: Option<(anyui::Window, &'static libwxeui::Surface)>,
) -> bool {
    let buttons: &[(u32, &str)] = match flags & 15 {
        0 => &[(1, "OK")],
        1 => &[(1, "OK"), (2, "Cancel")],
        2 => &[(3, "Abort"), (4, "Retry"), (5, "Ignore")],
        3 => &[(6, "Yes"), (7, "No"), (2, "Cancel")],
        4 => &[(6, "Yes"), (7, "No")],
        5 => &[(4, "Retry"), (2, "Cancel")],
        6 => &[(2, "Cancel"), (10, "Try Again"), (11, "Continue")],
        _ => return false,
    };
    let cancel = if buttons.len() == 1 {
        1
    } else if buttons.iter().any(|b| b.0 == 2) {
        2
    } else {
        0
    };
    let default = buttons
        .get(((flags >> 8) & 3) as usize)
        .unwrap_or(&buttons[0])
        .0;
    let mut style = anyui::WIN_FLAG_NOT_RESIZABLE
        | anyui::WIN_FLAG_NO_MAXIMIZE
        | anyui::WIN_FLAG_NO_MINIMIZE;
    const MB_SYSTEMMODAL: u32 = 0x1000;
    const MB_TOPMOST: u32 = 0x40000;
    if flags & (MB_SYSTEMMODAL | MB_TOPMOST) != 0 {
        style |= anyui::WIN_FLAG_ALWAYS_ON_TOP;
    }
    if cancel == 0 {
        style |= anyui::WIN_FLAG_NO_CLOSE;
    }
    let (_, _, available_w, available_h) = anyui::work_area();
    let w = available_w.saturating_sub(24).clamp(280, 432);
    let scale = anyui::theme::get_scale_factor();
    let font = ((14 * scale + 50) / 100) as u16;
    let text_width = (w - 50) * scale / 100;
    // Wrap at character boundaries, preferring spaces when available.
    let mut lines = anyos_std::Vec::new();
    for mut line in text.split('\n') {
        line = line.trim_end_matches('\r');
        while anyui::measure_text(line, 0, font).0 > text_width {
            let end = line
                .char_indices()
                .skip(1)
                .take_while(|(i, _)| anyui::measure_text(&line[..*i], 0, font).0 <= text_width)
                .last()
                .map(|(i, _)| i)
                .unwrap_or(line.len());
            let cut = line[..end].rfind(' ').filter(|i| *i != 0).unwrap_or(end);
            lines.push(&line[..cut]);
            line = line[cut..].trim_start();
        }
        lines.push(line);
    }
    // Keep actions visible and allow the message body to scroll.
    let max_h = available_h.saturating_sub(28).clamp(100, 588);
    let h = (104 + lines.len() as u32 * 22).min(max_h);
    let win = anyui::Window::new_with_flags(caption, -1, -1, w, h, style);
    if win.id() == 0 {
        return false;
    }
    if let Some((parent, _)) = owner {
        win.set_modal(&parent);
    }
    let finish = move |id| {
        if let Some((_, surface)) = owner {
            if surface.dialog_result.load(Ordering::Acquire) == libwxeui::DIALOG_PENDING {
                win.destroy();
                surface.dialog_result.store(id, Ordering::Release);
            }
        } else {
            RESULT.store(id, Ordering::Relaxed);
            anyui::quit();
        }
    };
    let tc = anyui::theme::colors();
    let footer = anyui::View::new();
    footer.set_dock(anyui::DOCK_BOTTOM);
    footer.set_size(w, 58);
    footer.set_color(tc.toolbar_bg);
    win.add(&footer);
    let count = buttons.len() as u32;
    let btn_w = ((w - 32 - 10 * (count - 1)) / count).min(96);
    let mut choices = anyos_std::Vec::new();
    for (i, &(id, title)) in buttons.iter().enumerate() {
        let btn = anyui::Button::new(title);
        let x = w - 16 + 10 - (btn_w + 10) * (count - i as u32);
        btn.set_position(x as i32, 12);
        btn.set_size(btn_w, 32);
        btn.on_click(move |_| finish(id));
        footer.add(&btn);
        if id == default {
            btn.set_color(tc.accent);
            // Start Tab traversal at the default, even when it isn't the first button.
            btn.focus();
        }
        choices.push(btn);
    }
    let body = anyui::ScrollView::new();
    body.set_dock(anyui::DOCK_FILL);
    body.set_padding(20, 22, 30, 18);
    win.add(&body);
    for line in lines {
        let label = anyui::Label::new(line);
        label.set_dock(anyui::DOCK_TOP);
        label.set_size(w - 50, 22);
        label.set_font_size(14);
        body.add(&label);
    }
    win.on_close_request(move |_| finish(cancel));
    win.on_key_down(move |k| match k.keycode {
        anyui::KEY_ENTER => finish(default),
        anyui::KEY_ESCAPE if cancel != 0 => finish(cancel),
        anyui::KEY_LEFT | anyui::KEY_RIGHT if k.modifiers == 0 => {
            if let Some(i) = choices.iter().position(|button| button.has_focus()) {
                let n = choices.len();
                let step = if k.keycode == anyui::KEY_LEFT { n - 1 } else { 1 };
                choices[(i + step) % n].focus();
            }
        }
        _ => {}
    });
    true
}
