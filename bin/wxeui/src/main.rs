//! Native window host for the WXE USER32 and GDI32 routes.
//! For a message box the exit status is the Win32 button ID.
#![no_std]
#![no_main]

mod controls;
mod window;
use anyos_std::process;
use anyui::Widget;
use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as anyui;

anyos_std::entry!(main);

static RESULT: AtomicU32 = AtomicU32::new(0);

fn main() {
    let mut buf = [0; 256];
    let raw = process::args(&mut buf);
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
    if anyui::init() && show_dialog(flags, caption, text, None) {
        anyui::run();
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
    let mut style = anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_NO_MAXIMIZE;
    if cancel == 0 {
        style |= anyui::WIN_FLAG_NO_CLOSE;
    }
    // Wrap at character boundaries, preferring spaces when available.
    let mut lines = anyos_std::Vec::new();
    for mut line in text.split('\n') {
        line = line.trim_end_matches('\r');
        while anyui::measure_text(line, 0, 14).0 > 382 {
            let end = line
                .char_indices()
                .skip(1)
                .take_while(|(i, _)| anyui::measure_text(&line[..*i], 0, 14).0 <= 382)
                .last()
                .map(|(i, _)| i)
                .unwrap_or(line.len());
            let cut = line[..end].rfind(' ').filter(|i| *i != 0).unwrap_or(end);
            lines.push(&line[..cut]);
            line = line[cut..].trim_start();
        }
        lines.push(line);
    }
    if lines.len() > 22 {
        return false;
    }
    let h = 104 + lines.len() as u32 * 22;
    let win = anyui::Window::new_with_flags(caption, -1, -1, 432, h, style);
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
    for (i, line) in lines.iter().enumerate() {
        let label = anyui::Label::new(line);
        label.set_position(24, 21 + i as i32 * 22);
        label.set_size(384, 22);
        label.set_font_size(14);
        win.add(&label);
    }
    for (i, &(id, title)) in buttons.iter().enumerate() {
        let btn = anyui::Button::new(title);
        btn.set_position(418 - 106 * (buttons.len() - i) as i32, h as i32 - 51);
        btn.set_size(96, 32);
        btn.on_click(move |_| finish(id));
        win.add(&btn);
    }
    win.on_close_request(move |_| finish(cancel));
    win.on_key_down(move |k| match k.keycode {
        anyui::KEY_ENTER => finish(default),
        anyui::KEY_ESCAPE if cancel != 0 => finish(cancel),
        _ => {}
    });
    true
}
