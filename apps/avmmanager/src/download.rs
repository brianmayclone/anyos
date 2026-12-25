//! Installation media is loaded by a separate avmfetch process. That it ended
//! well is not enough: only a checked and published file is used.
use crate::{
    app,
    io::{Session, Task},
    look::*,
    App, Page,
};
use anyos_std::{format, fs, i18n::t, String};
use libanyui_client::{self as ui, form, theme::colors, Mark, Widget};
use libavm::media::Medium;

// Stat has a 32-bit length. Use seek for multi-gigabyte partial images.
fn partial_size(target: &str, media: &Medium) -> Option<u64> {
    let staging = format!("{}.download", target);
    let marker = format!("{}/source", staging);
    let data = format!("{}/media.part", staging);
    for (p, ty) in [(&staging, 1), (&marker, 0), (&data, 0)] {
        let mut st = [0; 7];
        if fs::lstat(p, &mut st) != 0 || st[0] != ty || st[2] & 1 != 0 {
            return None;
        }
    }
    let mut digest = [0; 65];
    let fd = fs::open(&marker, 0);
    if fd == u32::MAX {
        return None;
    }
    let n = fs::read(fd, &mut digest);
    fs::close(fd);
    if n != 64 || &digest[..64] != media.digest.as_bytes() {
        return None;
    }
    let fd = fs::open(&data, 0);
    if fd == u32::MAX {
        return None;
    }
    let size = fs::lseek64(fd, 0, fs::SEEK_END);
    fs::close(fd);
    size.filter(|&n| n <= media.size)
}

fn free_bytes(dir: &str) -> Option<u64> {
    let mut path = dir.trim_end_matches('/');
    if !dir.starts_with('/') {
        return None;
    }
    // statfs expects a mount point, not an arbitrary subdirectory.
    loop {
        if path.is_empty() {
            return fs::statfs("/").map(|stat| stat.free_bytes);
        }
        if let Some(stat) = fs::statfs(path) {
            return Some(stat.free_bytes);
        }
        path = path.rsplit_once('/')?.0;
    }
}

pub struct Download {
    pub root: ui::View,
    title: ui::Label,
    folder: ui::TextField,
    pub name: ui::TextField,
    choose: ui::Button,
    space: ui::Label,
    bar: ui::ProgressBar,
    pub status: ui::Label,
    cancel: ui::Button,
    start: ui::Button,
    path: String,
    resume: bool,
}

impl Download {
    pub fn new(parent: &ui::Container) -> Self {
        let root = page(parent);
        let (title, _) = heading(&root, "", t("The file comes directly from the manufacturer."));
        let footer = form::footer(&root);
        let start = form::action(&footer, t("Download"), 128, ui::DOCK_RIGHT);
        form::primary(&start);
        start.on_click(|_| app().start_download());
        let cancel = form::action(&footer, t("Back"), 112, ui::DOCK_RIGHT);
        cancel.on_click(|_| app().cancel_download(false));

        let body = form::page(&root);
        let (_, card) = form::section(&body, t("File"));
        let mut choose = None;
        let (_, folder) = path_line(&card, t("Save in"), "", false, |row, field| {
            choose = Some(line_button(
                row,
                t("Choose…"),
                104,
                choose_folder(field, || app().check_destination()),
            ));
        });
        folder.on_text_changed(|_| app().check_destination());
        let name = form::field(&card, t("File name"), "", false);
        name.set_max_length(230);
        name.on_text_changed(|_| app().check_destination());
        let (_, space) = value_line(&card, t("Space"), true);
        let bar = ui::ProgressBar::new(0);
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(400, 8);
        bar.set_margin(38, 18, 38, 0);
        body.add(&bar);
        let status = form::note(&body, "");
        status.set_size(400, 20);
        status.set_margin(38, 10, 24, 10);
        status.set_font_size(13);
        status.set_text_color(colors().text);
        Self {
            root,
            title,
            folder,
            name,
            choose: choose.unwrap(),
            bar,
            status,
            space,
            cancel,
            start,
            path: String::new(),
            resume: false,
        }
    }

    fn say(&self, mark: Mark, text: &str) {
        self.status.set_mark(mark);
        self.status.set_text(text);
    }

    pub fn progress(&self, log: &str) {
        for line in log.lines().rev() {
            if line.starts_with("AVMFETCH VERIFY ") {
                self.say(Mark::None, t("Checking saved download…"));
                break;
            }
            if let Some(rest) = line.strip_prefix("AVMFETCH PROGRESS ") {
                let mut split = rest.split_whitespace();
                let mut number = || split.next().and_then(|v| v.parse::<u64>().ok());
                if let (Some(loaded), Some(total)) = (number(), number()) {
                    if total == 0 || loaded > total {
                        continue;
                    }
                    let percent = (loaded.saturating_mul(100) / total) as u32;
                    self.bar
                        .set_state(if loaded == 0 { 0 } else { percent.max(1) });
                    let text = format!(
                        "{} {} {}  ·  {} %",
                        size_text(loaded),
                        t("of"),
                        size_text(total),
                        percent
                    );
                    self.say(Mark::None, &text);
                    break;
                }
            }
        }
    }

