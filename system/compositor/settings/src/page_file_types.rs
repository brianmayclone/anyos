//! Which program opens which files. The choices are in confd, see
//! `docs/file-types.md`.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as ui;
use libopen::{registry::{self, FileType}, types};
use ui::Widget;

use crate::layout;

const GROUPS: [&str; 4] = ["Pictures", "Music and videos", "Documents", "Code and other files"];

fn group(ending: &str) -> usize {
    let mime = types::mime_of(ending);
    match mime.split('/').next().unwrap_or("") {
        "image" => 0,
        "audio" | "video" => 1,
        _ if matches!(ending, "mjv" | "h264" | "h265" | "hevc") => 1,
        _ if matches!(ending, "txt" | "md" | "csv" | "rtf" | "html" | "htm" | "eml" | "epub" | "ics" | "vcf") => 2,
        "application" if mime.contains("document") || mime.contains("ms-") || matches!(ending, "pdf" | "doc") => 2,
        _ => 3,
    }
}

pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(&panel, t("File Types"), t("Choose which program opens a file when you double-click it."));

    layout::section_title(&panel, t("Internet"));
    let card = layout::build_auto_card(&panel);
    browser(&card);

    let mut groups: [Vec<FileType>; 4] = Default::default();
    for kind in registry::file_types() {
        groups[group(&kind.ending)].push(kind);
    }
    for (title, kinds) in GROUPS.iter().zip(groups) {
        if kinds.is_empty() {
            continue;
        }
        layout::section_title(&panel, t(title));
        let card = layout::build_auto_card(&panel);
        for (i, kind) in kinds.into_iter().enumerate() {
            if i > 0 {
                layout::build_separator(&card);
            }
            row(&card, kind, i == 0);
        }
    }
    layout::section_title(&panel, t("Other programs"));
    let card = layout::build_auto_card(&panel);
    let hint = ui::Label::new(t("To use a program that is not listed, right-click a file in the Finder and choose “Open With”. Installers always open with the part of anyOS that belongs to them."));
    hint.set_dock(ui::DOCK_TOP);
    hint.set_size(500, 40);
    hint.set_auto_size(true);
    hint.set_margin(20, 12, 20, 12);
    hint.set_text_color(layout::text_dim());
    card.add(&hint);
    parent.add(&panel);
    panel.id()
}

/// The browser for links from programs
fn browser(card: &ui::Card) {
    let row = layout::build_setting_row(card, t("Web browser"), true);
    let browsers = libopen::web::browsers();
    let names: Vec<String> = browsers.iter().map(|browser| browser.name.replace('|', " ")).collect();
    let current = libopen::web::default_browser();
    let choice = ui::DropDown::new(&names.join("|"));
    choice.set_dock(ui::DOCK_RIGHT);
    choice.set_size(240, 28);
    choice.set_margin(8, 8, 0, 8);
    choice.set_selected_index(browsers.iter().position(|browser| browser.app == current).unwrap_or(0) as u32);
    choice.on_selection_changed(move |e| {
        if !browsers.get(e.index as usize).is_some_and(|browser| libopen::web::set_default_browser(&browser.app)) {
            ui::show_notification(t("File Types"), t("Could not save your settings."), None, 3500);
        }
    });
    row.add(&choice);
}

fn row(card: &ui::Card, kind: FileType, first: bool) {
    let row = layout::build_setting_row(card, &format!(".{}", kind.ending), first);
    // Without a default the user is asked, which is an entry of its own.
    let asks = kind.usual.is_empty();
    let mut names: Vec<String> = kind.programs.iter().map(|program| t(&program.name).replace('|', " ")).collect();
    if asks {
        names.insert(0, t("Ask every time").into());
    }
    let current = kind.programs.iter().position(|program| program.app == kind.app).map_or(0, |at| at + asks as usize);
    if names.len() == 1 {
        let name = ui::Label::new(&names[0]);
        name.set_dock(ui::DOCK_RIGHT);
        name.set_size(232, 20);
        name.set_margin(8, 12, 0, 12);
        name.set_text_color(layout::text_dim());
        row.add(&name);
        return;
    }
    let choice = ui::DropDown::new(&names.join("|"));
    choice.set_dock(ui::DOCK_RIGHT);
    choice.set_size(240, 28);
    choice.set_margin(8, 8, 0, 8);
    choice.set_selected_index(current as u32);
    choice.on_selection_changed(move |e| {
        let app = (e.index as usize).checked_sub(asks as usize).and_then(|at| kind.programs.get(at));
        let saved = match app {
            Some(program) if program.app != kind.usual => registry::set_default(&kind.ending, &program.app),
            // Nothing stored is as good.
            _ => registry::reset_default(&kind.ending) || !registry::is_chosen(&kind.ending),
        };
        if !saved {
            ui::show_notification(t("File Types"), t("Could not save your settings."), None, 3500);
        }
    });
    row.add(&choice);
}
