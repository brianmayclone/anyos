//! Settings page: Apps — scan installed applications, show details, manage
//! permissions, and uninstall.
//!
//! Scans `/Applications/` and the programs of the user for `.app` bundles, reads `Info.conf` metadata from
//! each, and presents an interactive list with icons, version info, a Details
//! button (opens a permission-management window), and an Uninstall button.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs;
use anyos_std::i18n;
use anyos_std::icons;
use anyos_std::permissions;
use anyos_std::process;
use libanyui_client as ui;
use ui::Widget;

use crate::{layout, page_display};

mod commands;
mod ownership;
mod removal;
mod rows;
mod windows;

// ── Capability bit definitions (must match kernel) ──────────────────────────

const CAP_FILESYSTEM: u32 = 1 << 0;
const CAP_NETWORK: u32 = 1 << 1;
const CAP_AUDIO: u32 = 1 << 2;
const CAP_DISPLAY: u32 = 1 << 3;
const CAP_DEVICE: u32 = 1 << 4;
const CAP_PROCESS: u32 = 1 << 5;
const CAP_COMPOSITOR: u32 = 1 << 9;
const CAP_SYSTEM: u32 = 1 << 10;
const CAP_HYPERVISOR: u32 = 1 << 15;
const CAP_PRINT: u32 = 1 << 16;

struct PermGroup {
    mask: u32,
    name: &'static str,
}

const PERM_GROUPS: &[PermGroup] = &[
    PermGroup {
        mask: CAP_FILESYSTEM,
        name: "Files & Storage",
    },
    PermGroup {
        mask: CAP_NETWORK,
        name: "Internet & Network",
    },
    PermGroup {
        mask: CAP_AUDIO,
        name: "Audio",
    },
    PermGroup {
        mask: CAP_DISPLAY | CAP_COMPOSITOR,
        name: "Display",
    },
    PermGroup {
        mask: CAP_DEVICE,
        name: "Devices",
    },
    PermGroup {
        mask: CAP_PROCESS | CAP_SYSTEM,
        name: "System",
    },
    PermGroup {
        mask: CAP_PRINT,
        name: "Printing",
    },
    PermGroup {
        mask: CAP_HYPERVISOR,
        name: "Hardware virtualization",
    },
];

// Note: PERM_GROUPS names are translated at the point of use via i18n::t()

// ── App bundle metadata ─────────────────────────────────────────────────────

struct AppInfo {
    name: String,
    id: String,
    version: String,
    category: String,
    capabilities: String,
    icon_path: String,
    bundle_path: String,
    entry_only: bool,
    /// What the rights of the app are stored under. Outside the folders of the
    /// system its ID is only a claim, there the path of the bundle counts.
    rights: String,
}

// ── Build ───────────────────────────────────────────────────────────────────

/// Build the Apps settings panel. Returns the panel View ID.
pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    // ── Page header ─────────────────────────────────────────────────────
    layout::build_page_header(
        &panel,
        i18n::t("Apps"),
        i18n::t("Manage installed applications and permissions"),
    );

    // Above the list, which is long.
    store_terms(&panel);
    layout::section_title(&panel, i18n::t("Installed"));

    // ── Scan apps ───────────────────────────────────────────────────────
    let apps = scan_apps();

    if apps.is_empty() {
        let empty = ui::Label::new(i18n::t("No applications found in /Applications/"));
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(552, 30);
        empty.set_font_size(13);
        empty.set_text_color(layout::text_dim());
        empty.set_margin(24, 8, 24, 0);
        panel.add(&empty);
    } else {
        // One card per app
        let rows = rows::Rows::default();
        for app in &apps {
            build_app_row(&panel, app, &rows);
        }
    }

    commands::build(&panel);

    parent.add(&panel);
    panel.id()
}

/// The terms that the user accepted in the Store, to read them again.
fn store_terms(panel: &ui::View) {
    layout::section_title(panel, i18n::t("App Store"));
    let card = layout::build_auto_card(panel);
    let row = layout::build_setting_row(&card, i18n::t("Terms of use"), true);
    let button = ui::IconButton::new(i18n::t("Show"));
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size(110, 28);
    button.set_margin(4, 8, 0, 8);
    button.on_click(|_| libstoreterms::show(&ui::Window::from_id(crate::app().win_id)));
    row.add(&button);
}

