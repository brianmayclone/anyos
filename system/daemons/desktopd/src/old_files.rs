//! Tells an administrator once that a newer version could not bring some files
//! of older versions into the folders of the users. Usually nothing is left.
use alloc::{format, string::String};
use anyos_std::{fs, i18n::t};
use libanyui_client as ui;

/// Written by `init`. Only administrators can read it.
const REPORT: &str = "/System/logs/user-files.log";
/// What this user knows about.
const KNOWN: &str = "old_files_notice";

/// The notice on the screen, and the folder that a click opens.
pub struct Notice {
    notifications: ui::Notifications,
    folder: String,
}

impl Notice {
    /// `None` if there is nothing to tell.
    pub fn show() -> Option<Self> {
        let report = fs::read_to_string(REPORT).ok()?;
        let paths = |what| report.lines().filter_map(move |line| line.strip_prefix(what));
        let (left, unknown) = (paths("still at: "), paths("unknown owner: "));
        let count = left.clone().count() + unknown.clone().count();
        // A file is shown in its folder, a folder of an unknown owner is opened.
        let folder = match left.clone().next() {
            Some(path) => path.rsplit_once('/').map_or("/", |(folder, _)| if folder.is_empty() { "/" } else { folder }),
            None => unknown.clone().next()?,
        };
        let id = format!("{count} {folder}");
        let profile = libconf_schema::profile("desktop");
        // Without a note it would come again and again.
        if profile.read_string(KNOWN).as_deref() == Some(id.as_str()) || profile.write_string(KNOWN, &id).is_err() {
            return None;
        }
        let title = if left.clone().next().is_some() {
            "Some files are still in their old folder"
        } else {
            "The owner of some files is not known"
        };
        let mut notifications = ui::Notifications::new();
        notifications.show(t(title), t("Click here to show them in Finder."), None, 15_000);
        Some(Self { notifications, folder: String::from(folder) })
    }

    /// The folder, if the user has clicked on the notice.
    pub fn clicked(&mut self) -> Option<&str> {
        self.notifications.clicked().map(|_| self.folder.as_str())
    }
}
