//! SMB connections run on a worker. Secrets remain outside settings files.
use crate::gfx::{Fb, FONT_BOLD, FONT_REG};
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{
    drive_rules,
    page_sonar::header,
    util::{Lock, Pool},
    App, TF_DRIVE_MOUNT, TF_DRIVE_SOURCE,
};
use anyos_std::{format, String, Vec};
pub struct DrivePage {
    pub remember: bool,
    remote_remember: bool,
    pub autoconnect: bool,
    pool: Pool,
    initialized: bool,
    saved_page: usize,
    share_page: usize,
    view: u8,
}
impl DrivePage {
    pub fn new() -> Self {
        Self {
            remember: false,
            remote_remember: false,
            autoconnect: false,
            pool: Pool::new(),
            initialized: false,
            saved_page: 0,
            share_page: 0,
            view: 0,
        }
    }
}
const MAX_DEFINITIONS_BYTES: usize = 128 * 1024;
struct Job {
    source: String,
    target: String,
    login: String,
    password: Vec<u8>,
    remember: bool,
    unmount: bool,
    warning: bool,
    discover: bool,
    autoconnect: bool,
}
struct State {
    job: Option<Job>,
    status: String,
    active: String,
    rows: Vec<(String, u64, u64, u64)>,
    saved: Vec<anyos_std::json::Value>,
    shares: Vec<String>,
    busy: bool,
}
static STATE: Lock<State> = Lock::new(State {
    job: None,
    status: String::new(),
    active: String::new(),
    rows: Vec::new(),
    saved: Vec::new(),
    shares: Vec::new(),
    busy: false,
});
// Names resolved by the current discovery round; no lookup is needed when drawing.
static SERVER_NAMES: Lock<Vec<(String, core::net::IpAddr)>> = Lock::new(Vec::new());

fn record_server_name(host: &str, ip: core::net::IpAddr) {
    if host.parse::<core::net::IpAddr>().is_ok() {
        return;
    }
    let mut names = SERVER_NAMES.lock();
    if let Some(entry) = names.iter_mut().find(|entry| entry.0.eq_ignore_ascii_case(host)) {
        entry.1 = ip;
    } else if names.len() < 2048 {
        names.push((host.into(), ip));
    }
}

fn endpoint(source: &str, link: &str) -> crate::drive_endpoint::Endpoint {
    let mut endpoint = crate::drive_endpoint::parse(source);
    {
        let names = SERVER_NAMES.lock();
        if endpoint.ip.is_none() && !endpoint.name.is_empty() {
            endpoint.ip = names.iter().find(|(name, _)| name.eq_ignore_ascii_case(&endpoint.name))
                .map(|(_, ip)| *ip);
        }
        if endpoint.name.is_empty() {
            if let Some((name, _)) = names.iter().find(|(_, ip)| Some(*ip) == endpoint.ip) {
                endpoint.name = name.clone();
            }
        }
    }
    let inventory = crate::scan::ST.lock();
    if let Some(ip) = endpoint.ip {
        let mut devices = inventory.devices.iter().filter(|d| d.link == link);
        let device = devices.clone().find(|d| d.ip == ip)
            .or_else(|| devices.find(|d| d.addresses.iter().any(|a| a.target.ip == ip)));
        if let Some(device) = device {
            if !device.alias.is_empty() {
                endpoint.name = device.alias.clone();
            } else if !device.name.is_empty() {
                endpoint.name = device.name.clone();
            }
        }
    } else if !endpoint.name.is_empty() {
        let mut matches = inventory.devices.iter().filter(|d|
            d.link == link && !d.name.is_empty() && d.name.eq_ignore_ascii_case(&endpoint.name));
        if let Some(device) = matches.next() {
            if matches.next().is_none() {
                endpoint.ip = Some(device.ip);
            }
        }
    }
    endpoint
}

pub fn mount(app: &mut App) {
    start(app, 0)
}
pub fn unmount(app: &mut App) {
    start(app, 1)
}
pub fn refresh(app: &mut App) {
    app.drives.pool.reap();
    let mut s = STATE.lock();
    if s.busy {
        return;
    }
    s.busy = true;
    drop(s);
    if !app.drives.pool.spawn(refresh_worker, "sonar-mounts") {
        STATE.lock().busy = false;
    }
}
fn refresh_worker() {
    refresh_rows();
    STATE.lock().busy = false;
}
fn refresh_rows() {
    let mut rows = Vec::new();
    let mut buf = [0u8; 16384];
    let n = anyos_std::fs::list_mounts(&mut buf) as usize;
    if n <= buf.len() {
        for line in core::str::from_utf8(&buf[..n]).unwrap_or("").lines() {
            let mut parts = line.split('\t');
            let path = parts.next().unwrap_or("");
            let kind = parts.next().unwrap_or("");
            if kind.eq_ignore_ascii_case("smb")
                || path.starts_with("/Volumes/SMB-private-")
                || path.starts_with("/mnt/")
            {
                if let Some(s) = anyos_std::fs::statfs(path) {
                    rows.push((
                        String::from(path),
                        s.total_bytes,
                        s.used_bytes,
                        s.free_bytes,
                    ));
                }
            }
        }
    }
    let saved = definitions();
    let mut s = STATE.lock();
    s.rows = rows;
    s.saved = saved;
}

