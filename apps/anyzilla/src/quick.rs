//! Connection and navigation surfaces for the transfer workspace.
use super::*;

pub fn label(
    text: &str,
    x: i32,
    y: i32,
    w: u32,
    size: u32,
    color: u32,
    bold: bool,
) -> anyui::Label {
    let l = anyui::Label::new(text);
    l.set_position(x, y);
    l.set_size(w, size + 10);
    l.set_font_size(size);
    l.set_text_color(color);
    if bold {
        l.set_font(1);
    }
    l
}

fn glyph(parent: &anyui::View, name: &str, x: i32, y: i32, size: u32, color: u32) {
    let v = anyui::ImageView::new(size, size);
    v.set_position(x, y);
    // Without a picture it would be a grey box.
    v.set_visible(v.set_system_icon(name, IconType::Outline, color, size));
    parent.add(&v);
}

fn item(panel: &anyui::View, y: i32, icon: &str, name: &str, action: impl Fn() + 'static) {
    let tc = anyui::theme::colors();
    glyph(panel, icon, 18, y + 6, 18, tc.accent);
    panel.add(&label(name, 45, y + 4, 134, 14, tc.text, false));
    let hit = anyui::Label::new("");
    hit.set_position(8, y);
    hit.set_size(172, 32);
    hit.on_click(move |_| action());
    panel.add(&hit);
}

pub fn sidebar() {
    let tc = anyui::theme::colors();
    let panel = app().sidebar.clone();
    panel.clear();
    glyph(&panel, "arrows-exchange", 17, 18, 24, tc.accent);
    panel.add(&label("anyZilla", 49, 15, 126, 20, tc.text, true));
    panel.add(&label(anyos_std::i18n::t("Places"), 18, 70, 150, 12, tc.text_secondary, true));
    let home = get_home_dir();
    let mut y = 96;
    for (name, glyph, path) in [
        (anyos_std::i18n::t("Personal"), "home", home.clone()),
        (
            anyos_std::i18n::t("Desktop"),
            "device-desktop",
            format!("{}/Desktop", home.trim_end_matches('/')),
        ),
        (
            "Downloads",
            "download",
            format!("{}/Downloads", home.trim_end_matches('/')),
        ),
        ("anyOS HD", "server", String::from("/")),
    ] {
        if path == home && name == "anyOS HD" {
            continue;
        }
        let mut info = [0; 7];
        if fs::stat(&path, &mut info) != 0 || info[0] != 1 {
            continue;
        }
        item(&panel, y, glyph, name, move || {
            app().local_dir = path.clone();
            app().focus_pane = 0;
            refresh_local();
        });
        y += 34;
    }
    y += 20;
    panel.add(&label(
        anyos_std::i18n::t("Connections"),
        18,
        y,
        150,
        12,
        tc.text_secondary,
        true,
    ));
    y += 26;
    item(&panel, y, "plus", anyos_std::i18n::t("New Server"), || {
        if app().is_connected {
            show_connect_dialog();
            return;
        }
        let a = app();
        a.qc_host.set_text("");
        a.qc_port.set_text("21");
        a.qc_user.set_text("");
        a.qc_pass.set_text("");
        a.qc_host.focus();
    });
    y += 34;
    item(
        &panel,
        y,
        "address-book",
        anyos_std::i18n::t("Manage Servers"),
        show_site_manager,
    );
    y += 34;
    let height = app().win.get_size().1 as i32;
    for (i, profile) in app().sites.iter().enumerate() {
        if y + 36 > height {
            break;
        }
        item(&panel, y, "server", &profile.name, move || {
            let Some(site) = app().sites.get(i).cloned() else {
                return;
            };
            let a = app();
            a.qc_host.set_text(&site.host);
            a.qc_port.set_text(&format!("{}", site.port));
            a.qc_user.set_text(&site.user);
            a.qc_pass.set_text(&site.pass);
            a.initial_remote_dir = site.remote_dir;
            do_connect(&site.host, site.port, &site.user, &site.pass);
        });
        y += 34;
    }
}

pub fn form() -> anyui::View {
    let tc = anyui::theme::colors();
    let form = anyui::View::new();
    form.set_size(276, 330);
    form.set_color(tc.window_bg);
    glyph(&form, "server", 117, 0, 42, tc.accent);
    let title = label(anyos_std::i18n::t("Connect to Server"), 0, 53, 276, 20, tc.text, true);
    title.set_text_align(anyui::TEXT_ALIGN_CENTER);
    form.add(&title);
    for (name, x, y, w) in [
        (anyos_std::i18n::t("Server"), 0, 95, 190),
        (anyos_std::i18n::t("Port"), 214, 95, 62),
        (anyos_std::i18n::t("Username"), 0, 158, 276),
        (anyos_std::i18n::t("Password"), 0, 220, 276),
    ] {
        form.add(&label(name, x, y, w, 12, tc.text_secondary, true));
    }
    form
}

pub fn position() {
    let a = app();
    let (w, h) = a.remote_pane.get_size();
    let pos = (
        w.saturating_sub(276) as i32 / 2,
        h.saturating_sub(330) as i32 / 2,
    );
    if a.form.get_position() != pos {
        a.form.set_position(pos.0, pos.1);
    }
}

pub struct Connection {
    pub panel: anyui::View,
    pub host: anyui::TextField,
    pub port: anyui::TextField,
    pub user: anyui::TextField,
    pub pass: anyui::TextField,
    pub primary: anyui::Button,
    pub secondary: anyui::Button,
}

pub fn connection(prefs: &Prefs, secondary: &str) -> Connection {
    let qc_bar = form();
    let qc_host = anyui::TextField::new();
    qc_host.set_placeholder("ftp.example.com");
    if !prefs.last_host.is_empty() {
        qc_host.set_text(&prefs.last_host);
    }
    qc_host.set_position(0, 118);
    qc_host.set_size(204, 31);
    qc_bar.add(&qc_host);

    let qc_port = anyui::TextField::new();
    qc_port.set_placeholder(anyos_std::i18n::t("Port"));
    qc_port.set_text(&format!("{}", prefs.last_port));
    qc_port.set_position(214, 118);
    qc_port.set_size(62, 31);
    qc_bar.add(&qc_port);

    let qc_user = anyui::TextField::new();
    qc_user.set_placeholder("anonymous");
    if !prefs.last_user.is_empty() {
        qc_user.set_text(&prefs.last_user);
    }
    qc_user.set_position(0, 181);
    qc_user.set_size(276, 31);
    qc_bar.add(&qc_user);

    let qc_pass = anyui::TextField::new();
    qc_pass.set_placeholder(anyos_std::i18n::t("Optional for guests"));
    qc_pass.set_password_mode(true);
    if !prefs.last_pass.is_empty() {
        qc_pass.set_text(&prefs.last_pass);
    }
    qc_pass.set_position(0, 243);
    qc_pass.set_size(276, 31);
    qc_bar.add(&qc_pass);

    let qc_btn = anyui::Button::new(anyos_std::i18n::t("Connect"));
    qc_btn.set_position(125, 292);
    qc_btn.set_size(151, 31);
    qc_bar.add(&qc_btn);

    let qc_btn_save = anyui::Button::new(secondary);
    qc_btn_save.set_position(0, 292);
    qc_btn_save.set_size(116, 31);
    qc_bar.add(&qc_btn_save);

    qc_btn.set_color(anyui::theme::colors().accent);

    Connection {
        panel: qc_bar,
        host: qc_host,
        port: qc_port,
        user: qc_user,
        pass: qc_pass,
        primary: qc_btn,
        secondary: qc_btn_save,
    }
}