// ── Single app row ──────────────────────────────────────────────────────────

fn build_app_row(panel: &ui::View, app: &AppInfo, rows: &rows::Rows) {
    let card = layout::build_auto_card(panel);

    // Main row container
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 48);
    row.set_margin(16, 8, 16, 8);

    // ── Right-aligned buttons (added first so DOCK_RIGHT reserves space) ──

    if let Some(remove) = removal_button(app, rows) {
        rows.add(&app.bundle_path, &app.rights, app.entry_only, card);
        row.add(&remove);
    }

    // Details button (next from right)
    let btn_details = ui::IconButton::new(i18n::t("Details"));
    btn_details.set_dock(ui::DOCK_RIGHT);
    btn_details.set_size(86, 28);
    btn_details.set_margin(4, 10, 4, 10);
    let detail_name = app.name.clone();
    let detail_id = app.id.clone();
    let detail_rights = app.rights.clone();
    let detail_version = app.version.clone();
    let detail_category = app.category.clone();
    let detail_caps = app.capabilities.clone();
    let detail_path = app.bundle_path.clone();
    btn_details.on_click(move |_| {
        open_details_window(
            &detail_name,
            &detail_id,
            &detail_rights,
            &detail_version,
            &detail_category,
            &detail_caps,
            &detail_path,
        );
    });
    row.add(&btn_details);

    // ── Left-side content ────────────────────────────────────────────────

    // Icon (32x32 ImageView loaded from bundle)
    let icon_view = ui::ImageView::new(32, 32);
    icon_view.set_dock(ui::DOCK_LEFT);
    icon_view.set_size(32, 32);
    icon_view.set_margin(0, 8, 8, 8);
    let own = fs::stat(&app.icon_path, &mut [0; 7]) == 0;
    icon_view.load_ico(if own { &app.icon_path } else { icons::DEFAULT_APP_ICON }, 32);
    row.add(&icon_view);

    // Info area (name + version stacked vertically)
    let info = ui::View::new();
    info.set_dock(ui::DOCK_FILL);

    let name_lbl = ui::Label::new(&app.name);
    name_lbl.set_dock(ui::DOCK_TOP);
    name_lbl.set_size(200, 20);
    name_lbl.set_font_size(14);
    name_lbl.set_text_color(layout::text());
    name_lbl.set_margin(0, 6, 0, 0);
    info.add(&name_lbl);

    let sub_text = if app.version.is_empty() {
        String::from(i18n::t(&app.category))
    } else if app.category.is_empty() {
        format!("v{}", app.version)
    } else {
        format!("v{} — {}", app.version, i18n::t(&app.category))
    };
    let sub_lbl = ui::Label::new(&sub_text);
    sub_lbl.set_dock(ui::DOCK_TOP);
    sub_lbl.set_size(200, 16);
    sub_lbl.set_font_size(11);
    sub_lbl.set_text_color(layout::text_dim());
    sub_lbl.set_margin(0, 2, 0, 0);
    info.add(&sub_lbl);

    row.add(&info);

    card.add(&row);
}

// ── Details window (permissions) ────────────────────────────────────────────

