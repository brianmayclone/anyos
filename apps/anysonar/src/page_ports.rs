//! Port scanner page: target and mode controls, an animated progress
//! dial with live counters, and the open-port table with service banners.

use crate::gfx::{self, Fb, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::page_sonar::header;
use crate::gfx::rgb;
use crate::netscan::{self, Host};
use crate::ports::{self, Proto};
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{util, port_rules, port_history, port_log, App, TF_MULTI, TF_PORTS_RANGE, TF_PORTS_TARGET, TF_SCAN_DELAY, TF_SCAN_PARALLEL, TF_SCAN_TIMEOUT, TF_SSH_USER};
use anyos_std::{format, String, Vec};
use core::sync::atomic::Ordering;

pub fn start(app: &mut App) {
    let target = app.field_text(TF_PORTS_TARGET);
    let options = match options(app) { Some(o)=>o, None=>return };
    let mode = if app.ports_expert { app.ports_mode } else { 0 };
    let tcp: Vec<u16> = match mode {
        0 => port_rules::NORMAL.to_vec(),
        3 => ports::QUICK.to_vec(),
        1 => match ports::parse_ports(&app.field_text(TF_PORTS_RANGE)) {
            Some(p) => p,
            None => {
                app.toast("Invalid range – example: 1-1024, 3389, 8000-8100");
                return;
            }
        },
        _ => (1..=65535u32).map(|p| p as u16).collect(),
    };
    let (tcp, udp) = match ports::split(app.ports_proto, tcp, mode == 0 || mode == 3) {
        Ok(l) => l,
        Err(e) => {
            app.toast(&e);
            return;
        }
    };
    if let Some(ip) = util::parse_ip(&target) {
        if let Err(e) = util::check_scan_target(&ip) {
            app.toast(&e);
            return;
        }
    }
    app.port_scroll = 0;
    let configured = crate::address::Family::from_u32(util::PORT_FAMILY.load(Ordering::Acquire));
    let literal = crate::address::Target::parse(&target).ok().map(|target| target.ip);
    let family = if app.drive_port_target.is_some() && literal == app.drive_port_target {
        crate::address::Family::Auto
    } else {
        configured
    };
    match ports::start(&mut app.ports_pool, &target, tcp, udp, options, family) {
        Ok(_) => crate::book::record(crate::book::K_PORTS, &target),
        Err(e) => app.toast(&e),
    }
}

struct Snap {
    target: String,
    ip: core::net::IpAddr,
    proto: Proto,
    results: Vec<ports::PortResult>,
    total: u32,
    scanned: u32,
    closed: u32,
    filtered: u32,
    started: u32,
    finished: u32,
    status: String,
    error: bool,
}

fn snap() -> Snap {
    let st = ports::ST.lock();
    let mut results = st.results.clone();
    results.sort_by_key(|r| (r.port, r.proto == Proto::Udp));
    Snap {
        target: st.target.clone(),
        ip: st.ip,
        proto: st.proto,
        results,
        total: st.total,
        scanned: st.scanned,
        closed: st.closed,
        filtered: st.filtered,
        started: st.started,
        finished: st.finished,
        status: st.status.clone(),
        error: st.error,
    }
}

/// Segmented tab switch between single-target and multi-target scans.
fn tabs(app: &mut App, x: i32, y: i32) -> i32 {
    let labels = ["Single target", "Several targets & networks", "Port history"];
    let widths: Vec<i32> = labels.iter().map(|l| Fb::text_w(l, 13, FONT_BOLD) + 36).collect();
    let total: i32 = widths.iter().sum::<i32>() + 8;
    let h = 36;
    let fb = &mut app.ui.fb;
    fb.rrect(x, y, total, h, h / 2, rgb(3, 14, 28), 220);
    fb.rrect_stroke(x, y, total, h, h / 2, 1, ui::CYAN_DIM, 110);
    let mut sx = x + 4;
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::new(sx, y + 4, widths[i], h - 8);
        let active = app.ports_tab == i as u8;
        let hov = app.ui.hovered(&r);
        let fb = &mut app.ui.fb;
        if active {
            fb.rrect_glow(r.x, r.y, r.w, r.h, r.h / 2, 5, ui::CYAN, 80);
            fb.rrect(r.x, r.y, r.w, r.h, r.h / 2, rgb(14, 90, 140), 235);
            fb.rrect_stroke(r.x, r.y, r.w, r.h, r.h / 2, 1, ui::CYAN, 210);
        } else if hov {
            fb.rrect(r.x, r.y, r.w, r.h, r.h / 2, ui::PANEL_HI, 200);
        }
        fb.text_center(r.x + r.w / 2, r.y + 7, 13, FONT_BOLD, if active { ui::TEXT } else { ui::TEXT_DIM }, l);
        app.ui.hit(r, Act::PortsTab(i as u8));
        sx += widths[i];
    }
    total
}

pub fn draw(app: &mut App, area: Rect) {
    if app.ports_tab == 1 {
        return draw_multi(app, area);
    }
    if app.ports_tab == 2 {
        return draw_history(app, area);
    }
    crate::geo::ensure(&mut app.geo_pool);
    let s = snap();
    let running = ports::RUN.load(Ordering::Relaxed);
    let body = header(app, area, "Port scanner", "Finds open ports and reads which service is behind them");
    let br = Rect::new(area.right() - 150, area.y + 6, 150, 38);
    if running {
        ui::button(&mut app.ui, br, "Stop ping", Act::PortsStop, BtnStyle::Danger, true);
        let pr = Rect::new(br.x - 118, br.y, 110, 38);
        ui::button(&mut app.ui, pr, if ports::paused() { "Continue" } else { "Pause" }, Act::PortsPause, BtnStyle::Secondary, true);
    } else {
        ui::button(&mut app.ui, br, "Start scan", Act::PortsStart, BtnStyle::Primary, !app.ports_pool.busy());
    }
    tabs(app, body.x, body.y - 8);
    settings_button(app, body);
    let body = Rect::new(body.x, body.y + 44, body.w, body.h - 44);

    let top = controls(app, body, running, false);
    let left = Rect::new(body.x, top, 300.min(body.w / 3), body.bottom() - top);
    draw_progress(app, left, &s, running);
    let right = Rect::new(left.right() + 16, top, body.right() - left.right() - 16, body.bottom() - top);
    draw_results(app, right, &s, running);
}

