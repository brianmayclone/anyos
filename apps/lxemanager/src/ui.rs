use crate::{inspect::Installation, state::*, worker};
use anyos_std::{format, i18n::t, process, String};
use core::sync::atomic::Ordering;
use libanyui_client as ui;
use ui::Widget;

const TITLE_BAR: u32 = 28;
const SCROLLBAR: u32 = 14;

struct Placement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Placement {
    fn current(offer: bool) -> Self {
        let (x, y, w, h) = ui::work_area();
        let width = WIN_W.min(w.saturating_sub(12)).max(1);
        let height = WIN_H.min(h.saturating_sub(TITLE_BAR + 12)).max(1);
        let dx = w.saturating_sub(width);
        let dy = h.saturating_sub(height + TITLE_BAR);
        // Keep the first-launch offer near the top right without taking
        // keyboard focus from the application the user is already using.
        Self {
            x: (x + if offer { dx - 18.min(dx / 2) } else { dx / 2 }) as i32,
            y: (y + if offer { 18.min(dy / 2) } else { dy / 2 }) as i32,
            width,
            height,
        }
    }
}

fn label(details: &ui::ScrollView, size: u32) -> ui::Label {
    let l = ui::Label::new("");
    l.set_font_size(size);
    l.set_color(0);
    if size >= 18 {
        l.set_font(1);
    }
    details.add(&l);
    l
}

fn button(win: &ui::Window) -> ui::Button {
    let b = ui::Button::new("");
    win.add(&b);
    b
}

pub fn build(installation: Installation, offer: bool) {
    let mut flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE;
    if offer {
        flags |= ui::WIN_FLAG_NO_ACTIVATE | ui::WIN_FLAG_NO_MINIMIZE;
    }
    let p = Placement::current(offer);
    let win = ui::Window::new_with_flags("LXE Manager", p.x, p.y, p.width, p.height, flags);
    let details = ui::ScrollView::new();
    win.add(&details);
    let icon = ui::ImageView::new(36, 36);
    details.add(&icon);
    let title = label(&details, 21);
    let body = label(&details, 14);
    let hint = label(&details, 14);
    let status = label(&details, 13);
    let bar = ui::ProgressBar::new(0);
    details.add(&bar);
    let primary = button(&win);
    let secondary = button(&win);
    let remove = button(&win);
    remove.set_text(t("Remove…"));
    set_app(App {
        win,
        details,
        icon,
        title,
        body,
        hint,
        status,
        bar,
        primary,
        secondary,
        remove,
        installation,
        offer,
        mode: ScreenMode::Welcome,
        status_error: false,
        timer_id: 0,
        last_seq: 0,
        active_operation: Operation::Install,
    });
    let a = app();
    a.primary.on_click(|_| app().primary());
    a.secondary.on_click(|_| app().secondary());
    a.remove.on_click(|_| app().confirm());
    a.win.on_close_request(|_| app().close());
    a.win.on_resize(|_| {
        // A scale change can leave the logical client size unchanged while
        // the previous physical origin is now outside the work area.
        let a = app();
        let p = Placement::current(a.offer);
        a.win.resize(p.width, p.height);
        a.win.move_to(p.x, p.y);
        a.layout();
    });
    a.win.on_theme_changed(|_| app().apply_palette());
    a.win.on_key_down(|key| match key.keycode {
        ui::KEY_PAGE_DOWN | ui::KEY_PAGE_UP => {
            let details = app().details;
            let (_, y) = details.scroll_offsets();
            let step = details.get_size().1.saturating_sub(16).max(1) as i32;
            let dy = if key.keycode == ui::KEY_PAGE_DOWN {
                step
            } else {
                -step
            };
            details.set_scroll_offsets(0, y + dy);
        }
        ui::KEY_ESCAPE => {
            if app().mode == ScreenMode::Confirm {
                app().home();
            } else {
                app().close();
            }
        }
        _ => {}
    });
    a.home();
    anyos_std::println!("lxemanager: ui ready (welcome={})", offer);
}

