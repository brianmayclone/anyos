//! Native Settings front end for /System/bin/sysupdate.
//! Only a completed check can enable installation of its exact version.

mod protocol;

use crate::layout;
use alloc::{format, string::String};
use anyos_std::{i18n::t, ipc, process};
use libanyui_client as ui;
use protocol::{Decoder, Reply};
use ui::Widget;

const UPDATER: &str = "/System/bin/sysupdate";

struct Page {
    panel: u32,
    title: ui::Label,
    description: ui::Label,
    progress: ui::ProgressBar,
    separator: ui::Divider,
    actions: ui::View,
    check: ui::Button,
    install: ui::Button,
    details: ui::Card,
    values: [ui::Label; 3],
}

struct Job {
    tid: u32,
    pipe: u32,
    timer: u32,
    install: Option<String>,
    decoder: Decoder,
    exit: Option<u32>,
}

struct Updater {
    page: Page,
    job: Option<Job>,
    result: Option<Reply>,
}

anyos_std::global_app_state!(Updater);

/// A theme or language switch can replace the widgets while a job is active.
/// Keep the pipe and transaction independent of the current view.
pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(
        &panel,
        t("System updates"),
        &format!("{}  ·  anyOS {}", t("Installed"), env!("ANYOS_VERSION")),
    );

    let card = layout::build_auto_card(&panel);
    let status = ui::View::new();
    status.set_dock(ui::DOCK_TOP);
    status.set_size(480, 58);
    status.set_margin(20, 18, 20, 10);
    card.add(&status);
    if let Some(icon) = ui::Icon::system("refresh", ui::IconType::Outline, layout::accent(), 36) {
        let image = icon.into_image_view(36, 36);
        image.set_dock(ui::DOCK_LEFT);
        image.set_margin(0, 8, 16, 14);
        status.add(&image);
    }
    let title = ui::Label::new("");
    title.set_dock(ui::DOCK_TOP);
    title.set_size(440, 28);
    title.set_text_color(layout::text());
    title.set_font_size(17);
    status.add(&title);
    let description = ui::Label::new("");
    description.set_dock(ui::DOCK_FILL);
    description.set_font_size(12);
    description.set_text_color(layout::text_dim());
    status.add(&description);

    let progress = ui::ProgressBar::new(0);
    progress.set_dock(ui::DOCK_TOP);
    progress.set_size(400, 8);
    progress.set_margin(20, 0, 20, 16);
    card.add(&progress);
    let separator = ui::Divider::new();
    separator.set_dock(ui::DOCK_TOP);
    separator.set_size(552, 1);
    separator.set_margin(20, 0, 20, 0);
    card.add(&separator);

    let actions = ui::View::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_size(544, 32);
    actions.set_margin(20, 12, 20, 16);
    card.add(&actions);
    let install = ui::Button::new(t("Install update"));
    install.set_dock(ui::DOCK_RIGHT);
    install.set_size(164, 32);
    install.set_color(layout::accent());
    install.on_click(|_| start(true));
    actions.add(&install);
    let check = ui::Button::new(t("Check for Updates"));
    check.set_dock(ui::DOCK_LEFT);
    check.set_size(184, 32);
    check.on_click(|_| start(false));
    actions.add(&check);

    let details = layout::build_auto_card(&panel);
    let values = ["Files to update", "Download size", "Changed data"].map(|key| {
        let first = key == "Files to update";
        if !first {
            layout::build_separator(&details);
        }
        let row = layout::build_setting_row(&details, t(key), first);
        let value = ui::Label::new("");
        value.set_dock(ui::DOCK_FILL);
        value.set_margin(166, 12, 0, 12);
        value.set_text_color(layout::text_dim());
        value.set_text_align(ui::TEXT_ALIGN_RIGHT);
        value.set_font_size(13);
        row.add(&value);
        value
    });
    parent.add(&panel);
    let id = panel.id();
    let page = Page {
        panel: id,
        title,
        description,
        progress,
        separator,
        actions,
        check,
        install,
        details,
        values,
    };
    unsafe {
        if let Some(state) = APP.as_mut() {
            state.page = page;
            state.render();
        } else {
            APP = Some(Updater {
                page,
                job: None,
                result: None,
            });
            start(false);
        }
    }
    id
}

fn start(install: bool) {
    let state = app();
    if state.job.is_some() {
        return;
    }
    let selected = match (&state.result, install) {
        (Some(Reply::Available(plan)), true) if process::getuid() == 0 => {
            Some(plan.version.clone())
        }
        (_, true) => return,
        (_, false) => None,
    };
    let args = match &selected {
        Some(version) => format!("sysupdate install {}", version),
        None => String::from("sysupdate check"),
    };
    let pipe = ipc::pipe_create(&format!("settings-update-{}", process::getpid()));
    if pipe != 0 && pipe != u32::MAX {
        // Reserve the poller before spawning so a failed timer allocation
        // never starts an unobservable transaction.
        let timer = ui::set_timer_raw(100, poll, 0);
        if timer != 0 {
            let tid = process::spawn_piped(UPDATER, &args, pipe);
            if tid > 0 && tid < process::STOPPED {
                if install {
                    // Closing Settings must not terminate an in-progress update.
                    process::detach(tid);
                }
                state.job = Some(Job {
                    tid,
                    pipe,
                    timer,
                    install: selected,
                    decoder: Decoder::default(),
                    exit: None,
                });
                state.result = None;
                state.render();
                return;
            }
            ui::kill_timer(timer);
        }
        ipc::pipe_close(pipe);
    }
    state.result = Some(Reply::Error("unavailable".into()));
    state.render();
}

