#![no_std]
#![no_main]

mod helpers;
mod tools;
mod progress;
mod script;
mod state;
mod target;
mod view;
mod worker;
mod upgrade;

use anyos_std::i18n::t;
use anyos_std::{format, process, sys, String};
use core::sync::atomic::Ordering;
use libanyui_client as ui;
use state::*;
use ui::Widget;

anyos_std::entry!(main);

fn select_slot(row: usize) {
    let a = app();
    let idx = a.page_offset + row;
    if a.page == Page::Destination && idx < a.disks.len() {
        a.selected_disk = Some(idx);
        a.corefs.set_state(0);
        a.render_disks();
    }
}

impl InstallerApp {
    fn target(&self) -> Option<&target::DiskEntry> {
        self.selected_disk.and_then(|i| self.disks.get(i))
    }

    fn set_action(&self, label: &str, enabled: bool, destructive: bool) {
        let tc = ui::theme::colors();
        self.next.set_text(t(label));
        self.next.set_enabled(enabled);
        self.next.set_color(if !enabled {
            tc.control_bg
        } else if destructive {
            tc.destructive
        } else {
            tc.accent
        });
        self.next.set_text_color(if enabled {
            0xffffffff
        } else {
            tc.text_disabled
        });
    }

    fn refresh_language(&self) {
        // The menu bar takes the application's name from the window title.
        self.win.set_title(t("Install anyOS"));
        install_menu(self.win.id());
        let layout = self.keyboard.selected_index();
        self.keyboard.set_items(&view::layout_names());
        self.keyboard.set_selected_index(layout);
        for (label, key) in &self.captions {
            label.set_text(t(key));
        }
        for ((_, label, _), (key, _)) in self.steps.iter().zip(view::STEPS) {
            label.set_text(t(key));
        }
        self.pw_field1.set_placeholder(t("At least 4 characters"));
        self.pw_field2.set_placeholder(t("Repeat your password"));
        self.corefs
            .set_text(t("Add a CoreFS partition (128 MiB, experimental)"));
        self.directory
            .set_text(t("Set up Active Directory or LDAP after first sign-in"));
        self.accept.set_text(t(
            "I accept these licenses, including those of third-party software",
        ));
        self.advanced.set_text(t("Advanced…"));
        self.show_log.set_text(t("Details"));
        self.prev.set_text(t("Previous"));
        self.more.set_text(t("Next"));
        self.back.set_text(t("Back"));
        self.next.set_text(t("Continue"));
    }

    fn render_disks(&self) {
        let tc = ui::theme::colors();
        let count = self.disks.len();
        self.prev.set_visible(count > ROWS);
        self.more.set_visible(count > ROWS);
        self.prev.set_enabled(self.page_offset > 0);
        self.more.set_enabled(self.page_offset + ROWS < count);
        self.position.set_visible(count > ROWS);
        self.position.set_text(&format!(
            "{} / {}",
            1 + self.page_offset / ROWS,
            count.div_ceil(ROWS)
        ));
        self.disk_hint.set_visible(count == 0);
        self.disk_hint
            .set_text(if self.upgrade_mode { t("No available anyOS installation.") } else {t("No suitable destination. Check free space in Disk Utility.")});
        for (i, row) in self.rows.iter().enumerate() {
            let idx = self.page_offset + i;
            let Some(d) = self.disks.get(idx) else {
                row.card.set_visible(false);
                continue;
            };
            let selected = self.selected_disk == Some(idx);
            row.card.set_visible(true);

            row.card.set_color(if selected {
                view::tint(tc.card_bg)
            } else {
                tc.card_bg
            });
            view::drawing(&row.drive, d.drawing(), 44);
            row.name.set_text(&d.name());
            row.size.set_text(&d.size());
            row.mark.set_visible(selected);
            let mode = if d.reset.is_some() {
                if d.efi.is_some() { t("Erase disk · GPT") } else { t("Erase disk · MBR") }
            } else if d.replaces_gpt_partition() {
                t("Erase partition · GPT")
            } else if d.uses_unallocated_space() {
                t("Free space · GPT")
            } else if d.existing.is_some() {
                t("Upgrade anyOS")
            } else if d.partition_index.is_some() {
                t("Existing partition")
            } else if d.blank_header {
                t("Unpartitioned")
            } else {
                t("Existing data")
            };
            let model: String = if let Some(old) = &d.existing {
                format!("{} · {}", if old.esp.is_some() { "UEFI" } else { "BIOS" },
                    old.version.as_deref().unwrap_or(t("Earlier release")))
            } else { d.label.chars().take(28).collect() };
            row.detail.set_text(&if model.is_empty() {
                String::from(mode)
            } else {
                format!("{}  ·  {}", mode, model)
            });
        }
        self.corefs
            .set_visible(self.target().is_some_and(|d| d.supports_corefs()));
        self.set_action("Continue", self.target().is_some(), false);
    }

