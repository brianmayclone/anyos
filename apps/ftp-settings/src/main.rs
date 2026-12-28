// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! FTP Settings — anyOS GUI for configuring the ftpd daemon.

#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::{format, i18n, ipc, net, println, process, String, Vec};
use libanyui_client as ui;
use libconf_schema::{
    default_bool, default_int, default_string, manifest, migration_copy, RegistryScope,
    ServiceSchema,
};
use ui::{form, ColumnDef};

/// The right to use the network, `CAP_NETWORK` of the kernel.
const NETWORK: u32 = 1 << 1;

// ── Constants ─────────────────────────────────────────────────────────────────

const FTPD_PIPE: &str = "ftpd";
const WIN_W: u32 = 520;
const WIN_H: u32 = 640;
const FTP_SETTINGS_DIRS: &[&str] = &["config"];
const FTP_SETTINGS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_bool("config/accept_connections", false),
    default_int("config/port", 21),
    default_bool("config/passive_mode", true),
    default_int("config/passive_port_min", 50_000),
    default_int("config/passive_port_max", 50_010),
    default_bool("config/allow_anonymous", false),
    default_string("config/anonymous_root", "/users/shared/ftp"),
    default_int("config/max_clients", 10),
    default_bool("config/chroot_users", true),
    default_string("config/shares_blob", "*:/users/shared/ftp:r\n"),
];
/// `config/enabled` belongs to `svc` and means "start the service". Before
/// version 2 it also meant "accept connections".
const FTP_SETTINGS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] =
    &[migration_copy(2, "config/enabled", "config/accept_connections")];
const FTP_SETTINGS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "services/ftpd",
    RegistryScope::System,
    2,
    FTP_SETTINGS_DIRS,
    FTP_SETTINGS_DEFAULTS,
    FTP_SETTINGS_MIGRATIONS,
);
const FTP_SETTINGS_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("ftp-settings", &FTP_SETTINGS_MANIFEST);

const MAX_SHARES: usize = 64;

// ── Config model ──────────────────────────────────────────────────────────────

#[derive(Clone)]
struct ShareEntry {
    user: String,
    path: String,
    can_read: bool,
    can_write: bool,
}

struct FtpConf {
    enabled: bool,
    port: u16,
    passive_mode: bool,
    passive_port_min: u16,
    passive_port_max: u16,
    allow_anonymous: bool,
    anonymous_root: String,
    max_clients: u16,
    chroot_users: bool,
    shares: Vec<ShareEntry>,
}

impl FtpConf {
    fn default_conf() -> Self {
        let mut cfg = FtpConf {
            enabled: false,
            port: 21,
            passive_mode: true,
            passive_port_min: 50000,
            passive_port_max: 51000,
            allow_anonymous: false,
            anonymous_root: String::from("/users/shared/ftp"),
            max_clients: 10,
            chroot_users: true,
            shares: Vec::new(),
        };
        cfg.shares.push(ShareEntry {
            user: String::from("*"),
            path: String::from("/users/shared/ftp"),
            can_read: true,
            can_write: false,
        });
        cfg
    }
}

// ── Config I/O ────────────────────────────────────────────────────────────────

