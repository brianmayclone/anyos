//! demo_anyui — Showcase of all anyui components.
//!
//! Demonstrates ScrollView, Expander, StackPanel, ContextMenu, Tooltips,
//! and every control type in an organized, scrollable layout.

#![no_std]
#![no_main]

use anyos_std::i18n;
use libanyui_client as ui;

mod inspector;

anyos_std::entry!(main);

fn main() {
    if !ui::init() {
        anyos_std::println!("Failed to load libanyui.so");
        return;
    }
    i18n::init();

    let (_, screen_h) = ui::screen_size();
    let height = screen_h.saturating_sub(148).clamp(280, 620);
    let content_h = height - 36;
    let win = ui::Window::new(i18n::t("anyui Component Showcase"), -1, -1, 520, height);
    win.set_min_size(520, 400);

    let tabs = ui::TabBar::new(&i18n::t_items("Basics|Desktop|Advanced|DnD|Inspector"));
    tabs.set_position(0, 0);
    tabs.set_size(520, 34);
    win.add(&tabs);

    let controls_panel = ui::View::new();
    controls_panel.set_position(0, 36);
    controls_panel.set_size(520, content_h);
    win.add(&controls_panel);

    let controls_scroll = ui::ScrollView::new();
    controls_scroll.set_position(0, 0);
    controls_scroll.set_size(520, content_h);
    controls_scroll.set_dock(ui::DOCK_FILL);
    controls_panel.add(&controls_scroll);

    let controls_content = ui::StackPanel::vertical();
    controls_content.set_position(0, 0);
    controls_content.set_size(500, 1220);
    controls_content.set_padding(20, 10, 20, 20);
    controls_scroll.add(&controls_content);

    let desktop_panel = ui::View::new();
    desktop_panel.set_position(0, 36);
    desktop_panel.set_size(520, content_h);
    win.add(&desktop_panel);

    let desktop_scroll = ui::ScrollView::new();
    desktop_scroll.set_position(0, 0);
    desktop_scroll.set_size(520, content_h);
    desktop_scroll.set_dock(ui::DOCK_FILL);
    desktop_panel.add(&desktop_scroll);

    let desktop_content = ui::StackPanel::vertical();
    desktop_content.set_position(0, 0);
    desktop_content.set_size(500, 1100);
    desktop_content.set_padding(20, 10, 20, 20);
    desktop_scroll.add(&desktop_content);

    let misc_panel = ui::View::new();
    misc_panel.set_position(0, 36);
    misc_panel.set_size(520, content_h);
    win.add(&misc_panel);

    let misc_scroll = ui::ScrollView::new();
    misc_scroll.set_position(0, 0);
    misc_scroll.set_size(520, content_h);
    misc_scroll.set_dock(ui::DOCK_FILL);
    misc_panel.add(&misc_scroll);

    let misc_content = ui::StackPanel::vertical();
    misc_content.set_position(0, 0);
    misc_content.set_size(500, 520);
    misc_content.set_padding(20, 10, 20, 20);
    misc_scroll.add(&misc_content);

    // ── DnD tab — drag & drop showcase ────────────────────────────────
    let dnd_panel = ui::View::new();
    dnd_panel.set_position(0, 36);
    dnd_panel.set_size(520, content_h);
    win.add(&dnd_panel);

    let dnd_scroll = ui::ScrollView::new();
    dnd_scroll.set_position(0, 0);
    dnd_scroll.set_size(520, content_h);
    dnd_scroll.set_dock(ui::DOCK_FILL);
    dnd_panel.add(&dnd_scroll);

    let dnd_content = ui::StackPanel::vertical();
    dnd_content.set_position(0, 0);
    dnd_content.set_size(500, 1300);
    dnd_content.set_padding(20, 10, 20, 20);
    dnd_scroll.add(&dnd_content);

    build_dnd_tab(&dnd_content);

    let inspector_panel = ui::View::new();
    inspector_panel.set_position(0, 36);
    inspector_panel.set_size(520, content_h);
    win.add(&inspector_panel);
    inspector::build(&inspector_panel);

    tabs.connect_panels(&[&controls_panel, &desktop_panel, &misc_panel, &dnd_panel, &inspector_panel]);

    // ════════════════════════════════════════════════════════════════
    //  Header
    // ════════════════════════════════════════════════════════════════

    let title = ui::Label::new(i18n::t("Controls"));
    title.set_font_size(21);
    title.set_size(460, 32);
    title.set_margin(0, 0, 0, 2);
    controls_content.add(&title);

    let subtitle = ui::Label::new(i18n::t(
        "Desktop controls, layouts and data views in one place",
    ));
    subtitle.set_font_size(12);
    subtitle.set_size(460, 20);
    subtitle.set_margin(0, 0, 0, 12);
    controls_content.add(&subtitle);

    let div = ui::Divider::new();
    div.set_size(460, 1);
    div.set_margin(0, 0, 0, 8);
    controls_content.add(&div);

    // ════════════════════════════════════════════════════════════════
    //  Section 1: Buttons & Actions
    // ════════════════════════════════════════════════════════════════

    let exp_buttons = ui::Expander::new(i18n::t("Buttons & Actions"));
    exp_buttons.set_size(460, 82); // 32 header + 50 content
    exp_buttons.set_margin(0, 0, 0, 8);
    controls_content.add(&exp_buttons);

    // Horizontal row of button-like controls
    let row_btns = ui::FlowPanel::new();
    row_btns.set_position(0, 0);
    row_btns.set_size(460, 40);
    row_btns.set_padding(10, 9, 10, 9);
    exp_buttons.add(&row_btns);

    let btn = ui::Button::new(i18n::t("Primary"));
    btn.set_size(100, 32);
    btn.set_margin(0, 0, 6, 0);
    btn.set_color(ui::theme::colors().accent);
    btn.set_tooltip(i18n::t("Show MessageBox"));
    btn.on_click(|_e| {
        ui::MessageBox::show(ui::MessageBoxType::Info, i18n::t("Button clicked!"), None);
    });
    row_btns.add(&btn);

    let icon_btn = ui::IconButton::new("*");
    icon_btn.set_size(32, 32);
    icon_btn.set_margin(0, 0, 6, 0);
    icon_btn.on_click(|_e| {
        ui::MessageBox::show(ui::MessageBoxType::Warning, i18n::t("Starred!"), Some(i18n::t("Cool")));
    });
    row_btns.add(&icon_btn);

    let tag1 = ui::Tag::new("Rust");
    tag1.set_color(ui::theme::colors().accent);
    tag1.set_margin(0, 4, 4, 0);
    row_btns.add(&tag1);

    let tag2 = ui::Tag::new("anyOS");
    tag2.set_color(ui::theme::colors().accent);
    tag2.set_margin(0, 4, 4, 0);
    row_btns.add(&tag2);

    let badge = ui::Badge::new("3");
    badge.set_size(22, 22);
    badge.set_font_size(12);
    badge.set_color(ui::theme::colors().destructive);
    badge.set_margin(0, 4, 8, 0);
    row_btns.add(&badge);

    let status = ui::StatusIndicator::new(i18n::t("Online"));
    status.set_state(1);
    status.set_margin(0, 6, 0, 0);
    row_btns.add(&status);

    // ════════════════════════════════════════════════════════════════
    //  Section 2: Input Controls
    // ════════════════════════════════════════════════════════════════

    let exp_inputs = ui::Expander::new(i18n::t("Input Controls"));
    exp_inputs.set_size(460, 420);
    exp_inputs.set_margin(0, 0, 0, 8);
    controls_content.add(&exp_inputs);

    let inp_stack = ui::StackPanel::vertical();
    inp_stack.set_position(0, 0);
    inp_stack.set_size(460, 388);
    inp_stack.set_padding(10, 10, 10, 10);
    exp_inputs.add(&inp_stack);

    // Toggle row
    let toggle_row = ui::View::new();
    toggle_row.set_size(440, 28);
    toggle_row.set_margin(0, 0, 0, 6);
    inp_stack.add(&toggle_row);

    let toggle_lbl = ui::Label::new(i18n::t("Dark Mode"));
    toggle_lbl.set_position(0, 4);
    toggle_row.add(&toggle_lbl);

    let toggle = ui::Toggle::new(!ui::theme::is_light());
    toggle.set_position(100, 0);
    toggle_row.add(&toggle);
    toggle.on_checked_changed(|event| ui::set_theme(!event.checked));

    // Checkbox
    let cb = ui::Checkbox::new(i18n::t("Enable notifications"));
    cb.set_size(440, 20);
    cb.set_margin(0, 0, 0, 6);
    cb.set_state(0);
    inp_stack.add(&cb);

    // Radio buttons row
    let radio_row = ui::RadioGroup::horizontal();
    radio_row.set_size(440, 20);
    radio_row.set_margin(0, 0, 0, 6);
    inp_stack.add(&radio_row);

    let rb1 = ui::RadioButton::new(i18n::t("Option A"));
    rb1.set_size(120, 20);
    rb1.set_state(1);
    radio_row.add(&rb1);

    let rb2 = ui::RadioButton::new(i18n::t("Option B"));
    rb2.set_size(120, 20);
    radio_row.add(&rb2);

    // Text inputs row
    let text_row = ui::View::new();
    text_row.set_size(440, 28);
    text_row.set_margin(0, 0, 0, 6);
    inp_stack.add(&text_row);

    let tf = ui::TextField::new();
    tf.set_position(0, 0);
    tf.set_size(216, 28);
    tf.set_text("Hello World");
    tf.set_placeholder(i18n::t("Regular text field"));
    tf.set_tooltip(i18n::t("Type your name here"));
    text_row.add(&tf);

    let search = ui::SearchField::new();
    search.set_position(224, 0);
    search.set_size(216, 28);
    search.set_placeholder(i18n::t("Search"));
    text_row.add(&search);

    let field_row = ui::View::new();
    field_row.set_size(440, 28);
    field_row.set_margin(0, 0, 0, 6);
    inp_stack.add(&field_row);

    let pwd = ui::TextField::new();
    pwd.set_position(0, 0);
    pwd.set_size(216, 28);
    pwd.set_placeholder(i18n::t("Password field"));
    pwd.set_password_mode(true);
    pwd.set_text("secret42");
    field_row.add(&pwd);

    let readonly = ui::TextField::new();
    readonly.set_position(224, 0);
    readonly.set_size(216, 28);
    readonly.set_text("/Users/demo/Documents");
    readonly.set_read_only(true);
    readonly.set_tooltip(i18n::t(
        "Read-only text fields still support selection and copy",
    ));
    field_row.add(&readonly);

    let select_row = ui::View::new();
    select_row.set_size(440, 28);
    select_row.set_margin(0, 0, 0, 6);
    inp_stack.add(&select_row);

    let dd = ui::DropDown::new(&i18n::t_items("System|Dark|Light"));
    dd.set_position(0, 0);
    dd.set_size(150, 28);
    dd.set_selected_index(0);
    select_row.add(&dd);

    let combo = ui::ComboBox::new();
    combo.set_position(160, 0);
    combo.set_size(140, 28);
    combo.set_items(&i18n::t_items("Stable|Beta|Nightly"));
    combo.set_selected_index(Some(1));
    select_row.add(&combo);

    let combo_edit = ui::ComboBox::new();
    combo_edit.set_position(310, 0);
    combo_edit.set_size(130, 28);
    combo_edit.set_editable(true);
    combo_edit.set_placeholder(i18n::t("Tag or branch"));
    combo_edit.set_items("main|release|feature/ui-refresh|fix/dnd");
    select_row.add(&combo_edit);

    let auto = ui::AutoCompleteTextField::new();
    auto.set_size(440, 28);
    auto.set_margin(0, 0, 0, 6);
    auto.set_placeholder(i18n::t("Autocomplete: type 'mi', 'an' or 'de'"));
    auto.set_suggestions("Mike Strathmann|Anna Becker|Dennis Schulz|Mila Winter|Anya Dev");
    inp_stack.add(&auto);

    let ta = ui::TextArea::new();
    ta.set_size(440, 72);
    ta.set_margin(0, 0, 0, 6);
    ta.set_text(i18n::t("Editable text area with selection, drag selection and keyboard navigation.\nTry Ctrl+A, Shift+Arrow or copy/paste here."));
    inp_stack.add(&ta);

    let ta_readonly = ui::TextArea::new();
    ta_readonly.set_size(440, 56);
    ta_readonly.set_read_only(true);
    ta_readonly.set_text(
        i18n::t("Read-only text area.\nUseful for logs, paths, generated commands and diagnostics."),
    );
    inp_stack.add(&ta_readonly);

    // ════════════════════════════════════════════════════════════════
    //  Section 3: Sliders & Progress
    // ════════════════════════════════════════════════════════════════

    let exp_sliders = ui::Expander::new(i18n::t("Sliders & Progress"));
    exp_sliders.set_size(460, 152); // 32 + 120
    exp_sliders.set_margin(0, 0, 0, 8);
    controls_content.add(&exp_sliders);

    let sl_stack = ui::StackPanel::vertical();
    sl_stack.set_position(0, 0);
    sl_stack.set_size(460, 120);
    sl_stack.set_padding(10, 10, 10, 10);
    exp_sliders.add(&sl_stack);

    // Volume slider row
    let vol_row = ui::View::new();
    vol_row.set_size(440, 20);
    vol_row.set_margin(0, 0, 0, 8);
    sl_stack.add(&vol_row);

    let sl_label = ui::Label::new(i18n::t("Volume"));
    sl_label.set_position(0, 2);
    vol_row.add(&sl_label);

    let slider = ui::Slider::new(65);
    slider.set_position(86, 0);
    slider.set_size(354, 20);
    vol_row.add(&slider);

    // Progress bar row
    let prog_row = ui::View::new();
    prog_row.set_size(440, 20);
    prog_row.set_margin(0, 0, 0, 8);
    sl_stack.add(&prog_row);

    let pb_label = ui::Label::new(i18n::t("Progress"));
    pb_label.set_position(0, 0);
    prog_row.add(&pb_label);

    let progress = ui::ProgressBar::new(65);
    progress.set_position(86, 6);
    progress.set_size(354, 8);
    prog_row.add(&progress);

    slider.on_value_changed(move |e| {
        progress.set_state(e.value);
    });

    // Stepper row
    let step_row = ui::View::new();
    step_row.set_size(440, 28);
    sl_stack.add(&step_row);

    let st_label = ui::Label::new(i18n::t("Qty"));
    st_label.set_position(0, 6);
    step_row.add(&st_label);

    let stepper = ui::Stepper::new();
    stepper.set_position(70, 0);
    stepper.set_state(5);
    step_row.add(&stepper);

    // ════════════════════════════════════════════════════════════════
    //  Section 4: Segmented Control
    // ════════════════════════════════════════════════════════════════

    let exp_tabs = ui::Expander::new(i18n::t("Segmented Control"));
    exp_tabs.set_size(460, 128); // 32 + 96
    exp_tabs.set_margin(0, 0, 0, 8);
    controls_content.add(&exp_tabs);

    let tab_stack = ui::StackPanel::vertical();
    tab_stack.set_position(0, 0);
    tab_stack.set_size(460, 96);
    tab_stack.set_padding(10, 10, 10, 10);
    exp_tabs.add(&tab_stack);

    let seg_str = alloc::format!(
        "{}|{}|{}",
        i18n::t("General"),
        i18n::t("Appearance"),
        i18n::t("Privacy")
    );
    let seg = ui::SegmentedControl::new(&seg_str);
    seg.set_size(440, 28);
    seg.set_margin(0, 0, 0, 6);
    tab_stack.add(&seg);

    let panel_a = ui::View::new();
    panel_a.set_size(440, 40);
    tab_stack.add(&panel_a);
    let pa_lbl = ui::Label::new(i18n::t("General settings panel"));
    pa_lbl.set_position(10, 10);
    panel_a.add(&pa_lbl);

    let panel_b = ui::View::new();
    panel_b.set_size(440, 40);
    tab_stack.add(&panel_b);
    let pb_lbl = ui::Label::new(i18n::t("Appearance settings panel"));
    pb_lbl.set_position(10, 10);
    panel_b.add(&pb_lbl);

    let panel_c = ui::View::new();
    panel_c.set_size(440, 40);
    tab_stack.add(&panel_c);
    let pc_lbl = ui::Label::new(i18n::t("Privacy settings panel"));
    pc_lbl.set_position(10, 10);
    panel_c.add(&pc_lbl);

    seg.connect_panels(&[&panel_a, &panel_b, &panel_c]);

    // ════════════════════════════════════════════════════════════════
    //  Section 5: Cards & Containers
    // ════════════════════════════════════════════════════════════════

    let exp_cards = ui::Expander::new(i18n::t("Cards & Containers"));
    exp_cards.set_size(460, 162);
    exp_cards.set_margin(0, 0, 0, 8);
    desktop_content.add(&exp_cards);

    let cards_row = ui::View::new();
    cards_row.set_position(0, 0);
    cards_row.set_size(460, 124);

    exp_cards.add(&cards_row);

    let card = ui::Card::new();
    card.set_position(10, 10);
    card.set_size(215, 110);
    cards_row.add(&card);

    let card_title = ui::Label::new(i18n::t("Glass Card"));
    card_title.set_position(12, 8);
    card_title.set_size(196, 16);
    card_title.set_text_color(ui::theme::colors().accent);
    card.add(&card_title);

    let card_text = ui::Label::new(i18n::t(
        "Rounded corners and a\nsoft gradient.",
    ));
    card_text.set_position(12, 30);
    card_text.set_size(196, 38);
    card.add(&card_text);

    let card_tag = ui::Tag::new(i18n::t("New"));
    card_tag.set_position(12, 72);
    card_tag.set_color(ui::theme::colors().success);
    card.add(&card_tag);

    let gb = ui::GroupBox::new(i18n::t("Settings Group"));
    gb.set_position(235, 10);
    gb.set_size(215, 110);
    cards_row.add(&gb);

    let gb_lbl = ui::Label::new(i18n::t(
        "Group related settings\nin a desktop form.",
    ));
    gb_lbl.set_position(12, 30);
    gb_lbl.set_size(196, 38);
    gb.add(&gb_lbl);

    let gb_status = ui::StatusIndicator::new(i18n::t("Ready"));
    gb_status.set_position(12, 72);
    gb_status.set_state(1);
    gb.add(&gb_status);

    // ════════════════════════════════════════════════════════════════
    //  Section 6: Color & Status
    // ════════════════════════════════════════════════════════════════

    let exp_misc = ui::Expander::new(i18n::t("Color & Status"));
    exp_misc.set_size(460, 110); // 32 + 78
    exp_misc.set_margin(0, 0, 0, 8);
    desktop_content.add(&exp_misc);

    let misc_stack = ui::StackPanel::vertical();
    misc_stack.set_position(0, 0);
    misc_stack.set_size(460, 78);
    misc_stack.set_padding(10, 10, 10, 10);
    exp_misc.add(&misc_stack);

    // Color picker row
    let color_row = ui::View::new();
    color_row.set_size(440, 28);
    color_row.set_margin(0, 0, 0, 8);
    misc_stack.add(&color_row);

    let cw_label = ui::Label::new(i18n::t("Pick a color:"));
    cw_label.set_position(0, 6);
    color_row.add(&cw_label);

    let swatches = [
        0xFFFF3B30u32,
        ui::theme::colors().accent,
        0xFF59C135u32,
        0xFF8E44D9u32,
        0xFF4B5260u32,
    ];
    for (idx, color) in swatches.iter().enumerate() {
        let sw = ui::ColorWell::new();
        sw.set_position(100 + (idx as i32 * 30), 2);
        sw.set_size(20, 20);
        sw.set_color(*color);
        color_row.add(&sw);
    }

    // Status indicators row
    let status_row = ui::View::new();
    status_row.set_size(440, 20);
    misc_stack.add(&status_row);

    let si1 = ui::StatusIndicator::new(i18n::t("Connected"));
    si1.set_position(0, 0);
    si1.set_state(1); // green
    status_row.add(&si1);

    let si2 = ui::StatusIndicator::new(i18n::t("Idle"));
    si2.set_position(120, 0);
    si2.set_state(2); // yellow
    status_row.add(&si2);

    let si3 = ui::StatusIndicator::new(i18n::t("Offline"));
    si3.set_position(200, 0);
    si3.set_state(0); // red
    status_row.add(&si3);

    // ════════════════════════════════════════════════════════════════
    //  Section 7: Date/Time Pickers & ListBox
    // ════════════════════════════════════════════════════════════════

    let exp_datetime = ui::Expander::new(i18n::t("Date/Time, Lists & Menus"));
    exp_datetime.set_size(460, 248);
    exp_datetime.set_margin(0, 0, 0, 8);
    desktop_content.add(&exp_datetime);

    let dt_stack = ui::StackPanel::vertical();
    dt_stack.set_size(460, 216);
    dt_stack.set_padding(10, 10, 10, 10);
    exp_datetime.add(&dt_stack);

    // DatePicker row
    let date_row = ui::View::new();
    date_row.set_size(440, 28);
    date_row.set_margin(0, 0, 0, 6);
    dt_stack.add(&date_row);

    let date_label = ui::Label::new(i18n::t("Date:"));
    date_label.set_position(0, 6);
    date_label.set_size(80, 20);
    date_row.add(&date_label);

    let date_picker = ui::DatePicker::new();
    date_picker.set_position(80, 0);
    date_picker.set_size(180, 28);
    date_picker.set_date(9, 4, 2026);
    date_row.add(&date_picker);

    // TimePicker row
    let time_row = ui::View::new();
    time_row.set_size(440, 28);
    time_row.set_margin(0, 0, 0, 6);
    dt_stack.add(&time_row);

    let time_label = ui::Label::new(i18n::t("Time:"));
    time_label.set_position(0, 6);
    time_label.set_size(80, 20);
    time_row.add(&time_label);

    let time_picker = ui::TimePicker::new();
    time_picker.set_position(80, 0);
    time_picker.set_size(120, 28);
    time_picker.set_time(14, 30);
    time_row.add(&time_picker);

    // DateTimePicker row
    let datetime_row = ui::View::new();
    datetime_row.set_size(440, 28);
    datetime_row.set_margin(0, 0, 0, 6);
    dt_stack.add(&datetime_row);

    let datetime_label = ui::Label::new(i18n::t("DateTime:"));
    datetime_label.set_position(0, 6);
    datetime_label.set_size(80, 20);
    datetime_row.add(&datetime_label);

    let datetime_picker = ui::DateTimePicker::new();
    datetime_picker.set_position(80, 0);
    datetime_picker.set_size(216, 28);
    datetime_picker.set_datetime(9, 4, 2026, 14, 30);
    datetime_row.add(&datetime_picker);

    // ListBox row
    let list_row = ui::View::new();
    list_row.set_size(440, 90);
    dt_stack.add(&list_row);

    let list_label = ui::Label::new(i18n::t("ListBox:"));
    list_label.set_position(0, 0);
    list_label.set_size(80, 20);
    list_row.add(&list_label);

    let listbox = ui::ListBox::new(&i18n::t_items("Apple|Banana|Cherry|Mango|Elderberry|Fig|Grape"));
    listbox.set_position(80, 0);
    listbox.set_size(200, 90);
    list_row.add(&listbox);

    let picker_mode = ui::DropDown::new(&i18n::t_items("Fast install|Balanced|Safe mode"));
    picker_mode.set_position(290, 28);
    picker_mode.set_size(150, 28);
    picker_mode.set_selected_index(1);
    list_row.add(&picker_mode);

    // ════════════════════════════════════════════════════════════════
    //  Section 8: Data Views & Split Layout
    // ════════════════════════════════════════════════════════════════

    let exp_data = ui::Expander::new(i18n::t("Data Views & Split Layout"));
    exp_data.set_size(460, 286);
    exp_data.set_margin(0, 0, 0, 8);
    desktop_content.add(&exp_data);

    let split = ui::SplitView::new();
    split.set_position(10, 10);
    split.set_size(440, 220);
    split.set_orientation(ui::ORIENTATION_HORIZONTAL);
    split.set_split_ratio(34);
    split.set_min_split(24);
    split.set_max_split(72);
    exp_data.add(&split);

    let left_panel = ui::View::new();
    left_panel.set_size(148, 220);
    split.add(&left_panel);

    let project_tree = ui::TreeView::new(148, 220);
    project_tree.set_position(0, 0);
    project_tree.set_size(148, 220);
    left_panel.add(&project_tree);

    let root = project_tree.add_root("demo_anyui");
    let src = project_tree.add_child(root, "src");
    project_tree.add_child(src, "main.rs");
    project_tree.add_child(root, "Cargo.toml");
    let assets = project_tree.add_child(root, "assets");
    project_tree.add_child(assets, "icon.ico");
    project_tree.set_expanded(root, true);
    project_tree.set_expanded(src, true);
    project_tree.set_selected(src);

    let right_panel = ui::View::new();
    right_panel.set_size(286, 220);
    split.add(&right_panel);

    let grid = ui::DataGrid::new(286, 182);
    grid.set_position(0, 0);
    grid.set_size(286, 182);
    grid.set_columns(&[
        ui::ColumnDef::new(i18n::t("File")).width(96),
        ui::ColumnDef::new(i18n::t("State")).width(104),
        ui::ColumnDef::new(i18n::t("Lines"))
            .width(62)
            .align(ui::ALIGN_RIGHT)
            .numeric(),
    ]);
    grid.set_data(&[
        alloc::vec!["main.rs", i18n::t("Modified"), "612"],
        alloc::vec!["theme.rs", i18n::t("Staged"), "534"],
        alloc::vec!["combobox.rs", i18n::t("New"), "418"],
        alloc::vec!["installer.log", i18n::t("Read-only"), "248"],
    ]);
    grid.set_selected_row(0);
    right_panel.add(&grid);

    let data_status = ui::Label::new(i18n::t("TreeView, SplitView and DataGrid are interactive."));
    data_status.set_position(0, 192);
    data_status.set_size(286, 20);
    right_panel.add(&data_status);

    let data_status_tree = data_status;
    project_tree.on_selection_changed(move |e| {
        let msg = i18n::tf("Tree selection changed: node {}", &[&e.index]);
        data_status_tree.set_text(&msg);
    });

    let data_status_grid = data_status;
    grid.on_selection_changed(move |e| {
        let msg = i18n::tf("Grid selection changed: row {}", &[&e.index]);
        data_status_grid.set_text(&msg);
    });

    // ════════════════════════════════════════════════════════════════
    //  Section 9: Context Menu Demo
    // ════════════════════════════════════════════════════════════════

    let ctx_label = ui::Label::new(i18n::t("Right-click the button for a context menu:"));
    ctx_label.set_size(460, 16);
    ctx_label.set_margin(0, 4, 0, 4);
    misc_content.add(&ctx_label);

    let ctx_btn = ui::Button::new(i18n::t("Right-Click Me"));
    ctx_btn.set_size(160, 32);
    ctx_btn.set_margin(0, 0, 0, 8);
    misc_content.add(&ctx_btn);

    let menu_str = alloc::format!(
        "{}|\u{1d}{}|{}|-|{}",
        i18n::t("Open"),
        i18n::t("Rename (Coming Soon)"),
        i18n::t("Copy"),
        i18n::t("Select All")
    );
    let menu = ui::ContextMenu::new(&menu_str);
    menu.on_item_click(|e| {
        let item_name = match e.index {
            0 => i18n::t("Open"),
            2 => i18n::t("Copy"),
            4 => i18n::t("Select All"),
            _ => return,
        };
        ui::MessageBox::show(ui::MessageBoxType::Info, item_name, Some("OK"));
    });
    misc_content.add(&menu);
    ctx_btn.set_context_menu(&menu);

    let notify = ui::Button::new(i18n::t("Show notification"));
    notify.set_size(220, 32);
    notify.set_margin(0, 0, 0, 8);
    misc_content.add(&notify);
    notify.on_click(|_| {
        ui::show_notification("anyUI", i18n::t("Notifications are ready. Click this banner to dismiss it."), None, 8000);
    });

    // ════════════════════════════════════════════════════════════════
    //  Section 10: Canvas Drawing
    // ════════════════════════════════════════════════════════════════

    let exp_canvas = ui::Expander::new(i18n::t("Canvas Drawing"));
    exp_canvas.set_size(460, 152); // 32 + 120
    exp_canvas.set_margin(0, 0, 0, 8);
    misc_content.add(&exp_canvas);

    let canvas = ui::Canvas::new(440, 100);
    canvas.set_position(10, 10);
    canvas.clear(ui::theme::colors().control_bg);
    canvas.fill_rect(10, 10, 80, 40, ui::theme::colors().accent);
    canvas.fill_rect(100, 10, 80, 40, ui::theme::colors().success);
    canvas.fill_rect(190, 10, 80, 40, ui::theme::colors().destructive);
    canvas.draw_line(10, 70, 300, 70, ui::theme::colors().text);
    canvas.fill_circle(350, 50, 22, 0xFF7A35D8);
    exp_canvas.add(&canvas);

    // ════════════════════════════════════════════════════════════════
    //  Footer
    // ════════════════════════════════════════════════════════════════

    let div2 = ui::Divider::new();
    div2.set_size(460, 1);
    div2.set_margin(0, 0, 0, 8);
    misc_content.add(&div2);

    let footer = ui::Label::new(i18n::t("End of showcase - built with anyui"));
    footer.set_text_color(ui::theme::colors().text_secondary);
    footer.set_size(460, 22);
    misc_content.add(&footer);

    // ── Run event loop ──
    ui::run();
}

