//! An explicit host decision creates a private, read-only snapshot for the
//! running guest. No guest request can select or open a host file.
use crate::{app, console::Mode, disc, look::*, transfer::*, App};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{fs, i18n::t};
use libanyui_client::{self as ui, form, theme::colors, Widget};

const INVALID: &str =
    "Select up to 10 regular files with distinct DVD names and at most 128 MiB in total.";
const READ_ERROR: &str = "Could not read the selected files.";
const IN_USE: &str = "The DVD drive is busy. Eject the disc in the guest and try again.";
struct Input {
    file: fs::File,
    left: usize,
    padding: usize,
}

struct Job {
    files: Vec<Input>,
    header: Vec<u8>,
    buffer: Vec<u8>,
    total: usize,
    sent: usize,
}
impl Job {
    fn open(paths: &[String]) -> Result<Self, &'static str> {
        if paths.is_empty() || paths.len() > disc::MAX_FILES {
            return Err(INVALID);
        }
        let mut files = Vec::new();
        let mut entries = Vec::new();
        for path in paths {
            let mut stat = [0; 7];
            let name = path.rsplit('/').next().ok_or(INVALID)?;
            if fs::lstat(path, &mut stat) != 0 || stat[0] != 0 {
                return Err(INVALID);
            }
            let file = fs::File::open(path).map_err(|_| READ_ERROR)?;
            let fd = file.fd();
            let size = fs::lseek64(fd, 0, fs::SEEK_END).ok_or(READ_ERROR)? as usize;
            if size > LIMIT || fs::lseek64(fd, 0, fs::SEEK_SET) != Some(0) {
                return Err(INVALID);
            }
            entries.push((String::from(name), size));
            files.push(Input {
                file,
                left: size,
                padding: size.next_multiple_of(disc::BLOCK) - size,
            });
        }
        files.reverse();
        let (header, total) = disc::build(&entries, LIMIT).ok_or(INVALID)?;
        Ok(Self {
            files,
            header,
            buffer: vec![0; CHUNK],
            total,
            sent: 0,
        })
    }

    fn send_next(&mut self, slot: &Slot) -> Result<(), &'static str> {
        let n = (self.total - self.sent).min(CHUNK);
        if n == 0 {
            return Err(READ_ERROR);
        }
        let mut pos = 0;
        if self.sent == 0 {
            self.buffer[..self.header.len()].copy_from_slice(&self.header);
            pos = self.header.len();
        }
        while pos < n {
            let input = self.files.last_mut().ok_or(READ_ERROR)?;
            if input.left != 0 {
                let count = input.left.min(n - pos);
                let read = fs::read(input.file.fd(), &mut self.buffer[pos..pos + count]) as usize;
                if read == 0 || read > count {
                    return Err(READ_ERROR);
                }
                input.left -= read;
                pos += read;
            } else {
                let pad = (n - pos).min(input.padding);
                self.buffer[pos..pos + pad].fill(0);
                input.padding -= pad;
                pos += pad;
                if input.padding == 0 {
                    self.files.pop();
                }
            }
        }
        slot.send(&self.buffer[..n]);
        self.sent += n;
        Ok(())
    }
}

const WIDTH: u32 = 664;
const HEIGHT: u32 = 390;

pub struct Import {
    root: ui::View,
    files: ui::TextArea,
    status: ui::Label,
    confirm: ui::Button,
    cancel: ui::Button,
    bar: ui::ProgressBar,
    paths: Vec<String>,
    job: Option<Job>,
    pub visible: bool,
    pub enabled: bool,
}