    fn review(&self) {
        let Some(d) = self.target() else { return };
        let upgrade = d.existing.is_some();
        let alongside = d.uses_unallocated_space();
        let replacement = d.replaces_gpt_partition();
        let part = d.partition_index.is_some();
        let extra = d.supports_corefs() && self.corefs.get_state() != 0;
        self.review_title.set_text(if upgrade {
            t("Upgrade anyOS")
        } else {
            t("Ready to install?")
        });
        view::drawing(&self.review_drive, d.drawing(), 56);
        self.review_name
            .set_text(&format!("{}  ·  {}", d.name(), d.size()));
        let model: String = d.label.chars().take(30).collect();
        let layout = if d.efi.is_some() {
            "UEFI · GPT · EFI + exFAT"
        } else if upgrade {
            t("Existing anyOS")
        } else if extra {
            "exFAT + CoreFS"
        } else {
            if part { "exFAT" } else { "BIOS · MBR · exFAT" }
        };
        self.review_detail.set_text(&if model.is_empty() {
            String::from(layout)
        } else {
            format!("{}  ·  {}", model, layout)
        });
        self.review_action.set_text(if d.reset.is_some() {
            t("All partitions and files on this disk will be erased.")
        } else if alongside {
            t("Only unallocated space will be used.")
        } else if upgrade {
            t("Update system files and keep user data.")
        } else if part || replacement {
            t("All files on this partition will be permanently erased.")
        } else {
            t("All files on this disk will be permanently erased.")
        });
        self.review_hint.set_text(if replacement {
            t("Other partitions will be kept. Back up important files.")
        } else if part && !upgrade {
            t("Your existing bootloader must support anyOS.")
        } else {
            t("Back up important files before continuing.")
        });
        self.confirm.set_text(if alongside {
            t("Install alongside existing partitions.")
        } else if upgrade {
            t("I want to upgrade this installation.")
        } else if part || replacement {
            t("I understand that this partition will be erased.")
        } else {
            t("I understand that this entire disk will be erased.")
        });
        self.update_confirmation();
    }

    fn update_confirmation(&self) {
        if self.page != Page::Review {
            return;
        }
        let upgrade = self.target().is_some_and(|d| d.existing.is_some());
        let alongside = self
            .target()
            .is_some_and(|d| d.uses_unallocated_space());
        self.set_action(
            if alongside {
                "Install"
            } else if upgrade {
                "Upgrade"
            } else {
                "Erase and install"
            },
            self.confirm.get_state() != 0,
            !upgrade && !alongside,
        );
    }

    fn show(&mut self, step: Page) {
        if step != self.page {
            // The choice between new and upgrade follows the welcome page.
            let order = |p: Page| if p == Page::Choice { 1 } else { 2 * p as usize };
            let kind = if order(step) < order(self.page) {
                ui::Transition::Back
            } else {
                ui::Transition::Forward
            };
            self.pages[self.page as usize].begin_transition(kind);
        }
        self.page = step;
        self.advanced.set_visible(step == Page::Destination && !self.upgrade_mode);

        for (i, page) in self.pages.iter().enumerate() {
            page.set_visible(i == step as usize);
        }
        let tc = ui::theme::colors();
        let upgrade = self.target().is_some_and(|d| d.existing.is_some());
        for (i, (card, title, iv)) in self.steps.iter().enumerate() {
            let current = if step == Page::Choice { Page::Welcome } else { step };
            let active = i == current as usize;
            let done = i < current as usize;
            let skipped = upgrade && i == Page::Account as usize;
            title.set_font(if active { 1 } else { 0 });
            let color = if active {
                tc.text
            } else if skipped {
                tc.text_disabled
            } else if done {
                tc.text
            } else {
                tc.text_secondary
            };
            card.set_visible(active);
            title.set_text_color(color);
            view::symbol(
                iv,
                if done && !skipped {
                    "circle-check"
                } else {
                    view::STEPS[i].1
                },
                if done && !skipped {
                    tc.success
                } else if active {
                    tc.accent
                } else {
                    color
                },
                19,
            );
        }
        self.back
            .set_visible(step != Page::Welcome && step != Page::Install);
        self.next.set_visible(!matches!(step, Page::Install | Page::Choice));
        self.show_log.set_visible(step == Page::Install);
        match step {
            Page::Welcome => self.set_action("Continue", true, false),
            Page::License => self.set_action("Agree", self.accept.get_state() != 0, false),
            Page::Destination => self.render_disks(),
            Page::Account => {
                self.validate_password();
                self.pw_field1.focus();
            }
            Page::Review => {
                self.confirm.set_state(0);
                self.review();
            }
            Page::Install | Page::Choice => {}
        }
    }

