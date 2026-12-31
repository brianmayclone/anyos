//! The panel at the right of a document, with one page for each kind of selection.

use anyos_std::i18n::{t, t_items};
use libanyui_client as ui;
use ui::inspector::Inspector;
use ui::Widget;

pub fn build(parent: &ui::View) {
    let inspector = Inspector::new(parent);
    inspector.page("style", t("Format"), |page| {
        let font = page.group(t("Font"));
        font.choice(t("Font"), "Inter|EB Garamond|JetBrains Mono");
        let size = font.number(t("Size"), "pt", 100, 40000, 100);
        size.set(Some(1250));
        font.toggle(t("Bold")).set_state(1);
        font.colour(t("Color")).set_selected_color(0xFF2563EB);
        let spacing = page.group(t("Spacing"));
        spacing.wide(&ui::SegmentedControl::new(&t_items("Left|Center|Right")), 28);
        spacing.number(t("Top"), "cm", 0, 1000, 10).set(Some(25));
        // Several values are selected, so none is shown.
        spacing.number(t("Bottom"), "cm", 0, 1000, 10).set(None);
        page.folded_group(t("More")).toggle(t("Automatic"));
    });
    inspector.page("picture", t("Picture"), |page| {
        let size = page.group(t("Size"));
        size.number(t("Width"), "cm", 10, 5000, 10).set(Some(800));
        size.number(t("Height"), "cm", 10, 5000, 10).set(Some(450));
    });
    inspector.show(&["style", "picture"]);

    let document = ui::View::new();
    document.set_dock(ui::DOCK_FILL);
    parent.add(&document);
    for (at, (title, keys)) in [(t("Text"), &["style"][..]), (t("Picture"), &["style", "picture"][..])].into_iter().enumerate() {
        let choose = ui::Button::new(title);
        choose.set_position(20, 20 + at as i32 * 40);
        choose.set_size(140, 30);
        let own = inspector.clone();
        choose.on_click(move |_| own.show(keys));
        document.add(&choose);
    }
    let hide = ui::Button::new(t("Inspector"));
    hide.set_position(20, 100);
    hide.set_size(140, 30);
    hide.on_click(move |_| inspector.set_visible(!inspector.is_visible()));
    document.add(&hide);
}
