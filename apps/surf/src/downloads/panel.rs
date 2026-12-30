//! The list below the button in the toolbar.
use super::{Item, Phase};
use crate::http::download;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n::{size, t}, process};
use core::sync::atomic::Ordering::Relaxed;
use libanyui_client as ui;
use ui::Widget;

const WIDTH: u32 = 340;
const HEAD: i32 = 40;
const ROW: i32 = 58;

struct Row {
    id: u32,
    phase: Phase,
    state: ui::Label,
    bar: ui::ProgressBar,
}

pub(super) struct Panel {
    win: ui::Window,
    content: Option<ui::View>,
    rows: Vec<Row>,
    pending: Option<Activation>,
}

fn describe(item: &Item) -> String {
    let received = item.shared.received.load(Relaxed);
    let total = item.shared.total.load(Relaxed);
    match item.shared.phase() {
        Phase::Done => size(received),
        Phase::Failed => t("Failed").into(),
        Phase::NoSpace => t("Could not be written").into(),
        Phase::Running if item.path.is_empty() => t("Waiting for a place to save").into(),
        Phase::Running => {
            let mut text = size(received);
            if total > 0 {
                text = format!("{} / {}", text, size(total));
            }
            if item.speed > 0 && !item.shared.complete.load(Relaxed) {
                text.push_str(&format!("  ·  {}/s", size(item.speed)));
                let left = total.saturating_sub(received) / item.speed;
                if total > 0 && left > 0 {
                    text.push_str(&match left {
                        0..=59 => format!("  ·  {} s", left),
                        60..=3599 => format!("  ·  {} min", left.div_ceil(60)),
                        _ => format!("  ·  {} h {} min", left / 3600, left % 3600 / 60),
                    });
                }
            }
            text
        }
    }
}

struct Activation {
    item: u32,
    timer: u32,
}

fn disarm() -> Option<u32> {
    let first = super::all().panel.as_mut()?.pending.take()?;
    ui::kill_timer(first.timer);
    Some(first.item)
}

// Keep the list over the page until the second click has landed. Otherwise
// it can follow a link underneath or take focus from the newly opened app.
fn activate(item: u32) {
    if disarm() == Some(item) {
        return launch(item);
    }
    let Some(panel) = super::all().panel.as_mut() else { return };
    let timer = ui::set_timer_raw(ui::theme::double_click_ms(), single_click, 0);
    panel.pending = Some(Activation { item, timer });
}

extern "C" fn single_click(timer: u32, _: u32, _: u64) {
    // Timers are collected before input. Let Esc, blur and clicks from
    // this frame run before committing to a single click.
    ui::marshal_dispatch(finish_single, timer as u64);
}

extern "C" fn finish_single(timer: u64) {
    let timer = timer as u32;
    let Some(panel) = super::all().panel.as_mut() else { return };
    if let Some(first) = panel.pending.take_if(|first| first.timer == timer) {
        ui::kill_timer(timer);
        launch(first.item);
    }
}

fn launch(id: u32) {
    let Some(item) = super::all().items.iter().find(|item| item.id == id && item.shared.phase() == Phase::Done)
        else { return };
    let path = item.path.clone();
    let kind = item.shared.kind.with_queue(|kinds| kinds.front().cloned()).unwrap_or_default();
    super::close_panel();
    open(&path, &kind);
}

impl Panel {
    pub fn open() -> Self {
        let app = crate::state();
        let scale = ui::theme::get_scale_factor().max(100) as i32;
        // Windows report physical pixels, controls logical ones.
        let (wx, wy) = app.win.get_position();
        let (bx, by) = app.btn_downloads.get_abs_position();
        let x = wx * 100 / scale + bx + 32 - WIDTH as i32;
        let y = wy * 100 / scale + by + 34;
        let win = ui::Window::new_with_flags(t("Downloads"), x.max(4), y, WIDTH, HEAD as u32 + ROW as u32,
            ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_ALWAYS_ON_TOP
                | ui::WIN_FLAG_SHADOW | ui::WIN_FLAG_SKIP_TASKBAR);
        win.on_blur(|_| super::close_panel());
        win.on_key_down(|e| {
            if e.keycode == ui::KEY_ESCAPE {
                super::close_panel();
            }
        });
        Self { win, content: None, rows: Vec::new(), pending: None }
    }

    pub fn close(self) {
        if let Some(first) = self.pending {
            ui::kill_timer(first.timer);
        }
        self.win.destroy();
    }