    fn validate_password(&self) -> bool {
        let mut b1 = [0; 256];
        let mut b2 = [0; 256];
        let n1 = self.pw_field1.get_text(&mut b1) as usize;
        let n2 = self.pw_field2.get_text(&mut b2) as usize;
        let msg = if n1 == 0 {
            ""
        } else if n1 < 4 {
            t("Use at least 4 characters.")
        } else if n1 > 127 {
            t("This password is too long.")
        } else if n2 == 0 {
            ""
        } else if n1 != n2 || b1[..n1] != b2[..n2] {
            t("The passwords don’t match.")
        } else {
            ""
        };
        let ok = msg.is_empty() && n1 >= 4 && n1 == n2;
        self.pw_error_label.set_text(t(msg));
        if self.page == Page::Account {
            self.set_action("Continue", ok, false);
        }
        ok
    }

    fn edit_partitions(&mut self) {
        if self.page != Page::Destination || self.editing || self.upgrade_mode {
            return;
        }
        let pid = process::spawn("/Applications/Disk Utility.app/Disk Utility", "");
        if pid == u32::MAX || pid == 0 {
            ui::MessageBox::show(
                ui::MessageBoxType::Warning,
                t("Could not start Disk Utility."),
                None,
            );
            return;
        }
        self.editing = true;
        self.disks.clear();
        self.selected_disk = None;
        self.page_offset = 0;
        self.corefs.set_state(0);
        self.render_disks();
        self.disk_hint
            .set_text(t("Close Disk Utility to refresh the list."));
        self.back.set_enabled(false);
        self.advanced.set_enabled(false);
        self.timer_id = ui::set_timer(300, move || {
            if process::try_waitpid(pid) == process::STILL_RUNNING {
                return;
            }
            let a = app();
            ui::kill_timer(a.timer_id);
            a.editing = false;
            a.back.set_enabled(true);
            a.advanced.set_enabled(true);
            a.disks = helpers::detect_disks();
            a.render_disks();
        });
    }

    fn back(&mut self) {
        if self.editing {
            return;
        }
        match self.page {
            Page::License if self.has_upgrades => self.show(Page::Choice),
            Page::License | Page::Choice => self.show(Page::Welcome),
            Page::Destination => self.show(Page::License),
            Page::Account => self.show(Page::Destination),
            Page::Review if self.target().is_some_and(|d| d.existing.is_some()) => {
                self.show(Page::Destination)
            }
            Page::Review => self.show(Page::Account),
            _ => {}
        }
    }

    fn choose_mode(&mut self, upgrade: bool) {
        if self.page != Page::Choice {return;}
        self.upgrade_mode = upgrade;
        self.license_accepted = false;
        self.disks.clear();
        self.selected_disk = None;
        self.show(Page::License);
    }

