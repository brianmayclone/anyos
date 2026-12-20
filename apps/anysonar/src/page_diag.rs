//! Diagnostics pages: ping monitor with live chart, traceroute with an
//! animated path graph, and DNS lookups. Also hosts the wireframe globe.

use crate::diag::{self, Hop, Role};
use crate::diag_stats;
use crate::dns;
use crate::gfx::{self, rgb, Fb, Rng, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::names::Kind;
use crate::page_sonar::header;
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{util, App, TF_DNS, TF_DNS_SERVER, TF_PING, TF_TRACE};
use anyos_std::{format, String, Vec};
use core::sync::atomic::Ordering;

// ── Globe ───────────────────────────────────────────────────────────────────

/// Rotating wireframe globe with a graduated outer ring and glowing hosts.
pub fn globe(fb: &mut Fb, cx: f32, cy: f32, r: f32, t: f32, seed: u32) {
    fb.glow(cx, cy, r * 1.5, ui::CYAN, 0.16);
    fb.disc(cx, cy, r, rgb(4, 26, 48), 235);
    let rot = t * 0.35;
    let tilt = 0.38f32;
    let (ct, st) = (gfx::cos(tilt), gfx::sin(tilt));
    let project = |lat: f32, lon: f32| -> (f32, f32, f32) {
        let x = gfx::cos(lat) * gfx::sin(lon + rot);
        let y = gfx::sin(lat);
        let z = gfx::cos(lat) * gfx::cos(lon + rot);
        let y2 = y * ct - z * st;
        let z2 = y * st + z * ct;
        (cx + r * x, cy - r * y2, z2)
    };
    let seg = |fb: &mut Fb, a: (f32, f32, f32), b: (f32, f32, f32)| {
        let front = a.2 + b.2 > 0.0;
        let alpha = if front { 170 } else { 38 };
        fb.line(a.0, a.1, b.0, b.1, if front { 1.2 } else { 1.0 }, ui::CYAN, alpha, false);
    };
    // Latitude circles.
    for k in -2..=2 {
        let lat = k as f32 * 0.52;
        let mut prev = project(lat, 0.0);
        for i in 1..=40 {
            let p = project(lat, i as f32 / 40.0 * gfx::TAU);
            seg(fb, prev, p);
            prev = p;
        }
    }
    // Meridians.
    for m in 0..10 {
        let lon = m as f32 / 10.0 * gfx::PI;
        let mut prev = project(-gfx::PI / 2.0, lon);
        for i in 1..=28 {
            let p = project(-gfx::PI / 2.0 + i as f32 / 28.0 * gfx::TAU, lon);
            seg(fb, prev, p);
            prev = p;
        }
    }
    // Hosts on the surface.
    let mut rng = Rng(seed | 1);
    for i in 0..9 {
        let lat = (rng.f() - 0.5) * 2.2;
        let lon = rng.f() * gfx::TAU;
        let (x, y, z) = project(lat, lon);
        if z > 0.05 {
            let p = 0.5 + 0.5 * gfx::sin(t * 2.0 + i as f32);
            fb.glow(x, y, 7.0 + 5.0 * p, rgb(120, 240, 255), 0.6 * z);
            fb.disc(x, y, 1.8, rgb(230, 255, 255), (220.0 * z) as u32);
        }
    }
    fb.ring(cx, cy, r, 1.6, rgb(150, 230, 255), 230);
    // Graduated outer ring.
    let ro = r + 12.0;
    fb.ring(cx, cy, ro, 1.0, ui::CYAN_DIM, 140);
    for i in 0..72 {
        let a = i as f32 / 72.0 * gfx::TAU + t * 0.05;
        let l = if i % 6 == 0 { 7.0 } else { 3.0 };
        fb.line(cx + ro * gfx::cos(a), cy + ro * gfx::sin(a), cx + (ro + l) * gfx::cos(a), cy + (ro + l) * gfx::sin(a), 1.0, ui::CYAN_DIM, 150, false);
    }
    // Orbiting probe.
    let oa = t * 1.1;
    fb.arc(cx, cy, ro + 18.0, 1.5, oa - 1.4, 1.4, ui::CYAN, 120, true);
    fb.glow(cx + (ro + 18.0) * gfx::cos(oa), cy + (ro + 18.0) * gfx::sin(oa), 9.0, ui::CYAN, 0.9);
}

// ── Ping ────────────────────────────────────────────────────────────────────

const PING_COLORS: [u32; 4] = [ui::CYAN, ui::TEAL, ui::VIOLET, ui::YELLOW];

fn fmt_opt(v: u32) -> String {
    if v == diag::LOST { String::from("—") } else { util::fmt_us(v) }
}

pub fn draw_ping(app: &mut App, area: Rect) {
    let running = diag::PING_RUN.load(Ordering::Relaxed);
    let body = header(app, area, "Ping-Monitor", "Kontinuierlicher Ping mit Live-Diagramm, Median, P95, Jitter und Paketverlust");
    crate::page_activity::button(app, area, "ping");
    let br = Rect::new(area.right() - 150, area.y + 6, 150, 38);
    if running {
        ui::button(&mut app.ui, br, "Stoppen", Act::PingStop, BtnStyle::Danger, true);
    } else {
        ui::button(&mut app.ui, br, "Ping starten", Act::PingStart, BtnStyle::Primary, !app.ping_pool.busy());
    }
    let y0 = body.y + 18;
    app.want_field(TF_PING, Rect::new(body.x, y0, 320, 34), "ZIELE · BIS ZU 4, MIT KOMMA GETRENNT");
    let mut x = body.x + 344;
    app.ui.fb.text(x + 4, y0 - 18, 11, FONT_BOLD, ui::TEXT_FAINT, "INTERVALL");
    for (label, ms) in [("250 ms", 250u32), ("500 ms", 500), ("1 s", 1000), ("2 s", 2000)] {
        x += ui::chip(&mut app.ui, x, y0 + 3, label, app.ping_interval == ms, Act::PingInterval(ms), true) + 8;
    }

    crate::book::draw_row(app, body.x, y0 + 42, body.w, crate::book::K_PING);
    // Presets toggle a target in the field; the window limits statistics and chart.
    let y1 = y0 + 42 + crate::book::ROW_H + 4;
    let typed = app.field_text(TF_PING);
    let gw = util::net_cfg().gw;
    let mut x = body.x;
    let presets: [(&str, String); 4] = [
        ("Router", if gw != [0; 4] { util::ip_str(&gw) } else { String::new() }),
        ("Cloudflare", String::from("1.1.1.1")),
        ("Quad9", String::from("9.9.9.9")),
        ("Google", String::from("8.8.8.8")),
    ];
    for (i, (label, value)) in presets.iter().enumerate() {
        let on = !value.is_empty() && typed.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).any(|t| t == value);
        x += ui::chip(&mut app.ui, x, y1, label, on, Act::PingPreset(i as u8), !running && (i != 0 || gw != [0; 4])) + 8;
    }
    x = x.max(body.x + 380);
    if x + 62 + 5 * 78 < body.right() {
        app.ui.fb.text(x, y1 + 8, 11, FONT_BOLD, ui::TEXT_FAINT, "FENSTER");
        x += 62;
        for (label, ms) in diag::WINDOWS {
            x += ui::chip(&mut app.ui, x, y1, label, app.ping_window == ms, Act::PingWindow(ms), true) + 8;
        }
    }

    let window = app.ping_window;
    let views = diag::ping_views(window, 40);
    // Selected targets (bitmask); the lowest one feeds tiles and quality badge.
    let all_mask: u8 = ((1u16 << views.len().min(8)) - 1) as u8;
    let mut mask = app.ping_sel & all_mask;
    if mask == 0 { mask = all_mask.min(1).max(all_mask & all_mask.wrapping_neg()); }
    let sel = mask.trailing_zeros() as usize;
    let empty = diag::PingView { target: String::new(), ip: [0; 4], status: String::new(), error: false,
        stats: diag::Stats::EMPTY, last: None, spark: Vec::new() };
    let v = views.get(sel).unwrap_or(&empty);
    let st = v.stats;

    let ty = y1 + 44;
    let n = 7;
    let gap = 10;
    let tw = (body.w - (n - 1) * gap) / n;
    let last = v.last.unwrap_or(diag::LOST);
    let tiles = [
        ("AKTUELL", match v.last { None => String::from("—"), Some(diag::LOST) => String::from("Timeout"), Some(r) => util::fmt_us(r) },
            if last == diag::LOST && v.last.is_some() { ui::RED } else { ui::latency_color(last) }, format!("{} gesendet", st.sent)),
        ("MINIMUM", fmt_opt(st.min), ui::GREEN, String::new()),
        ("MEDIAN", fmt_opt(st.median), ui::latency_color(st.median), if st.avg == diag::LOST { String::new() } else { format!("Ø {}", util::fmt_us(st.avg)) }),
        ("P95", fmt_opt(st.p95), ui::latency_color(st.p95), String::from("95 % schneller")),
        ("MAXIMUM", if st.max == 0 { String::from("—") } else { util::fmt_us(st.max) }, ui::latency_color(st.max), String::new()),
        ("JITTER", fmt_opt(st.jitter), if st.jitter != diag::LOST && st.jitter > 20_000 { ui::YELLOW } else { ui::TEAL }, String::from("Ø Schwankung")),
        ("VERLUST", format!("{}.{}%", st.loss_x10 / 10, st.loss_x10 % 10),
            if st.loss_x10 == 0 { ui::GREEN } else if st.loss_x10 < 50 { ui::YELLOW } else { ui::RED }, format!("{} verloren", st.sent - st.recv)),
    ];
    for (i, (l, val, c, s)) in tiles.iter().enumerate() {
        ui::stat_tile(&mut app.ui, Rect::new(body.x + i as i32 * (tw + gap), ty, tw, 80), l, val, *c, s);
    }

    let mut top = ty + 92;
    if views.len() > 1 {
        let th = 44 + views.len() as i32 * 28;
        draw_ping_targets(app, Rect::new(body.x, top, body.w, th), &views, mask);
        top += th + 12;
    }

    let cr = Rect::new(body.x, top, body.w, (body.bottom() - top).max(120));
    let title = WINDOWS_TITLE.iter().find(|w| w.0 == window).map(|w| w.1).unwrap_or("LATENZ LIVE");
    let c = ui::card(&mut app.ui, cr, title);
    let (avg, loss, jitter, recv) = (st.median, st.loss_x10, st.jitter, st.recv);
    let quality = if recv == 0 {
        ("", ui::TEXT_DIM)
    } else if loss > 500 || avg > 150_000 {
        ("Verbindung schlecht", ui::RED)
    } else if loss > 100 || avg > 60_000 || (jitter != diag::LOST && jitter > 30_000) {
        ("Verbindung mäßig", ui::YELLOW)
    } else if avg > 25_000 {
        ("Verbindung gut", ui::TEAL)
    } else {
        ("Verbindung exzellent", ui::GREEN)
    };
    {
        let fb = &mut app.ui.fb;
        if !quality.0.is_empty() {
            let w = Fb::text_w(quality.0, 11, FONT_BOLD) + 16;
            ui::pill(fb, cr.right() - 18 - w, cr.y + 11, quality.0, quality.1);
        }
        if mask.count_ones() > 1 {
            let mut lx = cr.x + 210;
            for (i, tv) in views.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0) {
                let col = PING_COLORS[i % PING_COLORS.len()];
                fb.disc(lx as f32, (cr.y + 20) as f32, 4.0, col, 255);
                let w = Fb::text_w(&tv.target, 11, FONT_REG);
                fb.text(lx + 9, cr.y + 14, 11, FONT_REG, ui::TEXT_DIM, &tv.target);
                lx += w + 28;
            }
        } else {
            let info = if v.ip != [0; 4] { format!("{} · {}", util::ip_str(&v.ip), v.status) } else { v.status.clone() };
            fb.text_fit(cr.x + 190, cr.y + 14, 11, FONT_REG, if v.error { ui::RED } else { ui::TEXT_FAINT }, &info, cr.w - 400);
        }
    }
    let cols = ((c.w - 60) / 6).max(1) as usize;
    let lines: Vec<Line> = (0..views.len()).filter(|i| mask & (1 << i) != 0)
        .map(|i| Line { series: diag::ping_series(i, window, cols), color: PING_COLORS[i % PING_COLORS.len()] }).collect();
    chart(app, c, &lines, st.median, running, window);
}