fn draw_progress(app: &mut App, r: Rect, s: &Snap, running: bool) {
    let c = ui::card(&mut app.ui, r, "SCAN PROGRESS");
    let t = app.ui.t;
    let fb = &mut app.ui.fb;
    let frac = if s.total == 0 { 0.0 } else { s.scanned as f32 / s.total as f32 };
    // The dial gives way in low windows, so the counters and the status stay inside the card.
    let rad = ((c.w / 2) as f32 - 26.0).min((c.h - 128) as f32 / 2.0).min(88.0).max(36.0);
    let cx = c.x as f32 + c.w as f32 / 2.0;
    let cy = c.y as f32 + rad + 18.0;
    // Dial: tick ring, track, progress arc with a glowing head.
    for i in 0..60 {
        let a = i as f32 / 60.0 * gfx::TAU;
        let r0 = rad + 12.0;
        let r1 = rad + if i % 5 == 0 { 18.0 } else { 15.0 };
        fb.line(cx + r0 * gfx::cos(a), cy + r0 * gfx::sin(a), cx + r1 * gfx::cos(a), cy + r1 * gfx::sin(a), 1.0, ui::CYAN_DIM, 120, false);
    }
    fb.ring(cx, cy, rad, 10.0, ui::CYAN_DIM, 50);
    let start = -gfx::PI / 2.0;
    if frac > 0.0 {
        fb.arc(cx, cy, rad, 10.0, start, frac * gfx::TAU, ui::CYAN, 230, false);
        fb.arc(cx, cy, rad, 22.0, start, frac * gfx::TAU, ui::CYAN, 40, true);
        let ha = start + frac * gfx::TAU;
        fb.glow(cx + rad * gfx::cos(ha), cy + rad * gfx::sin(ha), 18.0, ui::CYAN, 0.9);
    }
    if running {
        // Rotating scanner beam inside the dial.
        let a = t * 3.0;
        fb.arc(cx, cy, rad * 0.45, rad * 0.9, a - 0.8, 0.8, ui::CYAN, 40, true);
        fb.line(cx, cy, cx + rad * 0.88 * gfx::cos(a), cy + rad * 0.88 * gfx::sin(a), 1.4, ui::CYAN, 200, false);
    }
    let pct = format!("{}%", (frac * 100.0) as u32);
    fb.text_center(cx as i32, cy as i32 - 18, 30, FONT_BOLD, ui::TEXT, &pct);
    fb.text_center(cx as i32, cy as i32 + 16, 11, FONT_REG, ui::TEXT_DIM, &tr!("{} / {} ports", s.scanned, s.total));

    // Counters.
    let ty = (cy + rad + 32.0) as i32;
    let tw = (c.w - 16) / 3;
    let counters = [("OPEN", s.results.len() as u32, ui::GREEN), ("ERROR", s.closed, ui::TEXT_DIM), ("UNKNOWN", s.filtered, ui::YELLOW)];
    for (i, (l, v, col)) in counters.iter().enumerate() {
        let x = c.x + i as i32 * (tw + 8);
        fb.rrect(x, ty, tw, 54, 10, ui::PANEL_HI, 150);
        fb.text_center(x + tw / 2, ty + 8, 20, FONT_BOLD, *col, &format!("{}", v));
        fb.text_center(x + tw / 2, ty + 34, 10, FONT_BOLD, ui::TEXT_FAINT, l);
    }
    // Facts.
    let mut y = ty + 70;
    let elapsed = if s.finished != 0 { s.finished.wrapping_sub(s.started) } else if s.started != 0 { util::now_ms().wrapping_sub(s.started) } else { 0 };
    let rate = if elapsed > 500 { s.scanned as u64 * 1000 / elapsed as u64 } else { 0 };
    let eta = if running && rate > 0 { util::fmt_duration(((s.total - s.scanned.min(s.total)) as u64 * 1000 / rate) as u32) } else { String::from("—") };
    let mut target = if !s.ip.is_unspecified() && util::parse_ip(&s.target).is_none() {
        tr!("{} ({})", s.target, format!("{}", s.ip))
    } else {
        ui::or_dash(&s.target)
    };
    if !s.ip.is_unspecified() {
        if let crate::geo::Tag::Country(c) = crate::geo::tag(s.ip) {
            target = tr!("{} · {}", target, crate::geo::name(c));
        }
    }
    let facts = [
        ("TARGET", target),
        ("METHOD", {
            let d = ports::DELAY.load(Ordering::Relaxed);
            let base = match s.proto { Proto::Udp => "UDP probes", Proto::Both => "TCP connect + UDP probes", Proto::Tcp => "TCP connect" };
            if d > 0 && (running || s.finished == 0) { tr!("{} · slow, pause {}", base, port_rules::fmt_delay(d)) } else { String::from(base) }
        }),
        ("SPEED", tr!("{} ports/s · remaining {}", rate, eta)),
        ("DURATION", if s.started == 0 { String::from("—") } else { util::fmt_duration(elapsed) }),
    ];
    for (l, v) in facts.iter() {
        if y + 32 > c.bottom() - 24 {
            break;
        }
        ui::label_value(fb, c.x, y, c.w, l, v, ui::TEXT);
        y += 38;
    }
    if !s.status.is_empty() {
        fb.text_fit(c.x, c.bottom() - 16, 12, FONT_BOLD, if s.error { ui::RED } else { ui::CYAN }, &s.status, c.w);
    }
}

/// Open-port table column keys.
const P_PORT: u8 = 0;
const P_PROTO: u8 = 1;
const P_SERVICE: u8 = 2;
const P_BANNER: u8 = 3;

/// Active-host list sort keys.
const H_PORTS: u8 = 0;
const H_IP: u8 = 1;
const H_NAME: u8 = 2;