fn load_conf() -> FtpConf {
    let mut cfg = FtpConf::default_conf();
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_bool("config/accept_connections") {
        cfg.enabled = v;
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_i64("config/port") {
        if v > 0 && v <= u16::MAX as i64 {
            cfg.port = v as u16;
        }
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_bool("config/passive_mode") {
        cfg.passive_mode = v;
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_i64("config/passive_port_min") {
        if v >= 0 && v <= u16::MAX as i64 {
            cfg.passive_port_min = v as u16;
        }
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_i64("config/passive_port_max") {
        if v >= 0 && v <= u16::MAX as i64 {
            cfg.passive_port_max = v as u16;
        }
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_bool("config/allow_anonymous") {
        cfg.allow_anonymous = v;
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_string("config/anonymous_root") {
        cfg.anonymous_root = v;
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_i64("config/max_clients") {
        if v > 0 && v <= u16::MAX as i64 {
            cfg.max_clients = v as u16;
        }
    }
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_bool("config/chroot_users") {
        cfg.chroot_users = v;
    }
    cfg.shares.clear();
    if let Some(v) = FTP_SETTINGS_SCHEMA.read_string("config/shares_blob") {
        for line in v.split('\n') {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(3, ':');
            let user = parts.next().unwrap_or("").trim();
            let path = parts.next().unwrap_or("").trim();
            let perms = parts.next().unwrap_or("").trim();
            if user.is_empty() || path.is_empty() {
                continue;
            }
            cfg.shares.push(ShareEntry {
                user: String::from(user),
                path: String::from(path),
                can_read: perms.contains('r') || perms.contains('R'),
                can_write: perms.contains('w') || perms.contains('W'),
            });
        }
    }
    cfg
}

/// Write every value. False when at least one of them could not be stored.
fn save_conf(cfg: &FtpConf) -> bool {
    let mut ok = true;
    ok &= FTP_SETTINGS_SCHEMA.write_bool("config/accept_connections", cfg.enabled).is_ok();
    if cfg.enabled {
        ok &= FTP_SETTINGS_SCHEMA.write_bool("config/enabled", true).is_ok();
    }
    ok &= FTP_SETTINGS_SCHEMA.write_i64("config/port", cfg.port as i64).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_bool("config/passive_mode", cfg.passive_mode).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_i64("config/passive_port_min", cfg.passive_port_min as i64).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_i64("config/passive_port_max", cfg.passive_port_max as i64).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_bool("config/allow_anonymous", cfg.allow_anonymous).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_string("config/anonymous_root", &cfg.anonymous_root).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_i64("config/max_clients", cfg.max_clients as i64).is_ok();
    ok &= FTP_SETTINGS_SCHEMA.write_bool("config/chroot_users", cfg.chroot_users).is_ok();

    let mut shares_out = String::new();
    for share in &cfg.shares {
        shares_out.push_str(&share.user);
        shares_out.push(':');
        shares_out.push_str(&share.path);
        shares_out.push(':');
        if share.can_read {
            shares_out.push('r');
        }
        if share.can_write {
            shares_out.push('w');
        }
        shares_out.push('\n');
    }
    ok & FTP_SETTINGS_SCHEMA
        .write_string("config/shares_blob", &shares_out)
        .is_ok()
}

// ── App state ─────────────────────────────────────────────────────────────────

struct AppState {
    cfg: FtpConf,
    toggle_enabled: ui::Toggle,
    port_field: ui::TextField,
    toggle_passive: ui::Toggle,
    pasv_min_field: ui::TextField,
    pasv_max_field: ui::TextField,
    toggle_anon: ui::Toggle,
    anon_root_field: ui::TextField,
    max_clients_field: ui::TextField,
    toggle_chroot: ui::Toggle,
    shares_grid: ui::DataGrid,
    btn_edit_share: ui::Button,
    btn_remove_share: ui::Button,
    status_label: ui::Label,
    /// The server got a second start since the last Apply.
    restarted: bool,
}

anyos_std::global_app_state!(AppState);

// ── Helpers ───────────────────────────────────────────────────────────────────

fn perm_str(can_read: bool, can_write: bool) -> &'static str {
    match (can_read, can_write) {
        (true, true) => i18n::t("Read and write"),
        (true, false) => i18n::t("Only read"),
        (false, true) => i18n::t("Write only"),
        _ => i18n::t("No access"),
    }
}

fn refresh_shares_grid() {
    let s = app();
    let rows: Vec<Vec<&str>> = s
        .cfg
        .shares
        .iter()
        .map(|sh| {
            let mut v: Vec<&str> = Vec::new();
            v.push(sh.user.as_str());
            v.push(sh.path.as_str());
            v.push(perm_str(sh.can_read, sh.can_write));
            v
        })
        .collect();
    s.shares_grid.set_data(&rows);
    let has = !s.cfg.shares.is_empty();
    s.btn_edit_share.set_enabled(has);
    s.btn_remove_share.set_enabled(has);
}

fn read_form_into_cfg() {
    let s = app();
    s.cfg.enabled = s.toggle_enabled.get_state() != 0;
    s.cfg.passive_mode = s.toggle_passive.get_state() != 0;
    s.cfg.allow_anonymous = s.toggle_anon.get_state() != 0;
    s.cfg.chroot_users = s.toggle_chroot.get_state() != 0;

    let mut buf = [0u8; 16];

    let n = s.port_field.get_text(&mut buf);
    if n > 0 && n != u32::MAX {
        if let Ok(t) = core::str::from_utf8(&buf[..n as usize]) {
            if let Ok(p) = t.trim().parse::<u16>() {
                if p > 0 {
                    s.cfg.port = p;
                }
            }
        }
    }

    let n = s.pasv_min_field.get_text(&mut buf);
    if n > 0 && n != u32::MAX {
        if let Ok(t) = core::str::from_utf8(&buf[..n as usize]) {
            if let Ok(p) = t.trim().parse::<u16>() {
                s.cfg.passive_port_min = p;
            }
        }
    }

    let n = s.pasv_max_field.get_text(&mut buf);
    if n > 0 && n != u32::MAX {
        if let Ok(t) = core::str::from_utf8(&buf[..n as usize]) {
            if let Ok(p) = t.trim().parse::<u16>() {
                s.cfg.passive_port_max = p;
            }
        }
    }

    let n = s.max_clients_field.get_text(&mut buf);
    if n > 0 && n != u32::MAX {
        if let Ok(t) = core::str::from_utf8(&buf[..n as usize]) {
            if let Ok(p) = t.trim().parse::<u16>() {
                if p > 0 {
                    s.cfg.max_clients = p;
                }
            }
        }
    }

    let mut path_buf = [0u8; 256];
    let n = s.anon_root_field.get_text(&mut path_buf);
    if n > 0 && n != u32::MAX {
        if let Ok(t) = core::str::from_utf8(&path_buf[..n as usize]) {
            let t = t.trim();
            if !t.is_empty() {
                s.cfg.anonymous_root = String::from(t);
            }
        }
    }
}

fn apply() {
    read_form_into_cfg();
    let ok = save_conf(&app().cfg);

    // A running daemon reloads its settings.
    let pipe = ipc::pipe_open(FTPD_PIPE);
    if pipe != 0 && pipe != u32::MAX {
        ipc::pipe_write(pipe, b"reload\n");
    }
    // Allowing access starts the daemon; `svc` leaves a running one alone. The
    // pipe says nothing about that, it outlives a stopped daemon.
    if ok && app().cfg.enabled {
        app().restarted = false;
        svc("start");
    }

    let status = &app().status_label;
    if !ok {
        status.set_text(i18n::t("Error: could not save config."));
    } else if app().cfg.enabled {
        status.set_text(i18n::t("Saved. Starting the server ..."));
        show_state(true);
    } else {
        status.set_text(i18n::t("Saved. FTP server disabled."));
    }
}

fn svc(action: &str) {
    let tid = process::spawn("/System/bin/svc", &format!("svc {} ftpd", action));
    if tid != 0 && tid != u32::MAX {
        let _ = process::detach(tid);
    }
}

/// Tell whether the server really accepts connections. A new start takes a
/// moment.
fn show_state(saved: bool) {
    let port = app().cfg.port;
    form::until(
        if saved { 6 } else { 1 },
        move || net::program_listens("ftpd", port),
        move |reached| {
            let s = app();
            if !s.cfg.enabled || s.cfg.port != port {
                return; // changed again meanwhile
            }
            if reached {
                let text = i18n::t(if saved { "Saved. FTP server enabled on port" } else { "FTP active on port" });
                s.status_label.set_text(&format!("{} {}", text, port));
                return;
            }
            // Its server has the rights of this program, also when it was started
            // before the user allowed the network here.
            let allowed = process::get_capabilities() & NETWORK != 0;
            if saved && allowed && !s.restarted {
                s.restarted = true;
                svc("restart");
                show_state(true);
                return;
            }
            s.status_label.set_text(i18n::t("FTP is not reachable."));
            if saved && !allowed {
                let reason = i18n::t("This program is not allowed to use the network, so its server accepts no connections. Allow “Internet & Network” for it in Settings under Apps, then open it again.");
                ui::MessageBox::show(ui::MessageBoxType::Warning, reason, Some(i18n::t("OK")));
            } else if saved {
                let reason = i18n::tf("Your settings are saved, but the FTP server does not accept connections on port {}. Another program may already use this port.", &[&port]);
                ui::MessageBox::show(ui::MessageBoxType::Warning, &reason, Some(i18n::t("OK")));
            }
        },
    );
}

// ── Add/Edit Share Dialog ─────────────────────────────────────────────────────

/// edit_idx: None = add new share, Some(i) = edit share at index i
fn show_share_dialog(edit_idx: Option<usize>) {
    let title = if edit_idx.is_some() {
        i18n::t("Edit Share")
    } else {
        i18n::t("Add Share")
    };
    let dlg = ui::Window::new_with_flags(
        title,
        -1,
        -1,
        460,
        330,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );

    // Pre-fill values from existing share when editing
    let (init_user, init_path, init_read, init_write) = if let Some(idx) = edit_idx {
        let s = app();
        if idx < s.cfg.shares.len() {
            let sh = &s.cfg.shares[idx];
            (sh.user.clone(), sh.path.clone(), sh.can_read, sh.can_write)
        } else {
            (String::from("*"), String::new(), true, false)
        }
    } else {
        (String::from("*"), String::new(), true, false)
    };

    let footer = form::footer(&dlg);
    let btn_ok = form::action(&footer, i18n::t("Save"), 110, ui::DOCK_RIGHT);
    form::primary(&btn_ok);
    let btn_cancel = form::action(&footer, i18n::t("Cancel"), 110, ui::DOCK_RIGHT);
    let page = form::page(&dlg);
    let (_, card) = form::section(&page, i18n::t("Shared Directory"));
    let user_field = form::field(&card, i18n::t("User"), "", false);
    user_field.set_text(&init_user);
    let path_field = form::field(&card, i18n::t("Path"), "", false);
    path_field.set_text(&init_path);
    let chk_read = form::toggle(&card, i18n::t("Allow reading"), init_read, false);
    let chk_write = form::toggle(&card, i18n::t("Allow writing"), init_write, true);
    form::note(&page, i18n::t("An asterisk (*) as the user stands for everyone."));

    {
        let user_ref = user_field.clone();
        let path_ref = path_field.clone();
        let chk_r = chk_read.clone();
        let chk_w = chk_write.clone();
        let dlg_ok = dlg.clone();
        let confirm = move || {
            let mut ubuf = [0u8; 64];
            let un = user_ref.get_text(&mut ubuf);
            let mut pbuf = [0u8; 256];
            let pn = path_ref.get_text(&mut pbuf);

            if un == 0 || un == u32::MAX || pn == 0 || pn == u32::MAX {
                return;
            }
            let user_str = match core::str::from_utf8(&ubuf[..un as usize]) {
                Ok(s) => s.trim(),
                Err(_) => return,
            };
            let path_str = match core::str::from_utf8(&pbuf[..pn as usize]) {
                Ok(s) => s.trim(),
                Err(_) => return,
            };
            if user_str.is_empty() || path_str.is_empty() {
                return;
            }

            // Read checkbox states BEFORE destroying the dialog
            let can_read = chk_r.get_state() != 0;
            let can_write = chk_w.get_state() != 0;

            let user_owned = String::from(user_str);
            let path_owned = String::from(path_str);

            dlg_ok.destroy();

            let s = app();
            if let Some(idx) = edit_idx {
                // Edit existing share
                if idx < s.cfg.shares.len() {
                    s.cfg.shares[idx] = ShareEntry {
                        user: user_owned,
                        path: path_owned,
                        can_read,
                        can_write,
                    };
                    s.status_label
                        .set_text(i18n::t("Share updated."));
                }
            } else {
                // Add new share
                if s.cfg.shares.len() >= MAX_SHARES {
                    s.status_label.set_text(i18n::t("Error: maximum number of shares reached."));
                    return;
                }
                s.cfg.shares.push(ShareEntry {
                    user: user_owned,
                    path: path_owned,
                    can_read,
                    can_write,
                });
                s.status_label
                    .set_text(i18n::t("Share added."));
            }
            refresh_shares_grid();
        };
        let submit = [confirm.clone(), confirm.clone()];
        btn_ok.on_click(move |_| confirm());
        for (field, submit) in [&user_field, &path_field].into_iter().zip(submit) {
            field.on_submit(move |_| submit());
        }
        path_field.focus();
    }

    {
        let dlg_cancel = dlg.clone();
        btn_cancel.on_click(move |_| {
            dlg_cancel.destroy();
        });
    }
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
        println!("[FTP Settings] Failed to init libanyui");
        return;
    }
    i18n::init();
    let _ = FTP_SETTINGS_SCHEMA.register();

    let cfg = load_conf();

    let win = ui::Window::new(i18n::t("FTP Settings"), -1, -1, WIN_W, WIN_H);
    win.set_min_size(440, 320);

    let footer = form::footer(&win);
    let btn_apply = form::action(&footer, i18n::t("Apply"), 110, ui::DOCK_RIGHT);
    form::primary(&btn_apply);
    let btn_cancel = form::action(&footer, i18n::t("Close"), 100, ui::DOCK_RIGHT);
    let status_label = form::status(&footer);

    let page = form::page(&win);
    let (_, server) = form::section(&page, i18n::t("FTP Server"));
    let toggle_enabled = form::toggle(&server, i18n::t("Allow FTP access"), cfg.enabled, false);
    let port_field = form::field(&server, i18n::t("Port"), "21", false);
    port_field.set_text(&format!("{}", cfg.port));
    let max_clients_field = form::field(&server, i18n::t("Max Clients"), "10", true);
    max_clients_field.set_text(&format!("{}", cfg.max_clients));

    let (_, passive) = form::section(&page, i18n::t("Passive Mode"));
    let toggle_passive =
        form::toggle(&passive, i18n::t("Allow passive connections"), cfg.passive_mode, false);
    let pasv_min_field = form::field(&passive, i18n::t("First Port"), "", false);
    pasv_min_field.set_text(&format!("{}", cfg.passive_port_min));
    let pasv_max_field = form::field(&passive, i18n::t("Last Port"), "", true);
    pasv_max_field.set_text(&format!("{}", cfg.passive_port_max));

    let (_, access) = form::section(&page, i18n::t("Access"));
    let toggle_chroot =
        form::toggle(&access, i18n::t("Keep users inside their share"), cfg.chroot_users, false);
    let toggle_anon =
        form::toggle(&access, i18n::t("Allow anonymous sign-in"), cfg.allow_anonymous, false);
    let anon_root_field = form::field(&access, i18n::t("Anonymous Folder"), "", true);
    anon_root_field.set_text(&cfg.anonymous_root);

    let (_, shares) = form::section(&page, i18n::t("Shared Directories"));
    let shares_grid = ui::DataGrid::new(400, 170);
    shares_grid.set_dock(ui::DOCK_TOP);
    shares_grid.set_margin(8, 8, 8, 0);
    shares_grid.set_columns(&[
        ColumnDef::new(i18n::t("User")).width(120),
        ColumnDef::new(i18n::t("Path")).width(WIN_W - 350).fill(),
        ColumnDef::new(i18n::t("Access")).width(140),
    ]);
    shares_grid.set_row_height(28);
    shares_grid.set_selection_mode(ui::SELECTION_SINGLE);
    shares.add(&shares_grid);
    let tools = ui::View::new();
    tools.set_dock(ui::DOCK_TOP);
    tools.set_size(400, 46);
    shares.add(&tools);
    let btn_add_share = tool_button(&tools, i18n::t("Add Share..."), 180, 12);
    let btn_edit_share = tool_button(&tools, i18n::t("Edit..."), 120, 0);
    let btn_remove_share = tool_button(&tools, i18n::t("Remove"), 110, 0);

    // ── Initialize AppState ───────────────────────────────────────────────────
    unsafe {
        APP = Some(AppState {
            cfg,
            toggle_enabled,
            port_field,
            toggle_passive,
            pasv_min_field,
            pasv_max_field,
            toggle_anon,
            anon_root_field,
            max_clients_field,
            toggle_chroot,
            shares_grid,
            btn_edit_share,
            btn_remove_share,
            status_label,
            restarted: false,
        });
    }

    refresh_shares_grid();

    if app().cfg.enabled {
        show_state(false);
    }

    // ── Event handlers ────────────────────────────────────────────────────────
    btn_apply.on_click(|_| apply());

    btn_cancel.on_click(|_| {
        anyos_std::process::exit(0);
    });

    btn_add_share.on_click(|_| {
        show_share_dialog(None);
    });

    btn_edit_share.on_click(|_| {
        let sel = app().shares_grid.selected_row();
        if sel != u32::MAX && (sel as usize) < app().cfg.shares.len() {
            show_share_dialog(Some(sel as usize));
        }
    });

    // Doppelklick oder Enter auf Grid-Zeile öffnet Edit-Dialog
    app().shares_grid.on_submit(|e| {
        let idx = e.index as usize;
        if idx < app().cfg.shares.len() {
            show_share_dialog(Some(idx));
        }
    });

    btn_remove_share.on_click(|_| {
        let s = app();
        let sel = s.shares_grid.selected_row();
        if sel != u32::MAX && (sel as usize) < s.cfg.shares.len() {
            s.cfg.shares.remove(sel as usize);
            s.status_label
                .set_text(i18n::t("Share removed."));
            refresh_shares_grid();
        }
    });

    ui::run();
}