// Labels render explicit line breaks. Reflow the existing copy on a mode
// change without re-running a page action or restarting the installer.
fn paragraph(label: ui::Label, x: i32, y: i32, width: u32, size: u32) -> i32 {
    let mut buf = [0; 512];
    let len = label.get_text(&mut buf) as usize;
    let original = core::str::from_utf8(&buf[..len.min(buf.len())]).unwrap_or("");
    let text = original.replace('\n', " ");
    let mut rest = text.as_str();
    let mut lines = String::new();
    let mut height = 0;
    while !rest.is_empty() {
        let (line, next) = fit(rest, width);
        if line.is_empty() {
            break;
        }
        if height > 0 {
            lines.push('\n');
        }
        lines.push_str(line);
        height += size + 2;
        rest = next;
    }
    if original != lines {
        label.set_text(&lines);
    }
    label.set_position(x, y);
    label.set_size(width, height + 5);
    y + height as i32
}

impl App {
    fn layout(&self) {
        let (w, h) = self.win.get_size();
        let compact = w < WIN_W || h < WIN_H;
        let pad = if compact { 12 } else { 24 };
        let narrow = w < 394;
        let action_y = h as i32 - pad - 34;
        let extra_row = narrow && self.mode == ScreenMode::Manage;
        let footer_top = action_y - if extra_row { 42 } else { 0 };
        let primary_w = 130.min((w.saturating_sub(2 * pad as u32)) * 55 / 100);
        let primary_x = w as i32 - pad - primary_w as i32;
        let secondary_w = (primary_x - pad - 10).clamp(1, 108);
        self.primary.set_position(primary_x, action_y);
        self.primary.set_size(primary_w, 34);
        self.secondary
            .set_position(primary_x - 10 - secondary_w, action_y);
        self.secondary.set_size(secondary_w as u32, 34);
        self.remove.set_position(pad, footer_top);
        self.remove.set_size(110, 34);

        // Only the explanatory copy scrolls. A short display must never hide
        // either choice or put it under the Dock.
        let progress = self.mode == ScreenMode::Progress;
        let bottom = if progress { h as i32 } else { footer_top - 6 };
        self.details.set_size(w, bottom.max(1) as u32);
        let mut width = w.saturating_sub(2 * pad as u32);
        if compact {
            width = width.saturating_sub(SCROLLBAR);
        }
        let show_icon = width >= 328 && h >= 140;
        self.icon.set_visible(show_icon);
        self.icon.set_position(pad, pad);
        let indent = if show_icon { 50 } else { 0 };
        self.title
            .set_position(pad + indent, if h < 140 { 6 } else { pad + 4 });
        self.title.set_size(width.saturating_sub(indent as u32), 32);
        self.title.set_font_size(if compact { 17 } else { 21 });
        let y = if !compact {
            77
        } else if show_icon {
            56
        } else if h < 140 {
            30
        } else {
            46
        };
        let y = paragraph(self.body, pad, y, width, 14) + 8;
        self.bar.set_position(pad, y + 8);
        self.bar.set_size(width, 11);
        let y = if progress {
            y + 32
        } else {
            paragraph(self.hint, pad, y, width, 14) + if compact { 8 } else { 22 }
        };
        paragraph(self.status, pad, y, width, 13);
    }

    // Recolor in place so a live theme change keeps the current step,
    // confirmation, worker status and progress text intact.
    fn apply_palette(&self) {
        let tc = ui::theme::colors();
        let (symbol, color) = match self.mode {
            ScreenMode::Manage if self.installation == Installation::Partial => {
                ("alert-circle", tc.warning)
            }
            ScreenMode::Manage | ScreenMode::Welcome => ("terminal-2", tc.accent),
            ScreenMode::Confirm => ("alert-triangle", tc.destructive),
            ScreenMode::Progress => ("download", tc.accent),
            ScreenMode::Done if WORKER_ERROR.load(Ordering::Acquire) => {
                ("alert-circle", tc.destructive)
            }
            ScreenMode::Done => ("circle-check", tc.success),
        };
        if let Some(icon) = ui::Icon::system(symbol, ui::IconType::Outline, color, 36) {
            self.icon.set_pixels(&icon.pixels, 36, 36);
        }
        self.title.set_text_color(tc.text);
        self.body.set_text_color(tc.text);
        self.hint.set_text_color(tc.text_secondary);
        self.status.set_text_color(if self.status_error {
            tc.destructive
        } else {
            tc.text_secondary
        });
        self.remove.set_text_color(tc.destructive);
        self.primary.set_color(if self.mode == ScreenMode::Confirm {
            tc.destructive
        } else {
            tc.accent
        });
        self.primary.set_text_color(0xffffffff);
    }