pub fn discover(app: &mut App) {
    app.drives.view = 1;
    app.drives.share_page = 0;
    start(app, 2)
}
fn start(app: &mut App, operation: u8) {
    let source = app.field_text(TF_DRIVE_SOURCE);
    let remote = remote_source(&source);
    if remote && operation != 1 {app.drives.view=1;app.drives.share_page=0;}
    let unmount = operation == 1;
    if !remote && app.drives.autoconnect && !app.field_text(crate::TF_DRIVE_USER).is_empty() {
        app.drives.remember = true;
    }
    app.drives.pool.reap();
    let mut s = STATE.lock();
    if s.busy {
        return;
    }
    let mut secret = [0u8; 1025];
    let count = app.tf[crate::TF_DRIVE_PASSWORD].get_text(&mut secret) as usize;
    if count >= 1024 {
        secret.fill(0);
        s.status = "Password too long (at most 1023 bytes)".into();
        return;
    }
    let password = secret[..count].to_vec();
    secret.fill(0);
    let target = if unmount && !s.active.is_empty() {
        s.active.clone()
    } else {
        app.field_text(TF_DRIVE_MOUNT)
    };
    s.job = Some(Job {
        source,
        target,
        login: app.field_text(crate::TF_DRIVE_USER),
        password,
        remember: if remote { app.drives.remote_remember } else { app.drives.remember },
        unmount,
        warning: false,
        discover: operation == 2,
        autoconnect: !remote && app.drives.autoconnect,
    });
    s.busy = true;
    s.status = "Working on the connection …".into();
    drop(s);
    app.tf[crate::TF_DRIVE_PASSWORD].set_text("");
    if !app.drives.pool.spawn(worker, "sonar-smb") {
        let mut s = STATE.lock();
        if let Some(mut job) = s.job.take() {
            job.password.fill(0);
        }
        s.busy = false;
        s.status = "The worker could not be started".into();
    }
}
fn worker() {
    let Some(mut job) = STATE.lock().job.take() else {
        return;
    };
    if remote_source(&job.source) && !job.unmount && (!block_source(&job.source) || job.discover) {
        remote_inspect(&mut job);
        job.password.fill(0);
        return;
    }
    let result = if job.discover {
        enumerate(&mut job)
    } else {
        connect(&mut job)
    };
    let persistence_error = if result.is_ok() && !job.unmount && !job.discover && !block_source(&job.source) {
        save_definition(&job).err()
    } else {
        None
    };
    job.password.fill(0);
    refresh_rows();
    let mut s = STATE.lock();
    s.busy = false;
    match result {
        Ok(path) => {
            s.status = if job.discover {
                "Shares loaded".into()
            } else if job.unmount {
                "Network drive disconnected".into()
            } else {
                tr!("Connected at {}", path)
            };
            if let Some(error) = persistence_error {
                s.status.push_str(" · ");
                s.status.push_str(error);
            }
            if job.warning {
                s.status.push_str(
                    " · password and automatic sign-in not saved (check the keyring)",
                );
            }
            if !job.discover {
                s.active = path;
            }
        }
        Err(e) => s.status = e.into(),
    }
}
fn connect(job: &mut Job) -> Result<String, &'static str> {
    if !job.unmount && job.source.starts_with("nfs://") { return Err("NFS export found. An NFS mount driver is not available yet."); }
    if job.unmount {
        if !(job.target.starts_with("/Volumes/SMB-private-")
            || drive_rules::mountpoint(&job.target).is_ok())
        {
            return Err("Invalid mount point");
        }
        return if anyos_std::fs::umount(&job.target) == 0 {
            Ok(String::new())
        } else {
            Err("Disconnecting failed. Close open files.")
        };
    }
    if block_source(&job.source) {
        let target=drive_rules::mountpoint(&job.target)?;
        if !job.login.is_empty() || !job.password.is_empty(){return Err("Storage sign-in currently works without user and password; remove the sign-in data");}
        let _=anyos_std::fs::mkdir("/mnt");let _=anyos_std::fs::mkdir(&target);
        let kind=if job.source.starts_with("iscsi://"){9}else{10};
        return if anyos_std::fs::mount(&target,&job.source,kind)==0{Ok(target)}else{Err("Storage mount failed. Check target, LUN/namespace, partition and file system.")};
    }
    if job.source.trim().is_empty() {
        load_definition(job)?;
    }
    let source = drive_rules::source(&job.source)?;
    let mut parts = source[2..].split('/');
    let host = parts.next().unwrap();
    let share = parts.next().unwrap();
    if job.login.trim().is_empty() {
        let target = drive_rules::mountpoint(&job.target)?;
        let _ = anyos_std::fs::mkdir("/mnt");
        let _ = anyos_std::fs::mkdir(&target);
        let ip = crate::util::resolve(host).ok_or("Server not resolvable")?;
        let numeric = format!("//{}.{}.{}.{}/{}", ip[0], ip[1], ip[2], ip[3], share);
        return if anyos_std::fs::mount(&target, &numeric, 5) == 0 {
            Ok(target)
        } else {
            Err("Guest connection failed. Check server, share and guest access.")
        };
    }
    let ip = crate::util::resolve(host).ok_or("The server has no reachable IPv4 address")?;
    let key = credential_key(host, share, &job.login);
    if job.password.is_empty() {
        job.password = load_credential(host, share, &job.login)
            .map_err(|_| "Enter the password; saved sign-in data is not available")?;
    }
    if job.password.contains(&0) || job.login.contains('\0') {
        return Err("The sign-in data contains invalid characters");
    }
    let nonce = (anyos_std::process::getpid() as u64) << 32 | crate::util::now_ms() as u64;
    let mut request = Vec::new();
    request.extend_from_slice(&nonce.to_le_bytes());
    request.extend_from_slice(&ip);
    for part in [host.as_bytes(), share.as_bytes(), job.login.as_bytes()] {
        request.extend_from_slice(part);
        request.push(0);
    }
    request.extend_from_slice(&job.password);
    let result = anyos_std::fs::mount_private_smb(&request);
    request.fill(0);
    if result != 0 {
        return Err("Sign-in failed. Check address, share and sign-in data.");
    }
    if job.remember || job.autoconnect {
        if libkeyring::Keyring::connect()
            .and_then(|mut k| k.store(&key, &job.password))
            .is_err()
        {
            job.warning = true;
            job.autoconnect = false;
        }
    }
    Ok(format!(
        "/Volumes/SMB-private-{}-{:016x}",
        anyos_std::process::getuid(),
        nonce
    ))
}
pub fn draw(app: &mut App, area: Rect) {
    app.drives.pool.reap();
    if !app.drives.initialized {
        app.drives.initialized = true;
        refresh(app);
    }
    let body = header(
        app,
        area,
        "Network drives",
        "Find network storage · connect SMB, iSCSI and NVMe/TCP",
    );
    // Room for the caption above the first field.
    let body = Rect::new(body.x, body.y + 14, body.w, body.h - 14);
    let field_w = body.w.min(450);
    let start_w = (Fb::text_w("Search network", 13, FONT_BOLD) + 28).max(140);
    let search_w=(body.w-start_w-120).max(120).min(450);
    app.want_field(crate::TF_DRIVE_SEARCH, Rect::new(body.x, body.y, search_w, 34), "Search targets: 192.168.1.1-254, server or CIDR");
    ui::button(&mut app.ui, Rect::new(body.x + search_w + 10, body.y, start_w, 34), "Search network", Act::DriveScan, BtnStyle::Primary, !STATE.lock().busy);
    ui::button(&mut app.ui, Rect::new(body.x + search_w + start_w + 20, body.y, 90, 34), "Stop", Act::DriveScanStop, BtnStyle::Secondary, STATE.lock().busy);
    crate::book::draw_row(app, body.x, body.y + 40, body.w, crate::book::K_DRIVES);
    let top = 64 + crate::book::ROW_H;
    let body = Rect::new(body.x, body.y + top, body.w, body.h - top);
    for (index, offset, hint) in [
        (TF_DRIVE_SOURCE, 0, "Share or service URL"),
        (TF_DRIVE_MOUNT, 60, "Local mount point (/mnt/name)"),
    ] {
        app.want_field(index, Rect::new(body.x, body.y + offset, field_w, 34), hint);
    }
    let credential_w = (body.w.min(600) - 10) / 2;
    app.want_field(
        crate::TF_DRIVE_USER,
        Rect::new(body.x, body.y + 120, credential_w, 34),
        "User (empty = guest)",
    );
    app.want_field(
        crate::TF_DRIVE_PASSWORD,
        Rect::new(body.x + credential_w + 10, body.y + 120, credential_w, 34),
        "Password (empty = from the keyring)",
    );
    let selected_source = app.field_text(TF_DRIVE_SOURCE);
    let remote_selected = remote_source(&selected_source);
    let remember_available = remember_supported(&selected_source);
    let remember = if remote_selected { app.drives.remote_remember } else { app.drives.remember };
    let s = STATE.lock();
    ui::button(
        &mut app.ui,
        Rect::new(body.x + field_w + 10, body.y + 60, 140, 34),
        "Choose folder…",
        Act::DriveChoosePath,
        BtnStyle::Secondary,
        !s.busy,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x + field_w + 10, body.y, 140, 34),
        if block_source(&selected_source){"Check target"}else{"Find shares"},
        Act::DriveDiscover,
        BtnStyle::Secondary,
        !s.busy,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x + 280, body.y + 172, 120, 36),
        "Refresh",
        Act::DriveRefresh,
        BtnStyle::Secondary,
        !s.busy,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x + 410, body.y + 172, 100, 36),
        "Finder",
        Act::DriveOpen,
        BtnStyle::Secondary,
        !s.active.is_empty(),
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x, body.y + 172, 140, 36),
        if remote_selected && !block_source(&selected_source) {"Check service"} else {"Connect"},
        Act::DriveMount,
        BtnStyle::Primary,
        !s.busy,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x + 150, body.y + 172, 120, 36),
        "Disconnect",
        Act::DriveUnmount,
        BtnStyle::Secondary,
        !s.busy,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x, body.y + 218, field_w / 2 - 4, 34),
        if !remember_available {"Remember password (not available)"} else if remember {
            "Remember password: on"
        } else {
            "Remember password: off"
        },
        Act::DriveRemember,
        BtnStyle::Secondary,
        !s.busy && remember_available,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x + field_w / 2 + 4, body.y + 218, field_w / 2 - 4, 34),
        if remote_selected {"Automatic sign-in (SMB)"} else if app.drives.autoconnect {
            "At login: on"
        } else {
            "At login: off"
        },
        Act::DriveAuto,
        BtnStyle::Secondary,
        !s.busy && !remote_selected,
    );
    let fb = &mut app.ui.fb;
    fb.text_fit(
        body.x,
        body.y + 266,
        13,
        FONT_REG,
        ui::TEXT,
        &s.status,
        body.w,
    );
    fb.text_fit(
        body.x,
        body.y + 292,
        12,
        FONT_REG,
        ui::TEXT_DIM,
        "An empty address connects the last drive. Connecting at login can be set for each connection.",
        body.w,
    );
    let mut y = body.y + 324;
    for (view, label) in [
        (0, "Saved"),
        (1, "Shares"),
        (2, "Connected"),
        (3, "Server"),
    ] {
        ui::button(
            &mut app.ui,
            Rect::new(body.x + view as i32 * 112, y, 106, 28),
            label,
            Act::DriveView(view),
            BtnStyle::Secondary,
            true,
        );
    }
    y += 34;
    let view = app.drives.view;
    let row_width = if view == 0 { (body.w - 104).max(100) } else { body.w };
    let candidates = if view == 3 { servers() } else { Vec::new() };
    let link = if view == 1 && !s.shares.is_empty() { crate::util::active_link() } else { String::new() };
    let len = match view {
        0 => s.saved.len(),
        1 => s.shares.len(),
        2 => s.rows.len(),
        _ => candidates.len(),
    };
    let header_h = 24;
    let row_h = 30;
    let per = ((body.bottom() - y - 34 - header_h) / row_h).max(1) as usize;
    let page = app.drives.share_page.min(len.saturating_sub(1) / per);
    app.drives.share_page = page;
    ui::button(
        &mut app.ui,
        Rect::new(body.x, y, 100, 28),
        "Back",
        Act::DriveSharePage(-1),
        BtnStyle::Secondary,
        page > 0,
    );
    ui::button(
        &mut app.ui,
        Rect::new(body.x + 110, y, 100, 28),
        "More",
        Act::DriveSharePage(1),
        BtnStyle::Secondary,
        (page + 1) * per < len,
    );
    app.ui.fb.text_fit(
        body.x + 226, y + 8, 12, FONT_REG, ui::TEXT_DIM,
        &tr!("{} entries", len), body.w - 226,
    );
    y += 34;

    // Use the same widths for the header and each row, including when resized.
    let (headers, percentages): (&[&str], &[i32]) = match view {
        0 => (&["SHARE", "USER", "MOUNT POINT"], &[40, 25, 35]),
        1 => (&["PROTOCOL", "SERVER IP", "NAME", "PORT", "ADDRESS / SHARE", "STATUS"],
              &[13, 21, 13, 9, 25, 19]),
        2 => (&["MOUNT POINT", "USED", "FREE (MiB)", "TOTAL (MiB)"], &[49, 13, 19, 19]),
        _ => (&["SERVER", "FILE SERVICES"], &[38, 62]),
    };
    let widths: Vec<i32> = percentages.iter().map(|p| row_width * p / 100).collect();
    let mut x = body.x + 8;
    for (label, width) in headers.iter().zip(&widths) {
        app.ui.fb.text_fit(x, y + 4, 11, FONT_BOLD, ui::TEXT_FAINT, label, *width - 16);
        x += width;
    }
    app.ui.fb.hline(body.x, y + header_h - 3, row_width, ui::GRID, 95);
    y += header_h;
    for (vi, index) in (page * per..len).take(per).enumerate() {
        let r = Rect::new(body.x, y, row_width, row_h - 2);
        match view {
            0 => {
                let saved = &s.saved[index];
                let source = saved["source"].as_str().unwrap_or("");
                let account = saved["account"].as_str().unwrap_or("");
                let mount = saved["mountpoint"].as_str().unwrap_or("");
                let cells = [source, if account.is_empty() { "Guest" } else { account }, mount];
                list_row(&mut app.ui, r, &cells, &widths, &[], Act::DriveSaved(index), vi,
                    source == selected_source.as_str(), !s.busy);
                ui::button(
                    &mut app.ui,
                    Rect::new(body.x + row_width + 8, y, 90, 28),
                    "Remove",
                    Act::DriveForget(index),
                    BtnStyle::Secondary,
                    !s.busy,
                );
            }
            1 => {
                let source = &s.shares[index];
                let (protocol, status) = share_columns(source);
                let server = endpoint(source, &link);
                let ip = server.ip.map(|ip| format!("{}", ip));
                let port = server.port.map(|port| format!("{}", port));
                let name = if server.name.is_empty() { "—" } else { &server.name };
                let cells = [protocol, ip.as_deref().unwrap_or("—"), name,
                    port.as_deref().unwrap_or("—"), source.as_str(), status];
                let links = [None, server.ip.map(Act::DriveDevice), None,
                    server.ip.zip(server.port).map(|(ip, port)| Act::DrivePort(ip, port))];
                list_row(&mut app.ui, r, &cells, &widths, &links,
                    Act::DriveShare(index), vi, *source == selected_source, !s.busy);
            }
            2 => {
                let (path, total, used, free) = &s.rows[index];
                let percent = format!("{} %", drive_rules::used_percent(*total, *used));
                let free = format!("{}", free / 1048576);
                let total = format!("{}", total / 1048576);
                list_row(&mut app.ui, r, &[path.as_str(), &percent, &free, &total], &widths, &[],
                    Act::DriveMounted(index), vi, *path == s.active, !s.busy);
            }
            _ => {
                let (source, services) = &candidates[index];
                list_row(&mut app.ui, r, &[source.trim_start_matches("//"), services.as_str()], &widths, &[],
                    Act::DriveServer(index), vi, *source == selected_source, !s.busy);
            }
        }
        y += row_h;
    }
    if len == 0 {
        app.ui.fb.text_center(body.x + body.w / 2, y + 12, 13, FONT_REG,
            ui::TEXT_FAINT, "No entries");
    }

}