fn open_details_window(
    name: &str,
    app_id: &str,
    rights: &str,
    version: &str,
    category: &str,
    capabilities: &str,
    path: &str,
) {
    let graphics = page_display::graphics_card::for_program(path);
    let title = format!("{} — {}", i18n::t("App Details"), name);
    let hypervisor = capabilities.split(',').any(|cap| cap.trim() == "hypervisor");
    let print = capabilities.split(',').any(|cap| cap.trim() == "print");
    let height = 512 + 40 * (u32::from(hypervisor) + u32::from(print) + u32::from(graphics.is_some()));
    let win = ui::Window::new(&title, -1, -1, 400, height);
    let win_id = win.id();

    let root = ui::View::new();
    root.set_dock(ui::DOCK_FILL);
    root.set_color(layout::bg());

    // ── App info section ────────────────────────────────────────────────
    let info_card = ui::Card::new();
    info_card.set_dock(ui::DOCK_TOP);
    info_card.set_size(368, 0);
    info_card.set_margin(16, 12, 16, 8);
    info_card.set_color(layout::card_bg());
    info_card.set_auto_size(true);

    build_detail_row(&info_card, i18n::t("Name"), name, true);
    build_detail_row(&info_card, i18n::t("ID"), app_id, false);
    if !version.is_empty() {
        build_detail_row(&info_card, i18n::t("Version"), version, false);
    }
    if !category.is_empty() {
        build_detail_row(&info_card, i18n::t("Category"), i18n::t(category), false);
    }

    if let Some(choice) = graphics {
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(336, 40);
        row.set_margin(16, 0, 16, 0);
        let label = ui::Label::new(i18n::t("Graphics card"));
        label.set_position(0, 12);
        label.set_size(110, 20);
        label.set_text_color(layout::text_dim());
        label.set_font_size(12);
        row.add(&label);
        choice.set_dock(ui::DOCK_FILL);
        choice.set_margin(112, 6, 0, 6);
        choice.set_size(224, 28);
        row.add(&choice);
        info_card.add(&row);
    }

    root.add(&info_card);

    // ── Permissions section ─────────────────────────────────────────────
    let perm_header = ui::Label::new(i18n::t("Permissions"));
    perm_header.set_dock(ui::DOCK_TOP);
    perm_header.set_size(368, 28);
    perm_header.set_font_size(14);
    perm_header.set_text_color(layout::text());
    perm_header.set_margin(16, 8, 16, 0);
    root.add(&perm_header);

    let perm_card = ui::Card::new();
    perm_card.set_dock(ui::DOCK_TOP);
    perm_card.set_size(368, 0);
    perm_card.set_margin(16, 4, 16, 8);
    perm_card.set_color(layout::card_bg());
    perm_card.set_auto_size(true);

    let uid = process::getuid();
    let granted = permissions::perm_check(rights, uid);
    // u32::MAX means no permission file exists — treat as all denied
    let current_granted = if granted == u32::MAX { 0u32 } else { granted };

    for (gi, group) in PERM_GROUPS.iter().enumerate() {
        if (group.mask == CAP_HYPERVISOR && !hypervisor) || (group.mask == CAP_PRINT && !print) {
            continue;
        }
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(336, 40);
        row.set_margin(16, if gi == 0 { 8 } else { 0 }, 16, 0);

        let lbl = ui::Label::new(i18n::t(group.name));
        lbl.set_position(0, 10);
        lbl.set_size(200, 20);
        lbl.set_text_color(layout::text());
        lbl.set_font_size(13);
        row.add(&lbl);

        let is_on = (current_granted & group.mask) != 0;
        let toggle = ui::Toggle::new(is_on);
        toggle.set_dock(ui::DOCK_RIGHT);
        toggle.set_size(40, 24);
        toggle.set_margin(8, 8, 0, 8);

        let mask = group.mask;
        let aid = String::from(rights);
        toggle.on_checked_changed(move |e| {
            // Preserve changes made to other permission groups in this dialog.
            let uid = process::getuid();
            let old_granted = match permissions::perm_check(&aid, uid) {
                u32::MAX => 0,
                value => value,
            };
            let new_granted = if e.checked {
                old_granted | mask
            } else {
                old_granted & !mask
            };
            if !permissions::perm_store(&aid, new_granted, uid) {
                toggle.set_state(u32::from(!e.checked));
                ui::show_notification(i18n::t("Apps"), i18n::t("Could not save your settings."), None, 3500);
            }
        });

        row.add(&toggle);
        perm_card.add(&row);
    }

    // Bottom padding inside perm card
    let pad = ui::View::new();
    pad.set_dock(ui::DOCK_TOP);
    pad.set_size(336, 8);
    perm_card.add(&pad);

    root.add(&perm_card);

    // ── Reset Permissions button ────────────────────────────────────────
    let reset_btn = ui::IconButton::new(i18n::t("Reset Permissions"));
    reset_btn.set_dock(ui::DOCK_TOP);
    reset_btn.set_size(160, 32);
    reset_btn.set_margin(16, 4, 16, 8);
    let reset_id = String::from(rights);
    let win_to_close = win_id;
    reset_btn.on_click(move |_| {
        permissions::perm_delete(&reset_id);
        // Close and reopen would be complex; just destroy the window
        destroy_window(win_to_close);
    });
    root.add(&reset_btn);

    win.add(&root);

    win.on_close(move |_| {
        destroy_window(win_id);
    });
}

