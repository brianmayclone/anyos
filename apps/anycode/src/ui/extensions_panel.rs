//! Finds, installs and removes extensions.
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use core::cell::Cell;
use libanyui_client as ui;
use ui::Widget;

use super::notice::{fitted, wrap};
use crate::logic::extensions::{self, Entry};
use crate::logic::workloads;

const CARD: u32 = 86;
/// Room for the picture on the left and the scrollbar on the right.
const LEFT: i32 = 56;
const RIGHT: i32 = 14;

struct Card {
    id: String,
    installed: bool,
    state: ui::Label,
    button: ui::Button,
    ring: ui::Spinner,
    more: ui::PlainButton,
}

pub struct ExtensionsPanel {
    pub panel: ui::View,
    header: ui::View,
    search: ui::SearchField,
    btn_file: ui::PlainButton,
    btn_settings: ui::PlainButton,
    btn_theme: ui::PlainButton,
    trust: ui::View,
    trust_text: ui::Label,
    btn_trust: ui::Button,
    list: ui::ScrollView,
    cards: Vec<Card>,
    width: Cell<u32>,
    /// Decoded pictures by file, None for those that cannot be shown.
    pictures: BTreeMap<String, Option<ui::Icon>>,
}

impl ExtensionsPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.sidebar_bg);

        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(200, 40);
        header.set_color(tc.sidebar_bg);
        panel.add(&header);
        let tool = |icon: &str, tip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(28, 28);
            button.set_margin(0, 6, 4, 6);
            button.set_system_icon(icon, ui::IconType::Outline, tc.text, 17);
            button.set_tooltip(tip);
            header.add(&button);
            button
        };
        let btn_settings = tool("settings", t("Extension Settings"));
        let btn_theme = tool("palette", t("Colour Theme"));
        let btn_file = tool("file-import", t("Install from File..."));
        let title = super::title(t("Extensions"));
        title.set_dock(ui::DOCK_FILL);
        header.add(&title);

        let search = ui::SearchField::new();
        search.set_dock(ui::DOCK_TOP);
        search.set_size(200, 30);
        search.set_margin(10, 2, 10, 6);
        search.set_placeholder(t("Search extensions..."));
        panel.add(&search);

        let trust = ui::View::new();
        trust.set_dock(ui::DOCK_TOP);
        trust.set_size(200, 40);
        trust.set_color(tc.sidebar_bg);
        trust.set_visible(false);
        panel.add(&trust);
        let btn_trust = ui::Button::new(t("Trust"));
        btn_trust.set_dock(ui::DOCK_RIGHT);
        btn_trust.set_size(84, 26);
        btn_trust.set_margin(4, 6, 10, 8);
        btn_trust.set_font_size(12);
        btn_trust.set_color(tc.accent);
        btn_trust.set_tooltip(t("Some extensions run programs of the project. They start when you trust it."));
        trust.add(&btn_trust);
        let trust_text = ui::Label::new("");
        trust_text.set_position(12, 12);
        trust_text.set_size(100, 18);
        trust_text.set_font_size(12);
        trust_text.set_text_color(tc.text_secondary);
        trust.add(&trust_text);

        let list = ui::ScrollView::new();
        list.set_dock(ui::DOCK_FILL);
        list.set_color(tc.sidebar_bg);
        panel.add(&list);

        Self {
            panel,
            header,
            search,
            btn_file,
            btn_settings,
            btn_theme,
            trust,
            trust_text,
            btn_trust,
            list,
            cards: Vec::new(),
            width: Cell::new(0),
            pictures: BTreeMap::new(),
        }
    }

    pub fn wire(&self) {
        self.search.on_text_changed(|e| {
            let mut buf = [0u8; 256];
            let n = ui::Control::from_id(e.id).get_text(&mut buf) as usize;
            extensions::typed(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""));
        });
        self.btn_file.on_click(|_| extensions::install_file());
        self.btn_theme.on_click(|_| extensions::choose_theme());
        self.btn_settings.on_click(|_| super::extension_settings::show(""));
        self.btn_trust.on_click(|_| extensions::trust());
    }

    pub fn search(&self, words: &str) {
        self.search.set_text(words);
        extensions::typed(words);
    }

    /// Texts are cut to the width of the view.
    pub fn fit(&mut self) {
        if self.panel.get_size().0 != self.width.get() {
            self.update();
        }
    }

    /// Shows the lists again.
    pub fn update(&mut self) {
        let width = self.panel.get_size().0;
        self.width.set(width);
        // Not laid out before it is shown for the first time.
        let width = if width == 0 { 248 } else { width };
        let scroll = self.list.scroll_offsets();
        self.list.clear();
        self.cards.clear();
        let ready = extensions::available();
        self.search.set_visible(ready);
        self.btn_file.set_visible(ready);
        self.btn_settings.set_visible(ready);
        self.btn_theme.set_visible(ready);
        self.header.set_visible(true);
        if ready {
            self.fill(width);
        } else {
            self.offer(width);
        }
        self.list.set_scroll_offsets(scroll.0, scroll.1);
        self.refresh();
    }

    /// The environment is missing. One button leads to its installation.
    fn offer(&self, width: u32) {
        let tc = ui::theme::colors();
        let middle = |w: u32| (width.saturating_sub(w) / 2) as i32;
        if let Some(icon) = ui::Icon::system("puzzle", ui::IconType::Outline, tc.accent, 40) {
            let image = icon.into_image_view(40, 40);
            image.set_position(middle(40), 36);
            self.list.add(&image);
        }
        let mut y = 92;
        let mut line = |text: &str, size: u16, color: u32| {
            let w = ui::measure_text(text, 0, size).0;
            let label = ui::Label::new(text);
            label.set_position(middle(w), y);
            label.set_size(w + 4, 20);
            label.set_font_size(size as u32);
            label.set_text_color(color);
            self.list.add(&label);
            y += 20;
        };
        line(t("Add what you need"), 15, tc.text);
        let text = t("Extensions bring languages, formatters and checks. They run in the Linux environment.");
        for part in wrap(text, width.saturating_sub(32), 12, 6) {
            line(&part, 12, tc.text_secondary);
        }
        let button = ui::Button::new(t("Set Up..."));
        button.set_size(120, 32);
        button.set_position(middle(120), y + 14);
        button.set_color(tc.accent);
        button.on_click(|_| super::workloads_dialog::offer(workloads::EXTENSIONS));
        self.list.add(&button);
    }

    fn fill(&mut self, width: u32) {
        let state = &crate::app().extensions;
        if !state.note.is_empty() {
            let mark = ui::Mark::Warning;
            let lines = wrap(&state.note, width.saturating_sub(32 + mark.width(12)), 12, 4);
            self.text(&lines, ui::theme::colors().text, mark);
        }
        let words = state.query.as_str();
        if words.is_empty() && !state.installed.is_empty() {
            self.section(&tf("Installed ({})", &[&state.installed.len()]));
            for entry in &state.installed {
                self.card(entry, true, width);
            }
        }
        let known = |e: &Entry| state.installed.iter().any(|i| i.id.eq_ignore_ascii_case(&e.id));
        let found: Vec<&Entry> = state.found.iter().filter(|e| !words.is_empty() || !known(e)).collect();
        if !found.is_empty() {
            self.section(t(if words.is_empty() { "Popular" } else { "Results" }));
        } else if !words.is_empty() && !extensions::searching() {
            self.text(&[String::from(t("Nothing found"))], ui::theme::colors().text_secondary, ui::Mark::None);
        }
        for entry in found {
            self.card(entry, known(entry), width);
        }
    }

    /// The mark stands before the first line, the others start below its text.
    fn text(&self, lines: &[String], color: u32, mark: ui::Mark) {
        let area = ui::View::new();
        area.set_dock(ui::DOCK_TOP);
        area.set_size(200, lines.len() as u32 * 18 + 16);
        area.set_color(ui::theme::colors().sidebar_bg);
        for (i, line) in lines.iter().enumerate() {
            let label = ui::Label::new(line);
            let indent = if i == 0 { 0 } else { mark.width(12) };
            label.set_position(12 + indent as i32, 8 + i as i32 * 18);
            label.set_size(self.width.get().max(248) - 20 - indent, 18);
            if i == 0 {
                label.set_mark(mark);
            }
            label.set_font_size(12);
            label.set_text_color(color);
            area.add(&label);
        }
        self.list.add(&area);
    }

    fn section(&self, title: &str) {
        let label = ui::Label::new(title);
        label.set_dock(ui::DOCK_TOP);
        label.set_size(200, 18);
        label.set_margin(12, 8, 0, 2);
        label.set_font_size(12);
        label.set_text_color(ui::theme::colors().text_secondary);
        self.list.add(&label);
    }

    fn card(&mut self, entry: &Entry, installed: bool, width: u32) {
        let tc = ui::theme::colors();
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(width, CARD);
        row.set_color(tc.sidebar_bg);
        let picture = (!entry.icon.is_empty())
            .then(|| self.pictures.entry(entry.icon.clone()).or_insert_with(|| picture(&entry.icon)))
            .and_then(|p| p.as_ref());
        let plain = || ui::Icon::system("puzzle", ui::IconType::Outline, tc.text_secondary, 32);
        let image = ui::ImageView::new(32, 32);
        match picture {
            Some(icon) => icon.apply_to(&image),
            None => {
                if let Some(icon) = plain() {
                    icon.apply_to(&image);
                }
            }
        }
        image.set_position(12, 12);
        row.add(&image);
        let room = (width as i32 - LEFT - RIGHT).max(40) as u32;
        let line = |text: &str, y: i32, size: u16, room: u32, color: u32| {
            let label = ui::Label::new(&fitted(text, room, size));
            label.set_position(LEFT, y);
            label.set_size(room, 18);
            label.set_font_size(size as u32);
            label.set_text_color(color);
            label.set_tooltip(text);
            row.add(&label);
            label
        };
        line(&entry.title, 8, 13, room, tc.text);
        line(&entry.about, 28, 12, room, tc.text_secondary);
        let below = match installed {
            true => entry.version.clone(),
            false => readable(entry.downloads),
        };
        let state = line(&below, 55, 11, room.saturating_sub(120), tc.text_secondary);
        if !installed {
            state.set_tooltip(&tf("Downloads: {}", &[&entry.downloads]));
        }

        let button = ui::Button::new("");
        button.set_size(80, 24);
        button.set_position(width as i32 - RIGHT - 80, 51);
        button.set_font_size(12);
        row.add(&button);
        let ring = ui::Spinner::new();
        ring.set_size(22, 22);
        ring.set_position(width as i32 - RIGHT - 22, 52);
        ring.set_spinner_color(tc.accent);
        ring.set_visible(false);
        row.add(&ring);
        let more = ui::PlainButton::new("");
        more.set_size(26, 24);
        more.set_position(width as i32 - RIGHT - 80 - 30, 51);
        more.set_system_icon("world", ui::IconType::Outline, tc.text_secondary, 15);
        more.set_tooltip(t("Show in the catalogue"));
        row.add(&more);
        let id = entry.id.clone();
        more.on_click(move |_| extensions::open_catalog_page(&id));
        let (id, title) = (entry.id.clone(), entry.title.clone());
        let publisher = entry.publisher.clone();
        button.on_click(move |_| {
            let id = id.clone();
            if installed {
                super::confirm_dialog::show(
                    t("Remove Extension"),
                    &fitted(&tf("Remove {}?", &[&title]), 388, 17),
                    t("Its settings are kept."),
                    t("Remove"),
                    move || extensions::remove(&id),
                );
            } else {
                let title = fitted(&tf("Install {}?", &[&title]), 388, 17);
                extensions::ask(&title, &publisher, move || extensions::install(&id));
            }
        });
        self.list.add(&row);
        self.cards.push(Card { id: entry.id.clone(), installed, state, button, ring, more });
    }

    /// Only what changes while something is installed.
    pub fn refresh(&self) {
        let tc = ui::theme::colors();
        for card in &self.cards {
            let progress = extensions::progress(&card.id);
            card.button.set_visible(progress.is_none());
            card.more.set_visible(progress.is_none());
            card.ring.set_visible(progress.is_some());
            card.state.set_visible(true);
            card.button.set_color(if card.installed { tc.control_bg } else { tc.accent });
            card.button.set_text(t(if card.installed { "Remove" } else { "Install" }));
            if let Some(percent) = progress {
                card.ring.set_progress(percent);
                card.ring.set_tooltip(&match percent {
                    Some(percent) => format!("{percent} %"),
                    None => String::from(t("Waiting...")),
                });
            }
        }
        let trust = extensions::wants_trust();
        self.trust.set_visible(trust);
        if trust {
            let room = self.width.get().saturating_sub(12 + 104);
            self.trust_text.set_text(&fitted(t("Trust this project?"), room, 12));
        }
    }
}

fn picture(file: &str) -> Option<ui::Icon> {
    let data = anyos_std::fs::read_to_vec(file).ok()?;
    ui::Icon::from_bytes(&data)?.scaled(32)
}

/// Downloads for people: 774 K, 1.2 M.
fn readable(count: u64) -> String {
    match count {
        0..=999 => format!("{count}"),
        1000..=999_999 => format!("{} K", count / 1000),
        _ => format!("{}.{} M", count / 1_000_000, count / 100_000 % 10),
    }
}