fn draw_results(app: &mut App, r: Rect, s: &Snap, running: bool) {
    let c = ui::card(&mut app.ui, r, "OPEN PORTS & SERVICES");
    {
        let fb = &mut app.ui.fb;
        fb.text_right(r.right() - 18, r.y + 14, 11, FONT_REG, ui::TEXT_FAINT, "Click shows details and actions");
    }
    // Compact columns in narrow windows so the action stays inside the card.
    let cols = if c.w < 720 {
        [("PORT", 68, P_PORT), ("PROTO", 56, P_PROTO), ("SERVICE", 112, P_SERVICE), ("BANNER / VERSION", 0, P_BANNER), ("", 100, ui::NO_SORT)]
    } else {
        [("PORT", 80, P_PORT), ("PROTO", 64, P_PROTO), ("SERVICE", 150, P_SERVICE), ("BANNER / VERSION", 0, P_BANNER), ("", 110, ui::NO_SORT)]
    };
    let fixed: i32 = cols.iter().map(|c| c.1).sum();
    let flex = (c.w - fixed - 10).max(40);
    let widths: Vec<i32> = cols.iter().map(|c| if c.1 == 0 { flex } else { c.1 }).collect();
    let hdr: Vec<(&str, i32, u8)> = cols.iter().zip(widths.iter()).map(|(c, w)| (c.0, *w, c.2)).collect();
    let sort = app.sorts[ui::SORT_PORTS as usize];
    ui::sort_header(&mut app.ui, c.x, c.y - 4, &hdr, ui::SORT_PORTS, sort);
    let mut results = s.results.clone();
    let expert = app.ports_expert;
    let svc = |r: &ports::PortResult| -> String {
        if expert { r.service.clone() } else { String::from(port_rules::label(r.port, &r.service)) }
    };
    ui::apply_sort(
        &mut results,
        sort,
        |r, k| match k {
            P_SERVICE => svc(r).is_empty(),
            P_BANNER => r.banner.is_empty(),
            _ => false,
        },
        |a, b, k| match k {
            P_PORT => a.port.cmp(&b.port),
            P_PROTO => (a.proto == Proto::Udp).cmp(&(b.proto == Proto::Udp)),
            P_SERVICE => ui::cmp_ci(&svc(a), &svc(b)),
            P_BANNER => ui::cmp_ci(&a.banner, &b.banner),
            _ => core::cmp::Ordering::Equal,
        },
    );

    let row_h = 48;
    let list = Rect::new(c.x - 6, c.y + 14, c.w + 12, c.bottom() - c.y - 10);
    let visible = (list.h / row_h).max(1) as usize;
    let max_scroll = s.results.len().saturating_sub(visible);
    app.port_scroll = app.port_scroll.min(max_scroll);
    app.ui.scrolls.push((list, 1));
    let now = util::now_ms();
    for (vi, res) in results.iter().skip(app.port_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        let rr = Rect::new(list.x, y, list.w - 8, row_h - 3);
        let hov = app.ui.hovered(&rr);
        let fb = &mut app.ui.fb;
        fb.rrect(rr.x, rr.y, rr.w, rr.h, 9, if hov { ui::PANEL_HI } else { ui::PANEL }, if hov { 220 } else { 140 });
        let age = now.wrapping_sub(res.found_at);
        if age < 1800 {
            let a = ((1.0 - age as f32 / 1800.0) * 110.0) as u32;
            fb.add_rect(rr.x, rr.y, rr.w, rr.h, ui::GREEN, a);
        }
        let ty = y + 9;
        let mut x = c.x;
        fb.glow(x as f32 + 5.0, y as f32 + 15.0, 8.0, ui::GREEN, 0.5);
        fb.disc(x as f32 + 5.0, y as f32 + 15.0, 3.0, ui::GREEN, 255);
        fb.text(x + 16, ty, 14, FONT_MONO, ui::TEXT, &format!("{}", res.port));
        x += widths[0];
        ui::pill(fb, x, y + 6, if res.proto == Proto::Udp { "UDP" } else { "TCP" }, if res.proto == Proto::Udp { ui::VIOLET } else { ui::CYAN });
        x += widths[1];
        fb.text_fit(x, ty, 13, FONT_BOLD, ui::TEAL, if app.ports_expert { &res.service } else { port_rules::label(res.port,&res.service) }, widths[2] - 10);
        x += widths[2];
        fb.text_fit(x, ty, 12, FONT_REG, ui::TEXT_DIM, &ui::or_dash(&res.banner), widths[3] - 12);
        let label = "Details ›";
        fb.text_right(rr.right() - 14, ty, 12, FONT_BOLD, if hov { ui::TEXT } else { ui::CYAN }, label);
        let hints=port_rules::advisories(res.port,res.proto==Proto::Udp,&res.service,&res.banner);
        let text=hints.first().copied().unwrap_or("Reachable does not automatically mean unsafe. The details show the measurement.");
        fb.text_fit(c.x+16,y+29,10,FONT_REG,if hints.is_empty(){ui::TEXT_FAINT}else{ui::ORANGE},text,rr.w-26);
        app.ui.hit(rr, Act::PortOpen(res.port, res.proto == Proto::Udp));
    }
    let fb = &mut app.ui.fb;
    if s.results.is_empty() {
        let cx = c.x + c.w / 2;
        let cy = c.y + c.h / 2;
        if running {
            ui::spinner(fb, cx as f32, cy as f32 - 20.0, 16.0, app.ui.t, ui::CYAN);
            fb.text_center(cx, cy + 10, 13, FONT_REG, ui::TEXT_DIM, "Scanning… open ports appear here right away");
        } else if s.started == 0 {
            fb.text_center(cx, cy - 10, 14, FONT_BOLD, ui::TEXT_DIM, "Ready");
            fb.text_center(cx, cy + 12, 12, FONT_REG, ui::TEXT_FAINT, "Enter a target, choose a mode and press “Start scan”");
        } else {
            fb.text_center(cx, cy, 13, FONT_REG, ui::TEXT_DIM, "No open ports found");
        }
    }
    ui::scrollbar(fb, Rect::new(list.right() - 6, list.y, 4, list.h), s.results.len(), visible, app.port_scroll);
}

fn action_label(port: u16, service: &str) -> &'static str {
    let s = service.to_ascii_uppercase();
    if s.starts_with("HTTP") || s.contains("WEB") || matches!(port, 80 | 443 | 8080 | 8443) {
        "In browser ›"
    } else if s == "SSH" || s == "TELNET" {
        "Terminal ›"
    } else if s == "FTP" {
        "anyZilla ›"
    } else if s == "RDP" {
        "Remote ›"
    } else {
        "Copy ›"
    }
}

// ── Multi-target tab ────────────────────────────────────────────────────────

pub fn multi_start(app: &mut App) {
    let spec = app.field_text(TF_MULTI);
    let options = match options(app) { Some(o)=>o, None=>return };
    let mode = if app.ports_expert { app.multi_mode } else { 0 };
    let tcp: Vec<u16> = match mode {
        0 => port_rules::NORMAL.to_vec(),
        1 => ports::QUICK.to_vec(),
        3 => (1..=65535u32).map(|p|p as u16).collect(),
        _ => match ports::parse_ports(&app.field_text(TF_PORTS_RANGE)) {
            Some(p) => p,
            None => {
                app.toast("Invalid range – example: 1-1024, 3389, 8000-8100");
                return;
            }
        },
    };
    let (tcp, udp) = match ports::split(app.ports_proto, tcp, mode <= 1) {
        Ok(l) => l,
        Err(e) => {
            app.toast(&e);
            return;
        }
    };
    app.multi_scroll = 0;
    match netscan::start(&mut app.netscan_pool, &spec, tcp, udp, options) {
        Ok(_) => crate::book::record(crate::book::K_MULTI, &spec),
        Err(e) => app.toast(&e),
    }
}

struct MultiSnap {
    hosts: Vec<Host>,
    total: u32,
    scanned: u32,
    phase: netscan::Phase,
    status: String,
    error: bool,
    started: u32,
    finished: u32,
    gen: u32,
    proto: Proto,
    pph: u32,
}

fn multi_snap() -> MultiSnap {
    let st = netscan::ST.lock();
    MultiSnap {
        hosts: st.hosts.clone(),
        total: st.total,
        scanned: st.scanned,
        phase: st.phase,
        status: st.status.clone(),
        error: st.error,
        started: st.started,
        finished: st.finished,
        gen: st.gen,
        proto: st.proto,
        pph: st.ports_per_host,
    }
}

