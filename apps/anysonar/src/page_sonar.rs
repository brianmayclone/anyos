//! Sonar page: radar, live statistics, selected-device dossier and the
//! device table.

use crate::gfx::{rgb, Fb, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::scan::{self, Device, Phase};
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{util, App};
use anyos_std::{format, String, Vec};
use core::sync::atomic::Ordering;

/// Page header with title, subtitle; returns the body rect.
pub fn header(app: &mut App, area: Rect, title: &str, subtitle: &str) -> Rect {
    let fb = &mut app.ui.fb;
    fb.text(area.x, area.y, 28, FONT_BOLD, ui::TEXT, title);
    fb.text(area.x + 1, area.y + 38, 13, FONT_REG, ui::TEXT_DIM, subtitle);
    Rect::new(area.x, area.y + 74, area.w, area.h - 74)
}

fn sorted_devices() -> (Vec<Device>, Phase, u32, String, Option<(u32, String)>, u32, u32) {
    let st = scan::ST.lock();
    let mut devs = st.devices.clone();
    devs.sort_by_key(|d| (!d.is_self, !d.is_new, !d.online, d.ip));
    let last = st.feed.last().cloned();
    (devs, st.phase, st.progress, st.status.clone(), last, st.started, st.finished)
}

pub fn draw(app: &mut App, area: Rect) {
    let (devs, phase, progress, status, last_feed, started, finished) = sorted_devices();
    let running = scan::RUN.load(Ordering::Relaxed);
    let body = header(app, area, "Sonar", "Alle Geräte in deinem Netzwerk – identifiziert und live überwacht");

    // Header actions.
    let bw = 150;
    let br = Rect::new(area.right() - bw, area.y + 6, bw, 38);
    if running {
        ui::button(&mut app.ui, br, "Scan stoppen", Act::ScanStop, BtnStyle::Danger, true);
    } else {
        ui::button(&mut app.ui, br, "Neu scannen", Act::ScanStart, BtnStyle::Primary, !app.scan_pool.busy());
    }
    crate::page_activity::button(app, area, "scan");
    // Activity ticker.
    if let Some((at, msg)) = last_feed {
        let age = util::now_ms().wrapping_sub(at);
        let c = if age < 3000 { ui::CYAN } else { ui::TEXT_FAINT };
        let fb = &mut app.ui.fb;
        let x = br.x - 134;
        fb.text_right(x, area.y + 8, 11, FONT_BOLD, ui::TEXT_FAINT, "LETZTE AKTIVITÄT");
        let mw = (x - area.x - 420).max(120);
        let tw = Fb::text_w(&msg, 12, FONT_REG).min(mw);
        fb.text_fit(x - tw, area.y + 26, 12, FONT_REG, c, &msg, mw);
    }

    let table_min = 170;
    let rs = (body.h - table_min - 14).min(body.w * 52 / 100).min(560).max(280);
    let radar_r = Rect::new(body.x, body.y, rs, rs);
    {
        let fb = &mut app.ui.fb;
        fb.glow(radar_r.x as f32 + rs as f32 / 2.0, radar_r.y as f32 + rs as f32 / 2.0, rs as f32 * 0.62, ui::CYAN, 0.10);
    }
    // Row hovered in the table last frame lights up its blip.
    let linked = app.dev_hover.take();
    app.radar.draw(&mut app.ui, radar_r, &devs, app.selected, linked, running && phase != Phase::Live);
    // Zoom chips; reset once the view was changed.
    let mut cx = radar_r.x;
    cx += ui::chip(&mut app.ui, cx, radar_r.y + 2, "+", false, Act::RadarZoom(1), true) + 6;
    cx += ui::chip(&mut app.ui, cx, radar_r.y + 2, "-", false, Act::RadarZoom(-1), app.radar.zoom > 1.01) + 6;
    if app.radar.zoom > 1.01 {
        app.ui.fb.text(cx + 2, radar_r.y + 9, 11, FONT_BOLD, ui::CYAN, &format!("×{:.1}", app.radar.zoom));
    }
    // Reset in the free bottom-left corner, clear of the compass labels.
    if app.radar.zoom > 1.01 || app.radar.rot != 0.0 {
        ui::chip(&mut app.ui, radar_r.x, radar_r.bottom() - 30, "Zurücksetzen", false, Act::RadarReset, true);
    }

    // Right column.
    let rx = radar_r.right() + 18;
    let rw = body.right() - rx;
    let tile_h = 86;
    let online = devs.iter().filter(|d| d.online).count();
    let rtts: Vec<u32> = devs.iter().filter(|d| !d.is_self && d.rtt_us != u32::MAX).map(|d| d.rtt_us).collect();
    let avg = if rtts.is_empty() { u32::MAX } else { rtts.iter().sum::<u32>() / rtts.len() as u32 };
    let tw = (rw - 24) / 3;
    ui::stat_tile(&mut app.ui, Rect::new(rx, body.y, tw, tile_h), "GERÄTE ONLINE", &format!("{} / {}", online, devs.len()), ui::GREEN, "im lokalen Subnetz");
    ui::stat_tile(&mut app.ui, Rect::new(rx + tw + 12, body.y, tw, tile_h), "Ø ANTWORTZEIT", &util::fmt_us(avg), ui::latency_color(avg), &if rtts.len() == 1 { String::from("1 Gerät antwortet auf Ping") } else { format!("{} Geräte antworten auf Ping", rtts.len()) });
    let pr = Rect::new(rx + 2 * (tw + 12), body.y, rw - 2 * (tw + 12), tile_h);
    let elapsed = if finished != 0 { finished.wrapping_sub(started) } else { util::now_ms().wrapping_sub(started) };
    let sub = if phase == Phase::Live { format!("Scan in {}", util::fmt_duration(elapsed)) } else { status.clone() };
    let phase_col = match phase {
        Phase::Error => ui::RED,
        Phase::Live => ui::TEAL,
        Phase::Idle => ui::TEXT_DIM,
        _ => ui::CYAN,
    };
    let label = if Fb::text_w(phase.label(), 16, FONT_BOLD) > pr.w - 24 { phase.short() } else { phase.label() };
    ui::stat_tile(&mut app.ui, pr, "STATUS", label, phase_col, &sub);
    if running && phase != Phase::Live {
        let fb = &mut app.ui.fb;
        let bw = pr.w - 28;
        fb.rrect(pr.x + 14, pr.y + 62, bw, 4, 2, ui::CYAN_DIM, 60);
        let pw = bw * progress as i32 / 1000;
        fb.rrect(pr.x + 14, pr.y + 62, pw.max(4), 4, 2, ui::CYAN, 230);
        fb.glow((pr.x + 14 + pw) as f32, (pr.y + 64) as f32, 10.0, ui::CYAN, 0.7);
    }

    let detail = Rect::new(rx, body.y + tile_h + 14, rw, rs - tile_h - 14);
    draw_detail(app, detail, &devs);

    if crate::wake::RUN.load(Ordering::Relaxed) {
        app.ui.fb.text_fit(body.x,radar_r.bottom()-12,11,FONT_REG,ui::CYAN,&crate::wake::STATUS.lock(),rs-95);
        ui::button(&mut app.ui,Rect::new(radar_r.right()-90,radar_r.bottom()-20,90,26),"Abbrechen",Act::WakeStop,BtnStyle::Secondary,true);
    }
    let error=crate::store::error();
    let reserve=if error.is_empty() {0}else{22};
    let table = Rect::new(body.x, radar_r.bottom() + 14, body.w, body.bottom() - radar_r.bottom() - 14-reserve);
    draw_table(app, table, &devs);
    if !error.is_empty() { app.ui.fb.text_fit(body.x,body.bottom()-14,11,FONT_REG,ui::ORANGE,&error,body.w); }
    // Hover card last, above the table.
    let sel = app.selected;
    app.radar.draw_tooltip(&mut app.ui, &devs, sel, body);
}

fn draw_detail(app: &mut App, r: Rect, devs: &[Device]) {
    let sel = app.selected.and_then(|ip| devs.iter().find(|d| d.ip == ip)).cloned();
    let content = ui::card(&mut app.ui, r, "ZIEL-DOSSIER");
    let t = app.ui.t;
    let Some(d) = sel else {
        let fb = &mut app.ui.fb;
        let cx = content.x as f32 + content.w as f32 / 2.0;
        let cy = content.y as f32 + content.h as f32 / 2.0 - 16.0;
        let p = (t * 0.7) % 1.0;
        fb.ring(cx, cy, 18.0 + p * 30.0, 1.4, ui::CYAN, ((1.0 - p) * 160.0) as u32);
        fb.ring(cx, cy, 16.0, 1.4, ui::CYAN_DIM, 160);
        fb.disc(cx, cy, 3.0, ui::CYAN, 255);
        fb.text_center(cx as i32, cy as i32 + 44, 13, FONT_BOLD, ui::TEXT_DIM, "Kein Ziel ausgewählt");
        fb.text_center(cx as i32, cy as i32 + 64, 12, FONT_REG, ui::TEXT_FAINT, "Klicke einen Punkt im Radar oder eine Zeile der Liste an");
        fb.text_center(cx as i32, cy as i32 + 82, 11, FONT_REG, ui::TEXT_FAINT, "Radar: Mausrad zoomt, Ziehen dreht");
        return;
    };
    ui::button(&mut app.ui,Rect::new(content.right()-100,content.y+27,100,26),"Bearbeiten",Act::DeviceEdit(d.ip),BtnStyle::Secondary,true);
    let fb = &mut app.ui.fb;
    // Identity block.
    let ix = content.x as f32 + 26.0;
    let iy = content.y as f32 + 24.0;
    let kc = if d.online { ui::CYAN } else { ui::RED };
    fb.glow(ix, iy, 34.0, kc, 0.35);
    fb.disc(ix, iy, 24.0, rgb(6, 40, 74), 255);
    fb.ring(ix, iy, 24.0, 1.5, kc, 220);
    let sweep = t * 2.0;
    fb.arc(ix, iy, 28.0, 2.0, sweep, 1.2, kc, 200, true);
    ui::device_icon(fb, d.kind, ix, iy, rgb(220, 250, 255));
    let tx = content.x + 64;
    let title_w = content.right() - tx - 90;
    fb.text_fit(tx, content.y + 2, 19, FONT_BOLD, ui::TEXT, &d.title(), title_w);
    fb.text_fit(tx, content.y + 30, 12, FONT_REG, ui::CYAN, d.kind.label(),(content.right()-tx-108).max(0));
    let (pill_txt, pill_c) = if d.online { ("ONLINE", ui::GREEN) } else { ("OFFLINE", ui::RED) };
    let pw = Fb::text_w(pill_txt, 11, FONT_BOLD) + 16;
    ui::pill(fb, content.right() - pw, content.y + 4, pill_txt, pill_c);

    // Facts grid.
    let gy = content.y + 62;
    let colw = content.w / 2 - 8;
    let host = if d.name.is_empty() { String::from("—") } else if d.name_src.is_empty() { d.name.clone() } else { format!("{}  ({})", d.name, d.name_src) };
    let mac = if d.mac == [0; 6] { String::from("—") } else { util::mac_str(&d.mac) };
    let (os_text, os_color) = match &d.os {
        Some(o) => (
            format!("{} · ca. {} %", o.label, o.confidence),
            if o.confidence >= 70 { ui::TEXT } else { ui::TEXT_DIM },
        ),
        None if d.is_self || d.fingerprinted => (String::from("nicht erkannt"), ui::TEXT_FAINT),
        None => (String::from("wird geprüft…"), ui::TEXT_FAINT),
    };
    let (product_text, product_color) = match &d.product {
        Some(p) => (
            format!("{} · ca. {} %", p.name, p.confidence),
            if p.confidence >= 70 { ui::TEXT } else { ui::TEXT_DIM },
        ),
        None if d.is_self => (String::from("dieses Gerät"), ui::TEXT_FAINT),
        None if d.fingerprinted => (String::from("nicht erkannt"), ui::TEXT_FAINT),
        None => (String::from("wird geprüft…"), ui::TEXT_FAINT),
    };
    let facts: [(&str, String, u32); 9] = [
        // Most important first: small windows show only the first rows.
        ("IP-ADRESSE", format!("{} · {} Adressen", d.address_label(), d.addresses.len()), ui::TEXT),
        ("ANTWORTZEIT", if d.is_self { String::from("lokal") } else { util::fmt_us(d.rtt_us) }, ui::latency_color(d.rtt_us)),
        ("HERSTELLER", ui::or_dash(&d.vendor), ui::TEXT),
        ("GERÄT (VERMUTUNG)", product_text, product_color),
        ("BETRIEBSSYSTEM (VERMUTUNG)", os_text, os_color),
        ("HOSTNAME", host, ui::TEXT),
        ("MAC-ADRESSE", mac, ui::TEXT),
        ("ERSTMALS GESEHEN", d.first_date.clone(), ui::TEXT_DIM),
        ("ZULETZT GESEHEN", d.last_date.clone(), ui::TEXT_DIM),
    ];
    let row_h = 40;
    let rows = ((content.bottom() - gy - 90) / row_h).clamp(1, 5) as usize;
    for (i, (l, v, c)) in facts.iter().enumerate().take(rows * 2) {
        let x = content.x + (i % 2) as i32 * (colw + 16);
        let y = gy + (i / 2) as i32 * row_h;
        ui::label_value(fb, x, y, colw, l, v, *c);
    }
    let after = gy + rows as i32 * row_h + 4;

    // Open services + latency trend.
    let mut y = after;
    if y + 60 < content.bottom() {
        fb.text(content.x, y, 11, FONT_BOLD, ui::TEXT_FAINT, "OFFENE DIENSTE");
        let mut x = content.x;
        let py = y + 16;
        if d.ports.is_empty() {
            let s = if !d.services.is_empty() { d.services[0].as_str() } else if !d.online { "offline · letzter Stand gespeichert" } else if d.fingerprinted { "keine typischen Ports offen" } else { "wird geprüft…" };
            fb.text_fit(x, py + 3, 12, FONT_REG, ui::TEXT_DIM, s, content.w);
        }
        for p in &d.ports {
            let name = crate::ports::service_name(*p, crate::ports::Proto::Tcp);
            let label = if name.is_empty() { format!("{}", p) } else { format!("{} {}", p, name) };
            let w = Fb::text_w(&label, 11, FONT_BOLD) + 16;
            if x + w > content.right() {
                break;
            }
            ui::pill(fb, x, py, &label, ui::TEAL);
            x += w + 6;
        }
        y += 48;
    }
    if y + 50 < content.bottom() - 44 && d.hist.len() > 1 {
        fb.text(content.x, y, 11, FONT_BOLD, ui::TEXT_FAINT, "LATENZ-VERLAUF");
        let loss = format!("Verlust {}%", d.loss_pct());
        fb.text_right(content.right(), y, 11, FONT_REG, ui::TEXT_DIM, &loss);
        let sr = Rect::new(content.x, y + 16, content.w, (content.bottom() - 50 - y - 16).min(56));
        ui::sparkline(fb, sr, &d.hist, ui::latency_color(d.rtt_us));
    }

    // Actions: buttons sized to their labels, laid out while they fit.
    let by = content.bottom() - 34;
    let admin = d.product.as_ref().and_then(|p| p.admin).map(|(port, _)| port);
    let web = admin.or_else(|| [80u16, 443, 8080, 8000, 5000].iter().copied().find(|p| d.ports.contains(p)));
    let mut acts: Vec<(&str, Act, BtnStyle)> = Vec::new();
    if !d.online && d.mac != [0;6] {
        acts.push(("Wecken",Act::DeviceWake(d.ip),BtnStyle::Primary));
    }
    if d.is_new { acts.push(("Ist bekannt",Act::DeviceTrust(d.ip),BtnStyle::Secondary)); }
    acts.extend_from_slice(&[
        ("Ports scannen", Act::DeviceTool(d.ip, 1), BtnStyle::Primary),
        ("Ping", Act::DeviceTool(d.ip, 2), BtnStyle::Secondary),
        ("Traceroute", Act::DeviceTool(d.ip, 3), BtnStyle::Secondary),
        ("DNS-Abfrage", Act::DeviceTool(d.ip, 4), BtnStyle::Secondary),
        ("Gerätemonitor", Act::DeviceOpen(d.ip), BtnStyle::Secondary),
    ]);
    if let Some(p) = web {
        let label = if admin.is_some() { "Admin-Seite öffnen" } else { "Web öffnen" };
        acts.push((label, Act::DeviceWeb(d.ip, p), BtnStyle::Secondary));
    }
    let mut bx = content.x;
    for (label, act, style) in acts {
        let bw = (Fb::text_w(label, 13, FONT_BOLD) + 32).max(72);
        if bx + bw > content.right() + 1 {
            break;
        }
        ui::button(&mut app.ui, Rect::new(bx, by, bw, 34), label, act, style, true);
        bx += bw + 8;
    }
}

/// Device table column keys.
const D_IP: u8 = 1;
const D_NAME: u8 = 2;
const D_VENDOR: u8 = 3;
const D_KIND: u8 = 4;
const D_MAC: u8 = 5;
const D_RTT: u8 = 6;
const D_PORTS: u8 = 7;

fn dev_rtt(d: &Device) -> u32 {
    if d.is_self { 0 } else { d.rtt_us }
}

fn sort_devices(devs: &mut Vec<Device>, s: ui::Sort) {
    ui::apply_sort(
        devs,
        s,
        |d, k| match k {
            D_VENDOR => d.vendor.is_empty(),
            D_MAC => d.mac == [0; 6],
            D_RTT => dev_rtt(d) == u32::MAX,
            D_PORTS => !d.fingerprinted,
            _ => false,
        },
        |a, b, k| match k {
            D_IP => a.ip.cmp(&b.ip),
            D_NAME => ui::cmp_ci(&a.title(), &b.title()),
            D_VENDOR => ui::cmp_ci(&a.vendor, &b.vendor),
            D_KIND => ui::cmp_ci(a.kind.label(), b.kind.label()),
            D_MAC => a.mac.cmp(&b.mac),
            D_RTT => dev_rtt(a).cmp(&dev_rtt(b)),
            D_PORTS => a.ports.len().cmp(&b.ports.len()),
            _ => core::cmp::Ordering::Equal,
        },
    );
}

fn draw_table(app: &mut App, r: Rect, devs: &[Device]) {
    if r.h < 70 {
        return;
    }
    let mut devs = devs.to_vec();
    sort_devices(&mut devs, app.sorts[ui::SORT_DEVICES as usize]);
    let devs = &devs[..];
    let content = ui::card(&mut app.ui, r, "ENTDECKTE GERÄTE");
    {
        let fb = &mut app.ui.fb;
        let n = format!("{} Einträge · Doppelklick = Port-Scan · > = Gerätemonitor", devs.len());
        fb.text_right(r.right() - 18, r.y + 14, 11, FONT_REG, ui::TEXT_FAINT, &n);
    }
    let ipv6 = devs.iter().any(|d| d.ip.is_ipv6());
    let ip_width = if ipv6 { (content.w / 4).clamp(124, 260) } else { 130 };
    let wide = content.w > if ipv6 { 1040 } else { 900 };
    let cols: Vec<(&str, i32, u8)> = if wide {
        alloc::vec![("", 30, ui::NO_SORT), ("IP-ADRESSE", ip_width, D_IP), ("NAME", 0, D_NAME), ("HERSTELLER", 190, D_VENDOR), ("TYP", 150, D_KIND), ("MAC", 160, D_MAC), ("LATENZ", 80, D_RTT), ("PORTS", 70, D_PORTS)]
    } else {
        alloc::vec![("", 30, ui::NO_SORT), ("IP-ADRESSE", ip_width, D_IP), ("NAME", 0, D_NAME), ("HERSTELLER", 150, D_VENDOR), ("TYP", 130, D_KIND), ("LATENZ", 76, D_RTT)]
    };
    let fixed: i32 = cols.iter().map(|c| c.1).sum();
    let flex = (content.w - fixed - 10).max(80);
    let widths: Vec<i32> = cols.iter().map(|c| if c.1 == 0 { flex } else { c.1 }).collect();
    let hdr: Vec<(&str, i32, u8)> = cols.iter().zip(widths.iter()).map(|(c, w)| (c.0, *w, c.2)).collect();
    let sort = app.sorts[ui::SORT_DEVICES as usize];
    ui::sort_header(&mut app.ui, content.x, content.y - 4, &hdr, ui::SORT_DEVICES, sort);

    let row_h = 30;
    let list = Rect::new(content.x - 6, content.y + 14, content.w + 12, content.bottom() - content.y - 10);
    let visible = (list.h / row_h).max(1) as usize;
    // A device picked in the radar scrolls its row into view.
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
    let max_scroll = devs.len().saturating_sub(visible);
    if app.dev_scroll > max_scroll {
        app.dev_scroll = max_scroll;
    }
    app.ui.scrolls.push((list, 0));
    let now = util::now_ms();
    for (vi, d) in devs.iter().skip(app.dev_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        let rr = Rect::new(list.x, y, list.w - 8, row_h - 2);
        let sel = app.selected == Some(d.ip);
        let own_hov = app.ui.hovered(&rr);
        if own_hov {
            app.dev_hover = Some(d.ip);
        }
        // Hovering its blip in the radar marks the row too.
        let hov = own_hov || app.radar.hover == Some(d.ip);
        let fb = &mut app.ui.fb;
        if sel {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, rgb(14, 80, 130), 200);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 8, 1, ui::CYAN, 160);
            if hov {
                fb.add_rect(rr.x, rr.y, rr.w, rr.h, ui::CYAN, 30);
            }
        } else if hov {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, ui::PANEL_HI, 170);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 8, 1, ui::CYAN_DIM, 140);
        } else if vi % 2 == 1 {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, ui::PANEL_HI, 50);
        }
        // Fresh rows flash.
        let age = now.wrapping_sub(d.first_seen);
        if age < 1500 {
            let a = ((1.0 - age as f32 / 1500.0) * 90.0) as u32;
            fb.add_rect(rr.x, rr.y, rr.w, rr.h, ui::CYAN, a);
        }
        let ty = y + 8;
        let mut x = content.x;
        let oc = if d.is_new { ui::YELLOW } else if d.online { ui::GREEN } else { ui::TEXT_FAINT };
        fb.glow(x as f32 + 9.0, y as f32 + 14.0, 8.0, oc, 0.35);
        fb.disc(x as f32 + 9.0, y as f32 + 14.0, 3.5, oc, 255);
        x += widths[0];
        fb.text_fit(x, ty, 13, FONT_MONO, if sel { ui::TEXT } else { rgb(190, 225, 250) }, &d.address_label(), widths[1] - 12);
        x += widths[1];
        let title=if d.is_new {format!("NEU · {}",d.title())}else{d.title()};
        fb.text_fit(x, ty, 13, FONT_BOLD, if d.is_new {ui::YELLOW}else if d.online {ui::TEXT}else{ui::TEXT_FAINT}, &title, widths[2] - 12);
        x += widths[2];
        fb.text_fit(x, ty, 12, FONT_REG, ui::TEXT_DIM, &ui::or_dash(&d.vendor), widths[3] - 12);
        x += widths[3];
        ui::device_icon(fb, d.kind, x as f32 + 9.0, y as f32 + 14.0, ui::CYAN_DIM);
        fb.text_fit(x + 24, ty, 12, FONT_REG, ui::TEXT_DIM, d.kind.label(), widths[4] - 30);
        x += widths[4];
        if wide {
            let mac = if d.mac == [0; 6] { String::from("—") } else { util::mac_str(&d.mac) };
            fb.text(x, ty, 12, FONT_MONO, ui::TEXT_FAINT, &mac);
            x += widths[5];
        }
        let lat = if d.is_self { String::from("lokal") } else { util::fmt_us(d.rtt_us) };
        fb.text(x, ty, 12, FONT_BOLD, ui::latency_color(if d.is_self { 0 } else { d.rtt_us }), &lat);
        x += widths[if wide { 6 } else { 5 }];
        if wide {
            let p = if d.fingerprinted { format!("{}", d.ports.len()) } else { String::from("…") };
            fb.text(x, ty, 12, FONT_BOLD, if d.ports.is_empty() { ui::TEXT_FAINT } else { ui::TEAL }, &p);
        }
        app.ui.hit(rr, Act::SelectDevice(d.ip));
        // Jump button: opens the device monitor for this row.
        let jr = Rect::new(rr.right() - 30, rr.y + 3, 26, rr.h - 6);
        let jh = app.ui.hovered(&jr);
        let fb = &mut app.ui.fb;
        fb.rrect(jr.x, jr.y, jr.w, jr.h, 6, if jh { ui::CYAN_DIM } else { ui::PANEL_HI }, if jh { 220 } else { 120 });
        fb.text_center(jr.x + jr.w / 2, jr.y + 5, 14, FONT_BOLD, if jh { ui::TEXT } else { ui::CYAN }, ">");
        app.ui.hit(jr, Act::DeviceOpen(d.ip));
    }
    if devs.len() <= 1 {
        let fb = &mut app.ui.fb;
        let msg = if scan::RUN.load(Ordering::Relaxed) { "Suche nach Geräten…" } else { "Noch keine Geräte gefunden – starte einen Scan" };
        fb.text_center(content.x + content.w / 2, list.y + row_h + 10, 13, FONT_REG, ui::TEXT_FAINT, msg);
        if scan::RUN.load(Ordering::Relaxed) {
            ui::spinner(fb, (content.x + content.w / 2) as f32, (list.y + row_h + 46) as f32, 10.0, app.ui.t, ui::CYAN);
        }
    }
    ui::scrollbar(&mut app.ui.fb, Rect::new(list.right() - 6, list.y, 4, list.h), devs.len(), visible, app.dev_scroll);
}