const WINDOWS_TITLE: [(u32, &str); 5] = [(60_000, "LATENZ · LETZTE MINUTE"), (300_000, "LATENZ · LETZTE 5 MINUTEN"), (600_000, "LATENZ · LETZTE 10 MINUTEN"),
    (1_800_000, "LATENZ · LETZTE 30 MINUTEN"), (3_600_000, "LATENZ · LETZTE STUNDE")];

/// Compact comparison of all targets; a click selects one for the tiles and the chart.
fn draw_ping_targets(app: &mut App, r: Rect, views: &[diag::PingView], mask: u8) {
    let c = ui::card(&mut app.ui, r, "ZIELE IM VERGLEICH · MEHRFACHAUSWAHL");
    let cols = [("ZIEL", 0), ("AKTUELL", 84), ("MEDIAN", 84), ("P95", 84), ("VERLUST", 80), ("VERLAUF", 0)];
    let fixed: i32 = cols.iter().map(|c| c.1).sum();
    let flex = ((c.w - fixed) / 2).max(60);
    let widths: Vec<i32> = cols.iter().map(|c| if c.1 == 0 { flex } else { c.1 }).collect();
    let mut x = c.x + 18;
    for (i, (label, _)) in cols.iter().enumerate() {
        app.ui.fb.text(x, c.y - 6, 10, FONT_BOLD, ui::TEXT_FAINT, label);
        x += widths[i];
    }
    for (i, v) in views.iter().enumerate() {
        let row = Rect::new(c.x - 8, c.y + 12 + i as i32 * 28, c.w + 16, 26);
        let color = PING_COLORS[i % PING_COLORS.len()];
        let on = mask & (1 << i) != 0;
        if on {
            app.ui.fb.rrect(row.x, row.y, row.w, row.h, 8, color, 28);
            app.ui.fb.rrect_stroke(row.x, row.y, row.w, row.h, 8, 1, color, 120);
        } else if app.ui.hovered(&row) {
            app.ui.fb.rrect(row.x, row.y, row.w, row.h, 8, ui::PANEL_HI, 120);
        }
        app.ui.hit(row, Act::PingSelect(i as u8));
        let fb = &mut app.ui.fb;
        let ty = row.y + 6;
        if on {
            fb.disc((c.x + 6) as f32, (row.y + 13) as f32, 5.0, color, 255);
        } else {
            fb.ring((c.x + 6) as f32, (row.y + 13) as f32, 4.5, 1.5, color, 200);
        }
        let st = v.stats;
        let name = if v.ip != [0; 4] && v.target != util::ip_str(&v.ip) { format!("{} · {}", v.target, util::ip_str(&v.ip)) } else { v.target.clone() };
        let mut x = c.x + 18;
        if v.error {
            fb.text_fit(x, ty, 12, FONT_REG, ui::RED, &format!("{} – {}", v.target, v.status), widths[0] + widths[1] + widths[2]);
        } else {
            fb.text_fit(x, ty, 12, FONT_MONO, ui::TEXT, &name, widths[0] - 8);
            x += widths[0];
            let (txt, col) = match v.last {
                None => (String::from("—"), ui::TEXT_FAINT),
                Some(diag::LOST) => (String::from("Timeout"), ui::RED),
                Some(r) => (util::fmt_us(r), ui::latency_color(r)),
            };
            fb.text(x, ty, 12, FONT_REG, col, &txt);
            x += widths[1];
            fb.text(x, ty, 12, FONT_BOLD, ui::latency_color(st.median), &fmt_opt(st.median));
            x += widths[2];
            fb.text(x, ty, 12, FONT_REG, ui::latency_color(st.p95), &fmt_opt(st.p95));
            x += widths[3];
            let lc = if st.loss_x10 == 0 { ui::GREEN } else if st.loss_x10 < 50 { ui::YELLOW } else { ui::RED };
            fb.text(x, ty, 12, FONT_REG, lc, &format!("{}.{}%", st.loss_x10 / 10, st.loss_x10 % 10));
            x += widths[4];
            ui::sparkline(fb, Rect::new(x, row.y + 4, (c.x + c.w - x - 4).max(10), 18), &v.spark, color);
        }
    }
}