/// Alternating rows with the same selection and hover states as Sonar/Traceroute.
fn list_row(
    ui: &mut ui::Ui, r: Rect, cells: &[&str], widths: &[i32], links: &[Option<Act>], action: Act,
    index: usize, selected: bool, enabled: bool,
) {
    let hovered = enabled && ui.hovered(&r);
    let fb = &mut ui.fb;
    if selected {
        fb.rrect(r.x, r.y, r.w, r.h, 8, crate::gfx::rgb(14, 80, 130), 200);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 8, 1, ui::CYAN, 160);
        if hovered {
            fb.add_rect(r.x, r.y, r.w, r.h, ui::CYAN, 30);
        }
    } else if hovered {
        fb.rrect(r.x, r.y, r.w, r.h, 8, ui::PANEL_HI, 170);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 8, 1, ui::CYAN_DIM, 140);
    } else if index % 2 == 1 {
        fb.rrect(r.x, r.y, r.w, r.h, 8, ui::PANEL_HI, 50);
    }
    // The most recently registered hit wins. Links stay usable as new results arrive.
    if enabled {
        ui.hit(r, action);
    }
    let mut x = r.x;
    for (i, (cell, width)) in cells.iter().zip(widths).enumerate() {
        let color = if let Some(&Some(link)) = links.get(i) {
            let rect = Rect::new(x, r.y, *width, r.h);
            ui.hit(rect, link);
            if ui.hovered(&rect) {
                ui.fb.rrect(rect.x, rect.y, rect.w, rect.h, 6, ui::CYAN_DIM, 55);
            }
            ui::CYAN
        } else if i == 0 || selected {
            ui::TEXT
        } else {
            ui::TEXT_DIM
        };
        ui.fb.text_fit(x + 8, r.y + 8, 13, FONT_REG, color, cell, *width - 16);
        x += width;
    }
}

fn share_columns(source: &str) -> (&'static str, &'static str) {
    if source.starts_with("nfs://") && !source[6..].contains('/') {
        ("NFS service", "Export list not available")
    } else if source.starts_with("//") && !source[2..].contains('/') {
        ("SMB server", "Sign-in / no public list")
    } else {
        (protocol_label(source), "Found")
    }
}

