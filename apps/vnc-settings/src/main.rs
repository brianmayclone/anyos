//! VNC Settings — anyOS GUI for configuring the vncd daemon.

#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::users;
use anyos_std::{format, i18n, ipc, println, String, Vec};
use libanyui_client as ui;
use libconf_schema::{
    default_bool, default_int, default_string, manifest, RegistryScope, ServiceSchema,
};
use ui::{form, ColumnDef};

// ── Constants ─────────────────────────────────────────────────────────────────

const VNCD_PIPE: &str = "vncd";
const WIN_W: u32 = 560;
const WIN_H: u32 = 600;
const VNC_SETTINGS_DIRS: &[&str] = &["config"];
const VNC_SETTINGS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_bool("config/enabled", false),
    default_int("config/port", 5900),
    default_bool("config/allow_root", false),
    default_string("config/password", ""),
    default_string("config/allowed_users_csv", ""),
];
const VNC_SETTINGS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const VNC_SETTINGS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "services/vncd",
    RegistryScope::System,
    1,
    VNC_SETTINGS_DIRS,
    VNC_SETTINGS_DEFAULTS,
    VNC_SETTINGS_MIGRATIONS,
);
const VNC_SETTINGS_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("vnc-settings", &VNC_SETTINGS_MANIFEST);

// ── Config model ──────────────────────────────────────────────────────────────

struct VncConf {
    enabled: bool,
    port: u16,
    allow_root: bool,
    password: String,
    allowed_users: Vec<String>,
}

impl VncConf {
    fn default_conf() -> Self {
        VncConf {
            enabled: false,
            port: 5900,
            allow_root: false,
            password: String::new(),
            allowed_users: Vec::new(),
        }
    }
}

// ── Config I/O ────────────────────────────────────────────────────────────────

fn load_conf() -> VncConf {
    let mut cfg = VncConf::default_conf();
    if let Some(v) = VNC_SETTINGS_SCHEMA.read_bool("config/enabled") {
        cfg.enabled = v;
    }
    if let Some(port) = VNC_SETTINGS_SCHEMA.read_i64("config/port") {
        if port > 0 && port <= u16::MAX as i64 {
            cfg.port = port as u16;
        }
    }
    if let Some(v) = VNC_SETTINGS_SCHEMA.read_bool("config/allow_root") {
        cfg.allow_root = v;
    }
    // The daemon owns the VNC secret. Settings intentionally shows an empty
    // field; entering a value replaces it through the privileged keyring API.
    if let Some(v) = VNC_SETTINGS_SCHEMA.read_string("config/allowed_users_csv") {
        for user in v.split(',') {
            let u = user.trim();
            if !u.is_empty() {
                cfg.allowed_users.push(String::from(u));
            }
        }
    }
    cfg
}

fn save_conf(cfg: &VncConf) {
    let _ = VNC_SETTINGS_SCHEMA.write_bool("config/enabled", cfg.enabled);
    let _ = VNC_SETTINGS_SCHEMA.write_i64("config/port", cfg.port as i64);
    let _ = VNC_SETTINGS_SCHEMA.write_bool("config/allow_root", cfg.allow_root);
    if !cfg.password.is_empty() {
        if let Ok(mut keyring) = libkeyring::Keyring::connect() {
            if keyring.store_for("vncd", "vnc/password", cfg.password.as_bytes()).is_ok() {
                let _ = VNC_SETTINGS_SCHEMA.write_string("config/password", "keyring:v1");
            }
        }
    }
    let mut users_csv = String::new();
    for (i, u) in cfg.allowed_users.iter().enumerate() {
        if i > 0 {
            users_csv.push(',');
        }
        users_csv.push_str(u);
    }
    let _ = VNC_SETTINGS_SCHEMA.write_string("config/allowed_users_csv", &users_csv);
}

/// Return `true` if `username` exists in the local user database.
fn user_exists(username: &str) -> bool {
    let mut buf = [0u8; 2048];
    let n = users::listusers(&mut buf);
    if n == 0 || n == u32::MAX {
        return false;
    }
    // Format from kernel: "uid:username\n" per line.
    let text = core::str::from_utf8(&buf[..n as usize]).unwrap_or("");
    for line in text.split('\n') {
        let parts: Vec<&str> = line.splitn(2, ':').collect();
        if parts.len() == 2 && parts[1].trim() == username {
            return true;
        }
    }
    false
}

