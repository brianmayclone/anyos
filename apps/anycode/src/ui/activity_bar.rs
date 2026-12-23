use alloc::string::String;

use libanyui_client as ui;
use ui::IconType;

/// VS Code-style vertical activity bar on the left edge.
/// Uses PlainButton — no border, no fill, only hover highlight.
pub struct ActivityBar {
    pub panel: ui::View,
    pub btn_files: ui::PlainButton,
    pub btn_git: ui::PlainButton,
    pub btn_search: ui::PlainButton,
    pub btn_run: ui::PlainButton,
    pub btn_outline: ui::PlainButton,
    pub btn_ai: ui::PlainButton,
    pub btn_extensions: ui::PlainButton,
    pub btn_views: ui::PlainButton,
    git_badge: ui::Badge,
    rows: [ui::View; BUTTON_COUNT],
    indicators: [ui::View; BUTTON_COUNT],
    active_index: u32,
}

const BAR_WIDTH: u32 = 52;
const BTN_SIZE: u32 = 42;
const ICON_SZ: u32 = 21;
const BUTTON_COUNT: usize = 8;

const ICON_NAMES: [&str; BUTTON_COUNT] = [
    "files",       // 0: Explorer
    "git-branch",  // 1: Source Control
    "search",      // 2: Search
    "player-play", // 3: Run & Debug
    "list-tree",   // 4: Outline
    "sparkles",    // 5: AI Assistant
    "puzzle",      // 6: Extensions
    "layout-list", // 7: Views of extensions
];

const TOOLTIP_KEYS: [&str; BUTTON_COUNT] = [
    "Explorer",
    "Source Control",
    "Search",
    "Run and Debug",
    "Outline",
    "AI Assistant",
    "Extensions",
    "Views of Extensions",
];

impl ActivityBar {
    pub fn new(_config: &crate::logic::config::Config) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_LEFT);
        panel.set_size(BAR_WIDTH, 600);
        panel.set_color(tc.sidebar_bg);

        let t = anyos_std::i18n::t;

        let top_spacer = ui::View::new();
        top_spacer.set_dock(ui::DOCK_TOP);
        top_spacer.set_size(BAR_WIDTH, 14);
        top_spacer.set_color(tc.window_bg);
        panel.add(&top_spacer);

        let mut buttons: [Option<ui::PlainButton>; BUTTON_COUNT] = Default::default();
        let mut rows: [Option<ui::View>; BUTTON_COUNT] = Default::default();
        let mut indicators: [Option<ui::View>; BUTTON_COUNT] = Default::default();

        for i in 0..BUTTON_COUNT {
            let row = ui::View::new();
            row.set_dock(ui::DOCK_TOP);
            row.set_size(BAR_WIDTH, BTN_SIZE);
            row.set_color(if i == 0 { tc.sidebar_bg } else { tc.window_bg });

            let ind = ui::View::new();
            ind.set_dock(ui::DOCK_LEFT);
            ind.set_size(2, BTN_SIZE);
            ind.set_color(if i == 0 { tc.accent } else { 0x00000000 });
            row.add(&ind);

            let btn = ui::PlainButton::new("");
            btn.set_size(BAR_WIDTH - 2, BTN_SIZE);
            btn.set_dock(ui::DOCK_FILL);
            let icon_color = if i == 0 { tc.text } else { tc.text_secondary };
            btn.set_system_icon(ICON_NAMES[i], IconType::Outline, icon_color, ICON_SZ);
            btn.set_tooltip(t(TOOLTIP_KEYS[i]));
            row.add(&btn);

            panel.add(&row);
            rows[i] = Some(row);
            buttons[i] = Some(btn);
            indicators[i] = Some(ind);
        }

        let git_badge = ui::Badge::new("");
        git_badge.set_size(18, 16);
        git_badge.set_position(30, 4);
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
            btn_files: buttons[0].take().unwrap(),
            btn_git: buttons[1].take().unwrap(),
            btn_search: buttons[2].take().unwrap(),
            btn_run: buttons[3].take().unwrap(),
            btn_outline: buttons[4].take().unwrap(),
            btn_ai: buttons[5].take().unwrap(),
            btn_extensions: buttons[6].take().unwrap(),
            btn_views: buttons[7].take().unwrap(),
            git_badge,
            rows: [
                rows[0].take().unwrap(),
                rows[1].take().unwrap(),
                rows[2].take().unwrap(),
                rows[3].take().unwrap(),
                rows[4].take().unwrap(),
                rows[5].take().unwrap(),
                rows[6].take().unwrap(),
                rows[7].take().unwrap(),
            ],
            indicators: [
                indicators[0].take().unwrap(),
                indicators[1].take().unwrap(),
                indicators[2].take().unwrap(),
                indicators[3].take().unwrap(),
                indicators[4].take().unwrap(),
                indicators[5].take().unwrap(),
                indicators[6].take().unwrap(),
                indicators[7].take().unwrap(),
            ],
            active_index: 0,
        }
    }

    pub fn set_active(&mut self, index: u32) {
        let previous = self.active_index as usize;
        if previous == index as usize || index as usize >= BUTTON_COUNT {
            return;
        }
        self.active_index = index;
        let tc = ui::theme::colors();
        let btns: [&ui::PlainButton; BUTTON_COUNT] = [
            &self.btn_files,
            &self.btn_git,
            &self.btn_search,
            &self.btn_run,
            &self.btn_outline,
            &self.btn_ai,
            &self.btn_extensions,
            &self.btn_views,
        ];
        for i in [previous, index as usize] {
            let active = i == index as usize;
            let color = if active { tc.text } else { tc.text_secondary };
            btns[i].set_system_icon(ICON_NAMES[i], IconType::Outline, color, ICON_SZ);
            self.indicators[i].set_color(if active { tc.accent } else { 0 });
            self.rows[i].set_color(if active { tc.sidebar_bg } else { tc.window_bg });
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