fn definition_path() -> Option<String> {
    let mut buf = [0u8; 512];
    let n = anyos_std::process::gethomedir(anyos_std::process::getuid(), &mut buf) as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let home = core::str::from_utf8(&buf[..n]).ok()?;
    let dir = format!("{}/.config/anysonar", home.trim_end_matches('/'));
    Some(format!("{}/shares.json", dir))
}
fn save_definition(job: &Job) -> Result<(), &'static str> {
    let path = definition_path().ok_or("User folder not available")?;
    let mut entries = read_definitions()
        .map_err(|_| "Connection file invalid or unreadable; the original is kept")?;
    if let Some((directory, _)) = path.rsplit_once('/') {
        if let Some((parent, _)) = directory.rsplit_once('/') {
            let _ = anyos_std::fs::mkdir(parent);
        }
        let _ = anyos_std::fs::mkdir(directory);
    }
    entries.retain(|entry| {
        entry["source"].as_str() != Some(job.source.as_str())
            || entry["account"].as_str() != Some(job.login.as_str())
    });
    if entries.len() >= 32 {
        return Err("32 connections saved: remove one before adding another");
    }
    let mut entry = anyos_std::json::Value::new_object();
    entry.set("autoconnect", job.autoconnect.into());
    entry.set("source", job.source.as_str().into());
    let mountpoint = if drive_rules::mountpoint(&job.target).is_ok() {
        job.target.as_str()
    } else if !job.login.is_empty() {
        "/mnt/nas"
    } else {
        return Err("Invalid mount point: connection not saved");
    };
    entry.set("mountpoint", mountpoint.into());
    entry.set("account", job.login.as_str().into());
    entries.insert(0, entry);
    write_definitions(&entries)
        .map_err(|_| "Connection not saved: check file size, permissions or free space")
}
fn write_definitions(entries: &[anyos_std::json::Value]) -> Result<(), ()> {
    let _ = read_definitions()?;
    let path = definition_path().ok_or(())?;
    let mut doc = anyos_std::json::Value::new_object();
    doc.set("version", 2i64.into());
    let mut array = anyos_std::json::Value::new_array();
    for entry in entries {
        array.push(entry.clone());
    }
    doc.set("connections", array);
    let text = doc.to_json_string();
    if text.len() > MAX_DEFINITIONS_BYTES {
        return Err(());
    }
    let temp = format!("{}.tmp", path);
    let fd = anyos_std::fs::open(
        &temp,
        anyos_std::fs::O_WRITE | anyos_std::fs::O_CREATE | anyos_std::fs::O_TRUNC,
    );
    if fd == u32::MAX {
        return Err(());
    }
    anyos_std::fs::close(fd);
    if anyos_std::fs::chmod_unix(&temp, 0o600) != 0 {
        return Err(());
    }
    anyos_std::fs::write_bytes(&temp, text.as_bytes()).map_err(|_| ())?;
    if anyos_std::fs::rename(&temp, &path) != 0 {
        return Err(());
    }
    Ok(())
}
fn definitions() -> Vec<anyos_std::json::Value> {
    read_definitions().unwrap_or_default()
}
fn read_definitions() -> Result<Vec<anyos_std::json::Value>, ()> {
    use anyos_std::fs::Read;
    let path = definition_path().ok_or(())?;
    let mut file = match anyos_std::fs::File::open(&path) {
        Ok(f) => f,
        Err(anyos_std::error::Error::NotFound) => return Ok(Vec::new()),
        Err(_) => return Err(()),
    };
    let mut bytes = Vec::new();
    let mut block = [0u8; 4096];
    loop {
        let n = file.read(&mut block).map_err(|_| ())?;
        if n == 0 {
            break;
        }
        if bytes.len() + n > MAX_DEFINITIONS_BYTES {
            return Err(());
        }
        bytes.extend_from_slice(&block[..n]);
    }
    let doc = core::str::from_utf8(&bytes)
        .ok()
        .and_then(|v| anyos_std::json::Value::parse(v).ok())
        .ok_or(())?;
    let entries = match doc["version"].as_i64() {
        Some(1) => alloc::vec![doc],
        Some(2) => {
            let entries = doc["connections"].as_array().ok_or(())?;
            if entries.len() > 32 {
                return Err(());
            }
            entries.clone()
        }
        _ => return Err(()),
    };
    for entry in &entries {
        let source = entry["source"].as_str().ok_or(())?;
        let account = entry["account"].as_str().ok_or(())?;
        let mount = entry["mountpoint"].as_str().ok_or(())?;
        if drive_rules::source(source).is_err()
            || account.len() > 512
            || account.contains('\0')
            || drive_rules::mountpoint(mount).is_err()
        {
            return Err(());
        }
    }
    Ok(entries)
}

fn load_definition(job: &mut Job) -> Result<(), &'static str> {
    let entries = definitions();
    let doc = entries
        .first()
        .ok_or("No saved connection")?;
    job.source = doc["source"].as_str().unwrap_or("").into();
    job.target = doc["mountpoint"].as_str().unwrap_or("").into();
    job.login = doc["account"].as_str().unwrap_or("").into();
    Ok(())
}
pub fn saved(app: &mut App, index: usize) {
    let entries = STATE.lock().saved.clone();
    if let Some(doc) = entries.get(index) {
        app.drives.autoconnect = doc["autoconnect"].as_bool().unwrap_or(false);
        if app.drives.autoconnect && !doc["account"].as_str().unwrap_or("").is_empty() {
            app.drives.remember = true;
        }
        app.set_field(TF_DRIVE_SOURCE, doc["source"].as_str().unwrap_or(""));
        app.set_field(TF_DRIVE_MOUNT, doc["mountpoint"].as_str().unwrap_or(""));
        app.set_field(crate::TF_DRIVE_USER, doc["account"].as_str().unwrap_or(""));
    }
}
pub fn open(app: &mut App) {
    let path = STATE.lock().active.clone();
    if path.is_empty() {
        app.toast("Connect a drive first");
        return;
    }
    if anyos_std::process::launch_app("/Applications/Finder.app", &format!("Finder {}", path))
        == u32::MAX
    {
        app.toast("Finder could not be started");
    }
}

pub fn saved_page(app: &mut App, delta: i8) {
    if delta < 0 {
        app.drives.saved_page = app.drives.saved_page.saturating_sub(1);
    } else {
        app.drives.saved_page = app.drives.saved_page.saturating_add(1);
    }
}

/// Login helper mode shares this bundle identity and its keyring namespace.
/// The coordinator invokes this before initializing the GUI for --reconnect.
pub fn reconnect_saved() {
    let mut failed = 0usize;
    let overall = crate::util::now_ms();
    for doc in definitions() {
        if crate::util::now_ms().wrapping_sub(overall) >= 120000 {
            failed += 1;
            break;
        }
        if doc["autoconnect"].as_bool() != Some(true) {
            continue;
        }
        let mut job = Job {
            source: doc["source"].as_str().unwrap_or("").into(),
            target: doc["mountpoint"].as_str().unwrap_or("").into(),
            login: doc["account"].as_str().unwrap_or("").into(),
            password: Vec::new(),
            remember: false,
            unmount: false,
            warning: false,
            discover: false,
            autoconnect: true,
        };
        let result = prepare_login(&mut job).and_then(|_| connect(&mut job));
        job.password.fill(0);
        if result.is_err() {
            failed += 1;
            anyos_std::println!("anySonar: reconnect failed for a saved share");
        }
    }
    if failed > 0 && libanyui_client::init() {
        libanyui_client::show_notification(
            "anySonar",
            &tr!("{} network drive connections failed. Check sign-in data and network.",
                failed
            ),
            None,
            6000,
        );
    }
}

fn prepare_login(job: &mut Job) -> Result<(), &'static str> {
    let deadline = crate::util::now_ms();
    loop {
        let cfg = crate::util::net_cfg();
        if cfg.link && cfg.ip != [0; 4] {
            break;
        }
        if crate::util::now_ms().wrapping_sub(deadline) >= 30000 {
            return Err("Network not ready yet at login");
        }
        crate::util::sleep(100);
    }
    if job.login.is_empty() {
        return Ok(());
    }
    let source = drive_rules::source(&job.source)?;
    let mut fields = source[2..].split('/');
    let host = fields.next().unwrap();
    let share = fields.next().unwrap();
    let key = credential_key(host, share, &job.login);
    loop {
        match load_credential(host, share, &job.login) {
            Ok(secret) => {
                job.password = secret;
                return Ok(());
            }
            Err(libkeyring::Error::Unavailable)
                if crate::util::now_ms().wrapping_sub(deadline) < 30000 =>
            {
                crate::util::sleep(100)
            }
            Err(_) => return Err("Saved sign-in data not available"),
        }
    }
}