impl Import {
    pub fn new(parent: &ui::View, screen: ui::Canvas) -> Self {
        let p = ui::View::new();
        attach(parent, &p, 0, 0, WIDTH, HEIGHT);
        label(&p, 0, 0, 650, t("Pass on files"), 20, colors().text);
        label(
            &p,
            0,
            38,
            650,
            t("The machine gets copies of these files on a DVD."),
            13,
            colors().text_secondary,
        );
        let files = ui::TextArea::new();
        files.set_read_only(true);
        attach(&p, &files, 0, 78, 664, 170);
        let bar = ui::ProgressBar::new(0);
        attach(&p, &bar, 0, 262, 664, 10);
        let status = label(&p, 0, 280, 664, "", 13, colors().text);
        let cancel = ui::Button::new(t("Cancel"));
        attach(&p, &cancel, 342, 334, 142, 30);
        cancel.on_click(|_| app().dismiss_import());
        let confirm = ui::Button::new(t("Insert DVD"));
        attach(&p, &confirm, 490, 334, 174, 30);
        form::primary(&confirm);
        confirm.on_click(|_| app().start_import());
        p.set_visible(false);
        screen.set_drop_target(true);
        screen.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_FILES));
        screen.on_drag_enter(|_| {
            if app().console.import.enabled {
                ui::drag_accept(ui::DND_EFFECT_COPY);
            } else {
                ui::drag_reject();
            }
        });
        screen.on_drop(|_| app().offer_import(ui::drag_get_files()));
        Self {
            root: p,
            files,
            status,
            cancel,
            confirm,
            bar,
            paths: Vec::new(),
            job: None,
            visible: false,
            enabled: false,
        }
    }

    pub fn center(&self, (w, h): (i32, i32)) {
        self.root
            .set_position((w - WIDTH as i32) / 2, (h - HEIGHT as i32) / 2);
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.job = None;
        self.paths.clear();
        self.files.set_text("");
        self.root.set_visible(false);
    }

    fn finish(&mut self, message: &'static str) {
        self.job = None;
        self.status.set_text(t(message));
        self.confirm.set_visible(false);
        self.cancel.set_visible(true);
        self.cancel.set_text(t("Done"));
        self.cancel.set_position(522, 334);
    }

    pub fn poll(&mut self, slot: &Slot) {
        if let Some(job) = &mut self.job {
            match slot.state() {
                READY => {
                    if let Err(e) = job.send_next(slot) {
                        slot.set(CANCEL);
                        self.finish(e);
                    } else {
                        // The last frame commits the disc. Await the guest response.
                        self.cancel.set_visible(job.sent < job.total);
                        self.bar.set_state((job.sent * 100 / job.total) as u32);
                    }
                }
                INSERTED => {
                    slot.set(IDLE);
                    self.finish("Open AVM FILES on the guest’s DVD drive.");
                }
                FAILED => {
                    slot.set(IDLE);
                    self.finish(IN_USE);
                }
                _ => {}
            }
        }
    }
}

impl App {
    pub fn offer_import(&mut self, paths: Vec<String>) {
        if self.session.as_ref().is_none_or(|s| s.stopping)
            || !self.console.viewing
            || self.console.import.visible
            || !self.console.import.enabled
            || paths.is_empty()
        {
            return;
        }
        self.release_input();
        self.console.backdrop.set_visible(false);
        let i = &mut self.console.import;
        i.visible = true;
        i.root.set_visible(true);
        i.root.focus();
        i.bar.set_visible(false);
        i.confirm.set_visible(true);
        i.cancel.set_position(342, 334);
        i.cancel.set_visible(true);
        i.cancel.set_text(t("Cancel"));
        i.status.set_text("");
        let i = &mut self.console.import;
        if paths.len() > disc::MAX_FILES
            || paths.iter().any(|path| {
                !path.starts_with('/')
                    || path.len() > 255
                    || path.starts_with("/dev/")
                    || path.chars().any(|c| {
                        c.is_control()
                            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                    || path[1..]
                        .split('/')
                        .any(|p| p.is_empty() || p == ".." || p == ".")
            })
        {
            return i.finish(INVALID);
        }
        i.files.set_text(&paths.join("\n"));
        i.paths = paths;
    }

    fn start_import(&mut self) {
        let i = &mut self.console.import;
        if !i.visible || i.job.is_some() || !i.enabled {
            return;
        }
        let Some(display) = self.session.as_ref().and_then(|s| s.display.as_ref()) else {
            return;
        };
        if display.tray.state() != IDLE {
            return i.finish(IN_USE);
        }
        let job = match Job::open(&i.paths) {
            Ok(j) => j,
            Err(e) => return i.finish(e),
        };
        i.bar.set_state(0);
        i.bar.set_visible(true);
        i.confirm.set_visible(false);
        i.cancel.set_position(522, 334);
        i.status.set_text(&format!(
            "{} · {} KiB",
            t("Preparing DVD"),
            job.total / 1024
        ));
        display.tray.set(REQUEST | job.total as u32);
        i.job = Some(job);
    }

    pub fn dismiss_import(&mut self) {
        if !self.console.import.visible {
            return;
        }
        if let Some(job) = &self.console.import.job {
            if job.sent == job.total {
                return;
            }
            if let Some(d) = self.session.as_ref().and_then(|s| s.display.as_ref()) {
                d.tray.set(CANCEL);
            }
        }
        self.console.import.hide();
        self.console_mode(Mode::Screen);
    }
}