// ════════════════════════════════════════════════════════════════════════
//  DnD tab — generic drag & drop showcase
// ════════════════════════════════════════════════════════════════════════

/// Shared state for the DnD tab. Stored in a `static mut` singleton because
/// callback closures must be `'static` and the widgets they mutate need to
/// outlive each closure individually.
struct DndState {
    // Section 1 — text drag
    text_sink: ui::Label,
    text_status: ui::Label,
    // Section 2 — list reorder
    reorder_cards: [ui::Card; 4],
    reorder_labels: [ui::Label; 4],
    reorder_values: [&'static str; 4],
    // Section 3 — URI list
    file_sink: ui::Label,
    // Section 4 — effect negotiation
    custom_sink: ui::Label,
}

static mut DND: Option<DndState> = None;
fn dnd_state() -> &'static mut DndState {
    unsafe { DND.as_mut().expect("DnD state not initialised") }
}

fn build_dnd_tab(dnd_content: &ui::StackPanel) {
    // ── Header ────────────────────────────────────────────────────────
    let title = ui::Label::new(i18n::t("Drag & Drop Framework"));
    title.set_font_size(21);
    title.set_size(460, 28);
    title.set_margin(0, 0, 0, 4);
    dnd_content.add(&title);

    let subtitle =
        ui::Label::new(i18n::t("Text / URI-list / custom payloads with copy-move-link effect negotiation"));
    subtitle.set_font_size(12);
    subtitle.set_size(460, 22);
    subtitle.set_margin(0, 0, 0, 10);
    dnd_content.add(&subtitle);

    // ── Section 1: Text payload ──────────────────────────────────────
    let exp_text = ui::Expander::new(i18n::t("1. Text payload (drag & drop strings)"));
    exp_text.set_size(460, 152);
    exp_text.set_margin(0, 0, 0, 8);
    dnd_content.add(&exp_text);

    let text_row = ui::StackPanel::horizontal();
    text_row.set_position(0, 0);
    text_row.set_size(460, 120);
    text_row.set_padding(10, 10, 10, 10);
    exp_text.add(&text_row);

    let text_src = ui::Label::new(i18n::t("Drag me!"));
    text_src.set_color(ui::theme::colors().accent);
    text_src.set_text_color(0xFFFFFFFF);
    text_src.set_text_align(ui::TEXT_ALIGN_CENTER);
    text_src.set_size(140, 60);
    text_src.set_margin(0, 20, 10, 0);
    text_src.set_draggable(true);
    text_row.add(&text_src);

    let text_sink = ui::Label::new(i18n::t("Drop zone"));
    text_sink.set_color(ui::theme::colors().control_bg);
    text_sink.set_text_color(ui::theme::colors().text_secondary);
    text_sink.set_text_align(ui::TEXT_ALIGN_CENTER);
    text_sink.set_size(260, 100);
    text_sink.set_drop_target(true);
    text_sink.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_TEXT));
    text_row.add(&text_sink);

    let text_status = ui::Label::new(i18n::t("Tip: hold Ctrl to copy, Shift to move."));
    text_status.set_margin(0, 2, 0, 8);
    text_status.set_text_color(ui::theme::colors().text_secondary);
    text_status.set_size(460, 20);
    dnd_content.add(&text_status);

    // ── Section 2: List reorder (custom payload carrying an index) ────
    let exp_reorder = ui::Expander::new(i18n::t("2. Reorder list (custom payload = item index)"));
    exp_reorder.set_size(460, 230);
    exp_reorder.set_margin(0, 0, 0, 8);
    dnd_content.add(&exp_reorder);

    let reorder_stack = ui::StackPanel::vertical();
    reorder_stack.set_position(0, 0);
    reorder_stack.set_size(460, 200);
    reorder_stack.set_padding(10, 10, 10, 10);
    exp_reorder.add(&reorder_stack);

    let palette = [ui::theme::colors().destructive, ui::theme::colors().success, ui::theme::colors().accent, 0xFF7A35D8];
    let labels = ["Alpha", "Beta", "Gamma", "Delta"];
    let mut cards: [core::mem::MaybeUninit<ui::Card>; 4] =
        unsafe { core::mem::MaybeUninit::uninit().assume_init() };
    let mut card_labels: [core::mem::MaybeUninit<ui::Label>; 4] =
        unsafe { core::mem::MaybeUninit::uninit().assume_init() };
    for i in 0..4usize {
        let card = ui::Card::new();
        card.set_size(440, 40);
        card.set_margin(0, 0, 0, 4);
        card.set_color(palette[i]);
        card.set_draggable(true);
        card.set_drop_target(true);
        card.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_CUSTOM));
        let lbl = ui::Label::new(labels[i]);
        lbl.set_position(12, 10);
        lbl.set_size(400, 20);
        lbl.set_text_color(0xFFFFFFFF);
        card.add(&lbl);
        reorder_stack.add(&card);
        cards[i].write(card);
        card_labels[i].write(lbl);
    }
    let cards: [ui::Card; 4] = unsafe { core::mem::transmute(cards) };
    let card_labels_arr: [ui::Label; 4] = unsafe { core::mem::transmute(card_labels) };

    // ── Section 3: URI list payload ───────────────────────────────────
    let exp_files = ui::Expander::new(i18n::t("3. URI list payload (multi-file drag)"));
    exp_files.set_size(460, 152);
    exp_files.set_margin(0, 0, 0, 8);
    dnd_content.add(&exp_files);

    let files_row = ui::StackPanel::horizontal();
    files_row.set_position(0, 0);
    files_row.set_size(460, 120);
    files_row.set_padding(10, 10, 10, 10);
    exp_files.add(&files_row);

    let files_src = ui::Label::new("readme.md\nnotes.txt\nicon.png");
    files_src.set_color(ui::theme::colors().success);
    files_src.set_text_color(0xFFFFFFFF);
    files_src.set_text_align(ui::TEXT_ALIGN_CENTER);
    files_src.set_size(160, 100);
    files_src.set_margin(0, 0, 10, 0);
    files_src.set_draggable(true);
    files_row.add(&files_src);

    let file_sink = ui::Label::new(i18n::t("Drop URI list here"));
    file_sink.set_color(ui::theme::colors().control_bg);
    file_sink.set_text_color(ui::theme::colors().text_secondary);
    file_sink.set_text_align(ui::TEXT_ALIGN_CENTER);
    file_sink.set_size(250, 100);
    file_sink.set_drop_target(true);
    file_sink.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_URI_LIST));
    files_row.add(&file_sink);

    // ── Section 4: Effect negotiation ────────────────────────────────
    let exp_effect = ui::Expander::new(i18n::t("4. Effect negotiation (copy / move / link)"));
    exp_effect.set_size(460, 152);
    exp_effect.set_margin(0, 0, 0, 8);
    dnd_content.add(&exp_effect);

    let effect_row = ui::StackPanel::horizontal();
    effect_row.set_position(0, 0);
    effect_row.set_size(460, 120);
    effect_row.set_padding(10, 10, 10, 10);
    exp_effect.add(&effect_row);

    let effect_src = ui::Label::new(i18n::t("Widget X\n(allows all)"));
    effect_src.set_color(0xFF7A35D8);
    effect_src.set_text_color(0xFFFFFFFF);
    effect_src.set_text_align(ui::TEXT_ALIGN_CENTER);
    effect_src.set_size(140, 100);
    effect_src.set_margin(0, 0, 10, 0);
    effect_src.set_draggable(true);
    effect_row.add(&effect_src);

    let custom_sink = ui::Label::new(
        i18n::t("Drop with:\n  plain = Move\n  Ctrl  = Copy\n  Shift = Move\n  Ctrl+Shift = Link"),
    );
    custom_sink.set_color(ui::theme::colors().control_bg);
    custom_sink.set_text_color(ui::theme::colors().text);
    custom_sink.set_text_align(ui::TEXT_ALIGN_CENTER);
    custom_sink.set_size(270, 100);
    custom_sink.set_drop_target(true);
    custom_sink.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_CUSTOM));
    effect_row.add(&custom_sink);

    // ── Section 5: Cross-window drop receiver ────────────────────────
    let exp_xwin =
        ui::Expander::new(i18n::t("5. Cross-window drag (drag any source into the second window)"));
    exp_xwin.set_size(460, 80);
    exp_xwin.set_margin(0, 0, 0, 8);
    dnd_content.add(&exp_xwin);

    let xwin_btn = ui::Button::new(i18n::t("Open second window"));
    xwin_btn.set_position(10, 10);
    xwin_btn.set_size(180, 28);
    exp_xwin.add(&xwin_btn);

    xwin_btn.on_click(|_| {
        open_xwin_receiver();
    });

    // ── Persist state for closures ────────────────────────────────────
    unsafe {
        DND = Some(DndState {
            text_sink,
            text_status,
            reorder_cards: cards,
            reorder_labels: card_labels_arr,
            reorder_values: labels,
            file_sink,
            custom_sink,
        });
    }

    // ── Wire callbacks ────────────────────────────────────────────────

    // Section 1: plain text
    text_src.on_drag_start(move |_| {
        ui::drag_set_payload(
            ui::DND_FORMAT_TEXT,
            b"Hello from the DnD demo!",
            ui::DND_EFFECT_COPY | ui::DND_EFFECT_MOVE,
        );
    });
    text_sink.on_drag_enter(move |_| {
        ui::drag_accept(ui::DND_EFFECT_COPY | ui::DND_EFFECT_MOVE);
    });
    text_sink.on_event_raw(ui::EVENT_DRAG, text_over_thunk_c, 0);
    text_sink.on_drop(move |_| {
        let (bytes, _fmt) = ui::drag_get_payload();
        let s = alloc::string::String::from_utf8_lossy(&bytes).into_owned();
        dnd_state().text_sink.set_text(&s);
        let effect = ui::drag_effect();
        let st = dnd_state();
        let msg = i18n::tf("Dropped: {}", &[&effect_name(effect)]);
        st.text_status.set_text(&msg);
    });
    text_sink.on_drag_leave(move |_| {
        // No-op; the framework clears drop_hover automatically.
    });

    // Section 2: reorder
    for i in 0..4usize {
        let cards_ref = cards;
        let src_idx = i as u32;
        cards[i].on_drag_start(move |_| {
            // Payload is the index as 4 little-endian bytes.
            let bytes = src_idx.to_le_bytes();
            ui::drag_set_payload(ui::DND_FORMAT_CUSTOM, &bytes, ui::DND_EFFECT_MOVE);
            // Simple ghost: a 200×30 semi-transparent rect in the card's
            // colour, with the label text drawn (compositor expects ARGB).
            let palette = [ui::theme::colors().destructive, ui::theme::colors().success, ui::theme::colors().accent, 0xFF7A35D8u32];
            let w = 200u32;
            let h = 30u32;
            let mut pixels = alloc::vec![0u32; (w * h) as usize];
            let base = palette[src_idx as usize % 4];
            // 60% alpha
            let alpha = 0x99u32;
            let r = (base >> 16) & 0xFF;
            let g = (base >> 8) & 0xFF;
            let b = base & 0xFF;
            let argb = (alpha << 24) | (r << 16) | (g << 8) | b;
            for px in pixels.iter_mut() {
                *px = argb;
            }
            ui::drag_set_image(&pixels, w, h, (w / 2) as i32, (h / 2) as i32);
            let _ = cards_ref;
        });
        cards[i].on_drag_enter(move |_| {
            ui::drag_accept(ui::DND_EFFECT_MOVE);
        });
        let target_idx = i;
        cards[i].on_drop(move |_| {
            let (bytes, fmt) = ui::drag_get_payload();
            if fmt != ui::DND_FORMAT_CUSTOM || bytes.len() != 4 {
                return;
            }
            let src_idx = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
            if src_idx == target_idx || src_idx >= 4 {
                return;
            }
            let st = dnd_state();
            st.reorder_values.swap(src_idx, target_idx);
            for (j, lbl) in st.reorder_labels.iter().enumerate() {
                lbl.set_text(st.reorder_values[j]);
            }
        });
    }

    // Section 3: URI list
    files_src.on_drag_start(move |_| {
        let payload =
            b"file:///home/user/readme.md\nfile:///home/user/notes.txt\nfile:///home/user/icon.png";
        ui::drag_set_payload(
            ui::DND_FORMAT_URI_LIST,
            payload,
            ui::DND_EFFECT_COPY | ui::DND_EFFECT_LINK,
        );
    });
    file_sink.on_drag_enter(move |_| {
        ui::drag_accept(ui::DND_EFFECT_COPY | ui::DND_EFFECT_LINK);
    });
    file_sink.on_drop(move |_| {
        let (bytes, _) = ui::drag_get_payload();
        let text = alloc::string::String::from_utf8_lossy(&bytes);
        let mut out = alloc::string::String::from(i18n::t("Received:"));
        out.push('\n');
        for (i, line) in text.lines().enumerate() {
            if i >= 6 {
                break;
            }
            out.push_str(line);
            out.push('\n');
        }
        dnd_state().file_sink.set_text(out.trim_end());
    });

    // Section 4: custom with all-effects source
    effect_src.on_drag_start(move |_| {
        // Magic bytes identify this as "Widget X".
        ui::drag_set_payload(ui::DND_FORMAT_CUSTOM, b"WIDGET_X", ui::DND_EFFECT_ALL);
    });
    // Re-negotiate effect on every over event so that holding Ctrl / Shift
    // mid-drag updates the displayed effect live.
    custom_sink.on_drag_enter(|id| custom_update(id));
    custom_sink.on_event_raw(ui::EVENT_DRAG, custom_update_thunk_c, 0);
    custom_sink.on_drop(move |_| {
        let (bytes, _) = ui::drag_get_payload();
        let effect = ui::drag_effect();
        let mut msg = i18n::tf("Dropped: {}", &[&effect_name(effect)]);
        msg.push('\n');
        msg.push_str(&alloc::string::String::from_utf8_lossy(&bytes));
        dnd_state().custom_sink.set_text(&msg);
    });
}

