//! Device monitor: everything anySonar knows about one device in one place.
//!
//! Left: the device list. Right: sections (identity, operating system,
//! reachability, services, port history, security). A value that has not been
//! collected yet shows a chip that jumps into the module which can fetch it
//! (`Act::MonJump`). The "Sicherheit" section is the anchor for the later
//! security check of a device.

use crate::gfx::{rgb, Fb, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::port_log::State;
use crate::scan::{self, Device};
use crate::ui::{self, Act, Rect};
use crate::{port_history, port_rules, ports, util, App};
use anyos_std::{format, String, Vec};
use core::sync::atomic::Ordering;

/// Scroll region id of the detail column (the device list uses id 0).
pub const SCROLL_ID: u8 = 7;

/// `Act::MonJump` targets.
pub const J_PORTS: u8 = 1;
pub const J_PING: u8 = 2;
pub const J_TRACE: u8 = 3;
pub const J_DNS: u8 = 4;
pub const J_SCAN: u8 = 5;

type Chip = (&'static str, Act);

enum Row {
    Head(&'static str),
    /// Label, value, value color, optional chip that fetches missing data.
    Kv(String, String, u32, Option<Chip>),
    /// Like `Kv` with two chips (rightmost first).
    Kv2(String, String, u32, Chip, Chip),
    Text(String, u32),
    Spark(Vec<u32>, u32),
    Gap,
}

impl Row {
    fn height(&self) -> i32 {
        match self {
            Row::Head(_) => 40,
            Row::Kv(..) | Row::Kv2(..) => 28,
            Row::Text(..) => 20,
            Row::Spark(..) => 76,
            Row::Gap => 8,
        }
    }
}

/// Word-wrap `s` to `w` pixels.
fn wrap(s: &str, w: i32, size: u16) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let cand = if line.is_empty() { String::from(word) } else { format!("{} {}", line, word) };
        if !line.is_empty() && Fb::text_w(&cand, size, FONT_REG) > w {
            out.push(core::mem::take(&mut line));
            line = String::from(word);
        } else {
            line = cand;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

fn text_rows(rows: &mut Vec<Row>, s: &str, color: u32, w: i32) {
    for l in wrap(s, w, 12) {
        rows.push(Row::Text(l, color));
    }
}

fn kv(rows: &mut Vec<Row>, label: &str, value: &str, color: u32) {
    rows.push(Row::Kv(String::from(label), String::from(value), color, None));
}

/// A value that may be missing: shows the chip when it is.
fn kv_opt(rows: &mut Vec<Row>, label: &str, value: Option<String>, chip: Chip) {
    match value {
        Some(v) => rows.push(Row::Kv(String::from(label), v, ui::TEXT, None)),
        None => rows.push(Row::Kv(String::from(label), String::from("—"), ui::TEXT_FAINT, Some(chip))),
    }
}

fn state_label(s: State) -> &'static str {
    s.name()
}

fn build(d: &Device, w: i32) -> Vec<Row> {
    let mut r: Vec<Row> = Vec::new();
    let ip = d.ip;
    let ports_chip: Chip = ("Ports scannen", Act::MonJump(ip, J_PORTS));
    let scan_chip: Chip = ("Neu scannen", Act::MonJump(ip, J_SCAN));

    // ── Identität ──
    r.push(Row::Head("IDENTITÄT"));
    kv_opt(&mut r, "EIGENER NAME", if d.alias.is_empty() { None } else { Some(d.alias.clone()) }, ("Benennen", Act::DeviceEdit(ip)));
    kv(&mut r, "ANZEIGENAME", &d.title(), ui::TEXT);
    let kind = if d.kind_override.is_some() { format!("{} (manuell)", d.kind.label()) } else { String::from(d.kind.label()) };
    kv(&mut r, "GERÄTETYP", &kind, ui::TEXT);
    let role = if d.is_self { "Dieses Gerät" } else if d.is_gw { "Router / Gateway" } else { "Gerät im lokalen Netz" };
    kv(&mut r, "ROLLE", role, ui::TEXT);
    match &d.product {
        Some(p) => {
            kv(&mut r, "PRODUKT (VERMUTUNG)", &format!("{} · ca. {} %", p.name, p.confidence), if p.confidence >= 70 { ui::TEXT } else { ui::TEXT_DIM });
            if !p.basis.is_empty() {
                text_rows(&mut r, &format!("Grundlage: {}", p.basis), ui::TEXT_FAINT, w);
            }
            if let Some((port, https)) = p.admin {
                kv(&mut r, "VERWALTUNGSSEITE", &format!("{}://{}:{}", if https { "https" } else { "http" }, util::ip_str(&ip), port), ui::TEXT);
                r.push(Row::Kv(String::new(), String::new(), ui::TEXT, Some(("Admin-Seite öffnen", Act::DeviceWeb(ip, port)))));
            }
        }
        None if d.is_self => kv(&mut r, "PRODUKT (VERMUTUNG)", "dieses Gerät", ui::TEXT_FAINT),
        None => r.push(Row::Kv(String::from("PRODUKT (VERMUTUNG)"), String::from("nicht erkannt"), ui::TEXT_FAINT, Some(ports_chip))),
    }
    kv_opt(&mut r, "MODELL (UPNP / MDNS)", if d.model.is_empty() { None } else { Some(d.model.clone()) }, scan_chip);
    kv_opt(&mut r, "HERSTELLER (MAC)", if d.vendor.is_empty() { None } else { Some(d.vendor.clone()) }, scan_chip);
    let host = if d.name.is_empty() { None } else if d.name_src.is_empty() { Some(d.name.clone()) } else { Some(format!("{}  ({})", d.name, d.name_src)) };
    kv_opt(&mut r, "HOSTNAME", host, ("DNS-Abfrage", Act::MonJump(ip, J_DNS)));
    kv(&mut r,"GERÄTE-ID",&d.device_id,ui::TEXT_DIM);
    kv(&mut r,"LINK",&d.link,ui::TEXT_DIM);
    for (index, address) in d.addresses.iter().enumerate() {
        let family = if address.target.ip.is_ipv4() { "IPv4" } else { "IPv6" };
        let selected = address.target.ip == ip;
        let status = if address.online { "erreichbar" } else if address.probeable(util::now_ms()) { "beobachtet" } else { "nicht frisch bestätigt" };
        let color = if address.online { ui::GREEN } else { ui::TEXT_DIM };
        r.push(Row::Kv(format!("{}{}", family, if selected { " · ausgewählt" } else { "" }), address.target.display(), ui::TEXT,
            if selected { None } else { Some(("Auswählen", Act::DeviceAddress(ip, index))) }));
        kv(&mut r, "ADRESSSTATUS", &format!("{} · {}", address.source, status), color);
    }
    kv_opt(&mut r, "MAC-ADRESSE", if d.mac == [0; 6] { None } else { Some(util::mac_str(&d.mac)) }, scan_chip);
    if d.mac != [0; 6] && d.mac[0] & 0x02 != 0 {
        text_rows(&mut r, "Die MAC-Adresse ist lokal vergeben (zufällig oder virtuell). Hersteller und Gerätetyp lassen sich daraus nicht ableiten.", ui::TEXT_FAINT, w);
    }
    if d.is_new {
        r.push(Row::Kv(String::from("VERTRAUEN"), String::from("neu im Netz – noch nicht bestätigt"), ui::YELLOW, Some(("Ist bekannt", Act::DeviceTrust(ip)))));
    } else if d.trusted {
        kv(&mut r, "VERTRAUEN", "als bekannt markiert", ui::GREEN);
    }
    r.push(Row::Gap);

    // ── Betriebssystem ──
    r.push(Row::Head("BETRIEBSSYSTEM"));
    match &d.os {
        Some(o) => {
            kv(&mut r, "VERMUTUNG", &format!("{} · ca. {} % ({})", o.label, o.confidence, o.certainty()), if o.confidence >= 70 { ui::TEXT } else { ui::TEXT_DIM });
            if !o.basis.is_empty() {
                text_rows(&mut r, &format!("Grundlage: {}", o.basis), ui::TEXT_FAINT, w);
            }
        }
        None if d.is_self => kv(&mut r, "VERMUTUNG", "dieses Gerät", ui::TEXT_FAINT),
        None => r.push(Row::Kv(String::from("VERMUTUNG"), String::from(if d.fingerprinted { "nicht erkannt" } else { "wird noch geprüft" }), ui::TEXT_FAINT, Some(ports_chip))),
    }
    if d.evidence.is_empty() {
        r.push(Row::Kv(String::from("TCP-BEOBACHTUNGEN"), String::from("keine gespeichert"), ui::TEXT_FAINT, if d.is_self { None } else { Some(ports_chip) }));
    } else {
        kv(&mut r, "TCP-BEOBACHTUNGEN", &format!("{} gespeichert", d.evidence.len()), ui::TEXT);
        for e in d.evidence.iter().rev() {
            let o = crate::osfp::parse_options(&e.opts);
            let mut t = format!("TTL {} (Start {}) · Fenster {} · Optionen {}", e.ttl, crate::osfp::initial_ttl(e.ttl), e.window, if o.layout.is_empty() { "—" } else { o.layout.as_str() });
            if let Some(m) = o.mss { t.push_str(&format!(" · MSS {}", m)); }
            if let Some(s) = o.wscale { t.push_str(&format!(" · WS {}", s)); }
            t.push_str(if e.df { " · DF" } else { " · kein DF" });
            r.push(Row::Text(t, ui::TEXT_FAINT));
        }
    }
    r.push(Row::Gap);

    // ── Erreichbarkeit ──
    r.push(Row::Head("ERREICHBARKEIT"));
    if d.online {
        kv(&mut r, "STATUS", "online", ui::GREEN);
    } else {
        let chip = if d.mac != [0; 6] { Some(("Wecken", Act::DeviceWake(ip))) } else { None };
        r.push(Row::Kv(String::from("STATUS"), String::from("offline"), ui::RED, chip));
    }
    if d.is_self {
        kv(&mut r, "ANTWORTZEIT", "lokal", ui::TEXT);
    } else if d.rtt_us == u32::MAX {
        r.push(Row::Kv(String::from("ANTWORTZEIT"), String::from("keine Antwort"), ui::TEXT_FAINT, Some(("Ping", Act::MonJump(ip, J_PING)))));
    } else {
        kv(&mut r, "ANTWORTZEIT", &util::fmt_us(d.rtt_us), ui::latency_color(d.rtt_us));
    }
    if d.sent > 0 {
        kv(&mut r, "PAKETVERLUST", &format!("{} % ({} von {} Antworten)", d.loss_pct(), d.recv, d.sent), if d.loss_pct() > 5 { ui::ORANGE } else { ui::TEXT });
    }
    kv(&mut r, "ERSTMALS GESEHEN", &d.first_date, ui::TEXT_DIM);
    kv(&mut r, "ZULETZT GESEHEN", &d.last_date, ui::TEXT_DIM);
    if d.hist.len() > 1 {
        r.push(Row::Spark(d.hist.clone(), ui::latency_color(d.rtt_us)));
    } else if !d.is_self {
        r.push(Row::Kv(String::from("LATENZ-VERLAUF"), String::from("noch nicht erfasst"), ui::TEXT_FAINT, Some(("Ping-Monitor", Act::MonJump(ip, J_PING)))));
    }
    if !d.is_self {
        r.push(Row::Kv(String::from("ROUTE"), String::from("nicht erfasst"), ui::TEXT_FAINT, Some(("Traceroute", Act::MonJump(ip, J_TRACE)))));
    }
    r.push(Row::Gap);

    // ── Dienste ──
    r.push(Row::Head("DIENSTE"));
    // Open ports from both sources: the quick fingerprint of the sonar scan and the port scanner's history.
    let host = port_history::host(ip);
    let mut open: Vec<(u16, bool, String)> = Vec::new();
    for p in &d.ports {
        open.push((*p, false, String::from(ports::service_name(*p, ports::Proto::Tcp))));
    }
    if let Some(h) = &host {
        for p in h.ports.iter().filter(|p| p.last_state == State::Open) {
            if !open.iter().any(|o| o.0 == p.port && o.1 == p.udp) {
                let name = if p.service.is_empty() { String::from(ports::service_name(p.port, if p.udp { ports::Proto::Udp } else { ports::Proto::Tcp })) } else { p.service.clone() };
                open.push((p.port, p.udp, name));
            }
        }
    }
    open.sort_by_key(|o| (o.1, o.0));
    if open.is_empty() {
        let v = match &host {
            Some(h) => format!("keine offen (letzter Scan {})", h.last_scan),
            None if d.fingerprinted => String::from("keine typischen Ports offen (nur Kurzcheck)"),
            None => String::from("noch nicht geprüft"),
        };
        r.push(Row::Kv(String::from("OFFENE PORTS"), v, ui::TEXT_FAINT, Some(ports_chip)));
    }
    for (p, udp, name) in &open {
        let (v, col) = with_check(String::from(if name.is_empty() { "offen" } else { name.as_str() }), ui::TEAL, ip, *p, *udp);
        r.push(Row::Kv(format!("{} {}", if *udp { "UDP" } else { "TCP" }, p), v, col, Some(check_chip(ip, *p, *udp))));
    }
    for s in &d.services {
        r.push(Row::Kv(String::from("ANGEBOTEN"), s.clone(), ui::TEXT, None));
    }
    if d.services.is_empty() && !d.is_self {
        r.push(Row::Kv(String::from("MDNS / UPNP"), String::from("nichts angekündigt"), ui::TEXT_FAINT, Some(scan_chip)));
    }
    for pg in &d.pages {
        let mut v = format!("{} {}", if pg.https { "HTTPS" } else { "HTTP" }, pg.status);
        if !pg.server.is_empty() {
            v.push_str(&format!(" · {}", pg.server));
        }
        if !pg.title.is_empty() {
            v.push_str(&format!(" · „{}“", pg.title));
        }
        r.push(Row::Kv(format!("WEB :{}", pg.port), v, ui::TEXT, Some(("Öffnen", Act::DeviceWeb(ip, pg.port)))));
        if !pg.location.is_empty() {
            text_rows(&mut r, &format!("Weiterleitung: {}", pg.location), ui::TEXT_FAINT, w);
        }
        if !pg.cert.is_empty() {
            text_rows(&mut r, &format!("Zertifikat: {}", pg.cert), ui::TEXT_FAINT, w);
        }
    }
    r.push(Row::Gap);

    // ── Port-Historie ──
    r.push(Row::Head("PORT-HISTORIE"));
    match &host {
        Some(h) => {
            kv(&mut r, "SCANS", &format!("{}", h.scans), ui::TEXT);
            kv(&mut r, "ERSTER SCAN", &h.first_scan, ui::TEXT_DIM);
            kv(&mut r, "LETZTER SCAN", &h.last_scan, ui::TEXT_DIM);
            if h.ports.is_empty() {
                kv(&mut r, "JE OFFEN GEWESEN", "keine Ports", ui::TEXT_DIM);
            }
            for p in &h.ports {
                let proto = if p.udp { "UDP" } else { "TCP" };
                let svc = if p.service.is_empty() { String::new() } else { format!("{} · ", p.service) };
                let v = format!("{}{} · {}× offen · seit {}", svc, state_label(p.last_state), p.open_count, p.first_open);
                let col = if p.last_state == State::Open { ui::TEAL } else { ui::TEXT_DIM };
                let (v, col) = with_check(v, col, ip, p.port, p.udp);
                r.push(Row::Kv2(format!("{} {}", proto, p.port), v, col, check_chip(ip, p.port, p.udp), ("Verlauf", Act::HistOpen(crate::port_history::address_key(ip), p.port, p.udp))));
                if !p.banner.is_empty() {
                    let b: String = p.banner.chars().filter(|c| !c.is_control()).take(200).collect();
                    text_rows(&mut r, &format!("Banner: {}", b), ui::TEXT_FAINT, w);
                }
            }
        }
        None => r.push(Row::Kv(String::from("SCANS"), String::from("noch nie gescannt"), ui::TEXT_FAINT, Some(ports_chip))),
    }
    r.push(Row::Gap);

    // ── Sicherheit ──
    r.push(Row::Head("SICHERHEIT"));
    let mut found = 0;
    let mut seen: Vec<(u16, bool)> = Vec::new();
    let mut check = |r: &mut Vec<Row>, port: u16, udp: bool, service: &str, banner: &str| {
        if seen.contains(&(port, udp)) {
            return;
        }
        seen.push((port, udp));
        for a in port_rules::advisories(port, udp, service, banner) {
            found += 1;
            r.push(Row::Kv(format!("{} {}", if udp { "UDP" } else { "TCP" }, port), String::from("Hinweis"), ui::ORANGE, None));
            text_rows(r, a, ui::TEXT_DIM, w);
        }
    };
    if let Some(h) = &host {
        for p in h.ports.iter().filter(|p| p.last_state == State::Open) {
            check(&mut r, p.port, p.udp, &p.service, &p.banner);
        }
    }
    for p in &d.ports {
        check(&mut r, *p, false, ports::service_name(*p, ports::Proto::Tcp), "");
    }
    if found == 0 {
        let v = if host.is_some() || !d.ports.is_empty() { "keine Auffälligkeiten in den vorhandenen Daten" } else { "keine Datenbasis – erst Ports scannen" };
        let chip = if host.is_none() && d.ports.is_empty() { Some(ports_chip) } else { None };
        r.push(Row::Kv(String::from("PORT-HINWEISE"), String::from(v), if chip.is_some() { ui::TEXT_FAINT } else { ui::GREEN }, chip));
    }
    r.push(Row::Kv(String::from("SICHERHEITSPRÜFUNG"), String::from("folgt – dieser Bereich nimmt die Prüfergebnisse auf"), ui::TEXT_FAINT, None));
    r
}

pub fn draw(app: &mut App, area: Rect) {
    let mut devs = scan::ST.lock().devices.clone();
    let fallback_ip = app.drive_device.as_ref().and_then(|requested| {
        let known = devs.iter().find(|d| d.link == requested.link && d.ip == requested.ip)
            .or_else(|| devs.iter().find(|d| d.link == requested.link &&
                d.addresses.iter().any(|a| a.target == requested.addresses[0].target)));
        let selected = known.map(|d| d.ip).unwrap_or(requested.ip);
        let fallback = known.is_none();
        if app.selected != Some(selected) {
            app.selected = Some(selected);
            app.dev_reveal = util::now_ms().wrapping_add(2500);
            app.mon_scroll = 0;
        }
        // Only the selected current-link device can represent this IP in a
        // monitor whose selection and actions are keyed by primary address.
        devs.retain(|d| d.ip != selected || d.link == requested.link);
        if fallback {
            devs.push(requested.clone());
            Some(selected)
        } else {
            None
        }
    });
    devs.sort_by_key(|d| (!d.is_self, !d.is_new, !d.online, d.ip));
    let body = crate::page_sonar::header(app, area, "Gerätemonitor", "Alles, was über ein Gerät bekannt ist – fehlende Daten lassen sich direkt nachholen");

    if app.selected.map(|ip| !devs.iter().any(|d| d.ip == ip)).unwrap_or(true) {
        app.selected = devs.first().map(|d| d.ip);
        app.mon_scroll = 0;
    }
    let lw = 270.min(body.w / 3);
    let list_r = Rect::new(body.x, body.y, lw, body.h);
    let detail_r = Rect::new(body.x + lw + 16, body.y, body.w - lw - 16, body.h);

    // ── Device list ──
    let running = scan::RUN.load(Ordering::Relaxed);
    let lc = ui::card(&mut app.ui, list_r, "GERÄTE");
    let row_h = 44;
    let list = Rect::new(lc.x - 6, lc.y + 8, lc.w + 12, lc.bottom() - lc.y - 4);
    let visible = (list.h / row_h).max(1) as usize;
    if app.dev_reveal != 0 && (app.dev_reveal.wrapping_sub(util::now_ms()) as i32) < 0 {
        app.dev_reveal = 0;
    }
    if app.dev_reveal != 0 {
        if let Some(pos) = app.selected.and_then(|ip| devs.iter().position(|d| d.ip == ip)) {
            if pos < app.dev_scroll {
                app.dev_scroll = pos;
            } else if pos >= app.dev_scroll + visible {
                app.dev_scroll = pos + 1 - visible;
            }
        }
    }
    app.dev_scroll = app.dev_scroll.min(devs.len().saturating_sub(visible));
    app.ui.scrolls.push((list, 0));
    for (vi, d) in devs.iter().skip(app.dev_scroll).take(visible).enumerate() {
        let rr = Rect::new(list.x, list.y + vi as i32 * row_h, list.w - 8, row_h - 3);
        let sel = app.selected == Some(d.ip);
        let hov = app.ui.hovered(&rr);
        let fb = &mut app.ui.fb;
        if sel {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, rgb(14, 80, 130), 200);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 8, 1, ui::CYAN, 160);
        } else if hov {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, ui::PANEL_HI, 170);
        }
        let oc = if d.is_new { ui::YELLOW } else if d.online { ui::GREEN } else { ui::TEXT_FAINT };
        fb.disc(rr.x as f32 + 12.0, rr.y as f32 + rr.h as f32 / 2.0, 3.5, oc, 255);
        ui::device_icon(fb, d.kind, rr.x as f32 + 36.0, rr.y as f32 + rr.h as f32 / 2.0, ui::CYAN_DIM);
        fb.text_fit(rr.x + 56, rr.y + 5, 13, FONT_BOLD, if d.online { ui::TEXT } else { ui::TEXT_FAINT }, &d.title(), rr.w - 62);
        fb.text_fit(rr.x + 56, rr.y + 23, 11, FONT_MONO, ui::TEXT_FAINT, &d.address_label(), rr.w - 62);
        app.ui.hit(rr, Act::MonSelect(d.ip));
    }
    if devs.is_empty() {
        let msg = if running { "Suche nach Geräten…" } else { "Noch keine Geräte – im Sonar scannen" };
        app.ui.fb.text_fit(lc.x, lc.y + 20, 12, FONT_REG, ui::TEXT_FAINT, msg, lc.w);
    }
    ui::scrollbar(&mut app.ui.fb, Rect::new(list.right() - 6, list.y, 4, list.h), devs.len(), visible, app.dev_scroll);

    // ── Detail ──
    let Some(d) = app.selected.and_then(|ip| devs.iter().find(|d| d.ip == ip)).cloned() else {
        let c = ui::card(&mut app.ui, detail_r, "GERÄTEDATEN");
        app.ui.fb.text_fit(c.x, c.y + 20, 13, FONT_REG, ui::TEXT_FAINT, "Kein Gerät ausgewählt", c.w);
        return;
    };
    if Some(d.ip) == fallback_ip {
        let c = ui::card(&mut app.ui, detail_r, "GERÄTEDATEN");
        app.ui.fb.text_fit(c.x, c.y + 6, 20, FONT_BOLD, ui::TEXT, &d.address_label(), c.w);
        app.ui.fb.text_fit(c.x, c.y + 36, 13, FONT_REG, ui::TEXT_DIM,
            "Server aus der Netzlaufwerkliste · noch kein Eintrag im Geräteinventar", c.w);
        return;
    }
    let mut d = d;
    crate::devdata::restore(&mut d);
    let card = ui::card(&mut app.ui, detail_r, "GERÄTEDATEN");
    let dc = crate::page_device_stats::toolbar(app, card);
    if app.mon_tab == 1 {
        crate::page_device_stats::draw(app, dc, &d);
        return;
    }
    let rows = build(&d, dc.w - 240);

    // Scroll is in rows; keep the last row reachable.
    let mut max_scroll = rows.len();
    let mut used = 0;
    while max_scroll > 0 && used + rows[max_scroll - 1].height() <= dc.h {
        used += rows[max_scroll - 1].height();
        max_scroll -= 1;
    }
    app.mon_scroll = app.mon_scroll.min(max_scroll);
    app.ui.scrolls.push((dc, SCROLL_ID));

    let label_w = 220;
    let mut y = dc.y;
    let mut shown = 0;
    for row in rows.iter().skip(app.mon_scroll) {
        if y + row.height() > dc.bottom() {
            break;
        }
        shown += 1;
        match row {
            Row::Head(t) => {
                let fb = &mut app.ui.fb;
                fb.text(dc.x, y + 14, 12, FONT_BOLD, ui::CYAN, t);
                fb.hline(dc.x + Fb::text_w(t, 12, FONT_BOLD) + 12, y + 22, dc.w - Fb::text_w(t, 12, FONT_BOLD) - 24, ui::CYAN, 40);
            }
            Row::Kv(label, value, color, chip) => {
                let chips: Vec<Chip> = chip.iter().copied().collect();
                kv_row(app, dc, y, label_w, label, value, *color, &chips);
            }
            Row::Kv2(label, value, color, c1, c2) => {
                kv_row(app, dc, y, label_w, label, value, *color, &[*c1, *c2]);
            }
            Row::Text(t, color) => {
                app.ui.fb.text_fit(dc.x + label_w, y + 2, 12, FONT_REG, *color, t, dc.w - label_w - 14);
            }
            Row::Spark(hist, color) => {
                let fb = &mut app.ui.fb;
                fb.text(dc.x, y + 4, 11, FONT_BOLD, ui::TEXT_FAINT, "LATENZ-VERLAUF");
                ui::sparkline(fb, Rect::new(dc.x + label_w, y + 2, dc.w - label_w - 14, 64), hist, *color);
            }
            Row::Gap => {}
        }
        y += row.height();
    }
    ui::scrollbar(&mut app.ui.fb, Rect::new(dc.right() - 4, dc.y, 4, dc.h), rows.len(), shown.max(1), app.mon_scroll);
}