    fn page(&mut self, mode: ScreenMode) {
        self.mode = mode;
        self.details.set_scroll_offsets(0, 0);
        self.status_error = false;
        self.apply_palette();
        let progress = mode == ScreenMode::Progress;
        self.bar.set_visible(progress);
        self.hint.set_visible(!progress);
        self.primary.set_visible(!progress);
        self.secondary
            .set_visible(!progress && mode != ScreenMode::Done);
        self.remove.set_visible(mode == ScreenMode::Manage);
        self.status.set_text("");
    }

    fn home(&mut self) {
        match self.installation {
            Installation::Empty => {
                self.page(ScreenMode::Welcome);
                self.title.set_text(t("Run Linux apps on anyOS?"));
                self.body
                    .set_text(t("LXE adds a Debian environment for Linux programs."));
                self.hint
                    .set_text(t("Installation downloads packages from the internet."));
                self.status
                    .set_text(t("You can also install it later in LXE Manager."));
                self.primary.set_text(t("Install LXE"));
                self.secondary.set_text(if self.offer {
                    t("Not now")
                } else {
                    t("Cancel")
                });
            }
            Installation::Ready => {
                self.page(ScreenMode::Manage);
                self.title.set_text(t("Linux is available"));
                self.body
                    .set_text(t("Open LXE Shell to run Linux commands."));
                self.hint.set_text(t(
                    "Repair checks the installation and restores missing files.",
                ));
                self.status.set_text(t("Repair may download packages."));
                self.primary.set_text(t("Open shell"));
                self.secondary.set_text(t("Repair"));
            }
            Installation::Partial => {
                self.page(ScreenMode::Manage);
                self.title.set_text(t("Finish installing LXE"));
                self.body.set_text(t("The Linux shell is missing."));
                self.hint
                    .set_text(t("Resume to download and install missing packages."));
                self.primary.set_text(t("Resume"));
                self.secondary.set_text(t("Cancel"));
            }
        }
        if self.installation == Installation::Ready
            && anyos_std::fs::stat("/Applications/Management/LXE Shell.app", &mut [0; 7]) != 0
        {
            self.primary.set_text(t("Repair"));
            self.secondary.set_visible(false);
            self.body
                .set_text(t("A Linux shell is available through Terminal."));
        }
        self.layout();
    }

    fn confirm(&mut self) {
        if self.mode != ScreenMode::Manage {
            return;
        }
        self.page(ScreenMode::Confirm);
        self.title.set_text(t("Remove LXE?"));
        self.body
            .set_text(t("This permanently removes the Linux environment"));
        self.hint
            .set_text(t("and files stored inside it. Downloaded packages stay."));
        self.primary.set_text(t("Remove LXE"));
        self.secondary.set_text(t("Cancel"));
        self.layout();
    }

    fn decide(&mut self, choice: &str) -> bool {
        if self.offer {
            if !crate::remember(choice) {
                self.status_error = true;
                self.status.set_text_color(ui::theme::colors().destructive);
                self.status
                    .set_text(t("Couldn’t save your choice. Try again."));
                self.layout();
                return false;
            }
            self.offer = false;
        }
        true
    }

    fn close(&mut self) {
        if self.mode == ScreenMode::Progress {
            return;
        }
        if !self.decide("later") {
            anyos_std::println!("lxemanager: could not save dismissal");
        }
        ui::quit();
    }
    fn primary(&mut self) {
        match self.mode {
            ScreenMode::Welcome => {
                if self.decide("install") {
                    self.start(Operation::Install);
                }
            }
            ScreenMode::Manage if self.installation == Installation::Ready => {
                let path = "/Applications/Management/LXE Shell.app";
                if anyos_std::fs::stat(path, &mut [0; 7]) != 0 {
                    self.start(Operation::Repair);
                } else if process::launch_app(path, "") == u32::MAX {
                    self.status.set_text(t("Couldn’t open LXE Shell."));
                    self.layout();
                } else {
                    ui::quit();
                }
            }
            ScreenMode::Manage => self.start(Operation::Install),
            ScreenMode::Confirm => self.start(Operation::Delete),
            ScreenMode::Done => self.close(),
            _ => {}
        }
    }
    fn secondary(&mut self) {
        match self.mode {
            ScreenMode::Confirm => self.home(),
            ScreenMode::Manage if self.installation == Installation::Ready => {
                self.start(Operation::Repair)
            }
            ScreenMode::Welcome | ScreenMode::Manage => self.close(),
            _ => {}
        }
    }
    fn start(&mut self, op: Operation) {
        self.page(ScreenMode::Progress);
        self.active_operation = op;
        self.title.set_text(match op {
            Operation::Install => t("Installing LXE"),
            Operation::Repair => t("Repairing LXE"),
            Operation::Delete => t("Removing LXE"),
        });
        self.body.set_text(t("Preparing…"));
        self.status
            .set_text(t("You can keep working while this runs."));
        self.bar.set_state(0);
        self.layout();
        worker::spawn(op);
        self.timer_id = ui::set_timer(175, || app().poll());
    }