// ── App state ─────────────────────────────────────────────────────────────────

struct AppState {
    cfg: VncConf,

    // ── UI handles ──
    toggle_enabled: ui::Toggle,
    toggle_root: ui::Toggle,
    port_field: ui::TextField,
    pw_field: ui::TextField,
    user_grid: ui::DataGrid,
    status_label: ui::Label,
    btn_remove: ui::Button,
}

anyos_std::global_app_state!(AppState);

// ── UI helpers ────────────────────────────────────────────────────────────────

/// Rebuild the user DataGrid from the current config.
fn refresh_user_grid() {
    let s = app();
    // Build row data and pass to set_data for a full refresh.
    let rows: Vec<Vec<&str>> = s
        .cfg
        .allowed_users
        .iter()
        .map(|u| {
            let mut v = Vec::new();
            v.push(u.as_str());
            v
        })
        .collect();
    s.user_grid.set_data(&rows);
    s.btn_remove.set_enabled(!s.cfg.allowed_users.is_empty());
}

fn read_form_into_cfg() {
    let s = app();

    s.cfg.enabled = s.toggle_enabled.get_state() != 0;
    s.cfg.allow_root = s.toggle_root.get_state() != 0;

    let mut buf = [0u8; 16];
    let n = s.port_field.get_text(&mut buf);
    if n > 0 && n != u32::MAX {
        if let Ok(text) = core::str::from_utf8(&buf[..n as usize]) {
            if let Ok(p) = text.trim().parse::<u16>() {
                if p > 0 {
                    s.cfg.port = p;
                }
            }
        }
    }

    let mut pw_buf = [0u8; 64];
    let pn = s.pw_field.get_text(&mut pw_buf);
    if pn > 0 && pn != u32::MAX {
        if let Ok(text) = core::str::from_utf8(&pw_buf[..pn as usize]) {
            let t = text.trim();
            if !t.is_empty() {
                s.cfg.password = String::from(t);
            }
        }
    }
}

fn apply() {
    read_form_into_cfg();
    save_conf(&app().cfg);

    // Signal running daemon to reload without restarting.
    let pipe = ipc::pipe_open(VNCD_PIPE);
    if pipe != 0 && pipe != u32::MAX {
        ipc::pipe_write(pipe, b"reload\n");
    }

    let s = app();
    let status = if s.cfg.enabled {
        format!(
            "{} {}",
            i18n::t("Saved. VNC enabled on port"),
            s.cfg.port
        )
    } else {
        String::from(i18n::t("Saved. VNC access disabled."))
    };
    s.status_label.set_text(&status);
}

// ── Add-user dialog (Finder-style non-blocking property window) ───────────────