/// What happens to the dragged content, in the language of the user.
fn effect_name(effect: u32) -> &'static str {
    match effect {
        ui::DND_EFFECT_COPY => i18n::t("copy"),
        ui::DND_EFFECT_MOVE => i18n::t("move"),
        ui::DND_EFFECT_LINK => i18n::t("link"),
        _ => i18n::t("nothing"),
    }
}

fn custom_update(_id: u32) {
    let effect = ui::drag_accept(ui::DND_EFFECT_ALL);
    let msg = i18n::tf("Release to {}", &[&effect_name(effect)]);
    dnd_state().custom_sink.set_text(&msg);
}

extern "C" fn custom_update_thunk_c(id: u32, _ev: u32, _ud: u64) {
    custom_update(id);
}

extern "C" fn text_over_thunk_c(_id: u32, _ev: u32, _ud: u64) {
    // Re-accept on every over event so modifier changes update the effect.
    ui::drag_accept(ui::DND_EFFECT_COPY | ui::DND_EFFECT_MOVE);
}

// ── Cross-window receiver ──────────────────────────────────────────────
//
// Opens a second window with a single big drop target that accepts any
// format. Used to demo cross-window drag-and-drop: drag a card from the
// main window's reorder section into this second window and watch the
// payload appear here.

static mut XWIN_SINK: Option<ui::Label> = None;