    pub fn rebuild(&mut self, items: &[Item]) {
        if let Some(old) = self.content.take() {
            old.remove();
        }
        self.rows.clear();
        let tc = ui::theme::colors();
        self.win.resize(WIDTH, (HEAD + ROW * items.len() as i32 + 6) as u32);
        let content = ui::View::new();
        content.set_dock(ui::DOCK_FILL);
        content.set_color(tc.window_bg);

        let head = ui::Label::new(t("Downloads"));
        head.set_position(14, 11);
        head.set_size(180, 20);
        head.set_font_size(14);
        content.add(&head);
        let clear = ui::Button::new(t("Clear"));
        clear.set_position(WIDTH as i32 - 92, 7);
        clear.set_size(80, 26);
        clear.set_enabled(items.iter().any(|i| !i.running()));
        clear.on_click(|_| {
            let _ = disarm();
            super::clear();
        });
        content.add(&clear);

        // The newest is on top.
        for (at, item) in items.iter().rev().enumerate() {
            let (id, y, phase) = (item.id, HEAD + ROW * at as i32, item.shared.phase());
            let line = ui::View::new();
            line.set_position(14, y);
            line.set_size(WIDTH - 28, 1);
            line.set_color(tc.separator);
            content.add(&line);

            // Shows where the pointer is. Stays below the texts.
            let glow = ui::View::new();
            glow.set_position(6, y + 5);
            glow.set_size(WIDTH - 56, ROW as u32 - 9);
            content.add(&glow);

            let ending = item.name.rsplit_once('.').map_or("", |(_, e)| e);
            if let Some(icon) = ui::Icon::for_filetype_sized(ending, 32) {
                let view = icon.into_image_view(32, 32);
                view.set_position(14, y + 13);
                content.add(&view);
            }
            let short = shorten(&item.name);
            let name = ui::Label::new(&short);
            name.set_position(56, y + 8);
            name.set_size(WIDTH - 56 - 48, 18);
            name.set_text_color(tc.text);
            content.add(&name);
            let bar = ui::ProgressBar::new(0);
            bar.set_position(56, y + 28);
            bar.set_size(WIDTH - 56 - 56, 4);
            bar.set_color(tc.accent);
            bar.set_visible(phase == Phase::Running);
            content.add(&bar);
            let state = ui::Label::new("");
            state.set_position(56, if phase == Phase::Running { y + 35 } else { y + 28 });
            state.set_size(WIDTH - 56 - 48, 16);
            state.set_font_size(11);
            let bad = matches!(phase, Phase::Failed | Phase::NoSpace);
            state.set_text_color(if bad { tc.text } else { tc.text_secondary });
            state.set_mark(if bad { ui::Mark::Error } else { ui::Mark::None });
            content.add(&state);

            let button = ui::IconButton::new("");
            button.set_position(WIDTH as i32 - 44, y + 14);
            button.set_size(30, 30);
            button.set_flat_style(true);
            let (icon, tip) = match phase {
                Phase::Running => ("x", "Cancel"),
                Phase::Done => ("folder", "Show in Finder"),
                _ if item.again.is_some() && !item.path.is_empty() => ("refresh", "Try Again"),
                _ => ("x", "Remove"),
            };
            button.set_system_icon(icon, ui::IconType::Outline, tc.text_secondary, 18);
            button.set_tooltip(t(tip));
            let path = item.path.clone();
            button.on_click(move |_| {
                let _ = disarm();
                match icon {
                    "folder" => {
                        show_folder(&path);
                        super::close_panel();
                    }
                    "refresh" => super::retry(id),
                    _ => super::cancel(id),
                }
            });
            content.add(&button);
            // The whole line answers, not only the letters of the name.
            let line = ui::View::new();
            line.set_position(6, y + 5);
            line.set_size(WIDTH - 56, ROW as u32 - 9);
            if short != item.name {
                line.set_tooltip(&item.name);
            }
            content.add(&line);
            if phase == Phase::Done {
                let hover = tc.control_hover;
                let left = glow;
                line.on_mouse_enter(move |_| glow.set_color(hover));
                line.on_mouse_leave(move |_| left.set_color(0));
                line.on_click(move |_| activate(id));
            }
            self.rows.push(Row { id, phase, state, bar });
        }
        self.win.add(&content);
        self.content = Some(content);
    }

    pub fn update(&mut self, items: &[Item]) {
        for row in &self.rows {
            let Some(item) = items.iter().find(|i| i.id == row.id) else { continue };
            row.state.set_text(&describe(item));
            if row.phase == Phase::Running {
                let total = item.shared.total.load(Relaxed);
                let received = item.shared.received.load(Relaxed);
                row.bar.set_state(if total == 0 { 0 } else { (received as u128 * 100 / total as u128).min(100) as u32 });
            }
        }
    }
}

/// Keep the ending, it tells what the file is.
fn shorten(name: &str) -> String {
    const MAX: usize = 34;
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= MAX {
        return name.into();
    }
    let (start, end) = (&chars[..MAX - 13], &chars[chars.len() - 12..]);
    start.iter().chain(&['…']).chain(end).collect()
}

fn show_folder(path: &str) {
    let folder = path.rsplit_once('/').map_or("/", |(f, _)| if f.is_empty() { "/" } else { f });
    process::launch_app("/Applications/Finder.app", &format!("Finder {}", folder));
}

/// Like a double click in the Finder, which also asks if no program fits.
fn open(path: &str, kind: &str) {
    let tid = process::spawn("/System/bin/open", &download::open_arguments(kind, path));
    if tid != u32::MAX {
        // What it starts stays open without Surf.
        process::detach(tid);
    }
}