    fn advance(&mut self) {
        if self.editing {
            return;
        }
        match self.page {
            Page::Welcome => {
                self.has_upgrades = !helpers::detect_upgrades().is_empty();
                self.upgrade_mode = false;
                self.selected_disk = None;
                self.show(if self.has_upgrades { Page::Choice } else { Page::License });
            },
            Page::License if self.accept.get_state() != 0 => {
                self.license_accepted = true;
                let old = self.target().cloned();
                self.disks = if self.upgrade_mode { helpers::detect_upgrades() } else { helpers::detect_disks() };
                self.selected_disk = old
                    .and_then(|d| self.disks.iter().position(|v| *v == d))
                    .or_else(|| target::default_target(&self.disks));
                self.page_offset = self.selected_disk.unwrap_or(0) / ROWS * ROWS;
                self.corefs.set_state(0);
                self.show(Page::Destination);
            }
            Page::Destination => {
                if let Some(d) = self.target() {
                    self.show(if d.existing.is_some() {
                        Page::Review
                    } else {
                        Page::Account
                    });
                }
            }
            Page::Account if self.validate_password() => self.show(Page::Review),
            Page::Review if self.license_accepted && self.confirm.get_state() != 0 => {
                self.start_install()
            }
            Page::Install if WORKER_DONE.load(Ordering::Acquire) => {
                if WORKER_ERROR.load(Ordering::Acquire) {
                    ui::quit();
                } else {
                    process::reboot();
                }
            }
            _ => {}
        }
    }

    fn start_install(&mut self) {
        let Some(d) = self.target().cloned() else {
            return;
        };
        if self.upgrade_mode != d.existing.is_some() {return;}
        if d.existing.is_none() {
            if !self.validate_password() {
                self.show(Page::Account);
                return;
            }
            let mut buf = [0; 128];
            let n = self.pw_field1.get_text(&mut buf) as usize;
            let Ok(pw) = core::str::from_utf8(&buf[..n]) else {
                return;
            };
            store_root_password(pw);
            DIRECTORY_SETUP.store(self.directory.get_state() != 0, Ordering::Release);
        }
        SYSTEM_FS.store(
            if d.supports_corefs() && self.corefs.get_state() != 0 {
                SYSTEM_FS_COREFS
            } else {
                SYSTEM_FS_EXFAT
            },
            Ordering::Release,
        );
        self.show(Page::Install);
        self.install_icon.set_visible(false);
        self.install_detail.set_visible(false);
        self.phase_label.set_visible(false);
        self.install_title.set_visible(false);
        self.status_label.set_text(t("Estimating time remaining…"));
        unsafe {
            REVIEWED_TARGET = Some(d);
            PHASE_LABEL_ID = self.phase_label.id();
        }
        INSTALL_START_MS.store(sys::uptime_ms(), Ordering::Release);
        WORKER_ACTIVE.store(true, Ordering::Release);
        match process::Thread::spawn_with_stack(worker::install_worker, 512 * 1024, "installer") {
            Ok(h) => core::mem::forget(h),
            Err(_) => {
                WORKER_ACTIVE.store(false, Ordering::Release);
                WORKER_ERROR.store(true, Ordering::Release);
                WORKER_DONE.store(true, Ordering::Release);
                self.phase_label
                    .set_text(t("Could not start the installation worker."));
            }
        }
        self.timer_id = ui::set_timer(125, || app().poll());
    }

    fn poll(&mut self) {
        let done = WORKER_DONE.load(Ordering::Acquire);
        if read_log(&mut self.log_text) {
            if let Some(ta) = self.log_textarea.as_ref() {
                ta.set_text(&self.log_text);
            }
        }
        let pct = WORKER_PROGRESS.load(Ordering::Acquire);
        if !done {
            let elapsed = sys::uptime_ms().wrapping_sub(INSTALL_START_MS.load(Ordering::Acquire));
            let pct = pct.min(99);
            self.progress_bar.set_state(pct);
            let text = match self.estimate.remaining(elapsed, pct) {
                None => String::from(t("Estimating time remaining…")),
                Some(s) if s >= 60 => t("About {} min remaining").replace("{}", &format!("{}", s.div_ceil(60))),
                Some(s) => t("About {} sec remaining").replace("{}", &format!("{}", s)),
            };
            self.status_label.set_text(&format!("{}%   ·   {}", pct, text));
            return;
        }
        self.install_icon.set_visible(true);
        self.install_detail.set_visible(true);
        self.install_logo.set_visible(false);
        self.install_title.set_visible(true);
        ui::kill_timer(self.timer_id);
        let error = WORKER_ERROR.load(Ordering::Acquire);
        let tc = ui::theme::colors();
        self.progress_bar.set_visible(false);
        self.status_label.set_visible(false);
        self.install_title.set_text(if error {
            t("Installation stopped")
        } else {
            t("anyOS is ready")
        });
        self.install_detail.set_text(if error {
            t("Open the log for details.")
        } else {
            t("Remove the installation disc and restart your computer.")
        });
        self.phase_label.set_visible(error);
        view::symbol(
            &self.install_icon,
            if error {
                "alert-circle"
            } else {
                "circle-check"
            },
            if error { tc.destructive } else { tc.success },
            48,
        );
        self.set_action(if error { "Close" } else { "Restart" }, true, false);
        self.next.set_visible(true);
    }

