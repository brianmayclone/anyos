//! Terms of use before the first use of the Store. The page takes the place
//! of the catalog. Updates and removal of installed programs work without it.
use crate::{anyui, app, layout, ui, AppState, DISCOVER, INSTALLED, UPDATES};
use anyos_std::i18n::{either, t};
use anyui::Widget;

const MARGIN: u32 = 26;
const BUTTON: u32 = 120;

/// Stays over reloads of the catalog, so the place in the text and the tick
/// are not lost.
pub struct Page {
    view: anyui::View,
    title: anyui::Label,
    text: anyui::RichTextEditor,
    read: anyui::Checkbox,
    decline: anyui::Button,
    accept: anyui::Button,
}

impl Page {
    pub fn new(win: &anyui::Window) -> Self {
        let view = anyui::View::new();
        let title = anyui::Label::new(libstoreterms::title());
        title.set_font(1);
        view.add(&title);
        let text = libstoreterms::reader();
        view.add(&text);
        let read = anyui::Checkbox::new("");
        view.add(&read);
        let decline = anyui::Button::new(t("Decline"));
        view.add(&decline);
        let accept = anyui::Button::new(either("Accept", "Akzeptieren"));
        accept.set_enabled(false);
        view.add(&accept);
        let button = accept.id();
        read.on_checked_changed(move |event| {
            anyui::Control::from_id(button).set_enabled(event.checked);
        });
        decline.on_click(|_| crate::close());
        accept.on_click(|_| accepted());
        win.add(&view);
        // The arrow keys scroll at once, Tab leads to the tick.
        text.focus();
        Self { view, title, text, read, decline, accept }
    }

    fn place(&self, w: u32, h: u32) {
        let tc = anyui::theme::colors();
        let inner = w - 2 * MARGIN;
        let left = MARGIN as i32;
        self.view.set_position(ui::SIDE as i32, 0);
        self.view.set_size(w, h);
        self.view.set_color(tc.window_bg);
        let width = |text: &str, size| anyui::measure_text(text, 1, size).0;
        let title = libstoreterms::title();
        // A small window has room for two lines of small text.
        let size = [28, 22].into_iter().find(|size| width(title, *size) <= inner).unwrap_or(17);
        self.title.set_text(&layout::wrap(title, inner, |text| width(text, size)).join("\n"));
        self.title.set_position(left, if size == 17 { 10 } else { 14 });
        self.title.set_size(inner, 46);
        self.title.set_font_size(size.into());
        self.title.set_text_color(tc.text);
        self.text.set_position(left, 60);
        self.text.set_size(inner, h.saturating_sub(60 + 98));
        let long = t("I have read the terms of use");
        let fits = anyui::measure_text(long, 0, 14).0 + 34 <= inner;
        self.read.set_text(if fits { long } else { t("I have read them") });
        self.read.set_position(left, h as i32 - 88);
        self.read.set_size(inner, 28);
        let y = h as i32 - 48;
        let right = (w - MARGIN - BUTTON) as i32;
        self.accept.set_position(right, y);
        self.accept.set_size(BUTTON, 32);
        self.accept.set_color(tc.accent);
        self.decline.set_position(right - BUTTON as i32 - 10, y);
        self.decline.set_size(BUTTON, 32);
    }
}

fn accepted() {
    let state = app();
    if !state.agreement.as_ref().is_some_and(|page| page.read.get_state() != 0) {
        return;
    }
    if !libstoreterms::accept() {
        anyui::MessageBox::show(
            anyui::MessageBoxType::Alert,
            t("Your consent could not be saved. The Store asks again next time."),
            None,
        );
    }
    if let Some(page) = state.agreement.take() {
        page.view.remove();
    }
    state.sidebar.search.set_enabled(true);
    state.render();
}

impl AppState {
    /// Shows or hides the terms. True if they cover the catalog.
    pub(super) fn place_agreement(&self) -> bool {
        let Some(page) = &self.agreement else { return false };
        let asking = !self.search.is_empty() || !matches!(self.tab, UPDATES | INSTALLED);
        page.view.set_visible(asking);
        if asking {
            let (w, h) = self.win.get_size();
            // The line at the bottom tells about a running or finished update.
            let status = self.install.is_some() || self.outcome.is_some() || self.refresh_pid.is_some();
            let h = h.max(crate::MIN_H) - if status { 50 } else { 0 };
            page.place(w.max(crate::MIN_W) - ui::SIDE, h);
        }
        asking
    }

    /// Whether this app would be new on the computer and the terms are not
    /// accepted yet. They are shown then instead of an installation.
    pub(super) fn needs_agreement(&mut self, index: usize) -> bool {
        let pkg = &self.packages[index];
        if self.agreement.is_none() || pkg.present || pkg.managed(&self.installed).is_some() {
            return false;
        }
        self.tab = DISCOVER;
        self.filter();
        true
    }
}
