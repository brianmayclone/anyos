use anyos_std::i18n::t;
use libanyui_client as ui;

/// Show the installed development tools beside the start page. Tool
/// discovery no longer holds the application behind a timed splash.
pub fn build() -> ui::ScrollView {
    let tc = ui::theme::colors();
    let list = ui::ScrollView::new();
    list.set_dock(ui::DOCK_FILL);
    list.set_color(tc.sidebar_bg);
    let body = ui::View::new();
    body.set_dock(ui::DOCK_TOP);
    body.set_color(tc.sidebar_bg);
    body.set_auto_size(true);
    body.set_margin(0, 0, 14, 0);
    list.add(&body);
    let tools = crate::logic::build::check_prerequisites();
    let setup = ui::View::new();
    setup.set_dock(ui::DOCK_TOP);
    setup.set_size(240, 42);
    setup.set_margin(8, 6, 8, 0);
    if let Some(icon) = ui::Icon::system("adjustments", ui::IconType::Outline, tc.accent, 18) {
        let mark = icon.into_image_view(18, 18);
        mark.set_dock(ui::DOCK_RIGHT);
        mark.set_margin(0, 12, 8, 12);
        setup.add(&mark);
    }
    let caption = ui::Label::new(t("Toolchains"));
    caption.set_font_size(15);
    caption.set_font(1);
    caption.set_dock(ui::DOCK_FILL);
    caption.set_margin(8, 10, 0, 0);
    caption.set_text_color(tc.text);
    setup.add(&caption);
    setup.set_tooltip(t("Configure toolchains"));
    setup.on_click_raw(show_settings, 0);
    setup.on_mouse_enter(|id| ui::Control::from_id(id).set_color(ui::theme::colors().control_bg));
    setup.on_mouse_leave(|id| ui::Control::from_id(id).set_color(0));
    body.add(&setup);
    let line = ui::Divider::new();
    line.set_dock(ui::DOCK_TOP);
    line.set_size(200, 1);
    line.set_margin(16, 0, 16, 0);
    body.add(&line);
    for available in [true, false] {
        if !tools.iter().any(|tool| tool.available == available) {
            continue;
        }
        let header = ui::Label::new(if available {
            t("Installed")
        } else {
            t("Not installed")
        });
        header.set_dock(ui::DOCK_TOP);
        header.set_size(200, 24);
        header.set_margin(16, 14, 6, 6);
        header.set_font_size(12);
        header.set_text_color(tc.text_secondary);
        body.add(&header);
        for tool in tools.iter().filter(|tool| tool.available == available) {
            let row = ui::View::new();
            row.set_dock(ui::DOCK_TOP);
            row.set_size(240, 29);
            row.set_tooltip(tool.description);
            body.add(&row);
            let (glyph, color) = if available {
                ("circle-check", tc.success)
            } else if ["crust", "ccargo", "anyrc"].contains(&tool.name) {
                ("alert-circle", tc.warning)
            } else {
                ("circle-dashed", tc.text_secondary)
            };
            if let Some(icon) = ui::Icon::system(glyph, ui::IconType::Outline, color, 16) {
                let mark = icon.into_image_view(16, 16);
                mark.set_dock(ui::DOCK_LEFT);
                mark.set_margin(16, 6, 9, 7);
                row.add(&mark);
            }
            let label = ui::Label::new(tool.name);
            label.set_dock(ui::DOCK_FILL);
            label.set_margin(0, 4, 10, 5);
            label.set_font_size(13);
            label.set_text_color(if available {
                tc.text
            } else {
                tc.text_secondary
            });
            row.add(&label);
        }
    }
    list
}

extern "C" fn show_settings(_: u32, _: u32, _: u64) {
    super::settings_dialog::show_toolchains();
}
