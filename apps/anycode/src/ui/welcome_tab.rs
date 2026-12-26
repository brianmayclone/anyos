use crate::logic::{commands, config::Config};
use crate::util::path;
use alloc::{string::String, vec::Vec};
use core::cell::RefCell;
use anyos_std::i18n::t;
use libanyui_client as ui;

/// The same action rows are used for the start page and creation dialog.
/// Clicks belong to the whole row, including its non-interactive labels.
pub fn action(icon: &str, color: u32, title: &str, hint: &str) -> ui::View {
    let tc = ui::theme::colors();
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(400, 44);
    row.set_margin(5, 1, 5, 1);
    if let Some(icon) = ui::Icon::system(icon, ui::IconType::Outline, color, 20) {
        let image = icon.into_image_view(20, 20);
        image.set_dock(ui::DOCK_LEFT);
        image.set_margin(13, 12, 12, 12);
        row.add(&image);
    }
    if !hint.is_empty() {
        let right = ui::Label::new(hint);
        right.set_dock(ui::DOCK_RIGHT);
        right.set_size(106, 20);
        right.set_margin(0, 12, 16, 12);
        right.set_text_color(tc.text_secondary);
        right.set_text_align(ui::TEXT_ALIGN_RIGHT);
        right.set_font_size(12);
        row.add(&right);
    }

    let label = ui::Label::new(title);
    label.set_dock(ui::DOCK_FILL);
    label.set_font_size(14);
    label.set_text_color(tc.text);
    label.set_margin(0, 12, 0, 12);
    row.add(&label);
    row.on_mouse_enter(|id| ui::Control::from_id(id).set_color(ui::theme::colors().control_bg));
    row.on_mouse_leave(|id| ui::Control::from_id(id).set_color(0));
    row
}

fn section(parent: &ui::View, title: &str) -> ui::Label {
    let caption = ui::Label::new(title);
    caption.set_dock(ui::DOCK_TOP);
    caption.set_font(1);
    caption.set_font_size(15);
    caption.set_text_color(ui::theme::colors().text);
    caption.set_size(400, 22);
    caption.set_margin(26, 18, 24, 7);
    parent.add(&caption);
    caption
}

fn tile(parent: &ui::SplitView, id: u64, glyph: &str, tint: u32, title: &str, detail: &str) {
    let tc = ui::theme::colors();
    let cell = ui::View::new();
    let card = ui::Card::new();
    card.set_dock(ui::DOCK_FILL);
    card.set_margin(5, 5, 5, 5);
    cell.add(&card);
    let row = ui::View::new();
    row.set_dock(ui::DOCK_FILL);
    row.set_margin(4, 4, 4, 4);
    if let Some(icon) = ui::Icon::system(glyph, ui::IconType::Outline, tint, 26) {
        let image = icon.into_image_view(26, 26);
        image.set_dock(ui::DOCK_LEFT);
        image.set_margin(12, 18, 14, 18);
        row.add(&image);
    }
    let label = ui::Label::new(title);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(180, 23);
    label.set_font_size(15);
    label.set_margin(0, 10, 8, 1);
    label.set_text_color(tc.text);
    row.add(&label);
    let hint = ui::Label::new(detail);
    hint.set_dock(ui::DOCK_FILL);
    hint.set_font_size(12);
    hint.set_text_color(tc.text_secondary);
    row.add(&hint);
    row.on_click_raw(activate, id);
    row.on_mouse_enter(|id| ui::Control::from_id(id).set_color(ui::theme::colors().control_bg));
    row.on_mouse_leave(|id| ui::Control::from_id(id).set_color(0));
    card.add(&row);
    parent.add(&cell);
}

pub struct WelcomeTab {
    pub panel: ui::ScrollView,
    context: ui::Label,
    caption: ui::Label,
    tools: ui::Card,
    recent: RefCell<Vec<String>>,
    /// What the list was made from: all projects and the open one.
    known: RefCell<Option<(Vec<String>, Option<String>)>>,
    header: ui::View,
    title: ui::Label,
    body: ui::View,
    compact: core::cell::Cell<Option<(bool, bool)>>,
}