/// One chart line: series (oldest first) and its colour in multi-target mode.
struct Line { series: Vec<u32>, color: u32 }

fn chart(app: &mut App, c: Rect, lines: &[Line], avg: u32, running: bool, window: u32) {
    let t = app.ui.t;
    let fb = &mut app.ui.fb;
    let plot = Rect::new(c.x + 52, c.y + 6, c.w - 60, c.h - 30);
    if plot.w < 40 || plot.h < 40 {
        return;
    }
    let step = 6.0f32;
    let multi = lines.len() > 1;
    let peak = lines.iter().flat_map(|l| l.series.iter().copied()).filter(|&s| s != diag::LOST && s != diag::GAP).max().unwrap_or(10_000);
    // Nice upper bound in ms.
    let mut top = 5_000u32;
    for cand in [5_000u32, 10_000, 20_000, 50_000, 100_000, 200_000, 500_000, 1_000_000, 2_000_000] {
        top = cand;
        if peak <= cand * 9 / 10 {
            break;
        }
    }
    // Grid.
    for k in 0..=4 {
        let y = plot.y + plot.h - plot.h * k / 4;
        fb.hline(plot.x, y, plot.w, ui::GRID, if k == 0 { 120 } else { 50 });
        let v = top / 4 * k as u32;
        fb.text_right(plot.x - 8, y - 7, 10, FONT_REG, ui::TEXT_FAINT, &format!("{} ms", v / 1000));
    }
    let mut x = plot.right();
    while x > plot.x {
        fb.vline(x, plot.y, plot.h, ui::GRID, 25);
        x -= 60;
    }
    if lines.iter().all(|l| l.series.is_empty()) {
        let msg = if running { "Warte auf erste Antwort…" } else { "Starte den Ping, um das Live-Diagramm zu sehen" };
        fb.text_center(plot.x + plot.w / 2, plot.y + plot.h / 2 - 8, 13, FONT_REG, ui::TEXT_FAINT, msg);
        return;
    }
    // Each column covers `window / columns` of time; the window is in the title.
    let _ = window;
    let ypos = |s: u32| -> f32 { plot.bottom() as f32 - (s.min(top) as f32 / top as f32) * plot.h as f32 };
    // Median line (single target only; several targets have their own medians in the table).
    if !multi && avg != u32::MAX {
        let ay = ypos(avg) as i32;
        let mut xx = plot.x;
        while xx < plot.right() {
            fb.hline(xx, ay, 8, ui::YELLOW, 120);
            xx += 14;
        }
        fb.text(plot.x + 6, ay - 16, 10, FONT_BOLD, ui::YELLOW, "Median");
    }
    let mut heads: Vec<(f32, f32, u32)> = Vec::new();
    for line in lines {
        let view = &line.series;
        let x0 = plot.right() as f32 - (view.len() as f32 - 1.0) * step;
        let mut prev: Option<(f32, f32)> = None;
        for (i, &s) in view.iter().enumerate() {
            let x = x0 + i as f32 * step;
            if s == diag::GAP {
                continue;
            }
            if s == diag::LOST {
                fb.blend_rect(x as i32 - 2, plot.y, 4, plot.h, ui::RED, if multi { 40 } else { 70 });
                fb.disc(x, plot.bottom() as f32 - 4.0, 2.5, if multi { line.color } else { ui::RED }, 255);
                prev = None;
                continue;
            }
            let y = ypos(s);
            let col = if multi { line.color } else { ui::latency_color(s) };
            if !multi {
                fb.blend_rect(x as i32 - 2, y as i32, 5, plot.bottom() - y as i32, col, 26);
            }
            if let Some((px, py)) = prev {
                fb.line(px, py, x, y, 6.0, col, if multi { 28 } else { 40 }, true);
                fb.line(px, py, x, y, 2.0, col, 255, false);
            }
            prev = Some((x, y));
        }
        if let Some((hx, hy)) = prev {
            heads.push((hx, hy, line.color));
        }
    }
    for (hx, hy, color) in heads {
        let p = 0.5 + 0.5 * gfx::sin(t * 6.0);
        let glow = if multi { color } else { ui::CYAN };
        fb.glow(hx, hy, 14.0 + 6.0 * p, glow, 0.9);
        fb.disc(hx, hy, 3.5, rgb(240, 255, 255), 255);
        if running {
            let pr = (t * 1.2) % 1.0;
            fb.ring(hx, hy, 6.0 + pr * 22.0, 1.2, glow, ((1.0 - pr) * 200.0) as u32);
        }
    }
}

