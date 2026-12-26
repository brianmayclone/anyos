use alloc::string::String;

use libanyui_client as ui;
use ui::IconType;

/// Chooses the view beside it. The chosen one looks like a selected place in
/// the side bar of the Finder.
pub struct ActivityBar {
    pub panel: ui::View,
    pub buttons: [ui::PlainButton; BUTTON_COUNT],
    git_badge: ui::Badge,
    rows: [ui::View; BUTTON_COUNT],
    active_index: u32,
}

const BAR_WIDTH: u32 = 52;
const BTN_SIZE: u32 = 36;
const ICON_SZ: u32 = 20;
const BUTTON_COUNT: usize = 9;
/// From top to bottom.
const ORDER: [usize; BUTTON_COUNT] = [0, 1, 2, 3, 8, 4, 5, 6, 7];

const ICON_NAMES: [&str; BUTTON_COUNT] = [
    "folder",      // 0: Explorer
    "git-branch",  // 1: Source Control
    "search",      // 2: Search
    "player-play", // 3: Run & Debug
    "list-tree",   // 4: Outline
    "sparkles",    // 5: AI Assistant
    "puzzle",      // 6: Extensions
    "layout-list", // 7: Views of extensions
    "flask",       // 8: Tests
];

const TOOLTIP_KEYS: [&str; BUTTON_COUNT] = [
    "Explorer",
    "Source Control",
    "Search",
    "Run and Debug",
    "Document Outline",
    "AI Assistant",
    "Extensions",
    "Views of Extensions",
    "Tests",
];

impl ActivityBar {
    pub fn new(_config: &crate::logic::config::Config) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_LEFT);
        panel.set_size(BAR_WIDTH, 600);
        panel.set_color(tc.window_bg);

        let t = anyos_std::i18n::t;

        let top_spacer = ui::View::new();
        top_spacer.set_dock(ui::DOCK_TOP);
        top_spacer.set_size(BAR_WIDTH, 8);
        top_spacer.set_color(tc.window_bg);
        panel.add(&top_spacer);

        let mut buttons: [Option<ui::PlainButton>; BUTTON_COUNT] = Default::default();
        let mut rows: [Option<ui::View>; BUTTON_COUNT] = Default::default();

        for i in ORDER {
            let row = ui::View::new();
            row.set_dock(ui::DOCK_TOP);
            row.set_size(BAR_WIDTH - 14, BTN_SIZE);
            row.set_margin(7, 2, 7, 2);
            row.set_style(ui::STYLE_RADIUS, 8);
            row.set_color(if i == 0 { tc.control_bg } else { 0 });

            let btn = ui::PlainButton::new("");
            btn.set_size(BAR_WIDTH - 14, BTN_SIZE);
            btn.set_dock(ui::DOCK_FILL);
            let icon_color = if i == 0 { tc.accent } else { tc.text };
            btn.set_system_icon(ICON_NAMES[i], IconType::Outline, icon_color, ICON_SZ);
            btn.set_tooltip(t(TOOLTIP_KEYS[i]));
            row.add(&btn);

            panel.add(&row);
            rows[i] = Some(row);
            buttons[i] = Some(btn);
        }

        let git_badge = ui::Badge::new("");
        git_badge.set_size(18, 16);
        git_badge.set_position(20, 0);
        git_badge.set_color(tc.badge_red);
        git_badge.set_text_color(0xFFFFFFFF);
        git_badge.set_font_size(10);
        git_badge.set_visible(false);
        if let Some(ref row) = rows[1] {
            row.add(&git_badge);
        }

        if let Some(ref row) = rows[7] {
            row.set_visible(false);
        }

        Self {
            panel,
            buttons: buttons.map(Option::unwrap),
            git_badge,
            rows: rows.map(Option::unwrap),
            active_index: 0,
        }
    }

    pub fn set_active(&mut self, index: u32) {
        let previous = self.active_index as usize;
        if previous == index as usize {
            return;
        }
        self.active_index = index;
        let tc = ui::theme::colors();
        // Some views have no button.
        for i in [previous, index as usize].into_iter().filter(|i| *i < BUTTON_COUNT) {
            let active = i == index as usize;
            let color = if active { tc.accent } else { tc.text };
            self.buttons[i].set_system_icon(ICON_NAMES[i], IconType::Outline, color, ICON_SZ);
            self.rows[i].set_color(if active { tc.control_bg } else { 0 });
        }
    }

    /// Only shown while an extension has a view.
    pub fn offer_views(&self, any: bool) {
        self.rows[7].set_visible(any);
    }

    pub fn shows_outline(&self) -> bool {
        self.active_index == 4
    }

    pub fn set_git_change_count(&self, count: usize) {
        if count == 0 {
            self.git_badge.set_visible(false);
            self.git_badge.set_text("");
            return;
        }
        let text = if count > 99 {
            String::from("99+")
        } else {
            alloc::format!("{}", count)
        };
        self.git_badge.set_size(if count > 9 { 24 } else { 18 }, 16);
        self.git_badge.set_text(&text);
        self.git_badge.set_visible(true);
    }
}