fn draw_multi(app: &mut App, area: Rect) {
    let s = multi_snap();
    let family = crate::address::Family::from_u32(util::VIEW_FAMILY.load(Ordering::Acquire));
    let visible_hosts: Vec<Host> = s.hosts.iter()
        .filter(|h| family.accepts(h.ip) && (h.alive || !h.ports.is_empty()))
        .cloned()
        .collect();
    let running = netscan::RUN.load(Ordering::Relaxed);
    let subtitle = if s.started != 0 { s.status.as_str() } else {
        "Scans many computers and whole networks and shows them as a 3D network graph"
    };
    let body = header(app, area, "Port scanner", subtitle);
    let br = Rect::new(area.right() - 150, area.y + 6, 150, 38);
    if running {
        ui::button(&mut app.ui, br, "Stop ping", Act::MultiStop, BtnStyle::Danger, true);
        let pr = Rect::new(br.x - 118, br.y, 110, 38);
        ui::button(&mut app.ui, pr, if netscan::paused() { "Continue" } else { "Pause" }, Act::MultiPause, BtnStyle::Secondary, true);
    } else {
        ui::button(&mut app.ui, br, "Start scan", Act::MultiStart, BtnStyle::Primary, !app.netscan_pool.busy());
    }
    let tw = tabs(app, body.x, body.y - 8);
    settings_button(app, body);
    // Rights badge next to the tabs.
    {
        let root = util::is_root();
        let txt = if root {
            String::from("root · other networks too")
        } else {
            tr!("user · own network only {}", util::own_subnet())
        };
        let fb = &mut app.ui.fb;
        let x = body.x + tw + 14;
        if x + 200 < body.right() - 150 {
            ui::pill(fb, x, body.y, &txt, if root { ui::ORANGE } else { ui::TEAL });
        }
    }
    let body = Rect::new(body.x, body.y + 44, body.w, body.h - 44);

    let top = controls(app, body, running, true);
    let side = if body.w >= 860 { 286 } else { 0 };
    let gr = Rect::new(body.x, top, body.w - if side > 0 { side + 16 } else { 0 }, body.bottom() - top);
    draw_graph_card(app, gr, &s, &visible_hosts, running);
    if side > 0 {
        let sr = Rect::new(gr.right() + 16, top, side, body.bottom() - top);
        draw_multi_side(app, sr, &s, &visible_hosts, running);
    }
}

fn draw_graph_card(app: &mut App, r: Rect, s: &MultiSnap, visible: &[Host], running: bool) {
    let open: usize = visible.iter().map(|h| h.ports.len()).sum();
    let title = tr!("{} · {} {} · {} {}", if app.graph.routes { "PATH GRAPH" } else { "NETWORK GRAPH" }, visible.len(), if visible.len() == 1 { "HOST" } else { "HOSTS" }, open, if open == 1 { "PORT" } else { "PORTS" });
    ui::card(&mut app.ui, r, "");
    {
        let fb = &mut app.ui.fb;
        fb.rrect(r.x + 16, r.y + 15, 3, 13, 1, ui::CYAN, 230);
        fb.text_fit(r.x + 26, r.y + 13, 12, FONT_BOLD, ui::TEXT_DIM, &title, (r.w - 510).max(0));
    }
    let g = Rect::new(r.x + 2, r.y + 44, r.w - 4, r.h - 74);
    app.graph.draw(&mut app.ui, g, visible, s.gen, running);
    app.graph.draw_controls(&mut app.ui, r);
    if app.graph.routes {
        app.ui.fb.text_fit(g.x + 12, g.y + 6, 11, FONT_REG, ui::TEXT_DIM, "Paths derived from the network configuration · not a traceroute measurement", g.w - 24);
    }
    if visible.is_empty() {
        let fb = &mut app.ui.fb;
        let cx = g.x + g.w / 2;
        let cy = g.y + g.h / 2 + 46;
        if running {
            fb.text_center(cx, cy, 13, FONT_BOLD, ui::TEXT_DIM, netscan_phase_text(s));
        } else if s.started == 0 {
            fb.text_center(cx, cy, 14, FONT_BOLD, ui::TEXT_DIM, "Ready");
            let hint = tr!("Enter targets – e.g. your network {} – and press “Start scan”", util::own_subnet());
            fb.text_center(cx, cy + 22, 12, FONT_REG, ui::TEXT_FAINT, &hint);
        } else {
            fb.text_center(cx, cy, 13, FONT_REG, ui::TEXT_DIM, "No active hosts found");
        }
    }
    app.graph.draw_tooltip(&mut app.ui, &s.hosts);
}

fn netscan_phase_text(s: &MultiSnap) -> &'static str {
    match s.phase {
        netscan::Phase::Resolve => "Resolving names…",
        netscan::Phase::Discover => "Looking for active hosts…",
        netscan::Phase::Names => "Finding names…",
        _ => "Scanning…",
    }
}

