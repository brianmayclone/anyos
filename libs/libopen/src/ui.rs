//! The questions and messages of a double click.
use crate::{start_program, Opened};
use alloc::string::String;
use anyos_std::i18n;
use libanyui_client as ui;

/// Opens the file and tells the user what went wrong. The caller only has to
/// show folders and to let the user choose an application.
pub fn open(path: &str) -> Opened {
    open_as(path, "")
}

pub fn open_as(path: &str, mime: &str) -> Opened {
    tell(crate::open_as(path, mime), path)
}

pub fn open_with(app: &str, path: &str) {
    tell(crate::open_with(app, path), path);
}

fn tell(opened: Opened, path: &str) -> Opened {
    match opened {
        Opened::Ask => {
            ask(path);
            Opened::Started
        }
        Opened::Failed(reason) => {
            ui::MessageBox::show(ui::MessageBoxType::Alert, i18n::t(reason), None);
            Opened::Started
        }
        other => other,
    }
}

fn ask(path: &str) {
    let name = short(path.rsplit('/').next().unwrap_or(path));
    let path = String::from(path);
    ui::MessageBox::ask(
        &i18n::tf("Start the program “{}”?", &[&name]),
        i18n::t("Only start it if you trust where it comes from."),
        i18n::t("Start"),
        i18n::t("Cancel"),
        move |yes| {
            if yes {
                tell(start_program(&path), &path);
            }
        },
    );
}

/// The question has one line. The end of the name stays visible.
fn short(name: &str) -> String {
    let count = name.chars().count();
    if count <= 26 {
        return name.into();
    }
    let start = name.chars().take(13);
    start.chain(['…']).chain(name.chars().skip(count - 12)).collect()
}