    fn busy(&self, active: bool) {
        self.start.set_enabled(!active);
        self.bar.set_visible(active);
        self.folder.set_read_only(active);
        self.name.set_read_only(active);
        self.choose.set_enabled(!active);
        self.cancel.set_enabled(true);
        self.cancel
            .set_text(t(if active { "Cancel" } else { "Back" }));
    }
}

impl App {
    pub fn download_page(&mut self) {
        let Some(medium) = self.chosen_system().medium else {
            return;
        };
        self.show(Page::Download);
        self.fetch.busy(false);
        self.fetch.title.set_text(medium.label);
        let home = crate::io::home();
        let downloads = format!("{}/Downloads", home.trim_end_matches('/'));
        let mut st = [0; 7];
        let exists = fs::stat(&downloads, &mut st) == 0 && st[0] == 1;
        self.fetch.folder.set_text(if exists { &downloads } else { &home });
        self.fetch.name.set_text(medium.path);
        self.check_destination();
    }

    fn check_destination(&mut self) {
        let Some(medium) = self.chosen_system().medium else {
            return;
        };
        if self.fetching() {
            return;
        }
        let fetch = &mut self.fetch;
        fetch.start.set_enabled(false);
        fetch.start.set_text(t("Download"));
        fetch.path.clear();
        fetch.resume = false;
        fetch.bar.set_state(0);
        fetch.space.set_text("");
        fetch.say(Mark::None, "");
        let dir = value(fetch.folder);
        let target = match crate::model::installer_destination(&dir, &value(fetch.name)) {
            Ok(target) => target,
            Err(e) => return fetch.say(Mark::Info, t(e)),
        };
        let mut st = [0; 7];
        if dir != "/" && (fs::stat(&dir, &mut st) != 0 || st[0] != 1) {
            return fetch.say(Mark::Info, t("Choose an existing folder."));
        }
        let Some(free) = free_bytes(&dir) else {
            return fetch.say(Mark::Info, t("Could not check free space."));
        };
        let partial = partial_size(&target, medium);
        let required = medium.size - partial.unwrap_or(0) + (16 << 20);
        fetch.space.set_text(&format!(
            "{} {}  ·  {} {}",
            size_text(required),
            t("required"),
            size_text(free),
            t("free")
        ));
        let taken = |suffix: &str| fs::lstat(&format!("{}{}", target, suffix), &mut [0; 7]) == 0;
        if anyos_std::process::get_capabilities() & (1 << 1) == 0 {
            fetch.say(Mark::Warning, t("Enable network access for AVM in Settings."));
        } else if free < required {
            fetch.say(Mark::Warning, t("Choose a volume with more free space."));
        } else if taken("") || taken(".cancel") || partial.is_none() && taken(".download") {
            fetch.say(
                Mark::Info,
                t("This file already exists. Go back and choose it, or use another name."),
            );
        } else {
            if let Some(size) = partial {
                fetch.resume = true;
                fetch.start.set_text(t("Resume"));
                let text = format!("{} {}", size_text(size), t("already downloaded"));
                fetch.say(Mark::None, &text);
            }
            fetch.start.set_enabled(true);
            fetch.path = target;
        }
    }

    fn start_download(&mut self) {
        if self.session.is_some() {
            return;
        }
        self.check_destination();
        if self.fetch.path.is_empty() {
            return;
        }
        let Some(medium) = self.chosen_system().medium else {
            return;
        };
        let args = format!(
            "avmfetch {} {}\"{}\"",
            medium.argument,
            if self.fetch.resume { "-r " } else { "" },
            self.fetch.path
        );
        match Session::fetch(&args) {
            Ok(worker) => {
                self.fetch.busy(true);
                self.fetch.say(Mark::None, t("Connecting…"));
                self.watch(worker);
            }
            Err(err) => self.error(err),
        }
    }

    pub fn cancel_download(&mut self, close: bool) {
        if let Some(session) = self.session.as_mut() {
            if session.task != Task::Fetch {
                return;
            }
            let cancel = format!("{}.cancel", self.fetch.path);
            if !session.stopping && fs::write_bytes(&cancel, b"cancel\n").is_err() {
                return self.error("Could not cancel the download.");
            }
            session.stopping = true;
            session.close_after = close;
            self.fetch.cancel.set_enabled(false);
            self.fetch.say(Mark::None, t("Stopping…"));
        } else {
            self.show(Page::Create);
        }
    }

    pub fn download_done(&mut self, s: &Session, code: u32) {
        self.fetch.busy(false);
        if code == 0
            && s.log.lines().any(|l| l.starts_with("AVMFETCH DONE"))
            && fs::stat(&self.fetch.path, &mut [0; 7]) == 0
        {
            self.assistant.medium.set_text(&self.fetch.path);
            self.show(Page::Create);
        } else if s.stopping {
            self.show(Page::Create);
        } else {
            self.check_destination();
            let reason = s
                .log
                .lines()
                .rev()
                .find_map(|l| l.strip_prefix("AVMFETCH ERROR "));
            let text = t(reason.unwrap_or("Could not download the installer."));
            self.fetch.say(Mark::Error, text);
        }
    }
}