fn draw_multi_side(app: &mut App, r: Rect, s: &MultiSnap, visible_hosts: &[Host], running: bool) {
    // Progress card.
    let ph = 214.min(r.h - 100);
    let pr = Rect::new(r.x, r.y, r.w, ph);
    let c = ui::card(&mut app.ui, pr, "SCAN PROGRESS");
    let t = app.ui.t;
    let fb = &mut app.ui.fb;
    let frac = if s.total == 0 { if s.phase == netscan::Phase::Done { 1.0 } else { 0.0 } } else { s.scanned as f32 / s.total as f32 };
    let bar = Rect::new(c.x, c.y + 4, c.w, 8);
    fb.rrect(bar.x, bar.y, bar.w, bar.h, 4, ui::PANEL_HI, 200);
    let fw = (bar.w as f32 * frac) as i32;
    if fw > 0 {
        fb.rrect(bar.x, bar.y, fw.max(8), bar.h, 4, ui::CYAN, 230);
        fb.glow((bar.x + fw) as f32, (bar.y + 4) as f32, 12.0, ui::CYAN, 0.8);
    }
    if running {
        let sweep = (t * 0.7) % 1.0;
        fb.add_rect(bar.x + (bar.w as f32 * sweep) as i32, bar.y, 30.min(bar.w), bar.h, ui::CYAN, 50);
    }
    let alive = s.hosts.iter().filter(|h| h.alive).count();
    let open: usize = s.hosts.iter().map(|h| h.ports.len()).sum();
    fb.text(c.x, c.y + 20, 12, FONT_BOLD, ui::TEXT, s.phase.label());
    fb.text_right(c.right(), c.y + 20, 12, FONT_BOLD, ui::CYAN, &format!("{}%", (frac * 100.0) as u32));
    let ty = c.y + 46;
    let tw = (c.w - 16) / 3;
    let counters = [("HOSTS", format!("{}/{}", alive, s.hosts.len()), ui::CYAN), ("OPEN", format!("{}", open), ui::GREEN), ("PROBES", short_count(s.scanned), ui::TEXT_DIM)];
    for (i, (l, v, col)) in counters.iter().enumerate() {
        let x = c.x + i as i32 * (tw + 8);
        fb.rrect(x, ty, tw, 50, 10, ui::PANEL_HI, 150);
        let size = if Fb::text_w(v, 18, FONT_BOLD) > tw - 8 { 13 } else { 18 };
        fb.text_center(x + tw / 2, ty + 8, size, FONT_BOLD, *col, v);
        fb.text_center(x + tw / 2, ty + 32, 10, FONT_BOLD, ui::TEXT_FAINT, l);
    }
    let elapsed = if s.finished != 0 { s.finished.wrapping_sub(s.started) } else if s.started != 0 { util::now_ms().wrapping_sub(s.started) } else { 0 };
    let info = if s.started == 0 {
        String::from("—")
    } else {
        let d = netscan::DELAY.load(Ordering::Relaxed);
        let slow = if d > 0 { tr!(" · pause {}", port_rules::fmt_delay(d)) } else { String::new() };
        tr!("{} · {} {} per host · {}{}", util::fmt_duration(elapsed), s.pph, if s.pph == 1 { "port" } else { "ports" }, match s.proto { Proto::Udp => "UDP", Proto::Both => "TCP + UDP", Proto::Tcp => "TCP" }, slow)
    };
    fb.text_fit(c.x, ty + 62, 11, FONT_REG, ui::TEXT_DIM, &info, c.w);
    if !s.status.is_empty() {
        fb.text_fit(c.x, c.bottom() - 14, 11, FONT_BOLD, if s.error { ui::RED } else { ui::CYAN }, &s.status, c.w);
    }

    // Host list, most open ports first.
    let lr = Rect::new(r.x, r.y + ph + 14, r.w, r.h - ph - 14);
    let c = ui::card(&mut app.ui, lr, "ACTIVE HOSTS");
    let mut list: Vec<&Host> = visible_hosts.iter().collect();
    list.sort_by(|a, b| b.ports.len().cmp(&a.ports.len()).then(a.ip.cmp(&b.ip)));
    let sort = app.sorts[ui::SORT_HOSTS as usize];
    ui::sort_chips(&mut app.ui, lr.right() - 18, lr.y + 14, &[("ports", H_PORTS), ("Name", H_NAME), ("IP", H_IP)], ui::SORT_HOSTS, sort);
    ui::apply_sort(
        &mut list,
        sort,
        |h, k| match k {
            H_NAME => h.name.is_empty(),
            _ => false,
        },
        |a, b, k| match k {
            H_PORTS => a.ports.len().cmp(&b.ports.len()),
            H_IP => a.ip.cmp(&b.ip),
            H_NAME => ui::cmp_ci(&a.name, &b.name),
            _ => core::cmp::Ordering::Equal,
        },
    );
    let row_h = 44;
    let area = Rect::new(c.x - 6, c.y - 4, c.w + 12, c.h + 6);
    let visible = (area.h / row_h).max(1) as usize;
    // A host picked in the graph scrolls into view.
    if app.graph.reveal {
        app.graph.reveal = false;
        if let Some(pos) = app.graph.selected.and_then(|ip| list.iter().position(|h| h.ip == ip)) {
            if pos < app.multi_scroll {
                app.multi_scroll = pos;
            } else if pos >= app.multi_scroll + visible {
                app.multi_scroll = pos + 1 - visible;
            }
        }
    }
    app.multi_scroll = app.multi_scroll.min(list.len().saturating_sub(visible));
    app.ui.scrolls.push((area, 5));
    let sel = app.graph.selected;
    let hov_node = app.graph.hover;
    for (vi, h) in list.iter().skip(app.multi_scroll).take(visible).enumerate() {
        let y = area.y + vi as i32 * row_h;
        let rr = Rect::new(area.x, y, area.w - 8, row_h - 4);
        let own = app.ui.hovered(&rr);
        if own {
            // Lights the host up in the graph next frame.
            app.graph.linked = Some(h.ip);
        }
        let hov = own || hov_node == Some(crate::graph::Node::Host(h.ip));
        let active = sel == Some(h.ip);
        let fb = &mut app.ui.fb;
        if active {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 10, rgb(10, 70, 120), 210);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 10, 1, ui::CYAN, 180);
        } else {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 10, if hov { ui::PANEL_HI } else { ui::PANEL }, if hov { 220 } else { 140 });
        }
        let np = h.ports.len();
        let col = if np > 0 { ui::GREEN } else { ui::CYAN_DIM };
        fb.glow(rr.x as f32 + 16.0, rr.y as f32 + 20.0, 9.0, col, 0.5);
        fb.disc(rr.x as f32 + 16.0, rr.y as f32 + 20.0, 3.5, col, 255);
        let badge = if np > 0 { tr!("{} open", np) } else { String::new() };
        let bw = if badge.is_empty() { 0 } else { Fb::text_w(&badge, 11, FONT_BOLD) + 12 };
        fb.text_fit(rr.x + 30, rr.y + 5, 13, FONT_BOLD, ui::TEXT, &h.title(), rr.w - 44 - bw);
        let sub = if h.name.is_empty() {
            if h.rtt_us != u32::MAX { util::fmt_us(h.rtt_us) } else { String::new() }
        } else {
            format!("{}", h.ip)
        };
        fb.text_fit(rr.x + 30, rr.y + 23, 11, FONT_MONO, ui::TEXT_DIM, &sub, rr.w - 44);
        if !badge.is_empty() {
            fb.text_right(rr.right() - 10, rr.y + 7, 11, FONT_BOLD, ui::GREEN, &badge);
        }
        app.ui.hit(rr, Act::MultiSelect(h.ip));
    }
    let fb = &mut app.ui.fb;
    if list.is_empty() {
        fb.text_center(c.x + c.w / 2, c.y + c.h / 2 - 8, 12, FONT_REG, ui::TEXT_FAINT, if running { "No answers yet…" } else { "No hosts yet" });
    }
    ui::scrollbar(fb, Rect::new(area.right() - 6, area.y, 4, area.h), list.len(), visible, app.multi_scroll);
}

fn short_count(n: u32) -> String {
    if n >= 10_000 { format!("{}k", n / 1000) } else { format!("{}", n) }
}

fn options(app: &mut App) -> Option<port_rules::Options> {
    let mut o = if app.ports_expert {
        match port_rules::Options::parse(&app.field_text(TF_SCAN_PARALLEL), &app.field_text(TF_SCAN_TIMEOUT)) {
            Ok(o)=>o, Err(e)=>{ app.toast(&e); return None; }
        }
    } else { port_rules::Options::DEFAULT };
    if app.slow_scan {
        match port_rules::parse_delay(&app.field_text(TF_SCAN_DELAY)) {
            Ok(0) => {}
            Ok(ms) => o = o.slow(ms),
            Err(e) => { app.toast(&e); return None; }
        }
    }
    o.rescan = app.rescan;
    // Only TCP probes honour it; the kernel decides what this user may SYN-scan.
    ports::SYN.store(app.syn_scan, Ordering::Release);
    Some(o)
}