fn enumerate(job: &mut Job) -> Result<String, &'static str> {
    let rest = job.source.trim().trim_start_matches("//");
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
    {
        return Err("Enter the server as //server");
    }
    let ip = crate::util::resolve(host).ok_or("Server not resolvable")?;
    if job.login.contains('\0') || job.password.contains(&0) {
        return Err("Invalid sign-in data");
    }
    let mut request = Vec::new();
    request.extend_from_slice(&0u64.to_le_bytes());
    request.extend_from_slice(&ip);
    for field in [
        host.as_bytes(),
        b"IPC$",
        job.login.as_bytes(),
        job.password.as_slice(),
    ] {
        request.extend_from_slice(field);
        request.push(0);
    }
    request.extend_from_slice(b"@shares");
    let mut reply = [0u8; 65536];
    let result = anyos_std::fs::smb_shares(&request, &mut reply);
    request.fill(0);
    let n = result.ok_or("The shares could not be loaded. Check sign-in and server.")?;
    let text = core::str::from_utf8(&reply[..n - 1]).map_err(|_| "Invalid server response")?;
    let mut shares = Vec::new();
    for share in text.lines() {
        if share != "IPC$" {
            shares.push(format!("//{}/{}", host, share));
        }
    }
    let mut state = STATE.lock();
    SERVER_NAMES.lock().clear();
    record_server_name(host, ip.into());
    state.shares = shares;
    Ok(String::new())
}
pub fn share(app: &mut App, index: usize) {
    let source = STATE.lock().shares.get(index).cloned();
    if let Some(source) = source {
        app.set_field(TF_DRIVE_SOURCE, &source);
        STATE.lock().status = if block_source(&source) {String::from("Storage target selected. Check mount point and LUN/namespace, then connect. “Check target” asks discovery.")} else if remote_source(&source) {tr!("{} selected. Complete the sign-in data and check the folder or service. No mount backend available.",protocol_label(&source))} else if source.starts_with("nfs://") { if !source[6..].contains('/') {"NFS service found. Export list not available; the mount driver is missing.".into()} else {"NFS export selected. NFS mount driver not available yet.".into()} } else { "Share selected. Complete the sign-in data or find shares.".into() };
    }
}

fn credential_key(host: &str, share: &str, account: &str) -> String {
    hashed_credential_key("shares/", &[host, share, account])
}

fn hashed_credential_key(prefix: &str, values: &[&str]) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for value in values {
        hash.update((value.len() as u64).to_le_bytes());
        hash.update(value.as_bytes());
    }
    let bytes = hash.finalize();
    let mut key = String::from(prefix);
    for byte in bytes {
        key.push_str(&format!("{:02x}", byte));
    }
    key
}

/// Isolated regression entry point. Uses only the dedicated QEMU guestfwd host.
pub fn acceptance() {
    acceptance_mode(false)
}
pub fn acceptance_auth() {
    acceptance_mode(true)
}
fn acceptance_mode(auth: bool) {
    let result = (|| -> Result<(), &'static str> {
        let mut job = Job {
            source: "//10.0.2.100/DATA".into(),
            target: "/mnt/sonar-test".into(),
            login: if auth {
                "sonar-test".into()
            } else {
                String::new()
            },
            password: if auth {
                b"local-test-fixture".to_vec()
            } else {
                Vec::new()
            },
            remember: false,
            unmount: false,
            warning: false,
            discover: true,
            autoconnect: false,
        };
        if auth {
            let mut keyring = libkeyring::Keyring::connect().map_err(|_| "Keyring unavailable")?;
            let key = credential_key("10.0.2.100", "DATA", "sonar-test");
            keyring
                .store(&key, b"local-test-fixture")
                .map_err(|_| "Keyring store failed")?;
            let saved = keyring.load(&key).map_err(|_| "Keyring load failed")?;
            if saved != job.password {
                return Err("Keyring roundtrip mismatch");
            }
            keyring.delete(&key).map_err(|_| "Keyring delete failed")?;
            anyos_std::println!("ANYSONAR_KEYRING_OK");
            let legacy = drive_rules::keyring_name("10.0.2.100", "DATA", "sonar-test");
            keyring
                .store(&legacy, b"local-test-fixture")
                .map_err(|_| "Legacy keyring store failed")?;
            let mut migrated = load_credential("10.0.2.100", "DATA", "sonar-test")
                .map_err(|_| "Legacy credential migration failed")?;
            if migrated != job.password {
                return Err("Legacy migration secret mismatch");
            }
            migrated.fill(0);
            if keyring.load(&key).map_err(|_| "Migrated key absent")? != job.password {
                return Err("Migrated secret mismatch");
            }
            keyring
                .delete(&key)
                .map_err(|_| "Migration cleanup failed")?;
            anyos_std::println!("ANYSONAR_KEYRING_MIGRATION_OK");
            job.autoconnect = true;
            save_definition(&job)?;
            if !definitions().iter().any(|e| {
                e["source"].as_str() == Some(job.source.as_str())
                    && e["autoconnect"].as_bool() == Some(true)
            }) {
                return Err("Connection persistence failed");
            }
            *AUTO_JOB.lock() = Some((job.source.clone(), job.login.clone(), false));
            auto_worker();
            if !definitions().iter().any(|e| {
                e["source"].as_str() == Some(job.source.as_str())
                    && e["autoconnect"].as_bool() == Some(false)
            }) {
                return Err("Offline auto-disable persistence failed");
            }
            anyos_std::println!("ANYSONAR_AUTOCONNECT_PERSIST_OK");
            acceptance_definition_preservation(&job)?;
            anyos_std::println!("ANYSONAR_DEFINITIONS_PRESERVE_OK");
        }
        enumerate(&mut job)?;
        if !STATE.lock().shares.iter().any(|s| s == "//10.0.2.100/DATA") {
            return Err("DATA share not enumerated");
        }
        job.discover = false;
        let path = connect(&mut job)?;
        let file = format!("{}/anysonar-test.txt", path);
        let payload = b"anySonar SMB roundtrip\n";
        let check = (|| -> Result<(), &'static str> {
            anyos_std::fs::write_bytes(&file, payload).map_err(|_| "SMB write failed")?;
            let fd = anyos_std::fs::open(&file, 0);
            if fd == u32::MAX {
                return Err("SMB open failed");
            }
            let mut buf = [0u8; 64];
            let n = anyos_std::fs::read(fd, &mut buf) as usize;
            anyos_std::fs::close(fd);
            if n != payload.len() || buf[..n] != payload[..] {
                return Err("SMB read mismatch");
            }
            if anyos_std::fs::statfs(&path).is_none() {
                return Err("SMB statfs unavailable");
            }
            if anyos_std::fs::unlink(&file) != 0 {
                return Err("SMB cleanup failed");
            }
            Ok(())
        })();
        let unmount = anyos_std::fs::umount(&path);
        check?;
        if unmount != 0 {
            return Err("SMB unmount failed");
        }
        Ok(())
    })();
    match result {
        Ok(()) => anyos_std::println!("ANYSONAR_NAS_OK"),
        Err(e) => anyos_std::println!("ANYSONAR_NAS_FAILED {}", e),
    }
}

fn servers() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for host in crate::port_history::snapshot().hosts {
        let mut smb = false;
        let mut nfs = false;
        let mut afp = false;
        for p in host.ports {
            if p.last_state == crate::port_log::State::Open && !p.udp {
                match p.port {
                    139 | 445 => smb = true,
                    2049 => nfs = true,
                    548 => afp = true,
                    _ => {}
                }
            }
        }
        if smb || nfs || afp {
            let source = format!("//{}", host.ip.display());
            let label = tr!(
                "{}{}{}",
                if smb { "SMB " } else { "" },
                if nfs {
                    "NFS (mount not available) "
                } else {
                    ""
                },
                if afp { "AFP (display only)" } else { "" }
            );
            out.push((source, label));
        }
    }
    out
}
pub fn server(app: &mut App, index: usize) {
    if let Some((source, _)) = servers().get(index) {
        app.set_field(TF_DRIVE_SOURCE, source);
    }
}

