//! What a person sees before the first machine exists.
use crate::{app, look::*};
use anyos_std::i18n::t;
use libanyui_client::{self as ui, form, theme::colors, Widget};

pub struct Welcome {
    pub root: ui::View,
    body: ui::View,
    pub start: ui::Button,
    notice: ui::StatusIndicator,
}

const WIDTH: u32 = 520;
const HEIGHT: u32 = 404;

const POINTS: [(&str, &str, &str); 3] = [
    (
        "device-desktop",
        "Another system in a window",
        "Use Linux or Windows next to your anyOS programs.",
    ),
    (
        "shield",
        "Separated from your computer",
        "A machine only sees its own disk. Your files stay yours.",
    ),
    (
        "download",
        "Everything in one place",
        "AVM can load the installation file from the manufacturer.",
    ),
];

impl Welcome {
    pub fn new(parent: &ui::Container) -> Self {
        let tc = colors();
        let root = page(parent);
        let body = ui::View::new();
        attach(&root, &body, 0, 0, WIDTH, HEIGHT);
        let title = label(&body, 0, 0, WIDTH, t("Virtual machines"), 24, tc.text);
        title.set_text_align(ui::TEXT_ALIGN_CENTER);
        let note = label(
            &body,
            0,
            40,
            WIDTH,
            t("A virtual machine is a computer inside your computer."),
            14,
            tc.text_secondary,
        );
        note.set_text_align(ui::TEXT_ALIGN_CENTER);
        for (i, (icon, title, text)) in POINTS.iter().enumerate() {
            let y = 100 + 68 * i as i32;
            let view = ui::ImageView::new(28, 28);
            attach(&body, &view, 44, y + 4, 28, 28);
            symbol(view, icon, tc.accent, 28);
            label(&body, 92, y, WIDTH - 92, t(title), 14, tc.text);
            label(&body, 92, y + 21, WIDTH - 92, t(text), 13, tc.text_secondary);
        }
        let start = ui::Button::new(t("New machine…"));
        attach(&body, &start, (WIDTH as i32 - 200) / 2, 324, 200, 34);
        form::primary(&start);
        start.on_click(|_| app().new_machine());
        let notice = ui::StatusIndicator::new("");
        attach(&body, &notice, 44, 374, WIDTH - 44, 22);
        notice.set_text_color(tc.text);
        Self {
            root,
            body,
            start,
            notice,
        }
    }

    pub fn center(&self, (w, h): (u32, u32)) {
        let at = |room: u32, size: u32| (room.saturating_sub(size) / 2) as i32;
        self.body.set_position(at(w, WIDTH), at(h, HEIGHT));
    }

    pub fn update(&self, usable: bool, problem: Option<&str>) {
        self.start.set_enabled(usable);
        self.notice.set_visible(problem.is_some());
        if let Some(text) = problem {
            self.notice.set(ui::Mark::Warning, t(text));
        }
    }
}
