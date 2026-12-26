//! Files the user opens with the app, shares with it or chooses for it.
use super::protocol::event;
use super::devices::listen;
use super::{app, flush, pass, receive};
use anyos_std::i18n::{t, tf};
use anyos_std::{format, fs, println, vec, String, Vec};
use libanyui_client::{self as ui, Widget};

/// The app asks the user for files.
pub(super) struct Wish {
    pub(super) request: i32,
    pub(super) save: bool,
    /// The app may change the files.
    pub(super) change: bool,
    pub(super) many: bool,
    pub(super) folder: bool,
    pub(super) kinds: String,
    pub(super) name: String,
}

/// In front of files that are shared with an app instead of opened.
pub const SHARE: &str = "--share ";

/// The file an app is opened with.
pub(super) struct Document {
    pub(super) fd: u32,
    pub(super) path: String,
    pub(super) writable: bool,
}

impl Document {
    /// The files of a start: one to open, or several that are shared.
    pub(super) fn all(file: Option<&str>) -> Result<Vec<Self>, String> {
        match (file, file.and_then(|file| file.strip_prefix(SHARE))) {
            (Some(file), None) if file.starts_with(super::NOTICE) => Ok(Vec::new()),
            (_, Some(files)) => files.split('\u{1f}').map(|path| Self::open(path, false)).collect(),
            (Some(file), None) => Ok(vec![Self::open(file, true)?]),
            _ => Ok(Vec::new()),
        }
    }

    /// A shared file is only read.
    fn open(path: &str, change: bool) -> Result<Self, String> {
        // Longer arguments do not reach this program.
        if path.is_empty() {
            return Err("The file path is too long. Move the file to a shorter path.".into());
        }
        let mut stat = [0; 7];
        if !path.starts_with('/') || fs::stat(path, &mut stat) != 0 || stat[0] != 0 {
            return Err("The file could not be opened.".into());
        }
        for (flags, writable) in [(fs::O_WRITE, true), (0, false)].into_iter().skip(!change as usize) {
            let fd = fs::open(path, flags);
            if fd != u32::MAX {
                return Ok(Self { fd, path: path.into(), writable });
            }
        }
        Err("The file could not be opened.".into())
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        fs::close(self.fd);
    }
}

/// Pass one chosen file, or the end of the choice.
pub(super) fn offer(request: i32, file: Option<(u32, &str)>, writable: bool) {
    // The app learns the name and a number, never the place.
    let name = file.map_or(String::new(), |(_, path)| {
        format!("{}\x1f{}", app().folders.add_file(path, writable), path.rsplit('/').next().unwrap_or("file"))
    });
    pass([event::FILE, name.len() as i32, request, writable as i32], &name, file.map(|f| f.0));
}

/// Answer a request about files. No text means that it was refused.
pub(super) fn reply(request: i32, text: Option<String>, file: Option<u32>) {
    let (ok, text) = (text.is_some(), text.unwrap_or_default());
    pass([event::ANSWER, text.len() as i32, request, ok as i32], &text, file);
    if let Some(fd) = file {
        fs::close(fd);
    }
}

/// Let the user choose. The app only ever sees the chosen files.
pub(super) fn pick(wish: Wish) {
    // The app goes on meanwhile, and can end.
    let timer = ui::set_timer(10, || {
        if !app().gone && receive().is_none() {
            app().gone = true;
        }
        listen();
        flush();
        if app().gone || app().closing {
            ui::FilePanel::cancel();
        }
    });
    let what = if wish.folder { "Open a Folder for {}" } else if wish.save { "Save a File for {}" } else { "Open a File for {}" };
    let title = tf(what, &[&app().title]);
    let paths = ui::FilePanel {
        owner: app().window.id(),
        files: !wish.folder,
        folders: wish.folder,
        save: wish.save,
        many: wish.many,
        name: &wish.name,
        title: &title,
        kinds: &wish.kinds,
        ..Default::default()
    }.run();
    ui::kill_timer(timer);
    for path in paths.iter().take(if wish.many { 256 } else { 1 }) {
        if wish.folder {
            // The app may change everything in there.
            if path.trim_end_matches('/').is_empty() || path == "/System" || path.starts_with("/System/") {
                ui::MessageBox::show(ui::MessageBoxType::Alert, t("This folder belongs to anyOS. Choose another one for the app."), None);
                break;
            }
            let id = app().folders.add(path);
            let text = format!("{}\x1f{}", id, path.trim_end_matches('/').rsplit('/').next().unwrap_or("Folder"));
            pass([event::FILE, text.len() as i32, wish.request, 1], &text, None);
            break;
        }
        let flags = if wish.save { fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC } else { 0 };
        // Some apps want to work on the file, not only to read it.
        let write = if wish.change { fs::open(path, fs::O_WRITE) } else { u32::MAX };
        let fd = if write != u32::MAX { write } else { fs::open(path, flags) };
        if fd == u32::MAX {
            println!("AXE_FILE_NOT_OPENED");
            continue;
        }
        offer(wish.request, Some((fd, path)), wish.save || write != u32::MAX);
        fs::close(fd);
    }
    offer(wish.request, None, false);
}