fn settings_button(app:&mut App, body:Rect) {
    ui::button(&mut app.ui,Rect::new(body.right()-144,body.y-8,144,34),"Settings",Act::PortsSettings,BtnStyle::Secondary,true);
}

/// Rows wrap as units so controls stay inside a 984px-wide window.
fn controls(app:&mut App, body:Rect, running:bool, multi:bool)->i32 {
    let y=body.y+18;
    let field=if multi {TF_MULTI}else{TF_PORTS_TARGET};
    app.want_field(field,Rect::new(body.x,y,body.w,34),if multi {"TARGETS · IPv4/IPv6, names, ranges, prefix filters"}else{"TARGET · IPv4, IPv6%interface or host name"});
    crate::book::draw_row(app,body.x,y+42,body.w,if multi {crate::book::K_MULTI}else{crate::book::K_PORTS});
    let mut x=body.x;
    let mut row=y+52+crate::book::ROW_H;
    let selected=if multi {app.multi_mode}else{app.ports_mode};
    let labels: &[&str]=if !app.ports_expert { &["Normal · 40 services"] }
        else if multi { &["Normal · 40", "Top 60", "Range", "Full · 1–65535"] }
        else { &["Normal · 40", "Top 60", "Range", "Full · 1–65535"] };
    for (i,l) in labels.iter().enumerate() {
        let w=Fb::text_w(l,12,FONT_BOLD)+32;
        if x+w>body.right() {x=body.x;row+=40;}
        // Keep persisted single-target range/full mode values compatible.
        let mode=if multi {i as u8}else{[0,3,1,2][i]};
        let act=if multi {Act::MultiMode(mode)}else{Act::PortsMode(mode)};
        x+=ui::chip(&mut app.ui,x,row,l,selected==mode,act,!running)+8;
    }
    let range=app.ports_expert && if multi {selected==2}else{selected==1};
    if range {
        let w=180.min(body.w);
        if x+w>body.right() {x=body.x;row+=48;}
        app.want_field(TF_PORTS_RANGE,Rect::new(x,row-3,w,34),"PORTS");
    }
    row+=44; x=body.x;
    for (l,proto) in [("TCP connect",0),("UDP services",1),("TCP + UDP",2)] {
        x+=ui::chip(&mut app.ui,x,row,l,app.ports_proto==proto,Act::PortsProto(proto),!running)+8;
    }
    x+=ui::chip(&mut app.ui,x,row,"SYN scan",app.syn_scan,Act::PortsSyn,!running)+8;
    ui::chip(&mut app.ui,x,row,"Slow scan",app.slow_scan,Act::PortsSlow,!running);
    row+=34;
    if multi && !running {
        let preview=match crate::netscan::parse_targets(&app.field_text(TF_MULTI)){Ok((ips,names))=>tr!("{} concrete addresses · {} names before resolution",ips.len(),names.len()),Err(e)=>e};
        app.ui.fb.text_fit(body.x,row,11,FONT_REG,ui::TEXT_DIM,&preview,body.w);row+=22;
    }
    let slow=if app.slow_scan {tr!("Slow scan: one probe, then {} pause (Settings). ",app.field_text(TF_SCAN_DELAY))}else{String::new()};
    let syn=if app.syn_scan {"SYN scan: half-open TCP probes through the kernel (SYN-ACK = open, RST = closed, silence = filtered); without root only in your own network, otherwise connect. "}else{""};
    let base=if app.ports_proto==2 {"TCP + UDP: both probes run in one pass; UDP only for known services, no answer means open or filtered."}
        else if app.ports_proto==1 {"UDP: known protocol requests only; no answer means open or filtered."}
        else {"TCP: a timeout does not prove filtering."};
    let note=tr!("{}{}{}",slow,syn,base);
    let note=note.as_str();
    app.ui.fb.text_fit(body.x,row,11,FONT_REG,ui::TEXT_FAINT,note,body.w);
    row+28
}

pub fn detail_report(ip:core::net::IpAddr,p:&ports::PortResult)->String {
    let mut out=tr!("{}:{}/{}\n{} · {}\nResponse time: {} ms\nService/banner: {}\n",format!("{}", ip),p.port,
        if p.proto==Proto::Udp {"UDP"}else{"TCP"},port_rules::label(p.port,&p.service),p.service,p.elapsed_ms,p.banner);
    for h in port_rules::advisories(p.port,p.proto==Proto::Udp,&p.service,&p.banner) {out.push_str(h);out.push('\n');}
    out.push_str(crate::tr::t("Service names based on ports are assumptions; banners are claims of the other side.\n"));
    if p.proto==Proto::Tcp && ip.is_ipv4() && crate::ports::SYN.load(Ordering::Acquire) {out.push_str(crate::tr::t("Detected with a SYN probe: SYN-ACK of the other side, the connection was dropped with RST. The banner came afterwards over a normal connection. A timeout can mean filtering, loss or a host that is off.\n"));}
    else if p.proto==Proto::Tcp {out.push_str(crate::tr::t("Response time = TCP connection setup without banner. A quick connection error does not prove an RST; a timeout can also mean loss or a host that is off.\n"));}
    else {out.push_str(crate::tr::t("The response time includes the UDP protocol request. No answer does not distinguish open from filtered.\n"));}
    out.push_str(crate::tr::t("Raw banner (at most 2048 bytes, control characters masked):\n")); out.push_str(&p.raw);
    out
}

pub fn wrapped(text:&str,width:i32)->Vec<String> {
    let mut out=Vec::new();
    for line in text.split('\n') {
        let mut row=String::new();
        for ch in line.chars() {
            row.push(ch);
            if Fb::text_w(&row,12,FONT_MONO)>=width-12 {out.push(core::mem::take(&mut row));}
        }
        out.push(row);
    }
    out
}