fn open_xwin_receiver() {
    if unsafe { XWIN_SINK.is_some() } {
        return; // already open
    }
    let win = ui::Window::new(i18n::t("Drop Receiver"), -1, -1, 360, 200);
    let sink = ui::Label::new(i18n::t("Drop anything here\n(from this app or another)"));
    sink.set_dock(ui::DOCK_FILL);
    sink.set_color(ui::theme::colors().control_bg);
    sink.set_text_color(ui::theme::colors().text);
    sink.set_text_align(ui::TEXT_ALIGN_CENTER);
    sink.set_drop_target(true);
    sink.set_drop_formats(ui::DND_FORMAT_ACCEPT_ANY);
    win.add(&sink);

    sink.on_drag_enter(|_| {
        ui::drag_accept(ui::DND_EFFECT_COPY | ui::DND_EFFECT_MOVE);
    });
    sink.on_drop(|_| {
        let (bytes, fmt) = ui::drag_get_payload();
        let mut msg = i18n::tf(
            "Received: format {}, {} bytes",
            &[&fmt, &bytes.len()],
        );
        msg.push('\n');
        // Show the payload as text when possible, else as hex prefix.
        if bytes
            .iter()
            .all(|&b| b == 0 || (b >= 0x20 && b < 0x7F) || b == b'\n')
        {
            msg.push_str(&alloc::string::String::from_utf8_lossy(&bytes));
        } else {
            let hex = b"0123456789ABCDEF";
            for (k, &b) in bytes.iter().take(16).enumerate() {
                if k > 0 {
                    msg.push(' ');
                }
                msg.push(hex[(b >> 4) as usize] as char);
                msg.push(hex[(b & 0xF) as usize] as char);
            }
            if bytes.len() > 16 {
                msg.push_str(" …");
            }
        }
        if let Some(s) = unsafe { XWIN_SINK.as_ref() } {
            s.set_text(&msg);
        }
    });

    win.on_close(|_| unsafe {
        XWIN_SINK = None;
    });

    unsafe {
        XWIN_SINK = Some(sink);
    }
}
