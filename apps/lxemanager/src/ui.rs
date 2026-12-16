use crate::{inspect::Installation, state::*, worker};
use anyos_std::{format, i18n::t, process, String};
use core::sync::atomic::Ordering;
use libanyui_client as ui;
use ui::Widget;

const MARGIN: i32 = 24;
const WIDTH: u32 = WIN_W - 2 * MARGIN as u32;

fn label(win: &ui::Window, x: i32, y: i32, size: u32) -> ui::Label {
    let l = ui::Label::new("");
    l.set_position(x, y);
    l.set_size(WIN_W - x as u32 - MARGIN as u32, size + 10);
    l.set_font_size(size);
    l.set_color(0);
    if size >= 18 {
        l.set_font(1);
    }
    win.add(&l);
    l
}

fn button(win: &ui::Window, x: i32, width: u32) -> ui::Button {
    let b = ui::Button::new("");
    b.set_position(x, WIN_H as i32 - 58);
    b.set_size(width, 34);
    win.add(&b);
    b
}

pub fn build(installation: Installation, offer: bool) {
    let mut flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE;
    let (x, y) = if offer {
        flags |= ui::WIN_FLAG_NO_ACTIVATE | ui::WIN_FLAG_NO_MINIMIZE;
        let (x, y, w, _) = ui::work_area();
        (
            (x + w.saturating_sub(WIN_W + 18)) as i32,
            (y + 18).max(44) as i32,
        )
    } else {
        (-1, -1)
    };
    let win = ui::Window::new_with_flags("LXE Manager", x, y, WIN_W, WIN_H, flags);
    let icon = ui::ImageView::new(36, 36);
    icon.set_position(MARGIN, 24);
    win.add(&icon);
    let title = label(&win, 74, 28, 21);
    let body = label(&win, MARGIN, 77, 14);
    let hint = label(&win, MARGIN, 101, 14);
    let status = label(&win, MARGIN, 139, 13);
    let bar = ui::ProgressBar::new(0);
    bar.set_position(MARGIN, 118);
    bar.set_size(WIDTH, 11);
    win.add(&bar);
    let primary = button(&win, 276, 130);
    let secondary = button(&win, 158, 108);
    let remove = button(&win, MARGIN, 110);
    remove.set_text(t("Remove…"));
    set_app(App {
        win,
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
    a.win.on_theme_changed(|_| app().apply_palette());
    a.win.on_key_down(|key| {
        if key.keycode == ui::KEY_ESCAPE {
            if app().mode == ScreenMode::Confirm {
                app().home();
            } else {
                app().close();
            }
        }
    });
    a.home();
    anyos_std::println!("lxemanager: ui ready (welcome={})", offer);
}

impl App {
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
    }

    fn decide(&mut self, choice: &str) -> bool {
        if self.offer {
            if !crate::remember(choice) {
                self.status_error = true;
                self.status.set_text_color(ui::theme::colors().destructive);
                self.status
                    .set_text(t("Couldn’t save your choice. Try again."));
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
                let err = ERROR.read();
                let (first, rest) = fit(&err, WIDTH);
                self.body.set_text(first);
                self.hint.set_text(fit(rest, WIDTH).0);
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
        self.body
            .set_text(&format!("{}%  ·  {}", pct, fit(&phase, WIDTH - 65).0));
        self.status.set_text(if eta.is_empty() {
            fit(&detail, WIDTH).0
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