/// One label/value row with right-aligned chips (first chip rightmost).
fn kv_row(app: &mut App, dc: Rect, y: i32, label_w: i32, label: &str, value: &str, color: u32, chips: &[Chip]) {
    let mut vw = dc.w - label_w - 20;
    let mut right = dc.right() - 14;
    for (text, act) in chips {
        let cw = Fb::text_w(text, 11, FONT_BOLD) + 16;
        let cx = right - cw;
        let r = Rect::new(cx, y + 3, cw, 20);
        let live = *act != Act::Noop;
        let hov = live && app.ui.hovered(&r);
        let col = if !live { ui::TEXT_DIM } else if hov { ui::CYAN } else { ui::ORANGE };
        ui::pill(&mut app.ui.fb, cx, y + 3, text, col);
        if live {
            app.ui.hit(r, *act);
        }
        right = cx - 6;
        vw -= cw + 6;
    }
    let fb = &mut app.ui.fb;
    fb.text(dc.x, y + 6, 11, FONT_BOLD, ui::TEXT_FAINT, label);
    fb.text_fit(dc.x + label_w, y + 4, 14, FONT_REG, color, value, vw.max(40));
}

/// "Prüfen" chip of a port, or a passive "prüft…" while its check runs.
fn check_chip(ip: core::net::IpAddr, port: u16, udp: bool) -> Chip {
    if crate::portcheck::running(ip, port, udp) { ("prüft…", Act::Noop) } else { ("Prüfen", Act::MonCheck(ip, port, udp)) }
}

/// Value text of a port row with the result of the latest check appended.
fn with_check(base: String, color: u32, ip: core::net::IpAddr, port: u16, udp: bool) -> (String, u32) {
    match crate::portcheck::last(ip, port, udp) {
        Some(o) => {
            let c = match o.state { State::Open => ui::TEAL, State::Closed => ui::RED, State::Filtered => ui::ORANGE };
            (format!("{} · Prüfung {}: {}", base, &o.at[o.at.len().min(11)..o.at.len().min(16)], crate::portcheck::state_text(o.state)), c)
        }
        None => (base, color),
    }
}