extern "C" fn poll(_: u32, _: u32, _: u64) {
    let state = app();
    let Some(job) = state.job.as_mut() else {
        return;
    };
    // Observe termination first, then drain any final partial line. Limit work
    // per frame so other Settings pages keep responding to input.
    if job.exit.is_none() {
        let status = process::try_waitpid(job.tid);
        if status != process::STILL_RUNNING && status != process::STOPPED {
            job.exit = Some(status);
        }
    }
    let previous = job.decoder.progress;
    let mut buffer = [0u8; 512];
    for _ in 0..8 {
        let count = ipc::pipe_read(job.pipe, &mut buffer);
        if count == 0 || count == u32::MAX {
            if let Some(exit) = job.exit {
                let job = state.job.take().unwrap();
                job.release();
                state.result = Some(job.decoder.finish(job.install.as_deref(), exit));
                state.refresh();
                return;
            }
            break;
        }
        job.decoder.push(&buffer[..count as usize]);
    }
    if previous != job.decoder.progress {
        state.refresh();
    }
}

impl Job {
    fn release(&self) {
        ui::kill_timer(self.timer);
        ipc::pipe_close(self.pipe);
    }
}

pub fn shutdown() {
    if let Some(job) = unsafe { APP.take() }.and_then(|state| state.job) {
        job.release();
    }
}

impl Updater {
    fn refresh(&self) {
        if crate::app()
            .pages
            .iter()
            .any(|entry| entry.panel_id == self.page.panel)
        {
            self.render();
        }
    }

    fn render(&self) {
        let p = &self.page;
        let progress = self.job.as_ref().and_then(|job| job.decoder.progress);
        let plan = matches!(self.result, Some(Reply::Available(_)));
        let enabled = self.job.is_none() && !matches!(self.result, Some(Reply::Done(_)));
        let root = process::getuid() == 0;
        let actions_visible = !matches!(self.result, Some(Reply::Done(_)))
            && !self.job.as_ref().is_some_and(|job| job.install.is_some());
        p.actions.set_visible(actions_visible);
        p.separator.set_visible(actions_visible);
        p.install.set_visible(plan);
        p.install.set_enabled(plan && root && enabled);
        p.details.set_visible(plan);
        p.check.set_enabled(enabled);
        p.check.set_text(if plan {
            t("Check again")
        } else {
            t("Check for Updates")
        });
        p.check.set_color(if plan {
            ui::theme::colors().control_bg
        } else {
            layout::accent()
        });
        p.progress.set_visible(progress.is_some());
        if let Some(n) = progress {
            p.progress.set_state(n);
        }
        p.title.set_text_color(layout::text());
        match self.result.as_ref() {
            Some(Reply::Available(update)) => {
                p.title.set_text(&format!(
                    "{}  ·  anyOS {}",
                    t("Update available"),
                    update.version
                ));
                p.description.set_text(if root {
                    t("Save your work before installing.")
                } else {
                    t("Sign in as root to install this update.")
                });
                p.values[0].set_text(&format!("{}", update.files));
                p.values[1].set_text(&bytes(update.download));
                p.values[2].set_text(&bytes(update.changed));
            }
            Some(Reply::Current(version)) => {
                p.title.set_text(t("Your system is up to date"));
                p.description
                    .set_text(&format!("{}  ·  anyOS {}", t("Latest release"), version));
            }
            Some(Reply::NoRelease) => {
                p.title.set_text(t("No release available"));
                p.description
                    .set_text(t("No system release has been published yet."));
            }
            Some(Reply::Done(version)) => {
                p.title
                    .set_text(&format!("{}  ·  anyOS {}", t("Update installed"), version));
                p.description
                    .set_text(t("Restart your computer to finish the update."));
            }
            Some(Reply::Error(code)) => {
                p.title.set_text(t("Update unavailable"));
                p.title.set_text_color(ui::theme::colors().destructive);
                p.description.set_text(message(code));
            }
            None => {
                let install = self.job.as_ref().and_then(|j| j.install.as_ref());
                let text = match install {
                    Some(v) => format!("{} anyOS {}", t("Installing"), v),
                    None => String::from(t("Checking for updates…")),
                };
                if let Some(n) = progress {
                    p.title.set_text(&format!("{}  ·  {}%", text, n));
                } else {
                    p.title.set_text(&text);
                }
                p.description.set_text(if install.is_some() {
                    t("Keep your computer turned on.")
                } else {
                    t("Looking for a newer release of anyOS.")
                });
            }
        }
    }
}

fn message(code: &str) -> &'static str {
    t(match code {
        "network" => "Check your internet connection and try again.",
        "admin" => "Sign in as root to install this update.",
        "signature" => "The update signature could not be verified.",
        "manifest" => "The release information is invalid.",
        "storage" => "Check free space and write permissions.",
        "unsupported" => "This system does not support this update.",
        "busy" => "Another update is already running.",
        "install" => "Installation failed. Check for updates again.",
        "unavailable" => "The system updater could not be started.",
        _ => "The updater did not return a valid result.",
    })
}

fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{} B", n);
    }
    let mut unit = 1024u64;
    let mut suffix = "KiB";
    for next in ["MiB", "GiB", "TiB", "PiB", "EiB"] {
        if n / unit < 1024 {
            break;
        }
        unit *= 1024;
        suffix = next;
    }
    let tenths = (n as u128 * 10 + unit as u128 / 2) / unit as u128;
    format!("{}.{} {}", tenths / 10, tenths % 10, suffix)
}