// ── Traceroute ──────────────────────────────────────────────────────────────

pub fn draw_trace(app: &mut App, area: Rect) {
    let running = diag::TRACE_RUN.load(Ordering::Relaxed);
    let body = header(app, area, "Traceroute", "Verfolgt die Route über alle Zwischenstationen bis zum Zielserver");
    crate::page_activity::button(app, area, "trace");
    let br = Rect::new(area.right() - 150, area.y + 6, 150, 38);
    if running {
        ui::button(&mut app.ui, br, "Stoppen", Act::TraceStop, BtnStyle::Danger, true);
    } else {
        ui::button(&mut app.ui, br, "Route verfolgen", Act::TraceStart, BtnStyle::Primary, !app.trace_pool.busy());
    }
    let y0 = body.y + 18;
    app.want_field(TF_TRACE, Rect::new(body.x, y0, 360, 34), "ZIELSERVER");
    let (hops, reached, status, ip, target, err, cur) = {
        let st = diag::TRACE.lock();
        (st.hops.clone(), st.reached, st.status.clone(), st.ip, st.target.clone(), st.error, st.current_ttl)
    };
    {
        let fb = &mut app.ui.fb;
        let info = if ip != [0; 4] { format!("{} → {}", target, util::ip_str(&ip)) } else { String::new() };
        fb.text_fit(body.x + 384, y0 + 2, 13, FONT_BOLD, ui::TEXT, &info, body.w - 384);
        fb.text_fit(body.x + 384, y0 + 20, 12, FONT_REG, if err { ui::RED } else { ui::CYAN }, &status, body.w - 384);
    }

    crate::book::draw_row(app, body.x, y0 + 42, body.w, crate::book::K_TRACE);
    let top = y0 + 54 + crate::book::ROW_H;
    let avail = body.bottom() - top;
    let path_h = (avail * 45 / 100).clamp(170, 300);
    let pr = Rect::new(body.x, top, body.w, path_h);
    let pc = ui::card(&mut app.ui, pr, "ROUTE");
    draw_path(app, pc, &hops, reached, running, cur, &target);
    let tr = Rect::new(body.x, top + path_h + 14, body.w, body.bottom() - top - path_h - 14);
    draw_hop_table(app, tr, &hops, running);
}