pub fn share_page(app: &mut App, delta: i8) {
    if delta < 0 {
        app.drives.share_page = app.drives.share_page.saturating_sub(1);
    } else {
        app.drives.share_page = app.drives.share_page.saturating_add(1);
    }
}
pub fn view(app: &mut App, value: u8) {
    app.drives.view = value.min(3);
    app.drives.share_page = 0;
}

pub fn mounted(app: &mut App, index: usize) {
    let mut s = STATE.lock();
    if let Some((path, _, _, _)) = s.rows.get(index).cloned() {
        s.active = path.clone();
        app.set_field(TF_DRIVE_MOUNT, &path);
        s.status = tr!("Selected {}", path);
    }
}
static FORGET: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
pub fn forget(app: &mut App, index: usize) {
    let mut s = STATE.lock();
    if s.busy || index >= s.saved.len() {
        return;
    }
    s.busy = true;
    drop(s);
    FORGET.store(index, core::sync::atomic::Ordering::Release);
    if !app.drives.pool.spawn(forget_worker, "sonar-forget") {
        STATE.lock().busy = false;
    }
}
fn forget_worker() {
    let index = FORGET.load(core::sync::atomic::Ordering::Acquire);
    let mut entries = STATE.lock().saved.clone();
    if index >= entries.len() {
        STATE.lock().busy = false;
        return;
    }
    entries.remove(index);
    let result = write_definitions(&entries);
    let mut s = STATE.lock();
    s.busy = false;
    if result.is_ok() {
        s.saved = entries;
        s.status = "Connection definition removed; the keyring is kept".into();
    } else {
        s.status = "The connection could not be removed".into();
    }
}

static AUTO_JOB: Lock<Option<(String, String, bool)>> = Lock::new(None);
pub fn toggle_auto(app: &mut App) {
    app.drives.pool.reap();
    let mut state = STATE.lock();
    if state.busy {
        return;
    }
    app.drives.autoconnect = !app.drives.autoconnect;
    if app.drives.autoconnect && !app.field_text(crate::TF_DRIVE_USER).is_empty() {
        app.drives.remember = true;
    }
    let source = app.field_text(TF_DRIVE_SOURCE);
    let account = app.field_text(crate::TF_DRIVE_USER);
    if !state.saved.iter().any(|entry| {
        entry["source"].as_str() == Some(source.as_str())
            && entry["account"].as_str() == Some(account.as_str())
    }) {
        state.status = "The login choice is saved when you connect".into();
        return;
    }
    *AUTO_JOB.lock() = Some((source, account, app.drives.autoconnect));
    state.busy = true;
    drop(state);
    if !app.drives.pool.spawn(auto_worker, "sonar-auto") {
        STATE.lock().busy = false;
        *AUTO_JOB.lock() = None;
    }
}
fn auto_worker() {
    let Some((source, account, value)) = AUTO_JOB.lock().take() else {
        STATE.lock().busy = false;
        return;
    };
    let mut entries = definitions();
    let mut pending = false;
    let mut effective = value;
    if value && !account.is_empty() {
        let credential = drive_rules::source(&source).ok().and_then(|source| {
            let mut parts = source[2..].split('/');
            let host = parts.next()?;
            let share = parts.next()?;
            load_credential(host, share, &account).ok()
        });
        match credential {
            Some(mut secret) => secret.fill(0),
            None => {
                effective = false;
                pending = true;
            }
        }
    }
    for entry in &mut entries {
        if entry["source"].as_str() == Some(source.as_str())
            && entry["account"].as_str() == Some(account.as_str())
        {
            entry.set("autoconnect", effective.into());
        }
    }
    let result = write_definitions(&entries);
    let mut state = STATE.lock();
    state.busy = false;
    if result.is_ok() {
        state.saved = entries;
        state.status = if pending {
            "Available after connecting successfully with a remembered password"
        } else if effective {
            "Connect at login: saved"
        } else {
            "Login connection turned off and saved"
        }
        .into();
    } else {
        state.status = "The login choice could not be saved".into();
    }
}

pub fn acceptance_auto_setup() {
    let result = (|| -> Result<(), &'static str> {
        let mut keyring = libkeyring::Keyring::connect().map_err(|_| "Keyring unavailable")?;
        keyring
            .store(
                &credential_key("10.0.2.100", "DATA", "sonar-test"),
                b"local-test-fixture",
            )
            .map_err(|_| "Keyring store failed")?;
        let job = Job {
            source: "//10.0.2.100/DATA".into(),
            target: "/mnt/sonar-test".into(),
            login: "sonar-test".into(),
            password: Vec::new(),
            remember: true,
            unmount: false,
            warning: false,
            discover: false,
            autoconnect: true,
        };
        save_definition(&job)?;
        if !definitions().iter().any(|e| {
            e["source"].as_str() == Some(job.source.as_str())
                && e["autoconnect"].as_bool() == Some(true)
        }) {
            return Err("Setup definition not persisted");
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            if let Some(path) = auto_result_path() {
                let _ = anyos_std::fs::write_bytes(&path, b"OK");
            }
            anyos_std::println!("ANYSONAR_AUTO_SETUP_OK");
        }
        Err(e) => anyos_std::println!("ANYSONAR_AUTO_SETUP_FAILED {}", e),
    }
}
pub fn acceptance_auto_verify() {
    let result = (|| -> Result<(), &'static str> {
        let start = crate::util::now_ms();
        let mut path = String::new();
        while crate::util::now_ms().wrapping_sub(start) < 60000 {
            let mut buf = [0u8; 8192];
            let n = anyos_std::fs::list_mounts(&mut buf) as usize;
            if n <= buf.len() {
                for line in core::str::from_utf8(&buf[..n]).unwrap_or("").lines() {
                    let mount = line.split('\t').next().unwrap_or("");
                    if mount.starts_with("/Volumes/SMB-private-") {
                        path = mount.into();
                        break;
                    }
                }
            }
            if !path.is_empty() {
                break;
            }
            crate::util::sleep(100);
        }
        if path.is_empty() {
            return Err("Login helper did not reconnect");
        }
        if anyos_std::fs::statfs(&path).is_none() {
            return Err("Reconnected statfs missing");
        }
        let file = format!("{}/anysonar-login-test.txt", path);
        let bytes = b"login reconnect verified";
        anyos_std::fs::write_bytes(&file, bytes).map_err(|_| "Reconnected write failed")?;
        let fd = anyos_std::fs::open(&file, 0);
        if fd == u32::MAX {
            return Err("Reconnected read open failed");
        }
        let mut buf = [0u8; 64];
        let n = anyos_std::fs::read(fd, &mut buf) as usize;
        anyos_std::fs::close(fd);
        if n != bytes.len() || buf[..n] != bytes[..] {
            return Err("Reconnected read mismatch");
        }
        if anyos_std::fs::unlink(&file) != 0 {
            return Err("Reconnected cleanup failed");
        }
        Ok(())
    })();
    match result {
        Ok(()) => anyos_std::println!("ANYSONAR_AUTO_LOGIN_OK"),
        Err(e) => anyos_std::println!("ANYSONAR_AUTO_LOGIN_FAILED {}", e),
    }
}

fn auto_result_path() -> Option<String> {
    let path = definition_path()?;
    let (parent, _) = path.rsplit_once('/')?;
    Some(format!("{}/auto-test-result", parent))
}
pub fn acceptance_auto_launch_setup() {
    let Some(path) = auto_result_path() else {
        anyos_std::println!("ANYSONAR_AUTO_SETUP_FAILED result path");
        return;
    };
    let _ = anyos_std::fs::unlink(&path);
    let tid =
        anyos_std::process::launch_app("/Applications/anysonar.app", "anysonar --nas-auto-setup");
    if tid == 0 || tid >= 0x80000000 {
        anyos_std::println!("ANYSONAR_AUTO_SETUP_FAILED launch");
        return;
    }
    let start = crate::util::now_ms();
    while crate::util::now_ms().wrapping_sub(start) < 30000 {
        let fd = anyos_std::fs::open(&path, 0);
        if fd != u32::MAX {
            let mut buf = [0; 2];
            let n = anyos_std::fs::read(fd, &mut buf);
            anyos_std::fs::close(fd);
            if n == 2 && buf == *b"OK" {
                let _ = anyos_std::fs::unlink(&path);
                anyos_std::println!("ANYSONAR_AUTO_SETUP_OK");
                return;
            }
        }
        crate::util::sleep(100);
    }
    anyos_std::println!("ANYSONAR_AUTO_SETUP_FAILED bundle setup timeout");
}