/// Open a small dialog window to add a new allowed user.
///
/// The dialog is non-blocking: it registers its button handlers and returns
/// immediately. The user interacts with it as part of the normal event loop,
/// exactly like Finder property windows.
fn show_add_user_dialog() {
    let dlg = ui::Window::new_with_flags(
        i18n::t("Add Allowed User"),
        -1,
        -1,
        420,
        176,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let footer = form::footer(&dlg);
    let btn_ok = form::action(&footer, i18n::t("Add"), 110, ui::DOCK_RIGHT);
    form::primary(&btn_ok);
    let btn_cancel = form::action(&footer, i18n::t("Cancel"), 110, ui::DOCK_RIGHT);
    let page = form::page(&dlg);
    let (_, card) = form::section(&page, i18n::t("Account on this computer"));
    let input = form::field(&card, i18n::t("Username"), "", true);

    // OK: validate, add to list, close dialog.
    {
        let input_ref = input.clone();
        let dlg_ok = dlg.clone();
        btn_ok.on_click(move |_| {
            let mut buf = [0u8; 64];
            let n = input_ref.get_text(&mut buf);
            if n == 0 || n == u32::MAX {
                return;
            }
            let name = match core::str::from_utf8(&buf[..n as usize]) {
                Ok(t) => t.trim(),
                Err(_) => return,
            };
            if name.is_empty() {
                return;
            }

            dlg_ok.destroy();

            if !user_exists(name) {
                app().status_label.set_text(i18n::t("Error: user does not exist locally."));
                return;
            }
            let s = app();
            if s.cfg.allowed_users.iter().any(|u| u.as_str() == name) {
                s.status_label
                    .set_text(i18n::t("User already in list."));
                return;
            }
            s.cfg.allowed_users.push(String::from(name));
            s.status_label
                .set_text(i18n::t("User added."));
            refresh_user_grid();
        });
    }

    // Cancel: just close.
    {
        let dlg_cancel = dlg.clone();
        btn_cancel.on_click(move |_| {
            dlg_cancel.destroy();
        });
    }

    // Return immediately — dialog lives in the main event loop.
}

fn tool_button(bar: &ui::View, title: &str, width: u32, left: i32) -> ui::Button {
    let button = ui::Button::new(title);
    button.set_dock(ui::DOCK_LEFT);
    button.set_size(width, 28);
    button.set_margin(left, 8, 8, 10);
    bar.add(&button);
    button
}

// ── Main ──────────────────────────────────────────────────────────────────────

fn main() {
    if !ui::init() {
        println!("[VNC Settings] Failed to init libanyui");
        return;
    }
    i18n::init();
    let _ = VNC_SETTINGS_SCHEMA.register();

    let cfg = load_conf();

    // ── Window ───────────────────────────────────────────────────────────────
    let win = ui::Window::new(i18n::t("VNC Settings"), -1, -1, WIN_W, WIN_H);

    let footer = form::footer(&win);
    let btn_apply = form::action(&footer, i18n::t("Apply"), 110, ui::DOCK_RIGHT);
    form::primary(&btn_apply);
    let btn_cancel = form::action(&footer, i18n::t("Close"), 100, ui::DOCK_RIGHT);
    let status_label = form::status(&footer);

    let page = form::page(&win);
    let (_, server) = form::section(&page, i18n::t("Screen Sharing"));
    let toggle_enabled = form::toggle(&server, i18n::t("Allow VNC access"), cfg.enabled, false);
    let port_field = form::field(&server, i18n::t("Port"), "5900", false);
    port_field.set_text(&format!("{}", cfg.port));
    let pw_field = form::field(&server, i18n::t("Password"), i18n::t("Leave empty to keep the current one"), false);
    pw_field.set_password_mode(true);
    pw_field.set_text(&cfg.password);
    let toggle_root = form::toggle(&server, i18n::t("Allow sign-in as root"), cfg.allow_root, true);

    let (_, users) = form::section(&page, i18n::t("Allowed Users"));
    let user_grid = ui::DataGrid::new(400, 170);
    user_grid.set_dock(ui::DOCK_TOP);
    user_grid.set_margin(8, 8, 8, 0);
    user_grid.set_columns(&[ColumnDef::new(i18n::t("Username")).width(WIN_W - 80)]);
    user_grid.set_row_height(28);
    user_grid.set_selection_mode(ui::SELECTION_SINGLE);
    users.add(&user_grid);
    let tools = ui::View::new();
    tools.set_dock(ui::DOCK_TOP);
    tools.set_size(400, 46);
    users.add(&tools);
    let btn_add = tool_button(&tools, i18n::t("Add User..."), 170, 12);
    let btn_remove = tool_button(&tools, i18n::t("Remove"), 110, 0);
    btn_remove.set_enabled(!cfg.allowed_users.is_empty());
    form::note(&page, i18n::t("Only users with an account on this computer can be added."));

    // ── Initialize AppState ───────────────────────────────────────────────────
    unsafe {
        APP = Some(AppState {
            cfg,
            toggle_enabled,
            toggle_root,
            port_field,
            pw_field,
            user_grid,
            status_label,
            btn_remove,
        });
    }

    refresh_user_grid();

    // ── Event handlers ────────────────────────────────────────────────────────

    btn_apply.on_click(|_| apply());

    btn_cancel.on_click(|_| {
        anyos_std::process::exit(0);
    });

    btn_add.on_click(|_| {
        show_add_user_dialog();
    });

    btn_remove.on_click(|_| {
        let s = app();
        let sel = s.user_grid.selected_row();
        if sel != u32::MAX && (sel as usize) < s.cfg.allowed_users.len() {
            s.cfg.allowed_users.remove(sel as usize);
            s.status_label
                .set_text(i18n::t("User removed."));
            refresh_user_grid();
        }
    });

    ui::run();
}