    fn show_log(&mut self) {
        if self.log_win.is_some() {
            return;
        }
        let w = ui::Window::new(t("Installation log"), -1, -1, 640, 390);
        let ta = ui::TextArea::new();
        ta.set_dock(ui::DOCK_FILL);
        ta.set_font_size(12);
        ta.set_read_only(true);
        ta.set_text(&self.log_text);
        w.add(&ta);
        w.on_close(|_| {
            app().log_win = None;
            app().log_textarea = None;
        });
        self.log_textarea = Some(ta);
        self.log_win = Some(w);
    }
}

fn quit() {
    if !WORKER_ACTIVE.load(Ordering::Acquire) {
        ui::quit();
    }
}

fn install_menu(id: u32) {
    let menu = ui::MenuBar::set(
        id,
        ui::MenuBarBuilder::new()
            .menu("Installation")
            .item(1, t("Details"), 0)
            .separator()
            .item(2, t("Quit"), 0)
            .end_menu()
            .menu(t("Tools"))
            .item(5, t("System overview"), 0)
            .item(4, t("Device Manager"), 0)
            .item(6, t("Drives and partitions"), 0)
            .separator()
            .item(3, t("Startup log"), 0)
            .end_menu()
            .build(),
    );
    menu.on_item(|e| match e.item_id {
        1 => app().show_log(),
        2 => quit(),
        3..=6 => tools::show(e.item_id),
        _ => {}
    });
}

fn main() {
    if !ui::init() {
        return;
    }
    set_app(view::build());
    let a = app();
    install_menu(a.win.id());
    a.win.on_close_request(|_| quit());
    a.pw_field1.on_text_changed(|_| {
        app().validate_password();
    });
    a.pw_field2.on_text_changed(|_| {
        app().validate_password();
    });
    a.prev.on_click(|_| {
        let a = app();
        a.page_offset = a.page_offset.saturating_sub(ROWS);
        a.selected_disk = None;
        a.corefs.set_state(0);
        a.render_disks();
    });
    a.more.on_click(|_| {
        let a = app();
        if a.page_offset + ROWS < a.disks.len() {
            a.page_offset += ROWS;
            a.selected_disk = None;
            a.corefs.set_state(0);
            a.render_disks();
        }
    });
    a.accept.on_checked_changed(|_| {
        let a = app();
        a.set_action("Agree", a.accept.get_state() != 0, false);
    });
    a.confirm
        .on_checked_changed(|_| app().update_confirmation());
    a.advanced.on_click(|_| app().edit_partitions());
    a.back.on_click(|_| app().back());
    a.next.on_click(|_| app().advance());
    a.show_log.on_click(|_| app().show_log());
    a.win.on_key_down(|key| {
        let a = app();
        match key.keycode {
            ui::KEY_ESCAPE => a.back(),
            ui::KEY_ENTER if matches!(a.page, Page::Welcome | Page::Destination) => a.advance(),
            ui::KEY_UP | ui::KEY_DOWN if a.page == Page::Destination && !a.disks.is_empty() => {
                let idx = a
                    .selected_disk
                    .map(|i| {
                        if key.keycode == ui::KEY_UP {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(a.disks.len() - 1)
                        }
                    })
                    .unwrap_or(a.page_offset);
                a.page_offset = idx / ROWS * ROWS;
                a.selected_disk = Some(idx);
                a.corefs.set_state(0);
                a.render_disks();
            }
            _ => {}
        }
    });
    a.show(Page::Welcome);
    // Start the PS/2 observation window after firmware and startup input.
    let _ = anyos_std::sys::sysinfo(21, &mut []);
    anyos_std::println!("installer: ui ready");
    ui::run();
}