fn build_detail_row(card: &ui::Card, label_text: &str, value_text: &str, first: bool) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(336, 32);
    row.set_margin(16, if first { 8 } else { 0 }, 16, 0);

    let lbl = ui::Label::new(label_text);
    lbl.set_position(0, 6);
    lbl.set_size(80, 20);
    lbl.set_text_color(layout::text_dim());
    lbl.set_font_size(12);
    row.add(&lbl);

    let val = ui::Label::new(value_text);
    val.set_position(90, 6);
    val.set_size(240, 20);
    val.set_text_color(layout::text());
    val.set_font_size(12);
    row.add(&val);

    card.add(&row);
}

// ── App scanning ────────────────────────────────────────────────────────────

fn scan_apps() -> Vec<AppInfo> {
    let mut apps = Vec::new();
    let mut packages = None;
    for bundle_path in icons::collect_app_bundles().into_iter().chain(icons::collect_personal_app_bundles()) {
        if let Some(mut info) = parse_app_bundle(&bundle_path) {
            // Read apkg once per list, and only if a Windows shortcut exists.
            // The removal worker still checks the current owner independently.
            if info.entry_only {
                let records = packages.get_or_insert_with(removal::package_records);
                if let Some(db) = records {
                    info.entry_only = ownership::owning_package(db, &bundle_path).is_none();
                }
            }
            info.rights = if bundle_path.starts_with("/Applications/") { info.id.clone() } else { bundle_path };
            apps.push(info);
        }
    }

    for app in &mut apps {
        app.name = String::from(i18n::t(&app.name));
    }
    apps.sort_unstable_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
    apps
}

fn parse_app_bundle(bundle_path: &str) -> Option<AppInfo> {
    let conf_path = format!("{}/Info.conf", bundle_path);
    let icon_path = format!("{}/Icon.ico", bundle_path);

    // Read Info.conf
    let mut conf_buf = [0u8; 2048];
    let fd = fs::open(&conf_path, 0);
    if fd == u32::MAX {
        return None;
    }
    let bytes_read = fs::read(fd, &mut conf_buf) as usize;
    fs::close(fd);
    if bytes_read == 0 {
        return None;
    }

    let conf_str = core::str::from_utf8(&conf_buf[..bytes_read]).ok()?;

    let mut name = String::new();
    let mut id = String::new();
    let mut version = String::new();
    let mut category = String::new();
    let mut capabilities = String::new();
    let mut icon = String::new();

    for line in conf_str.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(eq_pos) = line.find('=') {
            let key = line[..eq_pos].trim();
            let value = line[eq_pos + 1..].trim();
            match key {
                "name" => name = String::from(value),
                // The first one counts, as in the kernel.
                "id" if id.is_empty() => id = String::from(value),
                "version" => version = String::from(value),
                "category" => category = String::from(value),
                "capabilities" => capabilities = String::from(value),
                "icon" => icon = String::from(value),
                _ => {}
            }
        }
    }

    if name.is_empty() {
        // Fall back to bundle directory name minus .app suffix
        if let Some(slash) = bundle_path.rfind('/') {
            let dir_name = &bundle_path[slash + 1..];
            if let Some(dot) = dir_name.rfind(".app") {
                name = String::from(&dir_name[..dot]);
            }
        }
    }

    // Resolve icon path: if Info.conf specifies an icon file name, use it;
    // otherwise fall back to Icon.ico in the bundle root.
    let resolved_icon = if !icon.is_empty() {
        format!("{}/{}", bundle_path, icon)
    } else {
        icon_path
    };

    let entry_only = libopen::launcher::windows_launcher(&id, conf_str);
    Some(AppInfo {
        entry_only,
        name,
        id,
        version: libopen::launcher::launcher_version(entry_only, conf_str, version),
        category,
        capabilities,
        icon_path: resolved_icon,
        bundle_path: String::from(bundle_path),
        rights: String::new(),
    })
}