pub fn draw_modal(app:&mut App,w:i32,h:i32) {
    app.ui.hits.clear(); app.ui.scrolls.clear(); app.tf_want.fill(None); app.graph.rect=None;
    app.ui.fb.texts.clear(); // page text is queued above all pixels; drop it under the modal
    app.ui.fb.blend_rect(0,0,w,h,rgb(0,4,12),220);
    let mw=660.min(w-40); let mh=480.min(h-40);
    let r=Rect::new((w-mw)/2,(h-mh)/2,mw,mh);
    let c=ui::card_opaque(&mut app.ui,r,if app.ports_settings {"SCANNER SETTINGS"}else if app.ssh_target.is_some(){"SSH CONNECTION"}else if app.hist_detail.is_some(){"PORT HISTORY"}else{"PORT DETAILS"});
    let idle=!ports::RUN.load(Ordering::Acquire) && !netscan::RUN.load(Ordering::Acquire) && !app.ports_pool.busy() && !app.netscan_pool.busy();
    if app.ports_settings {
        ui::button(&mut app.ui,Rect::new(c.x,c.y+8,220,34),if app.ports_expert {"Expert mode: on"}else{"Expert mode: off"},Act::PortsExpert,BtnStyle::Secondary,idle);
        let family=crate::address::Family::from_u32(util::PORT_FAMILY.load(Ordering::Acquire));
        ui::button(&mut app.ui,Rect::new(c.x+232,c.y+8,290,34),&tr!("Address family: {}",family.label()),Act::Family(false),BtnStyle::Secondary,idle);
        app.ui.fb.text_fit(c.x,c.y+60,12,FONT_REG,ui::TEXT_DIM,"Normal checks 40 common services. Experts choose ranges or all ports.",c.w);
        app.want_field(TF_SCAN_PARALLEL,Rect::new(c.x,c.y+112,200,34),"PARALLELISM · 1–64");
        app.want_field(TF_SCAN_TIMEOUT,Rect::new(c.x+224,c.y+112,200,34),"TCP TIMEOUT · 100–10000 ms");
        app.want_field(TF_SCAN_DELAY,Rect::new(c.x,c.y+166,200,34),"SLOW SCAN PAUSE · 500ms, 5s, 2min");
        let rw=(c.w-224).min(330).max(120);
        ui::button(&mut app.ui,Rect::new(c.x+224,c.y+166,rw,34),if app.rescan {"External targets: scan again"}else{"External targets: unchecked only"},Act::PortsRescan,BtnStyle::Secondary,idle);
        app.ui.fb.text_fit(c.x,c.y+216,12,FONT_REG,ui::TEXT_DIM,"The values apply to the next expert scan. UDP uses at most 6 workers.",c.w);
        app.ui.fb.text_fit(c.x,c.y+240,12,FONT_REG,ui::TEXT_DIM,"Slow scan (chip on the scan page): 1 probe, then a pause. Several targets take turns.",c.w);
        app.ui.fb.text_fit(c.x,c.y+264,12,FONT_REG,ui::TEXT_DIM,"External targets are checked only once per port, unless “scan again” is selected.",c.w);
        app.ui.fb.text_fit(c.x,c.y+288,12,FONT_REG,ui::TEXT_FAINT,"Every open port is saved to the history right away, even if it was open only briefly.",c.w);
        app.ui.fb.text_fit(c.x,c.y+312,12,FONT_REG,ui::TEXT_FAINT,"UDP probes use fixed protocol timeouts. Normal scans: 32 workers / 1200 ms.",c.w);
        app.ui.fb.text_fit(c.x,c.y+336,12,FONT_REG,ui::TEXT_FAINT,"Only scan devices that are yours or that you are explicitly allowed to scan.",c.w);
        ui::button(&mut app.ui,Rect::new(c.x,c.bottom()-38,250,34),"Export all data (JSON)",Act::PortsExport,BtnStyle::Secondary,true);
        ui::button(&mut app.ui,Rect::new(c.x+262,c.bottom()-38,250,34),"Import an export (merge)",Act::PortsImport,BtnStyle::Secondary,idle);
    } else if app.ssh_target.is_some() {
        app.ui.fb.text(c.x,c.y+15,13,FONT_REG,ui::TEXT,"Which user name do you want to sign in with?");
        app.want_field(TF_SSH_USER,Rect::new(c.x,c.y+74,c.w,34),"SSH USER NAME");
        app.ui.fb.text_fit(c.x,c.y+132,12,FONT_REG,ui::TEXT_DIM,"SSH asks for the password in Terminal.",c.w);
        ui::button(&mut app.ui,Rect::new(c.x,c.bottom()-38,160,34),"Connect",Act::SshConnect,BtnStyle::Primary,true);
    } else if let Some((ip,port,udp))=app.hist_detail {
        let lines=wrapped(&history_report(ip,port,udp),c.w-4);
        let n=((c.h-84)/19).max(1) as usize;
        app.hist_detail_scroll=app.hist_detail_scroll.min(lines.len().saturating_sub(n));
        for (i,line) in lines.iter().skip(app.hist_detail_scroll).take(n).enumerate() {
            app.ui.fb.text_fit(c.x,c.y+4+i as i32*19,12,FONT_MONO,ui::TEXT_DIM,line,c.w-4);
        }
        let y=c.bottom()-38;
        ui::button(&mut app.ui,Rect::new(c.x,y,34,34),"↑",Act::HistScroll(-5),BtnStyle::Secondary,app.hist_detail_scroll>0);
        ui::button(&mut app.ui,Rect::new(c.x+40,y,34,34),"↓",Act::HistScroll(5),BtnStyle::Secondary,app.hist_detail_scroll+n<lines.len());
    } else if let Some((ip,p))=app.port_detail.clone() {
        let lines=wrapped(&detail_report(ip,&p),c.w-4);
        let n=((c.h-84)/19).max(1) as usize;
        app.detail_scroll=app.detail_scroll.min(lines.len().saturating_sub(n));
        for (i,line) in lines.iter().skip(app.detail_scroll).take(n).enumerate() {
            app.ui.fb.text_fit(c.x,c.y+4+i as i32*19,12,FONT_MONO,ui::TEXT_DIM,line,c.w-4);
        }
        let y=c.bottom()-38;
        let action=if ip==core::net::IpAddr::from(util::net_cfg().gw) && (p.service.starts_with("HTTP") || matches!(p.port,80|443|8080|8443)) {"Router menu"}else{action_label(p.port,&p.service)};
        ui::button(&mut app.ui,Rect::new(c.x,y,138,34),action,Act::PortsDetailAction,BtnStyle::Primary,p.proto==Proto::Tcp);
        ui::button(&mut app.ui,Rect::new(c.x+146,y,100,34),"Copy",Act::PortsCopy,BtnStyle::Secondary,true);
        ui::button(&mut app.ui,Rect::new(c.x+254,y,34,34),"↑",Act::PortsDetailScroll(-5),BtnStyle::Secondary,app.detail_scroll>0);
        ui::button(&mut app.ui,Rect::new(c.x+294,y,34,34),"↓",Act::PortsDetailScroll(5),BtnStyle::Secondary,app.detail_scroll+n<lines.len());
    }
    ui::button(&mut app.ui,Rect::new(c.right()-112,c.bottom()-38,112,34),"Close",Act::PortsModalClose,BtnStyle::Secondary,true);
}

// ── History tab ─────────────────────────────────────────────────────────────

#[derive(Clone)]
struct HistRow {
    ip: crate::address::PortAddress,
    port: u16,
    udp: bool,
    service: String,
    state: port_log::State,
    first_open: String,
    last_open: String,
    count: u32,
}

/// Rebuilding the rows clones the log, so the frame loop reuses them for 600 ms.
static HIST: util::Lock<(u32, Vec<HistRow>, usize, usize)> = util::Lock::new((0, Vec::new(), 0, 0));

