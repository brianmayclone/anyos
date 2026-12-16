//! Installation media runs as a separate avmfetch process. A successful
//! process exit alone is insufficient to attach an unverified partial file.
use crate::{
    app,
    io::{Session, Task},
    model::Source,
    views::*,
    App,
};
use anyos_std::{format, fs, i18n::t, String};
use libanyui_client::{self as ui, theme::colors};
use libavm::media::{Medium, UBUNTU, WINDOWS};

fn release(kind: Source) -> &'static Medium {
    if kind == Source::Windows {
        &WINDOWS
    } else {
        &UBUNTU
    }
}

fn gib(n: u64) -> String {
    let hundredths = n.saturating_mul(100) / (1 << 30);
    format!("{}.{:02} GiB", hundredths / 100, hundredths % 100)
}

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
    art: ui::ImageView,
    title: ui::Label,
    folder: ui::TextField,
    name: ui::TextField,
    choose: ui::Button,
    space: ui::Label,
    bar: ui::ProgressBar,
    status: ui::Label,
    cancel: ui::Button,
    start: ui::Button,
    path: String,
    resume: bool,
}

impl Download {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        label(
            &p,
            28,
            22,
            765,
            t("Download installation media"),
            23,
            colors().text,
        );
        line(&p, 28, 77, 790);
        let art = image(&p, 28, 111);
        let title = label(&p, L, 99, 530, "", 19, colors().text);
        let space = label(&p, L, 138, 530, "", 14, colors().text_secondary);
        label(&p, L, 174, 530, t("Save in"), 14, colors().text);
        let folder = field(&p, L, 203, 409, "/Volumes/disk1", 225);
        folder.on_text_changed(|_| app().check_destination());
        let choose = btn(&p, R - 110, 203, 110, t("Browse…"), false, || {
            if let Some(path) = ui::FileDialog::open_folder() {
                if path.len() > 225 {
                    return app().error("This path is too long.");
                }
                app().fetch.folder.set_text(&path);
                app().check_destination();
            }
        });
        label(&p, L, 252, 530, t("File name"), 14, colors().text);
        let name = field(&p, L, 281, 532, "", 230);
        name.on_text_changed(|_| app().check_destination());
        let bar = ui::ProgressBar::new(0);
        attach(&p, &bar, L, 342, 532, 12);
        let status = label(&p, L, 366, 530, "", 13, colors().text_secondary);
        line(&p, 28, 443, 790);
        let cancel = btn(&p, 520, 464, 132, t("Back"), false, || {
            app().cancel_download(false)
        });
        let start = btn(&p, 664, 464, 154, t("Download"), true, || {
            app().start_download()
        });
        Self {
            root: p,
            art,
            title,
            folder,
            name,
            choose,
            bar,
            status,
            space,
            cancel,
            start,
            path: String::new(),
            resume: false,
        }
    }

    pub fn progress(&self, log: &str) {
        for line in log.lines().rev() {
            if line.starts_with("AVMFETCH VERIFY ") {
                self.status.set_text(t("Checking saved download…"));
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
                    let completed = if loaded < (1 << 30) {
                        format!("{} MiB", loaded >> 20)
                    } else {
                        gib(loaded)
                    };
                    self.status
                        .set_text(&format!("{} / {}", completed, gib(total)));
                    break;
                }
            }
        }
    }

    fn busy(&self, active: bool) {
        self.start.set_enabled(!active);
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
        self.show(self.fetch.root);
        self.fetch.busy(false);
        artwork(&self.fetch.art, self.kind);
        self.fetch.title.set_text(release(self.kind).label);
        let home = crate::io::home();
        let downloads = format!("{}/Downloads", home.trim_end_matches('/'));
        let mut st = [0; 7];
        self.fetch
            .folder
            .set_text(if fs::stat(&downloads, &mut st) == 0 && st[0] == 1 {
                &downloads
            } else {
                &home
            });
        self.fetch.name.set_text(release(self.kind).path);
        self.check_destination();
    }

    fn check_destination(&mut self) {
        if self.session.as_ref().is_some_and(|s| s.task == Task::Fetch) {
            return;
        }
        let fetch = &mut self.fetch;
        fetch.start.set_enabled(false);
        fetch.status.set_text("");
        fetch.path.clear();
        fetch.resume = false;
        fetch.start.set_text(t("Download"));
        fetch.bar.set_state(0);
        let rel = release(self.kind);
        let dir = value(fetch.folder);
        let target = match crate::model::installer_destination(&dir, &value(fetch.name)) {
            Ok(target) => target,
            Err(e) => {
                fetch.space.set_text(t(e));
                return;
            }
        };
        let mut st = [0; 7];
        if dir != "/" && (fs::stat(&dir, &mut st) != 0 || st[0] != 1) {
            fetch.space.set_text(t("Choose an existing folder."));
            return;
        }
        let Some(free) = free_bytes(&dir) else {
            fetch.space.set_text(t("Could not check free space."));
            return;
        };
        let partial = partial_size(&target, rel);
        let required = rel.size - partial.unwrap_or(0) + (16 << 20);
        fetch.space.set_text(&format!(
            "{} {}   ·   {} {}",
            gib(required),
            t("required"),
            gib(free),
            t("free")
        ));
        if anyos_std::process::get_capabilities() & (1 << 1) == 0 {
            fetch
                .status
                .set_text(t("Enable network access for AVM in Settings."));
        } else if free < required {
            fetch
                .status
                .set_text(t("Choose a volume with more free space."));
        } else if (partial.is_none()
            && fs::lstat(&format!("{}.download", target), &mut [0; 7]) == 0)
            || ["", ".cancel"]
                .iter()
                .any(|suffix| fs::lstat(&format!("{}{}", target, suffix), &mut [0; 7]) == 0)
        {
            fetch
                .status
                .set_text(t("A file already exists. Use Browse to attach it."));
        } else {
            if let Some(size) = partial {
                fetch.resume = true;
                fetch.start.set_text(t("Resume"));
                fetch
                    .status
                    .set_text(&format!("{} {}", gib(size), t("already downloaded")));
            } else {
                fetch
                    .status
                    .set_text(t("Includes 16 MiB of free space for the download."));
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
        let args = format!(
            "avmfetch {} {}\"{}\"",
            release(self.kind).argument,
            if self.fetch.resume { "-r " } else { "" },
            self.fetch.path
        );
        match Session::fetch(&args) {
            Ok(worker) => {
                self.fetch.busy(true);
                self.fetch.status.set_text(t("Connecting…"));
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
            self.fetch.status.set_text(t("Stopping…"));
        } else {
            self.source_page();
        }
    }

    pub fn download_done(&mut self, s: &Session, code: u32) {
        self.fetch.busy(false);
        if code == 0
            && s.log.lines().any(|l| l.starts_with("AVMFETCH DONE"))
            && fs::stat(&self.fetch.path, &mut [0; 7]) == 0
        {
            self.media.medium.set_text(&self.fetch.path);
            if self.kind == Source::Linux
                && self.index.is_none()
                && value(self.media.name) == "Linux"
                && !self
                    .vms
                    .iter()
                    .any(|m| m.name.eq_ignore_ascii_case("Ubuntu Desktop"))
            {
                self.media.name.set_text("Ubuntu Desktop");
            }
            self.hw.order.set_state(0);
            self.source_page();
        } else if s.stopping {
            self.source_page();
        } else {
            self.check_destination();
            self.fetch.status.set_text(
                s.log
                    .lines()
                    .rev()
                    .find_map(|l| l.strip_prefix("AVMFETCH ERROR "))
                    .map(t)
                    .unwrap_or(t("Could not download the installer.")),
            );
        }
    }
}