fn load_credential(host: &str, share: &str, account: &str) -> Result<Vec<u8>, libkeyring::Error> {
    let mut keyring = libkeyring::Keyring::connect()?;
    let key = credential_key(host, share, account);
    match keyring.load(&key) {
        Err(libkeyring::Error::NotFound) => {
            let legacy = drive_rules::keyring_name(host, share, account);
            if legacy.is_empty()
                || legacy.len() > 128
                || !legacy
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
            {
                return Err(libkeyring::Error::NotFound);
            }
            let mut secret = keyring.load(&legacy)?;
            if let Err(error) = keyring.store(&key, &secret) {
                secret.fill(0);
                return Err(error);
            }
            let _ = keyring.delete(&legacy);
            Ok(secret)
        }
        result => result,
    }
}

fn acceptance_definition_preservation(job: &Job) -> Result<(), &'static str> {
    let path = definition_path().ok_or("Preservation test path unavailable")?;
    let original =
        anyos_std::fs::read_to_vec(&path).map_err(|_| "Preservation original read failed")?;
    let result = (|| -> Result<(), &'static str> {
        for invalid in [b"{".to_vec(), alloc::vec![b' ';MAX_DEFINITIONS_BYTES+1]] {
            anyos_std::fs::write_bytes(&path, &invalid)
                .map_err(|_| "Invalid fixture write failed")?;
            if save_definition(job).is_ok() {
                return Err("Invalid existing definition overwritten");
            }
            if anyos_std::fs::read_to_vec(&path).map_err(|_| "Invalid fixture read failed")?
                != invalid
            {
                return Err("Invalid definition bytes changed");
            }
            anyos_std::fs::write_bytes(&path, &original)
                .map_err(|_| "Definition restore failed")?;
        }
        let mut entries = read_definitions().map_err(|_| "Serialized bound fixture read failed")?;
        let entry = entries
            .first_mut()
            .ok_or("Serialized bound fixture empty")?;
        let padding = String::from_utf8(alloc::vec![b'X';MAX_DEFINITIONS_BYTES+1])
            .map_err(|_| "Padding fixture invalid")?;
        entry.set("padding", padding.as_str().into());
        if write_definitions(&entries).is_ok() {
            return Err("Oversized serialized definition accepted");
        }
        if anyos_std::fs::read_to_vec(&path).map_err(|_| "Serialized bound check read failed")?
            != original
        {
            return Err("Oversized serialization changed original");
        }
        Ok(())
    })();
    anyos_std::fs::write_bytes(&path, &original).map_err(|_| "Final definition restore failed")?;
    result
}

pub fn toggle_remember(app: &mut App) {
    let source = app.field_text(TF_DRIVE_SOURCE);
    if STATE.lock().busy || !remember_supported(&source) {
        return;
    }
    if remote_source(&source) {
        app.drives.remote_remember = !app.drives.remote_remember;
        return;
    }
    app.drives.remember = !app.drives.remember;
    if !app.drives.remember
        && app.drives.autoconnect
        && !app.field_text(crate::TF_DRIVE_USER).is_empty()
    {
        toggle_auto(app);
    }
}

// Multi-host discovery never forwards entered credentials to a range.
struct ScanState { ips: Vec<[u8;4]>, next: usize, active: usize, done: usize, cancel: bool, seen: Vec<[u8;4]>, started: u32, total:usize }
static SCAN: Lock<ScanState> = Lock::new(ScanState { ips: Vec::new(), next:0, active:0, done:0, cancel:false, seen:Vec::new(), started:0, total:0 });
pub fn scan_stop(_: &mut App) { SCAN.lock().cancel=true; }
pub fn scan(app: &mut App) {
    app.drives.pool.reap();
    if STATE.lock().busy { return; }
    let spec=app.field_text(crate::TF_DRIVE_SEARCH);
    let (mut ips,names)=match crate::targets::parse(&spec) { Ok(v)=>v, Err(e)=>{STATE.lock().status=e;return;} };
    crate::book::record(crate::book::K_DRIVES,&spec);
    let total=ips.len()+names.len();
    // Resolution happens in the workers, keeping the UI responsive.
    SERVER_NAMES.lock().clear();
    *SCAN_NAMES.lock()=names;
    ips.sort_unstable(); ips.dedup();
    *SCAN.lock()=ScanState{ips,next:0,active:4,done:0,cancel:false,seen:Vec::new(),started:anyos_std::sys::uptime_ms(),total};
    {let mut s=STATE.lock();s.busy=true;s.shares.clear();s.status="Looking for network drives …".into();}
    app.drives.view=1; app.drives.share_page=0;
    for _ in 0..4 { if !app.drives.pool.spawn(scan_worker,"sonar-drive-search") {finish_scan_worker();} }
}
static SCAN_NAMES: Lock<Vec<String>>=Lock::new(Vec::new());
fn discovered(source:String) {
    let mut s=STATE.lock();
    if s.shares.len()<2048 && !s.shares.contains(&source) { s.shares.push(source); }
}
fn scan_worker() {
    loop {
        {let mut scan=SCAN.lock();if anyos_std::sys::uptime_ms().wrapping_sub(scan.started)>=120_000+scan.total.min(1024)as u32*1000 {scan.cancel=true;}if scan.cancel {break;}}
        let name=SCAN_NAMES.lock().pop();
        let ip=if let Some(name)=name {match crate::util::resolve(&name){Some(ip)=>{record_server_name(&name, ip.into());Some(ip)},None=>{SCAN.lock().done+=1;continue;}}} else {
            let mut scan=SCAN.lock();
            if scan.next>=scan.ips.len(){None}else{let ip=scan.ips[scan.next];scan.next+=1;Some(ip)}
        };
        let Some(ip)=ip else {break;};
        {let mut scan=SCAN.lock();if scan.seen.contains(&ip){continue;}scan.seen.push(ip);}
        let host=format!("{}.{}.{}.{}",ip[0],ip[1],ip[2],ip[3]);
        let socket=anyos_std::net::tcp_connect(&ip,445,350);
        if socket!=u32::MAX && socket!=0 {
            anyos_std::net::tcp_close(socket);
            let mut job=Job{source:format!("//{}",host),target:String::new(),login:String::new(),password:Vec::new(),remember:false,unmount:false,warning:false,discover:true,autoconnect:false};
            if enumerate_scan(&mut job).is_err(){discovered(format!("//{}",host));}
        }
        if !SCAN.lock().cancel {
            for source in crate::file_discovery::discover(ip) {discovered(source);}
        }
        if !SCAN.lock().cancel {
            for source in crate::storage_discovery::discover(ip) {discovered(source);}
        }
        if !SCAN.lock().cancel {
            match crate::nfs_discovery::exports(ip) {Ok(exports) if !exports.is_empty()=>{for export in exports {discovered(format!("nfs://{}{}",host,export));}},_=>{let fd=anyos_std::net::tcp_connect(&ip,2049,350);if fd!=u32::MAX && fd!=0 {anyos_std::net::tcp_close(fd);discovered(format!("nfs://{}",host));}}}
        }
        let mut scan=SCAN.lock();scan.done+=1;
        let mut s=STATE.lock(); s.status=tr!("{} / {} targets checked · {} results",scan.done,scan.total,s.shares.len());
    }
    finish_scan_worker();
}
fn finish_scan_worker() {
    let mut scan=SCAN.lock();scan.active=scan.active.saturating_sub(1);
    if scan.active==0 {let mut s=STATE.lock();s.busy=false;s.status=tr!("{} · {} targets · {} results{}",if scan.cancel{if anyos_std::sys::uptime_ms().wrapping_sub(scan.started)>=120_000+scan.total.min(1024)as u32*1000{"Time limit reached"}else{"Search stopped"}}else{"Search finished"},scan.done,s.shares.len(),if s.shares.len()>=2048{" (limit reached)"}else{""});}
}
fn enumerate_scan(job:&mut Job)->Result<(),()> {
    let host=job.source.trim_start_matches("//");
    let ip=crate::util::resolve(host).ok_or(())?;
    let mut request=Vec::new();request.extend_from_slice(&0u64.to_le_bytes());request.extend_from_slice(&ip);
    for field in [host.as_bytes(),b"IPC$",b"",b""] {request.extend_from_slice(field);request.push(0);}
    request.extend_from_slice(b"@shares");let mut reply=[0u8;65536];
    let n=anyos_std::fs::smb_shares(&request,&mut reply).ok_or(())?;
    if n==0 || n>reply.len(){return Err(());}
    let mut count=0;
    for share in core::str::from_utf8(&reply[..n-1]).map_err(|_|())?.lines().filter(|s|*s!="IPC$") {discovered(format!("//{}/{}",host,share));count+=1;}
    if count==0 {discovered(format!("//{}",host));}
    Ok(())
}