impl WelcomeTab {
    pub fn new(config: &Config) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::ScrollView::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.editor_bg);
        let body = ui::View::new();
        body.set_dock(ui::DOCK_TOP);
        body.set_auto_size(true);
        body.set_color(tc.editor_bg);
        panel.add(&body);

        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(640, 130);
        header.set_color(tc.editor_bg);
        body.add(&header);
        if let Some(icon) = ui::Icon::system("code", ui::IconType::Outline, tc.accent, 44) {
            let mark = icon.into_image_view(44, 44);
            mark.set_dock(ui::DOCK_LEFT);
            mark.set_margin(27, 24, 16, 20);
            header.add(&mark);
        }
        let title = ui::Label::new(anyos_std::i18n::t("anyOS Studio"));
        title.set_dock(ui::DOCK_TOP);
        title.set_size(480, 36);
        title.set_margin(0, 17, 0, 0);
        title.set_font_size(26);
        title.set_font(1);
        title.set_text_color(tc.text);
        header.add(&title);
        let context = ui::Label::new("");
        context.set_dock(ui::DOCK_TOP);
        context.set_size(480, 22);
        context.set_font_size(13);
        context.set_text_color(tc.text_secondary);
        header.add(&context);

        let line = ui::Divider::new();
        line.set_dock(ui::DOCK_TOP);
        line.set_size(540, 1);
        line.set_margin(24, 0, 24, 0);
        body.add(&line);
        section(&body, t("Workspace"));
        let pair = || {
            let pair = ui::SplitView::new();
            pair.set_dock(ui::DOCK_TOP);
            pair.set_size(600, 80);
            pair.set_margin(19, 0, 19, 0);
            pair.set_resizable(false);
            pair.set_split_ratio(50);
            body.add(&pair);
            pair
        };
        let keys = |name, usual| match crate::logic::shortcuts::current(&config.shortcuts, (name, usual)) {
            "" => String::new(),
            keys => super::keys(keys),
        };
        let open = pair();
        tile(
            &open,
            0,
            "folder-open",
            tc.accent,
            t("Open Folder"),
            &keys("File: Open Folder", "Ctrl+O"),
        );
        tile(
            &open,
            6,
            "file-code",
            tc.accent,
            t("Open Project"),
            t("Project file"),
        );
        let create = pair();
        tile(
            &create,
            1,
            "apps",
            tc.accent,
            t("New Project"),
            t("Program, app or driver"),
        );
        tile(
            &create,
            2,
            "file-plus",
            tc.accent,
            t("New File"),
            &keys("File: New File", "Ctrl+N"),
        );

        let caption = section(&body, "");
        let tools = ui::Card::new();
        tools.set_dock(ui::DOCK_TOP);
        tools.set_margin(24, 5, 24, 8);
        tools.set_padding(0, 4, 0, 4);
        tools.set_auto_size(true);
        body.add(&tools);
        let tab = Self {
            panel,
            context,
            caption,
            tools,
            recent: Default::default(),
            known: Default::default(),
            header,
            title,
            body,
            compact: core::cell::Cell::new(None),
        };
        tab.show_recent(config, None);
        tab
    }

    /// Lists the projects opened last, without the open one.
    fn show_recent(&self, config: &Config, open: Option<&str>) {
        let known = Some((config.recent_projects.clone(), open.map(Into::into)));
        if *self.known.borrow() == known {
            return;
        }
        *self.known.borrow_mut() = known;
        let mut recent = config.recent_projects.clone();
        recent.retain(|entry| {
            let own = open.is_some_and(|open| entry == open || path::parent(entry) == open && !path::is_directory(entry));
            !own && crate::logic::project::valid_entry(entry)
        });
        recent.truncate(3);
        let tc = ui::theme::colors();
        self.tools.clear();
        self.caption.set_text(if recent.is_empty() { t("Quick Access") } else { t("Recent Projects") });
        for (index, folder) in recent.iter().enumerate() {
            let item = action("folder", tc.accent, path::basename(folder), path::basename(path::parent(folder)));
            item.set_tooltip(folder);
            item.on_click_raw(activate, 10 + index as u64);
            self.tools.add(&item);
        }
        let clone = action("download", tc.accent, t("Clone Repository..."), "Git");
        clone.on_click_raw(activate, 8);
        self.tools.add(&clone);
        if recent.is_empty() {
            let keys = match crate::logic::shortcuts::current(&config.shortcuts, ("View: Command Palette", "Ctrl+Shift+P")) {
                "" => String::new(),
                keys => super::keys(keys),
            };
            for (id, icon, label, key) in
                [(4, "command", t("Command Palette"), &keys[..]), (7, "adjustments", t("Toolchains"), "")]
            {
                let item = action(icon, tc.accent, label, key);
                item.on_click_raw(activate, id);
                self.tools.add(&item);
            }
        } else {
            let item = action("history", tc.accent, t("Open Recent"), "");
            item.on_click_raw(activate, 3);
            self.tools.add(&item);
        }
        *self.recent.borrow_mut() = recent;
    }

    pub fn fit(&self, height: u32) {
        let compact = height < 512;
        let scroll = height < 452;
        if self.compact.replace(Some((compact, scroll))) == Some((compact, scroll)) {
            return;
        }
        self.header.set_size(640, if compact { 82 } else { 94 });
        self.title
            .set_margin(0, if compact { 12 } else { 17 }, 0, 1);
        self.title.set_font_size(if compact { 23 } else { 26 });
        self.body.set_margin(0, 0, if scroll { 16 } else { 0 }, 0);
    }

    pub fn set_workspace(&self, folder: Option<&str>, detail: Option<&str>) {
        self.show_recent(&crate::app().config, folder);
        self.title
            .set_text(folder.map(path::basename).unwrap_or("anyOS Studio"));
        let text = detail.unwrap_or_else(|| {
            if folder.is_some() {
                t("Choose a file in the sidebar.")
            } else {
                t("Open a folder or start a new project.")
            }
        });
        self.context.set_text(text);
        self.context.set_tooltip(text);
    }

    pub fn show(&self) {
        self.panel.set_visible(true);
    }
    pub fn hide(&self) {
        self.panel.set_visible(false);
    }
}

extern "C" fn activate(_: u32, _: u32, id: u64) {
    match id {
        0 => commands::open_folder(),
        1 => commands::show_new_project_dialog(),
        2 => commands::new_text_file(),
        3 => commands::show_recent_projects(),
        4 => crate::app().command_palette.show_commands(),
        6 => commands::open_manifest(),
        7 => super::settings_dialog::show_toolchains(),
        8 => super::clone_dialog::show(),
        10..=12 => {
            // Opening it changes the list.
            let chosen = crate::app().welcome.recent.borrow().get((id - 10) as usize).cloned();
            if let Some(path) = chosen {
                commands::open_workspace(&path, true);
            }
        }
        _ => {}
    }
}