    fn poll(&mut self) {
        if WORKER_DONE.load(Ordering::Acquire) {
            ui::kill_timer(self.timer_id);
            self.timer_id = 0;
            self.page(ScreenMode::Done);
            if WORKER_ERROR.load(Ordering::Acquire) {
                self.title.set_text(t("LXE setup stopped"));
                self.body.set_text(&ERROR.read());
                self.hint.set_text("");
                self.status.set_text(t("Reopen LXE Manager to try again."));
            } else {
                if self.active_operation == Operation::Delete {
                    self.title.set_text(t("LXE removed"));
                    self.body
                        .set_text(t("You can install it again in LXE Manager."));
                    self.hint.set_text(t("Your downloaded packages were kept."));
                } else {
                    self.title.set_text(t("LXE is ready"));
                    self.body
                        .set_text(t("Open LXE Shell to start using Linux."));
                    self.hint
                        .set_text(t("You’ll find it in Applications under Management."));
                }
            }
            self.primary.set_text(t("Done"));
            self.layout();
            return;
        }
        let seq = PROGRESS_SEQ.load(Ordering::Acquire);
        if seq == self.last_seq || seq % 2 != 0 {
            return;
        }
        let pct = PROGRESS_PERCENT.load(Ordering::Acquire).min(100);
        let phase = PHASE.read();
        let detail = DETAIL.read();
        let eta = eta_line();
        if seq != PROGRESS_SEQ.load(Ordering::Acquire) {
            return;
        }
        self.last_seq = seq;
        self.bar.set_state(pct);
        let width = self.bar.get_size().0;
        self.body.set_text(&format!(
            "{}%  ·  {}",
            pct,
            fit(&phase, width.saturating_sub(65)).0
        ));
        self.status.set_text(if eta.is_empty() {
            fit(&detail, width).0
        } else {
            &eta
        });
    }
}

fn fit(s: &str, width: u32) -> (&str, &str) {
    if ui::measure_text(s, 0, 14).0 <= width {
        return (s, "");
    }
    let mut end = 0;
    for (i, _) in s.char_indices() {
        if ui::measure_text(&s[..i], 0, 14).0 > width {
            break;
        }
        end = i;
    }
    let cut = s[..end].rfind(' ').filter(|n| *n > 0).unwrap_or(end);
    (&s[..cut], s[cut..].trim_start())
}

fn eta_line() -> String {
    let done = PROGRESS_BYTES_DONE.load(Ordering::Acquire);
    let total = PROGRESS_BYTES_TOTAL.load(Ordering::Acquire);
    let eta = PROGRESS_ETA.load(Ordering::Acquire);
    if total > 0 {
        format!(
            "{} of {} downloaded",
            bytes(done as u64),
            bytes(total as u64)
        )
    } else if eta > 0 {
        format!("About {} remaining", time_left(eta))
    } else {
        String::new()
    }
}
fn bytes(value: u64) -> String {
    if value >= 1024 * 1024 {
        format!("{} MiB", value / (1024 * 1024))
    } else if value >= 1024 {
        format!("{} KiB", value / 1024)
    } else {
        format!("{} B", value)
    }
}

fn time_left(seconds: u32) -> String {
    if seconds >= 60 {
        format!("{}:{:02} min", seconds / 60, seconds % 60)
    } else {
        format!("{} sec", seconds)
    }
}
