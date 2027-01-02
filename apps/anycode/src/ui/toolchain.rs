use crate::logic::{subsystem, workloads};
use anyos_std::i18n::t;
use libanyui_client as ui;

/// Show the installed development tools beside the start page. Tool
/// discovery no longer holds the application behind a timed splash.
pub fn build(config: &crate::logic::config::Config) -> ui::ScrollView {
    let tc = ui::theme::colors();
    let list = ui::ScrollView::new();
    list.set_dock(ui::DOCK_FILL);
    list.set_color(tc.sidebar_bg);
    fill(&list, config);
    list
}

/// Looks at the installed tools again.
pub fn refresh() {
    let list = &crate::app().tools;
    list.clear();
    fill(list, &crate::app().config);
}

fn fill(list: &ui::ScrollView, config: &crate::logic::config::Config) {
    let tc = ui::theme::colors();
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
    let sdk_hint = subsystem::missing_sdk();
    let rust_available = subsystem::rust(config);
    let mut groups = alloc::vec![
        (
            "anyOS",
            tools
                .iter()
                .map(|tool| (tool.name, tool.description, tool.available))
                .collect::<alloc::vec::Vec<_>>()
        ),
        ("Linux", alloc::vec![]),
        (
            "Windows",
            alloc::vec![(
                "C#  ·  .NET SDK",
                sdk_hint.unwrap_or("Windows .NET SDK"),
                sdk_hint.is_none()
            )]
        ),
    ];
    for (name, binary) in [
        ("GCC", "gcc"),
        ("G++", "g++"),
        ("Make", "make"),
        ("CMake", "cmake"),
        ("Rust", "rustc"),
        ("Cargo", "cargo"),
        ("Node.js", "node"),
        ("npm", "npm"),
        (".NET", "dotnet"),
        ("Python", "python3"),
        ("Go", "go"),
        ("Java", "javac"),
        ("Maven", "mvn"),
        ("Gradle", "gradle"),
    ] {
        let available = match binary {
            "rustc" | "cargo" => rust_available,
            "dotnet" => crate::logic::dotnet::installed(),
            "go" => crate::logic::go::installed(),
            "javac" | "mvn" => crate::logic::java::installed(),
            "gradle" => crate::logic::gradle::installed(),
            "node" | "npm" => subsystem::node(),
            _ => subsystem::linux(binary),
        };
        groups[1].1.push((name, binary, available));
    }
    groups[1].1.insert(
        2,
        (
            "C headers & runtime",
            "The C headers are missing. Choose Build > Install Tools.",
            subsystem::libc_dev(),
        ),
    );
    for (source, mut entries) in groups {
        entries.sort_by_key(|e| !e.2);
        let header = ui::Label::new(source);
        header.set_dock(ui::DOCK_TOP);
        header.set_size(200, 24);
        header.set_margin(16, 12, 6, 3);
        header.set_font_size(13);
        header.set_font(1);
        header.set_text_color(tc.text);
        body.add(&header);
        if source == "Linux" && !rust_available {
            let rust = super::welcome_tab::action("download", tc.accent, t("Install Rust..."), "");
            rust.set_tooltip(t(
                "Downloading Rust and Cargo for LXE requires an internet connection.",
            ));
            rust.on_click(|_| super::workloads_dialog::offer(workloads::RUST_TOOLS));
            body.add(&rust);
        }
        let missing = entries.iter().filter(|e| !e.2).count();
        let hidden = ui::View::new();
        hidden.set_dock(ui::DOCK_TOP);
        hidden.set_size(220, missing as u32 * 26);
        hidden.set_visible(false);
        for (name, description, available) in entries {
            let row = ui::View::new();
            row.set_dock(ui::DOCK_TOP);
            row.set_size(240, 26);
            row.set_tooltip(description);
            if available {
                body.add(&row);
            } else {
                hidden.add(&row);
            }
            let (glyph, color) = if available {
                ("circle-check", tc.success)
            } else {
                ("circle-dashed", tc.text_secondary)
            };
            if let Some(icon) = ui::Icon::system(glyph, ui::IconType::Outline, color, 16) {
                let mark = icon.into_image_view(16, 16);
                mark.set_dock(ui::DOCK_LEFT);
                mark.set_margin(16, 5, 9, 5);
                row.add(&mark);
            }
            let label = ui::Label::new(name);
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
        if missing > 0 {
            let collapsed = alloc::format!("{} ({missing})", t("Show missing"));
            let toggle = ui::Label::new(&collapsed);
            toggle.set_dock(ui::DOCK_TOP);
            toggle.set_size(200, 24);
            toggle.set_margin(16, 3, 8, 1);
            toggle.set_text_color(tc.accent);
            toggle.set_font_size(13);
            body.add(&toggle);
            body.add(&hidden);
            let mut expanded = false;
            toggle.on_click(move |event| {
                expanded = !expanded;
                hidden.set_visible(expanded);
                ui::Control::from_id(event.id).set_text(if expanded {
                    t("Hide missing")
                } else {
                    &collapsed
                });
            });
        }
    }
    let install = super::welcome_tab::action("download", tc.accent, t("Install Tools..."), "");
    install.set_margin(3, 10, 3, 4);
    install.on_click_raw(show_workloads, 0);
    body.add(&install);
}

extern "C" fn show_workloads(_: u32, _: u32, _: u64) {
    super::workloads_dialog::show();
}

extern "C" fn show_settings(_: u32, _: u32, _: u64) {
    super::settings_dialog::show_toolchains();
}