pub fn discovery_selftest() {
    *SCAN.lock()=ScanState{ips:crate::targets::parse("10.0.2.100-102").unwrap().0,next:0,active:4,done:0,cancel:false,seen:Vec::new(),started:anyos_std::sys::uptime_ms(),total:3};
    SCAN_NAMES.lock().clear(); SERVER_NAMES.lock().clear(); STATE.lock().shares.clear();
    let mut pool=Pool::new(); for _ in 0..4 {if !pool.spawn(scan_worker,"drive-test"){finish_scan_worker();}}
    while SCAN.lock().active>0 {crate::util::sleep(10);}
    pool.reap();
    let s=STATE.lock();
    if s.shares.iter().any(|s|s=="//10.0.2.100/DATA") && s.shares.iter().any(|s|s=="nfs://10.0.2.101/exports/docs") {anyos_std::println!("ANYSONAR_DISCOVERY_OK");} else {anyos_std::println!("ANYSONAR_DISCOVERY_FAILED {:?}",s.shares);}
}

fn remote_source(source:&str)->bool {
    source.contains("://") && !source.starts_with("nfs://")
}

fn remember_supported(source: &str) -> bool {
    if source.contains("://") {
        crate::remote_credentials::scope(source).is_some()
    } else {
        true
    }
}

fn remote_credential_key(source: &str, account: &str) -> Option<String> {
    if account.is_empty() || account.chars().any(|c| c.is_control()) {
        return None;
    }
    let (scheme, host, port) = crate::remote_credentials::scope(source)?;
    Some(hashed_credential_key("remote/", &[scheme, &host, &format!("{}", port), account]))
}

fn list_remote(job: &mut Job) -> Result<(Vec<String>, core::net::IpAddr), String> {
    let key = remote_credential_key(&job.source, &job.login);
    let save_password = job.remember && !job.password.is_empty();
    if let Some(key) = &key {
        if job.password.is_empty() {
            match libkeyring::Keyring::connect().and_then(|mut k| k.load(key)) {
                Ok(password) => job.password = password,
                Err(libkeyring::Error::NotFound | libkeyring::Error::Damaged) => {},
                Err(_) => return Err("Keyring not available; enter the password".into()),
            }
        }
    }
    let rows = crate::file_discovery::list(&job.source, &job.login, &job.password)?;
    if save_password {
        if let Some(key) = key {
            job.warning = libkeyring::Keyring::connect()
                .and_then(|mut k| k.store(&key, &job.password))
                .is_err();
        }
    }
    Ok(rows)
}

fn protocol_label(source:&str)->&'static str {
    match source.split("://").next().unwrap_or("") {
        "nfs"=>"NFS", "ftp"=>"FTP", "ftps"|"ftps+implicit"=>"FTPS",
        "sftp"=>"SFTP", "ssh"=>"SSH · SFTP not confirmed",
        "webdav"=>"WebDAV", "webdavs"=>"WebDAVS",
        "iscsi"=>"iSCSI", "nvme+tcp"=>"NVMe/TCP", _=>"SMB"
    }
}
fn remote_inspect(job:&mut Job) {
    let result=if job.source.starts_with("iscsi://") || job.source.starts_with("nvme+tcp://") {
        crate::storage_discovery::inspect(&job.source)
    } else {
        list_remote(job)
    };
    let mut state=STATE.lock();
    match result {
        Ok((rows, ip)) => {
            SERVER_NAMES.lock().clear();
            let endpoint = crate::drive_endpoint::parse(&job.source);
            if !endpoint.name.is_empty() {
                record_server_name(&endpoint.name, ip);
            }
            let storage = block_source(&job.source);
            state.shares = if storage { rows } else {
                rows.into_iter().filter_map(|row|crate::remote_paths::child(&job.source,&row)).collect()
            };
            state.status = if storage {
                "Discovery finished · select a target and connect it at the mount point".into()
            } else {
                "Folder query finished · no file system mounted".into()
            };
            if job.warning {
                state.status.push_str(crate::tr::t(" · password not saved (check the keyring)"));
            }
        }
        Err(error)=>state.status=error,
    }
    state.busy=false;
}

pub fn protocol_selftest(){
 let ip=[10,0,2,110];let mut rows=crate::file_discovery::discover(ip);rows.extend(crate::storage_discovery::discover(ip));
 for needed in ["ftp://10.0.2.110:21/","webdav://10.0.2.110:80/","iscsi://10.0.2.110:3260/iqn.2026-01.org.anyos:fixture","nvme+tcp://10.0.2.110:4420/nqn.2026-01.org.anyos:fixture"] {if !rows.iter().any(|r|r==needed){anyos_std::println!("PROTOCOL_SELFTEST_FAIL missing {} {:?}",needed,rows);return;}}
 for source in ["ftp://10.0.2.110:21/","ftps://10.0.2.110:21/","webdav://10.0.2.110:80/","webdavs://10.0.2.110:443/"] {match crate::file_discovery::list(source,"",b""){Ok((items,_))if !items.is_empty()=>{},other=>{anyos_std::println!("PROTOCOL_SELFTEST_FAIL listing {} {:?}",source,other);return;}}}
 if crate::file_discovery::list("webdavs://10.0.2.111:443/","fixture",b"never-send").is_ok(){anyos_std::println!("PROTOCOL_SELFTEST_FAIL wrong-host accepted");return;}
 anyos_std::println!("ANYSONAR_PROTOCOL_DISCOVERY_OK");
}

fn block_source(source:&str)->bool{source.starts_with("iscsi://")||source.starts_with("nvme+tcp://")}

pub fn block_selftest(source:&str){
 let target="/mnt/netblock-test";let _=anyos_std::fs::mkdir("/mnt");let _=anyos_std::fs::mkdir(target);
 let kind=if source.starts_with("iscsi://"){9}else if source.starts_with("nvme+tcp://"){10}else{anyos_std::println!("NETWORK_BLOCK_FAIL scheme");return;};
 if anyos_std::fs::mount(target,source,kind)!=0{anyos_std::println!("NETWORK_BLOCK_FAIL mount");return;}
 let result=(||->Result<(),&'static str>{
 let path="/mnt/netblock-test/anysonar-roundtrip.txt";let bytes=b"anyOS network block roundtrip\n";
 anyos_std::fs::write_bytes(path,bytes).map_err(|_|"write")?;
 let actual=anyos_std::fs::read_to_vec(path).map_err(|_|"read")?;if actual!=bytes{return Err("mismatch");}
 if anyos_std::fs::statfs(target).map(|s|s.total_bytes>0)!=Some(true){return Err("statfs");}
 let fd=anyos_std::fs::open(path,0);if fd==u32::MAX{return Err("busy-open");}let busy=anyos_std::fs::umount(target)!=0;anyos_std::fs::close(fd);if !busy{return Err("busy-unmount accepted");}
 if anyos_std::fs::read_to_vec(path).map_err(|_|"busy-volume-lost")?!=bytes{return Err("busy-volume-changed");}
 Ok(())})();
 let unmounted=anyos_std::fs::umount(target)==0;
 match result{Ok(())if unmounted=>anyos_std::println!("ANYSONAR_NETWORK_BLOCK_OK"),other=>anyos_std::println!("NETWORK_BLOCK_FAIL {:?} unmount={}",other,unmounted)}
}