fn history_rows() -> (Vec<HistRow>, usize, usize) {
    let now = util::now_ms();
    {
        let c = HIST.lock();
        if c.0 != 0 && now.wrapping_sub(c.0) < 600 && !port_history::urgent() {
            return (c.1.clone(), c.2, c.3);
        }
    }
    let log = port_history::snapshot();
    let mut rows = Vec::new();
    for h in &log.hosts {
        for p in &h.ports {
            rows.push(HistRow { ip: h.ip, port: p.port, udp: p.udp, service: p.service.clone(), state: p.last_state,
                first_open: p.first_open.clone(), last_open: p.last_open.clone(), count: p.open_count });
        }
    }
    // Most recently seen open first.
    rows.sort_by(|a, b| b.last_open.cmp(&a.last_open).then(a.ip.cmp(&b.ip)).then(a.port.cmp(&b.port)));
    let hosts = log.hosts.len();
    let total = log.open_ever();
    *HIST.lock() = (now | 1, rows.clone(), hosts, total);
    (rows, hosts, total)
}

pub fn history_report(ip: crate::address::PortAddress, port: u16, udp: bool) -> String {
    let log = port_history::snapshot();
    let Some(h) = log.host(ip) else { return String::from("No data") };
    let proto = if udp { "UDP" } else { "TCP" };
    let Some(p) = h.find(port, udp) else {
        return tr!("{}:{}/{}\nNever found open.\nFirst scan of the host: {}\n", ip.display(), port, proto, h.first_scan);
    };
    let state = |s: port_log::State| match s { port_log::State::Open => "open", port_log::State::Closed => "closed", port_log::State::Filtered => "filtered / no answer" };
    let mut out = tr!("{}:{}/{}\n{} · {}\n\n", ip.display(), port, proto, port_rules::label(port, &p.service), p.service);
    out.push_str(&tr!("Last seen:   {}\nLast check:  {}\n", state(p.last_state), p.last_checked));
    out.push_str(&tr!("First open:  {}\nLast open:   {}\nFound open:  {}×\n", p.first_open, p.last_open, p.open_count));
    out.push_str(&tr!("Scans of the host: {} (first {})\n\nHistory (changes only):\n", h.scans, h.first_scan));
    for e in &p.events { out.push_str(&tr!("  {}  {}\n", e.at, state(e.state))); }
    if !p.banner.is_empty() { out.push_str(&tr!("\nLast banner:\n{}\n", p.banner)); }
    out.push_str(crate::tr::t("\nTimes come from the system clock. Closed ports that were never open are only noted as checked.\n"));
    out
}

fn draw_history(app: &mut App, area: Rect) {
    let (rows, hosts, total) = history_rows();
    let body = header(app, area, "Port scanner", "Remembers every port, even if it was open only briefly");
    ui::button(&mut app.ui, Rect::new(area.right() - 150, area.y + 6, 150, 38), "Export", Act::PortsExport, BtnStyle::Primary, true);
    ui::button(&mut app.ui, Rect::new(area.right() - 308, area.y + 6, 150, 38), "Import", Act::PortsImport, BtnStyle::Secondary, true);
    tabs(app, body.x, body.y - 8);
    settings_button(app, body);
    let body = Rect::new(body.x, body.y + 44, body.w, body.h - 44);
    let confirm = app.hist_clear_at != 0 && util::now_ms().wrapping_sub(app.hist_clear_at) < 4000;
    ui::button(&mut app.ui, Rect::new(body.x, body.y + 6, 220, 34), if confirm { "Really delete?" } else { "Delete port history" }, Act::HistClear, BtnStyle::Danger, !rows.is_empty() || hosts > 0);
    let sum = tr!("{} {} checked · {} {} were open at some time", hosts, if hosts == 1 { "host" } else { "hosts" }, total, if total == 1 { "port" } else { "ports" });
    app.ui.fb.text_fit(body.x + 236, body.y + 14, 12, FONT_REG, ui::TEXT_DIM, &sum, body.w - 236);
    let r = Rect::new(body.x, body.y + 52, body.w, body.h - 52);
    let c = ui::card(&mut app.ui, r, "PORT HISTORY · LAST OPEN FIRST");
    let row_h = 52;
    let list = Rect::new(c.x - 6, c.y + 14, c.w + 12, c.bottom() - c.y - 10);
    let visible = (list.h / row_h).max(1) as usize;
    app.hist_scroll = app.hist_scroll.min(rows.len().saturating_sub(visible));
    app.ui.scrolls.push((list, 6));
    for (vi, h) in rows.iter().skip(app.hist_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        let rr = Rect::new(list.x, y, list.w - 8, row_h - 3);
        let hov = app.ui.hovered(&rr);
        let fb = &mut app.ui.fb;
        fb.rrect(rr.x, rr.y, rr.w, rr.h, 9, if hov { ui::PANEL_HI } else { ui::PANEL }, if hov { 220 } else { 140 });
        let open_now = h.state == port_log::State::Open;
        let col = if open_now { ui::GREEN } else { ui::ORANGE };
        fb.glow(c.x as f32 + 5.0, y as f32 + 16.0, 8.0, col, 0.5);
        fb.disc(c.x as f32 + 5.0, y as f32 + 16.0, 3.0, col, 255);
        let name = format!("{}:{}", h.ip.display(), h.port);
        fb.text(c.x + 16, y + 9, 14, FONT_MONO, ui::TEXT, &name);
        let mut x = c.x + 16 + Fb::text_w(&name, 14, FONT_MONO) + 12;
        x += ui::pill(fb, x, y + 7, if h.udp { "UDP" } else { "TCP" }, if h.udp { ui::VIOLET } else { ui::CYAN }) + 8;
        let svc = if h.service.is_empty() { port_rules::label(h.port, "") } else { port_rules::label(h.port, &h.service) };
        fb.text_fit(x, y + 9, 13, FONT_BOLD, ui::TEAL, svc, (rr.right() - 150 - x).max(40));
        let detail = tr!("last open {} · first {} · found {}×", h.last_open, h.first_open, h.count);
        fb.text_fit(c.x + 16, y + 31, 11, FONT_REG, ui::TEXT_DIM, &detail, rr.w - 170);
        let (label, pc) = if open_now { ("open now", ui::GREEN) } else { ("was open", ui::ORANGE) };
        let pw = Fb::text_w(label, 11, FONT_BOLD) + 16;
        ui::pill(fb, rr.right() - pw - 14, y + 14, label, pc);
        app.ui.hit(rr, Act::HistOpen(h.ip, h.port, h.udp));
    }
    let fb = &mut app.ui.fb;
    if rows.is_empty() {
        let cx = c.x + c.w / 2;
        let cy = c.y + c.h / 2;
        fb.text_center(cx, cy - 10, 14, FONT_BOLD, ui::TEXT_DIM, "No open ports saved yet");
        fb.text_center(cx, cy + 12, 12, FONT_REG, ui::TEXT_FAINT, "Every scan enters open ports here right away – even if they are closed again later");
    }
    ui::scrollbar(fb, Rect::new(list.right() - 6, list.y, 4, list.h), rows.len(), visible, app.hist_scroll);
}
