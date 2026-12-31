//! Menus, keys, copying and exporting.
use crate::{app, details, list, reload, set_level, set_paused, tr};
use alloc::format;
use anyos_std::{fs, i18n, String, Vec};
use libanyui_client as ui;
use libsyslog::export::{self, Form};
use libsyslog::{Origin, Section};
use ui::Widget;

const EXPORT: u32 = 1;
const RELOAD: u32 = 2;
const QUIT: u32 = 3;
const COPY: u32 = 10;
const FIND: u32 = 11;
pub const PAUSE: u32 = 20;
const NEWEST: u32 = 21;
const COMBINE: u32 = 22;
const LEVEL: u32 = 30;
pub const LEVEL_ITEMS: core::ops::Range<u32> = LEVEL..LEVEL + 4;
const SECTION: u32 = 40;
const SECTIONS: [(Section, &str); 6] = [
    (Section::All, "All Messages"),
    (Section::Crashes, "Crashes"),
    (Section::From(Origin::System), "System"),
    (Section::From(Origin::Services), "Services"),
    (Section::From(Origin::Programs), "Applications"),
    (Section::From(Origin::Kernel), "Kernel"),
];

/// The names of the keys in the language of the user.
fn keys(combination: &str) -> String {
    combination.split('+').map(i18n::t).collect::<Vec<_>>().join("+")
}

pub fn menu() {
    let t = i18n::t;
    let mut view = ui::MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_keys(EXPORT, t("Export..."), &keys("Ctrl+S"), 0)
        .item_with_keys(RELOAD, t("Reload"), &keys("Ctrl+R"), 0)
        .separator()
        .item(QUIT, t("Quit"), 0)
        .end_menu()
        .menu(t("Edit"))
        .item_with_keys(COPY, t("Copy"), &keys("Ctrl+C"), 0)
        .separator()
        .item_with_keys(FIND, t("Find"), &keys("Ctrl+F"), 0)
        .end_menu()
        .menu(t("View"));
    for (i, (_, name)) in SECTIONS.iter().enumerate() {
        view = view.item_with_keys(SECTION + i as u32, t(name), &keys(&format!("Ctrl+{}", i + 1)), 0);
    }
    view = view.separator();
    for (i, name) in ["Without technical details", "Warnings and errors", "Only errors", "With technical details"].iter().enumerate() {
        view = view.item(LEVEL + i as u32, t(name), if i == 0 { ui::MENU_FLAG_CHECKED } else { 0 });
    }
    let mut bar = view
        .separator()
        .item(COMBINE, t("Combine equal messages"), ui::MENU_FLAG_CHECKED)
        .item_with_keys(PAUSE, t("Pause"), &keys("Ctrl+P"), 0)
        .item_with_keys(NEWEST, t("Newest message"), &keys("Ctrl+End"), 0)
        .end_menu();
    let a = app();
    let menu = ui::MenuBar::set(a.win.id(), bar.build());
    menu.on_item(|e| match e.item_id {
        EXPORT => export(),
        RELOAD => reload(),
        QUIT => ui::quit(),
        COPY => copy(),
        FIND => app().search.focus(),
        PAUSE => set_paused(!app().paused),
        NEWEST => list::newest(),
        COMBINE => {
            let a = app();
            a.view.separate = !a.view.separate;
            check(COMBINE, !a.view.separate);
            crate::refilter();
        }
        id if LEVEL_ITEMS.contains(&id) => set_level(id - LEVEL),
        id if (SECTION..SECTION + SECTIONS.len() as u32).contains(&id) => app().sidebar.choose(SECTIONS[(id - SECTION) as usize].0),
        _ => {}
    });
    a.menu = Some(menu);

    a.win.on_key_down(|key| {
        if !key.ctrl() {
            return;
        }
        match key.char_code {
            0x63 => copy(),                         // C
            0x73 => export(),                       // S
            0x66 => app().search.focus(),           // F
            0x70 => set_paused(!app().paused),      // P
            0x72 => reload(),                       // R
            0x31..=0x36 => app().sidebar.choose(SECTIONS[key.char_code as usize - 0x31].0),
            _ if key.keycode == ui::KEY_END => list::newest(),
            _ => {}
        }
    });
}

pub fn check(item: u32, on: bool) {
    if let Some(menu) = &app().menu {
        menu.update_item(item, if on { ui::MENU_FLAG_CHECKED } else { 0 });
    }
}

pub fn copy() {
    if let Some(text) = details::clipboard() {
        ui::clipboard_set(&text);
    }
}

/// The program of the chosen row, in the box above the list.
pub fn only_this_program() {
    let a = app();
    let Some(group) = a.view.groups().get(a.list.grid.selected_row() as usize) else { return };
    let record = &a.store.records()[group.last as usize];
    let Some(at) = a.programs.iter().position(|&p| p == record.program_id()) else { return };
    a.program.set_selected_index(at as u32 + 1);
    a.filter.program = Some(record.program_id());
    crate::refilter();
}

const NOTICE: &str = "Logs can contain personal details, such as names of files, accounts and networks. Look through the file before you share it.";

pub fn export() {
    let question = i18n::count(app().view.messages() as u64, "Export 1 message?", "Export {} messages? [few]", "Export {} messages?");
    ui::MessageBox::question(&question, i18n::t(NOTICE), i18n::t("Export"), choose_file);
}

fn choose_file() {
    let day: String = crate::now().text().chars().take(10).collect();
    let name = format!("{} {day}", i18n::t("Messages"));
    let (paths, kind) = ui::FilePanel {
        owner: app().win.id(), files: true, save: true, name: &name, title: i18n::t("Export messages"), action: i18n::t("Export"),
        types: &[(i18n::t("Text"), "txt"), ("JSON", "json")], first_type: 1, complete: true, ..Default::default()
    }.run_with_type();
    let Some(path) = paths.into_iter().next() else { return };
    let form = if path.to_ascii_lowercase().ends_with(".json") || kind == 2 { Form::Json } else { Form::Text };
    if !save(&path, form) {
        ui::MessageBox::show(ui::MessageBoxType::Alert, i18n::t("The file could not be saved."), None);
    }
}

fn save(path: &str, form: Form) -> bool {
    use anyos_std::fs::Write;
    let a = app();
    let Ok(mut file) = fs::File::create(path) else { return false };
    export::export(&a.store, &a.filter, form, &tr(NOTICE), &mut |piece| file.write_all(piece).is_ok()) && file.finish().is_ok()
}