fn draw_path(app: &mut App, c: Rect, hops: &[Hop], reached: bool, running: bool, cur: u8, target: &str) {
    let t = app.ui.t;
    let fb = &mut app.ui.fb;
    // Nodes: start + hops (+ ghost of the next probe while running). Each
    // row needs ~70 px for node + two label lines; long routes keep only the
    // most recent hops and mark the skipped ones on the first edge.
    let total = hops.len() + running as usize;
    let max_rows = ((c.h - 10) / 70).clamp(1, 3) as usize;
    let per_row_cap = (((c.w - 120) / 125) + 1).max(3) as usize;
    let cap = per_row_cap * max_rows;
    let skip = (total + 1).saturating_sub(cap);
    let n = total - skip + 1;
    let rows = ((n + per_row_cap - 1) / per_row_cap).clamp(1, max_rows);
    let per_row = ((n + rows - 1) / rows).max(2);
    let row_h = (c.h - 10) / rows as i32;
    let margin = 64.0;
    let pos = |i: usize| -> (f32, f32) {
        let row = i / per_row;
        let mut col = i % per_row;
        if row % 2 == 1 {
            col = per_row - 1 - col; // snake layout
        }
        let span = c.w as f32 - 2.0 * margin;
        let x = c.x as f32 + margin + col as f32 * (span / (per_row - 1).max(1) as f32);
        let wobble = gfx::sin(i as f32 * 1.7) * 6.0;
        let y = c.y as f32 + row as f32 * row_h as f32 + 16.0 + (row_h as f32 - 50.0) * 0.4 + wobble;
        (x, y)
    };
    // Node k >= 1 shows hop index skip + k - 1 (== hops.len() is the ghost).
    let hop_of = |k: usize| skip + k - 1;
    // Edges with travelling packets.
    for i in 0..n.saturating_sub(1) {
        let (x0, y0) = pos(i);
        let (x1, y1) = pos(i + 1);
        let ghost = running && i + 1 == n - 1;
        let dead = |k: usize| k >= 1 && hops.get(hop_of(k)).map(|h| h.ip.is_none()).unwrap_or(false);
        let a = if ghost { 70 } else if dead(i) || dead(i + 1) { 60 } else { 170 };
        fb.line(x0, y0, x1, y1, 5.0, ui::CYAN, a / 5, true);
        fb.line(x0, y0, x1, y1, 1.4, ui::CYAN, a, false);
        let k = ((t * 0.9 + i as f32 * 0.27) % 1.0) as f32;
        let (px, py) = (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
        if !ghost {
            fb.glow(px, py, 8.0, rgb(160, 240, 255), 0.7);
            fb.disc(px, py, 1.8, rgb(240, 255, 255), 255);
        }
        if i == 0 && skip > 0 {
            let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            fb.text_center(mx as i32, my as i32 - 20, 10, FONT_BOLD, ui::CYAN_DIM, &format!("+{} {}", skip, if skip == 1 { "Hop" } else { "Hops" }));
        }
    }
    // Start node.
    let (sx, sy) = pos(0);
    fb.glow(sx, sy, 24.0, ui::CYAN, 0.45);
    fb.disc(sx, sy, 13.0, rgb(6, 40, 74), 255);
    fb.ring(sx, sy, 13.0, 1.5, ui::CYAN, 230);
    ui::device_icon(fb, Kind::ThisDevice, sx, sy, rgb(220, 250, 255));
    fb.text_center(sx as i32, sy as i32 + 20, 11, FONT_BOLD, ui::TEXT, "Du");
    let label_w = ((c.w as f32 - 2.0 * margin) / (per_row - 1).max(1) as f32) as i32 - 10;
    for k in 1..n {
        let i = hop_of(k);
        let Some(h) = hops.get(i) else { continue };
        let (x, y) = pos(k);
        let last = reached && i + 1 == hops.len();
        match h.ip {
            Some(hip) => {
                let col = ui::latency_color(h.avg());
                let rad = if last { 15.0 } else { 9.0 };
                let p = 0.5 + 0.5 * gfx::sin(t * 2.0 + i as f32);
                fb.glow(x, y, rad * 2.2 + 4.0 * p, col, 0.5);
                fb.disc(x, y, rad, rgb(6, 36, 66), 255);
                fb.ring(x, y, rad, 1.6, col, 240);
                if last {
                    fb.ring(x, y, rad + 6.0 + 4.0 * p, 1.0, col, 140);
                    fb.disc(x, y, 4.0, rgb(240, 255, 255), 255);
                } else {
                    fb.text_center(x as i32, y as i32 - 7, 10, FONT_BOLD, ui::TEXT, &format!("{}", h.ttl));
                }
                let label = if last && !target.is_empty() && util::parse_ip(target).is_none() { String::from(target) } else { util::ip_str(&hip) };
                let lw = Fb::text_w(&label, 11, FONT_BOLD).min(label_w);
                fb.text_fit(x as i32 - lw / 2, y as i32 + rad as i32 + 6, 11, FONT_BOLD, ui::TEXT, &label, label_w);
                fb.text_center(x as i32, y as i32 + rad as i32 + 22, 10, FONT_REG, col, &util::fmt_us(h.avg()));
            }
            None => {
                fb.ring(x, y, 8.0, 1.0, ui::TEXT_FAINT, 160);
                fb.text_center(x as i32, y as i32 - 7, 10, FONT_BOLD, ui::TEXT_FAINT, &format!("{}", h.ttl));
                fb.text_center(x as i32, y as i32 + 14, 10, FONT_REG, ui::TEXT_FAINT, "keine Antwort");
            }
        }
    }
    if running {
        let (x, y) = pos(n - 1);
        let p = (t * 1.5) % 1.0;
        fb.ring(x, y, 6.0 + p * 18.0, 1.4, ui::CYAN, ((1.0 - p) * 220.0) as u32);
        fb.ring(x, y, 7.0, 1.0, ui::CYAN_DIM, 160);
        fb.text_center(x as i32, y as i32 + 16, 10, FONT_REG, ui::CYAN, &format!("TTL {} …", cur));
    }
    if hops.is_empty() && !running {
        fb.text_center(c.x + c.w / 2, c.y + c.h / 2 - 8, 13, FONT_REG, ui::TEXT_FAINT, "Gib ein Ziel ein und starte die Routenverfolgung");
    }
}

/// Hop table column keys (probes are T_P1..T_P1+2).
const T_TTL: u8 = 0;
const T_ADDR: u8 = 1;
const T_NAME: u8 = 2;
const T_P1: u8 = 3;
const T_AVG: u8 = 6; // median
const T_SPREAD: u8 = 7;

/// DNS record table column keys.
const R_TYPE: u8 = 0;
const R_NAME: u8 = 1;
const R_TTL: u8 = 2;
const R_DATA: u8 = 3;

fn draw_hop_table(app: &mut App, r: Rect, hops: &[Hop], running: bool) {
    if r.h < 80 {
        return;
    }
    let c = ui::card(&mut app.ui, r, "STATIONEN");
    let cols = [("#", 44, T_TTL), ("ADRESSE", 128, T_ADDR), ("HOSTNAME", 0, T_NAME), ("PROBE 1", 68, T_P1), ("PROBE 2", 68, T_P1 + 1), ("PROBE 3", 68, T_P1 + 2), ("MEDIAN", 74, T_AVG), ("STREUUNG", 84, T_SPREAD)];
    let fixed: i32 = cols.iter().map(|c| c.1).sum();
    let flex = (c.w - fixed).max(100);
    let widths: Vec<i32> = cols.iter().map(|c| if c.1 == 0 { flex } else { c.1 }).collect();
    let hdr: Vec<(&str, i32, u8)> = cols.iter().zip(widths.iter()).map(|(c, w)| (c.0, *w, c.2)).collect();
    let sort = app.sorts[ui::SORT_HOPS as usize];
    ui::sort_header(&mut app.ui, c.x, c.y - 4, &hdr, ui::SORT_HOPS, sort);
    let mut hops = hops.to_vec();
    let rtt = |h: &Hop, k: u8| -> u32 { match k { T_AVG => h.median(), T_SPREAD => h.spread(), _ => h.rtts[(k - T_P1) as usize] } };
    let gw = util::net_cfg().gw;
    ui::apply_sort(
        &mut hops,
        sort,
        |h, k| match k {
            T_ADDR => h.ip.is_none(),
            T_NAME => h.name.is_empty(),
            T_P1..=T_SPREAD => rtt(h, k) == u32::MAX,
            _ => false,
        },
        |a, b, k| match k {
            T_TTL => a.ttl.cmp(&b.ttl),
            T_ADDR => util::ip_u32(&a.ip.unwrap_or_default()).cmp(&util::ip_u32(&b.ip.unwrap_or_default())),
            T_NAME => ui::cmp_ci(&a.name, &b.name),
            T_P1..=T_SPREAD => rtt(a, k).cmp(&rtt(b, k)),
            _ => core::cmp::Ordering::Equal,
        },
    );
    let hops = &hops[..];
    let row_h = 28;
    let list = Rect::new(c.x - 6, c.y + 14, c.w + 12, c.bottom() - c.y - 32);
    let visible = (list.h / row_h).max(1) as usize;
    // Follow the newest hop while running (natural order only).
    if running && !sort.active() && hops.len() > visible {
        app.trace_scroll = hops.len() - visible;
    }
    app.trace_scroll = app.trace_scroll.min(hops.len().saturating_sub(visible));
    app.ui.scrolls.push((list, 2));
    let now = util::now_ms();
    let fb = &mut app.ui.fb;
    for (vi, h) in hops.iter().skip(app.trace_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        if vi % 2 == 1 {
            fb.rrect(list.x, y, list.w - 8, row_h - 2, 8, ui::PANEL_HI, 50);
        }
        let age = now.wrapping_sub(h.at);
        if age < 1200 {
            fb.add_rect(list.x, y, list.w - 8, row_h - 2, ui::CYAN, ((1.0 - age as f32 / 1200.0) * 80.0) as u32);
        }
        let ty = y + 7;
        let mut x = c.x;
        fb.text(x, ty, 13, FONT_BOLD, ui::CYAN, &format!("{}", h.ttl));
        x += widths[0];
        let addr = h.ip.map(|i| util::ip_str(&i)).unwrap_or_else(|| String::from("*"));
        fb.text(x, ty, 13, FONT_MONO, if h.ip.is_some() { ui::TEXT } else { ui::TEXT_FAINT }, &addr);
        x += widths[1];
        let role = h.role(gw);
        let name = if h.ip.is_none() { String::from("Zeitüberschreitung") } else if h.unreachable { String::from("Ziel meldet: unerreichbar") } else if h.name.is_empty() && matches!(role, Role::Gateway | Role::Provider) { String::from(role.long()) } else { ui::or_dash(&h.name) };
        let role_w = if h.ip.is_some() && role != Role::Internet { Fb::text_w(role.label(), 11, FONT_BOLD) + 16 } else { 0 };
        fb.text_fit(x, ty, 12, FONT_REG, ui::TEXT_DIM, &name, (widths[2] - 12 - role_w).max(20));
        if role_w > 0 && role_w + 20 < widths[2] {
            let col = match role { Role::Gateway => ui::GREEN, Role::Provider => ui::VIOLET, Role::Target => ui::CYAN, _ => ui::TEXT_DIM };
            ui::pill(fb, x + widths[2] - role_w - 8, y + 3, role.label(), col);
        }
        x += widths[2];
        for k in 0..3 {
            let v = h.rtts[k];
            fb.text(x, ty, 12, FONT_REG, ui::latency_color(v), &if v == u32::MAX { String::from("*") } else { util::fmt_us(v) });
            x += widths[3 + k];
        }
        let med = h.median();
        fb.text(x, ty, 12, FONT_BOLD, ui::latency_color(med), &fmt_opt(med));
        x += widths[6];
        let sp = h.spread();
        fb.text(x, ty, 12, FONT_REG, if sp != diag::LOST && sp > 20_000 { ui::YELLOW } else { ui::TEXT_DIM }, &if sp == diag::LOST { String::from("—") } else { format!("± {}", util::fmt_us(sp)) });
    }
    let harmless = {
        let med: Vec<(u8, u32)> = hops.iter().map(|h| (h.ttl, h.median())).collect();
        diag_stats::slow_but_harmless(&med)
    };
    fb.text_fit(c.x, c.bottom() - 14, 11, FONT_REG, if harmless.is_empty() { ui::TEXT_FAINT } else { ui::YELLOW }, &diag_stats::hop_hint(&harmless), c.w);
    ui::scrollbar(fb, Rect::new(list.right() - 6, list.y, 4, list.h), hops.len(), visible, app.trace_scroll);
}

// ── DNS ─────────────────────────────────────────────────────────────────────

const DNS_TYPES: [(u16, &str); 10] = [
    (dns::T_ALL, "Alle"),
    (dns::T_A, "A"),
    (dns::T_AAAA, "AAAA"),
    (dns::T_MX, "MX"),
    (dns::T_TXT, "TXT"),
    (dns::T_NS, "NS"),
    (dns::T_CNAME, "CNAME"),
    (dns::T_SOA, "SOA"),
    (dns::T_PTR, "PTR"),
    (dns::T_CAA, "CAA"),
];

fn dns_servers() -> [(String, [u8; 4]); 4] {
    let cfg = util::net_cfg();
    let router = if cfg.dns != [0; 4] { cfg.dns } else { cfg.gw };
    [
        (format!("Router · {}", util::ip_str(&router)), router),
        (String::from("Cloudflare · 1.1.1.1"), [1, 1, 1, 1]),
        (String::from("Google · 8.8.8.8"), [8, 8, 8, 8]),
        (String::from("Eigener"), [0; 4]),
    ]
}

pub fn dns_run(app: &mut App) {
    let q = app.field_text(TF_DNS);
    let servers = dns_servers();
    let server = if app.dns_server == 3 {
        match util::parse_ip(&app.field_text(TF_DNS_SERVER)) {
            Some(ip) => ip,
            None => {
                app.toast("Eigener DNS-Server: bitte eine gültige IPv4-Adresse eingeben");
                return;
            }
        }
    } else {
        servers[app.dns_server.min(2)].1
    };
    // Typing an address selects a reverse lookup automatically.
    let qtype = if util::parse_ip(&q).is_some() && app.dns_type == dns::T_A { dns::T_PTR } else { app.dns_type };
    if qtype != app.dns_type {
        app.dns_type = qtype;
    }
    app.dns_scroll = 0;
    match diag::dns_start(&mut app.dns_pool, &q, server, qtype) {
        Ok(_) => {
            crate::book::record(crate::book::K_DNS, &q);
            if app.dns_server == 3 {
                crate::book::record(crate::book::K_DNS_SERVER, &app.field_text(TF_DNS_SERVER));
            }
        }
        Err(e) => app.toast(&e),
    }
}

pub fn draw_dns(app: &mut App, area: Rect) {
    let body = header(app, area, "DNS-Lookup", "A-, AAAA-, MX-, TXT-, NS- und weitere Einträge über frei wählbare DNS-Server");
    let busy = app.dns_pool.busy();
    crate::page_activity::button(app, area, "dns");
    let br = Rect::new(area.right() - 150, area.y + 6, 150, 38);
    ui::button(&mut app.ui, br, if busy { "Frage ab…" } else { "Abfragen" }, Act::DnsRun, BtnStyle::Primary, !busy);
    let y0 = body.y + 18;
    app.want_field(TF_DNS, Rect::new(body.x, y0, 340.min(body.w), 34), "DOMAIN ODER IP");
    // Type chips sit next to the field when they fit, else on their own row.
    let chips_w: i32 = DNS_TYPES.iter().map(|(_, l)| Fb::text_w(l, 12, FONT_BOLD) + 32).sum();
    let inline = body.w - 364 >= chips_w;
    crate::book::draw_row(app, body.x, y0 + 42, body.w, crate::book::K_DNS);
    let bh = crate::book::ROW_H;
    let (mut x, cy) = if inline { (body.x + 364, y0 + 3) } else { (body.x, y0 + 62 + bh) };
    app.ui.fb.text(x + 4, if inline { y0 - 18 } else { cy - 16 }, 11, FONT_BOLD, ui::TEXT_FAINT, "EINTRAGSTYP");
    for (t, label) in DNS_TYPES {
        if x + Fb::text_w(label, 12, FONT_BOLD) + 26 > body.right() {
            break;
        }
        x += ui::chip(&mut app.ui, x, cy, label, app.dns_type == t, Act::DnsType(t), true) + 6;
    }
    let y1 = if inline { y0 + 62 + bh } else { cy + 62 };
    let mut x = body.x;
    app.ui.fb.text(x + 4, y1 - 16, 11, FONT_BOLD, ui::TEXT_FAINT, "DNS-SERVER");
    for (i, (label, _)) in dns_servers().iter().enumerate() {
        x += ui::chip(&mut app.ui, x, y1, label, app.dns_server == i, Act::DnsServer(i), true) + 8;
    }
    if app.dns_server == 3 {
        app.want_field(TF_DNS_SERVER, Rect::new(x + 4, y1 - 3, 170, 34), "");
        crate::book::draw_row(app, body.x, y1 + 36, body.w, crate::book::K_DNS_SERVER);
    }

    let top = y1 + 46 + if app.dns_server == 3 { bh } else { 0 };
    let (result, server, qtype, query, at, step) = {
        let st = diag::DNS.lock();
        (st.result.clone(), st.server, st.qtype, st.query.clone(), st.at, st.step)
    };
    let left = Rect::new(body.x, top, 300.min(body.w / 3), body.bottom() - top);
    let lc = ui::card(&mut app.ui, left, "RESOLVER");
    let t = app.ui.t;
    {
        let fb = &mut app.ui.fb;
        let gr = ((lc.w as f32) / 2.0 - 40.0).min(90.0).max(40.0);
        let gcx = lc.x as f32 + lc.w as f32 / 2.0;
        let gcy = lc.y as f32 + gr + 34.0;
        globe(fb, gcx, gcy, gr, t * if busy { 3.0 } else { 1.0 }, 0xD15);
        let mut y = (gcy + gr + 52.0) as i32;
        let facts: Vec<(&str, String, u32)> = match &result {
            None if busy && step != 0 => alloc::vec![("STATUS", format!("Frage {} ab…", dns::type_name(step)), ui::CYAN)],
            None if busy => alloc::vec![("STATUS", String::from("Abfrage läuft…"), ui::CYAN)],
            None => alloc::vec![("STATUS", String::from("Bereit"), ui::TEXT_DIM)],
            Some(Err(e)) => alloc::vec![("SERVER", util::ip_str(&server), ui::TEXT), ("STATUS", e.clone(), ui::RED)],
            Some(Ok(a)) => {
                let mut flags = Vec::new();
                if a.authoritative {
                    flags.push("autoritativ");
                }
                if a.recursion {
                    flags.push("rekursiv");
                }
                if a.via_tcp {
                    flags.push("über TCP");
                }
                alloc::vec![
                    ("SERVER", util::ip_str(&server), ui::TEXT),
                    ("ANTWORT", format!("{}  ·  {} ms", dns::rcode_name(a.rcode), a.time_ms), if a.rcode == 0 { ui::GREEN } else { ui::YELLOW }),
                    ("ABFRAGE", format!("{} {}", dns::type_name(qtype), query), ui::TEXT),
                    ("FLAGS", if flags.is_empty() { String::from("—") } else { flags.join(", ") }, ui::TEXT_DIM),
                ]
            }
        };
        for (l, v, c) in facts {
            if y + 34 > lc.bottom() {
                break;
            }
            ui::label_value(fb, lc.x, y, lc.w, l, &v, c);
            y += 40;
        }
    }

    let right = Rect::new(left.right() + 16, top, body.right() - left.right() - 16, body.bottom() - top);
    let c = ui::card(&mut app.ui, right, "EINTRÄGE");
    let name_w = (c.w * 3 / 10).clamp(110, 220);
    let cols = [("TYP", 70, R_TYPE), ("NAME", name_w, R_NAME), ("TTL", 70, R_TTL), ("WERT", 0, R_DATA)];
    let fixed: i32 = cols.iter().map(|c| c.1).sum();
    let widths: Vec<i32> = cols.iter().map(|cc| if cc.1 == 0 { (c.w - fixed - 6).max(60) } else { cc.1 }).collect();
    let hdr: Vec<(&str, i32, u8)> = cols.iter().zip(widths.iter()).map(|(c, w)| (c.0, *w, c.2)).collect();
    let sort = app.sorts[ui::SORT_DNS as usize];
    ui::sort_header(&mut app.ui, c.x, c.y - 4, &hdr, ui::SORT_DNS, sort);
    let mut records: Vec<dns::Rec> = match &result {
        Some(Ok(a)) => a.records.clone(),
        _ => Vec::new(),
    };
    ui::apply_sort(
        &mut records,
        sort,
        |_, _| false,
        |a, b, k| match k {
            R_TYPE => ui::cmp_ci(&dns::type_name(a.rtype), &dns::type_name(b.rtype)),
            R_NAME => ui::cmp_ci(&a.name, &b.name),
            R_TTL => a.ttl.cmp(&b.ttl),
            R_DATA => ui::cmp_ci(&a.data, &b.data),
            _ => core::cmp::Ordering::Equal,
        },
    );
    let row_h = 30;
    let list = Rect::new(c.x - 6, c.y + 14, c.w + 12, c.bottom() - c.y - 10);
    let visible = (list.h / row_h).max(1) as usize;
    app.dns_scroll = app.dns_scroll.min(records.len().saturating_sub(visible));
    app.ui.scrolls.push((list, 3));
    let now = util::now_ms();
    let fb = &mut app.ui.fb;
    for (vi, rec) in records.iter().skip(app.dns_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        let i = vi + app.dns_scroll;
        let fade = now.wrapping_sub(at).saturating_sub(i as u32 * 70);
        if fade < 500 && fade > 0 {
            fb.add_rect(list.x, y, list.w - 8, row_h - 2, ui::CYAN, ((1.0 - fade as f32 / 500.0) * 70.0) as u32);
        }
        if vi % 2 == 1 {
            fb.rrect(list.x, y, list.w - 8, row_h - 2, 8, ui::PANEL_HI, 50);
        }
        let ty = y + 8;
        let mut x = c.x;
        let tc = match rec.section {
            0 => ui::TEAL,
            1 => ui::VIOLET,
            _ => ui::TEXT_DIM,
        };
        ui::pill(fb, x, y + 4, &dns::type_name(rec.rtype), tc);
        x += widths[0];
        fb.text_fit(x, ty, 12, FONT_REG, if rec.section == 0 { ui::TEXT } else { ui::TEXT_DIM }, &rec.name, widths[1] - 12);
        x += widths[1];
        fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, &format!("{} s", rec.ttl));
        x += widths[2];
        fb.text_fit(x, ty, 12, FONT_MONO, ui::TEXT, &rec.data, widths[3] - 14);
    }
    if records.is_empty() {
        let msg = match &result {
            Some(Ok(a)) if a.rcode == 3 => "Domain existiert nicht (NXDOMAIN)",
            Some(Ok(_)) => "Keine Einträge dieses Typs vorhanden",
            Some(Err(_)) => "Keine Antwort erhalten",
            None if busy => "",
            None => "Domain eingeben, Typ und Server wählen, dann „Abfragen“",
        };
        fb.text_center(c.x + c.w / 2, c.y + c.h / 2 - 8, 13, FONT_REG, ui::TEXT_FAINT, msg);
        if busy {
            ui::spinner(fb, (c.x + c.w / 2) as f32, (c.y + c.h / 2) as f32, 14.0, app.ui.t, ui::CYAN);
        }
    } else {
        let sections = ["Antworten", "Autorität", "Zusatz"];
        let mut legend = String::new();
        for (s, name) in sections.iter().enumerate() {
            let n = records.iter().filter(|r| r.section as usize == s).count();
            if n > 0 {
                if !legend.is_empty() {
                    legend.push_str(" · ");
                }
                legend.push_str(&format!("{}: {}", name, n));
            }
        }
        fb.text_right(right.right() - 18, right.y + 14, 11, FONT_REG, ui::TEXT_FAINT, &legend);
    }
    ui::scrollbar(fb, Rect::new(list.right() - 6, list.y, 4, list.h), records.len(), visible, app.dns_scroll);
}