// ── Uninstall ───────────────────────────────────────────────────────────────

fn removal_question(question: &str, name: &str, entry_only: bool) -> String {
    // The confirmation question is one line. Keep the action visible even
    // when the shortcut has a long name.
    let title = i18n::tf(question, &[&name]);
    if entry_only && ui::measure_text(&title, 0, 14).0 > 334 {
        let mut name: String = name.chars().take(40).collect();
        while !name.is_empty() && ui::measure_text(&i18n::tf(question, &[&format!("{}…", name)]), 0, 14).0 > 334 {
            name.pop();
        }
        name.push('…');
        return i18n::tf(question, &[&name]);
    }
    title
}

/// The program goes with its own uninstaller, which asks what else it wants to know.
fn confirm_uninstaller(name: &str, bundle: &str, rows: rows::Rows) {
    let bundle = String::from(bundle);
    ui::MessageBox::confirm(
        &removal_question("Uninstall \"{}\"?", name, true),
        i18n::t("The uninstaller of this Windows program opens."),
        i18n::t("Uninstall"),
        move || {
            let rows = rows.clone();
            windows::uninstall(&bundle, move || rows.update(None));
        },
    );
}

/// Deletes the bundle. That of a Windows program without a known uninstaller
/// only starts it, and nothing here may promise more.
fn confirm_removal(name: &str, bundle: &str, entry_only: bool, rows: rows::Rows) {
    let (action, question, effect) = if entry_only {
        ("Remove from menu", "Remove \"{}\" from the menu?", "The Windows program itself stays installed.")
    } else {
        ("Uninstall", "Uninstall \"{}\"?", "The program is deleted. Your documents stay.")
    };
    let bundle = String::from(bundle);
    ui::MessageBox::confirm(
        &removal_question(question, name, entry_only),
        i18n::t(effect),
        i18n::t(action),
        move || {
            let (rows, removed) = (rows.clone(), bundle.clone());
            removal::start(&bundle, entry_only, move |result| match result {
                Ok(()) => rows.update(Some(&removed)),
                Err(reason) => {
                    ui::MessageBox::show(ui::MessageBoxType::Alert, i18n::t(reason), None);
                }
            });
        },
    );
}

/// Programs of anyOS itself have no button: the next update would bring them
/// back, and without some of them the desktop does not work.
fn removal_button(app: &AppInfo, rows: &rows::Rows) -> Option<ui::IconButton> {
    if app.id.starts_with("com.anyos.") {
        return None;
    }
    let button = ui::IconButton::new(i18n::t("Uninstall"));
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size(110, 28);
    button.set_margin(4, 10, 0, 10);

    // The bundle of a Linux or Android app only starts it. The store removes
    // the package itself.
    if app.id.starts_with("org.lxe.") || app.id.starts_with("org.anyos.axe.") {
        button.on_click(|_| {
            process::launch_app_async("/Applications/App Store.app", "");
        });
        return Some(button);
    }

    let name = app.name.clone();
    let bundle = app.bundle_path.clone();
    let entry_only = app.entry_only;
    let rows = rows.clone();
    button.on_click(move |_| {
        if !entry_only {
            return confirm_removal(&name, &bundle, false, rows.clone());
        }
        let (name, path, rows) = (name.clone(), bundle.clone(), rows.clone());
        windows::uninstaller(&bundle, move |program| match program {
            Some(program) => confirm_uninstaller(&program, &path, rows),
            None => confirm_removal(&name, &path, true, rows),
        });
    });
    Some(button)
}

// ── Window destroy helper ───────────────────────────────────────────────────

/// Reconstruct a `ui::Window` from its raw control ID and destroy it.
///
/// Window is `#[derive(Clone, Copy)]` and consists entirely of a single `u32`
/// field nested as `Window { Container { Control { id } } }`. The transmute is
/// therefore layout-safe and lets us call `destroy()` from event closures that
/// only captured the raw ID.
fn destroy_window(id: u32) {
    let win: ui::Window = unsafe { core::mem::transmute(id) };
    win.destroy();
}
