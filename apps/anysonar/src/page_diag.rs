//! Diagnostics pages: ping monitor with live chart, traceroute with an
//! animated path graph, and DNS lookups. Also hosts the wireframe globe.

use crate::diag::{self, Hop, Role};
use crate::diag_stats;
use crate::dns;
use crate::gfx::{self, rgb, Fb, Rng, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::names::Kind;
use crate::page_sonar::header;
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{geo, geo_db, util, worldmap, App, TF_DNS, TF_DNS_SERVER, TF_PING, TF_TRACE};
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

const PING_COLORS: [u32; 8] = [ui::CYAN, ui::TEAL, ui::VIOLET, ui::YELLOW, ui::GREEN, ui::ORANGE, ui::RED, ui::CYAN_DIM];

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
    let family=crate::address::Family::from_u32(util::PING_FAMILY.load(Ordering::Acquire));
    ui::button(&mut app.ui,Rect::new(body.right()-190,y1,190,28),&format!("Familie: {}",family.label()),Act::Family(true),BtnStyle::Secondary,!running && !app.ping_pool.busy());
    if x + 62 + 5 * 78 < body.right()-198 {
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
    let empty = diag::PingView { target: String::new(), ip: crate::address::UNRESOLVED, status: String::new(), error: false,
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
            let info = if !v.ip.is_unspecified() { format!("{} · {}", format!("{}", v.ip), v.status) } else { v.status.clone() };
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
    geo::ensure(&mut app.geo_pool);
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
        let name = if !v.ip.is_unspecified() && v.target != format!("{}", v.ip) { format!("{} · {}", v.target, format!("{}", v.ip)) } else { v.target.clone() };
        let mut x = c.x + 18;
        if v.error {
            fb.text_fit(x, ty, 12, FONT_REG, ui::RED, &format!("{} – {}", v.target, v.status), widths[0] + widths[1] + widths[2]);
        } else {
            // Country tag first, so long names cannot push it out.
            let tw = if v.ip.is_unspecified() { 0 } else { geo::draw_tag(fb, x, ty, v.ip, false, widths[0] / 3) };
            let nx = if tw > 0 { x + tw + 8 } else { x };
            fb.text_fit(nx, ty, 12, FONT_MONO, ui::TEXT, &name, widths[0] - 8 - (nx - x));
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
    ui::button(&mut app.ui, Rect::new(area.right() - 150 - 8 - 110 - 8 - 132, area.y + 6, 132, 38), "Einstellungen", Act::TraceSettings, BtnStyle::Secondary, true);
    geo::ensure(&mut app.geo_pool);
    let y0 = body.y + 18;
    app.want_field(TF_TRACE, Rect::new(body.x, y0, 360, 34), "ZIELSERVER");
    let (hops, reached, status, ip, target, err, cur) = {
        let st = diag::TRACE.lock();
        (st.hops.clone(), st.reached, st.status.clone(), st.ip, st.target.clone(), st.error, st.current_ttl)
    };
    {
        let fb = &mut app.ui.fb;
        let info = if !ip.is_unspecified() { format!("{} → {}", target, util::ip_str(&ip)) } else { String::new() };
        fb.text_fit(body.x + 384, y0 + 2, 13, FONT_BOLD, ui::TEXT, &info, body.w - 384);
        fb.text_fit(body.x + 384, y0 + 20, 12, FONT_REG, if err { ui::RED } else { ui::CYAN }, &status, body.w - 384);
    }
    // Registered country of every hop (index into the world table).
    // City and region per hop (host name hints, DB-IP City, checked against the RTTs).
    let hop_in: Vec<geo::HopIn> = hops.iter().map(|h| geo::HopIn { ip: h.ip, name: &h.name, rtt: h.rtts.iter().copied().filter(|&r| r != diag::LOST).min() }).collect();
    let located = geo::locate_route(&hop_in);
    drop(hop_in);
    // A host name hint outranks the registered country (carriers register
    // routers at their head office).
    let lands: Vec<Option<usize>> = hops
        .iter()
        .zip(&located)
        .map(|(h, l)| match l {
            Some(l) if l.src == crate::geo_city::Src::Hostname => geo::index_of(core::str::from_utf8(&l.place.cc).unwrap_or("")).or_else(|| h.ip.and_then(geo::country)),
            _ => h.ip.and_then(geo::country),
        })
        .collect();

    crate::book::draw_row(app, body.x, y0 + 42, body.w, crate::book::K_TRACE);
    let top = y0 + 54 + crate::book::ROW_H;
    let avail = body.bottom() - top;
    // Route graph and world map side by side when there is room, else stacked.
    let wide = body.w >= 640;
    let row_h = if wide { (avail * 54 / 100).clamp(200, 440) } else { (avail * 34 / 100).clamp(170, 280) };
    let (pr, mr) = if wide {
        let pw = body.w * 47 / 100;
        (Rect::new(body.x, top, pw, row_h), Rect::new(body.x + pw + 14, top, body.w - pw - 14, row_h))
    } else {
        (Rect::new(body.x, top, body.w, row_h), Rect::new(body.x, top + row_h + 14, body.w, row_h))
    };
    // Hover is shared between route, map and table with one frame delay:
    // what one of them had under the cursor last frame lights up in all.
    let linked = app.trace_hover.take();
    let mut tip = Tip::None;
    // Draw the map first so all three views highlight the same stop this frame.
    let previous = app.map_view.tour_key;
    let stops = draw_map_card(app, mr, &hops, &lands, &located, reached, running, linked, &mut tip);
    let tour = app.map_view.tour_stop.and_then(|k| stops.get(k));
    let tour_changed = previous != app.map_view.tour_key;
    let pc = ui::card(&mut app.ui, pr, "ROUTE");
    draw_path(app, pc, &hops, &lands, reached, running, cur, &target, linked, tour, &mut tip);
    let tt = mr.bottom() + 14;
    let tr = Rect::new(body.x, tt, body.w, body.bottom() - tt);
    draw_hop_table(app, tr, &hops, &lands, &located, running, linked, tour, tour_changed);
    draw_trace_tip(app, body, tip, &hops, &lands, &located, &stops);
}

/// What the cursor is over in the route or the map.
#[derive(Clone, Copy, PartialEq)]
enum Tip {
    None,
    /// Own location ("Du").
    Origin,
    Hop(u8),
    /// Index into the map stops.
    Stop(usize),
    /// Candidate path, or the legend listing every candidate.
    Cable(Option<usize>),
}

fn in_range(r: Option<(u8, u8)>, ttl: u8) -> bool {
    r.map(|(a, b)| a <= ttl && ttl <= b).unwrap_or(false)
}

/// Stop containing the TTL range's start (0 = the own location).
fn stop_of(stops: &[geo_db::Stop], r: Option<(u8, u8)>) -> Option<usize> {
    let (a, _) = r?;
    if a == 0 {
        return stops.iter().position(|s| s.origin);
    }
    stops.iter().position(|s| s.hops > 0 && s.first_ttl <= a && a <= s.last_ttl)
}

/// One line per hop for the hover cards.
fn hop_lines(lines: &mut Vec<(String, u32, u16, u32)>, h: &Hop, land: Option<usize>, loc: Option<&crate::geo_city::Located>, full: bool) {
    let addr = h.ip.map(|i| util::ip_str(&i)).unwrap_or_else(|| String::from("*"));
    if full {
        lines.push((format!("Hop {} · {}", h.ttl, addr), ui::TEXT, 14, FONT_BOLD));
        if !h.name.is_empty() {
            lines.push((h.name.clone(), ui::CYAN, 12, FONT_MONO));
        }
        let role = h.role(util::net_cfg().gw);
        if h.ip.is_none() {
            lines.push((String::from("Keine Antwort (Zeitüberschreitung)"), ui::TEXT_FAINT, 12, FONT_REG));
        } else if h.unreachable {
            lines.push((String::from("Ziel meldet: unerreichbar"), ui::RED, 12, FONT_REG));
        } else if role != Role::Internet {
            lines.push((String::from(role.long()), ui::TEXT_DIM, 12, FONT_REG));
        }
        match (h.ip.and_then(geo::asn), h.ip) {
            (Some(a), _) => lines.push((format!("Anbieter: AS{} {}", a.asn, a.name), ui::TEXT_DIM, 11, FONT_REG)),
            (None, Some(ip)) if !geo_db::is_public(ip) => lines.push((String::from("Privates / lokales Netz"), ui::TEXT_DIM, 11, FONT_REG)),
            _ => {}
        }
        let place = match (loc, land) {
            (Some(l), Some(c)) => {
                let how = if l.src == crate::geo_city::Src::Hostname { "laut Hostname" } else { "ungefähr, DB-IP" };
                Some(format!("Ort: {} · {} ({})", l.place.label(), geo::name(c), how))
            }
            (None, Some(c)) => Some(format!("Land: {} (registriert)", geo::name(c))),
            _ => None,
        };
        if let Some(p) = place {
            lines.push((p, ui::TEXT_DIM, 11, FONT_REG));
        }
        let probes: Vec<String> = h.rtts.iter().map(|&v| if v == diag::LOST { String::from("*") } else { util::fmt_us(v) }).collect();
        lines.push((format!("Proben {}", probes.join(" · ")), ui::TEXT_DIM, 11, FONT_MONO));
        let med = h.median();
        let sp = h.spread();
        let spread = if sp == diag::LOST { String::new() } else { format!(" · Streuung ± {}", util::fmt_us(sp)) };
        lines.push((format!("Median {}{}", fmt_opt(med), spread), ui::latency_color(med), 12, FONT_BOLD));
    } else {
        let name = if h.name.is_empty() { String::new() } else { format!("  {}", h.name) };
        lines.push((format!("{:>2}  {}{}  {}", h.ttl, addr, name, fmt_opt(h.median())), ui::latency_color(h.median()), 11, FONT_MONO));
    }
}

fn draw_trace_tip(app: &mut App, bounds: Rect, tip: Tip, hops: &[Hop], lands: &[Option<usize>], located: &[Option<crate::geo_city::Located>], stops: &[geo_db::Stop]) {
    let mut lines: Vec<(String, u32, u16, u32)> = Vec::new();
    let sel = app.trace_sel;
    match tip {
        Tip::None => return,
        Tip::Cable(index) => {
            lines.push((String::from("Mögliche Seekabel"), ui::ORANGE, 14, FONT_BOLD));
            lines.push((String::from("Schematische Verläufe, Nutzung unbestätigt"), ui::TEXT_DIM, 11, FONT_REG));
            lines.push((String::from("Hinweise: Router-Standorte und RTT-Sprung"), ui::TEXT_DIM, 11, FONT_REG));
            let selected = index.and_then(|i| app.map_view.cables.get(i));
            for c in &app.map_view.cables {
                // Shared cable corridors can have more than one landing
                // branch; list them together even when their dashes overlap.
                if selected.map(|s| s.name == c.name && s.from_ttl == c.from_ttl && s.to_ttl == c.to_ttl).unwrap_or(true) {
                    lines.push((format!("{} · Hop {} → {}", c.name, c.from_ttl, c.to_ttl), ui::ORANGE, 12, FONT_BOLD));
                    lines.push((String::from(c.landings), ui::TEXT, 11, FONT_REG));
                }
            }
            ui::tooltip(&mut app.ui.fb, app.ui.mx, app.ui.my, bounds, &lines);
            return;
        }
        Tip::Origin => {
            let cfg = util::net_cfg();
            lines.push((String::from("Du – Start der Route"), ui::TEXT, 14, FONT_BOLD));
            lines.push((util::ip_str(&cfg.ip), ui::CYAN, 13, FONT_MONO));
            let public = diag::PUBLIC.lock().ip.clone();
            if !public.is_empty() {
                lines.push((format!("Öffentliche Adresse {}", public), ui::TEXT_DIM, 11, FONT_REG));
            }
            if let Some(c) = stops.iter().find(|s| s.origin).map(|s| s.country) {
                lines.push((format!("Standort: {} (laut öffentlicher Adresse)", geo::name(c)), ui::TEXT_DIM, 11, FONT_REG));
            }
        }
        Tip::Hop(ttl) => {
            let Some(i) = hops.iter().position(|h| h.ttl == ttl) else { return };
            hop_lines(&mut lines, &hops[i], lands.get(i).copied().flatten(), located.get(i).and_then(|l| l.as_ref()), true);
        }
        Tip::Stop(k) => {
            let Some(st) = stops.get(k) else { return };
            if st.origin {
                return draw_trace_tip(app, bounds, Tip::Origin, hops, lands, located, stops);
            }
            let country = geo::name(st.country);
            match st.place.and_then(|p| geo::place_name(p.id)) {
                Some(city) => {
                    lines.push((city, ui::TEXT, 14, FONT_BOLD));
                    lines.push((country, ui::TEXT_DIM, 12, FONT_REG));
                }
                None => lines.push((country, ui::TEXT, 14, FONT_BOLD)),
            }
            let range = if st.first_ttl == st.last_ttl { format!("Hop {}", st.first_ttl) } else { format!("Hop {}–{}", st.first_ttl, st.last_ttl) };
            let n = st.hops;
            lines.push((format!("{} · {} {} in diesem Land", range, n, if n == 1 { "Station" } else { "Stationen" }), ui::CYAN, 12, FONT_BOLD));
            let inside: Vec<usize> = (0..hops.len()).filter(|&i| st.first_ttl <= hops[i].ttl && hops[i].ttl <= st.last_ttl && hops[i].ip.is_some()).collect();
            for &i in inside.iter().take(6) {
                hop_lines(&mut lines, &hops[i], None, None, false);
            }
            if inside.len() > 6 {
                lines.push((format!("… und {} weitere", inside.len() - 6), ui::TEXT_FAINT, 11, FONT_REG));
            }
            if st.rtt != u32::MAX {
                lines.push((format!("Antwortzeit bis hier {}", util::fmt_us(st.rtt)), ui::latency_color(st.rtt), 12, FONT_BOLD));
            }
            lines.push((String::from("Positionen: registriertes Land bzw. Stadt, nicht der echte Standort"), ui::TEXT_FAINT, 10, FONT_REG));
        }
    }
    let marked = match tip {
        Tip::Origin => sel == Some((0, 0)),
        Tip::Hop(t) => sel == Some((t, t)),
        Tip::Stop(k) => stops.get(k).map(|s| sel == Some(if s.origin { (0, 0) } else { (s.first_ttl, s.last_ttl) })).unwrap_or(false),
        Tip::None | Tip::Cable(_) => false,
    };
    lines.push((String::from(if marked { "Klick: Markierung aufheben" } else { "Klick: in Route, Karte und Liste markieren" }), ui::TEXT_FAINT, 11, FONT_REG));
    let (mx, my) = (app.ui.mx, app.ui.my);
    ui::tooltip(&mut app.ui.fb, mx, my, bounds, &lines);
}

fn draw_map_card(app: &mut App, r: Rect, hops: &[Hop], lands: &[Option<usize>], located: &[Option<crate::geo_city::Located>], reached: bool, running: bool, linked: Option<(u8, u8)>, tip: &mut Tip) -> Vec<geo_db::Stop> {
    ui::card(&mut app.ui, r, "WELTKARTE");
    let three_d = app.trace_map_3d;
    // View chips right to left: 2D, 3D, zoom, reset.
    let mut x = r.right() - 14;
    let chips: [(&str, Act, bool); 4] = [
        ("2D", Act::TraceMap(false), !three_d),
        ("3D", Act::TraceMap(true), three_d),
        ("+", Act::MapZoom(1), false),
        ("-", Act::MapZoom(-1), false),
    ];
    for (label, act, active) in chips {
        let w = Fb::text_w(label, 12, FONT_BOLD) + 26;
        if x - w < r.x + 120 {
            break;
        }
        x -= w;
        ui::chip(&mut app.ui, x, r.y + 8, label, active, act, true);
        x -= if act == Act::TraceMap(true) || act == Act::MapZoom(-1) { 14 } else { 6 };
    }
    let hint = if three_d { "Ziehen: drehen · Rad: zoomen" } else { "Ziehen: verschieben · Rad: zoomen" };
    let hw = Fb::text_w(hint, 10, FONT_REG);
    if x - hw > r.x + 120 {
        app.ui.fb.text(x - hw, r.y + 16, 10, FONT_REG, ui::TEXT_FAINT, hint);
    }
    // Own position: country of the public address if known.
    let origin = {
        let p = diag::PUBLIC.lock();
        crate::address::Target::parse(&p.ip).ok().and_then(|t| geo::country(t.ip))
    };
    let route: Vec<geo_db::RouteHop> = hops
        .iter()
        .zip(lands)
        .zip(located)
        .map(|((h, c), l)| geo_db::RouteHop {
            ttl: h.ttl,
            country: *c,
            rtt: h.median(),
            place: l.as_ref().map(|l| geo_db::StopPlace { id: geo::place_id(&l.place), lon: l.place.lon, lat: l.place.lat }),
        })
        .collect();
    let stops = geo_db::route_stops(origin, &route);
    let cable_hops: Vec<crate::sea_cables::Hop<'_>> = hops.iter().zip(located).map(|(h, l)| crate::sea_cables::Hop {
        ttl: h.ttl,
        located: l.as_ref(),
        rtt: h.rtts.iter().copied().filter(|&r| r != diag::LOST).min(),
    }).collect();
    app.map_view.update_cables(&cable_hops);
    let m = Rect::new(r.x + 10, r.y + 42, r.w - 20, r.h - 50);
    let t = app.ui.t;
    if geo::loading() && geo::WORLD.lock().is_none() {
        app.map_view.tour_stop = None;
        app.map_view.tour_key = None;
        let fb = &mut app.ui.fb;
        ui::spinner(fb, (m.x + m.w / 2) as f32, (m.y + m.h / 2 - 10) as f32, 14.0, t, ui::CYAN);
        fb.text_center(m.x + m.w / 2, m.y + m.h / 2 + 16, 12, FONT_REG, ui::TEXT_FAINT, "Lade Weltkarte…");
        return stops;
    }
    let sel = stop_of(&stops, app.trace_sel);
    let lk = stop_of(&stops, linked);
    let mouse = (app.ui.mx, app.ui.my);
    worldmap::draw(&mut app.ui.fb, m, t, &mut app.map_view, &stops, !hops.is_empty(), running, reached, three_d, sel, lk, mouse);
    // Back to the automatic camera after dragging or zooming.
    if app.map_view.camera.manual() {
        let w = Fb::text_w("Zentrieren", 12, FONT_BOLD) + 26;
        ui::chip(&mut app.ui, m.right() - w - 6, m.bottom() - 50 - if hops.is_empty() { 0 } else { 18 }, "Zentrieren", false, Act::MapReset, true);
    }
    // Markers: click marks the stop's hops everywhere.
    let marks = app.map_view.marks.clone();
    for (k, x, y) in marks {
        let Some(s) = stops.get(k) else { continue };
        let range = if s.origin { (0, 0) } else { (s.first_ttl, s.last_ttl) };
        app.ui.hit(Rect::new(x as i32 - 12, y as i32 - 12, 24, 24), Act::TraceSelect(range.0, range.1));
    }
    if app.map_view.cable_legend_hover {
        *tip = Tip::Cable(None);
    } else if let Some(k) = app.map_view.hover {
        *tip = Tip::Stop(k);
        if let Some(s) = stops.get(k) {
            app.trace_hover = Some(if s.origin { (0, 0) } else { (s.first_ttl, s.last_ttl) });
        }
    } else if let Some(i) = app.map_view.cable_hover {
        *tip = Tip::Cable(Some(i));
        if let Some(c) = app.map_view.cables.get(i) {
            app.trace_hover = Some((c.from_ttl, c.to_ttl));
        }
    }
    stops
}

fn draw_path(app: &mut App, c: Rect, hops: &[Hop], lands: &[Option<usize>], reached: bool, running: bool, cur: u8, target: &str, linked: Option<(u8, u8)>, tour: Option<&geo_db::Stop>, tip: &mut Tip) {
    let t = app.ui.t;
    let sel = app.trace_sel;
    let (mx, my) = (app.ui.mx, app.ui.my);
    let mut hits: Vec<(Rect, Act)> = Vec::new();
    let mut own_hover: Option<(u8, Tip)> = None;
    let fb = &mut app.ui.fb;
    // Nodes: start + hops (+ ghost of the next probe while running). Each
    // row needs ~70 px for node + two label lines; long routes keep only the
    // most recent hops and mark the skipped ones on the first edge.
    let total = hops.len() + running as usize;
    let max_rows = ((c.h - 10) / 70).clamp(1, 3) as usize;
    let per_row_cap = (((c.w - 120) / 125) + 1).max(3) as usize;
    let cap = per_row_cap * max_rows;
    let mut skip = (total + 1).saturating_sub(cap);
    // Keep early camera stops visible even on a route that exceeds the card.
    if let Some(i) = hops.iter().zip(lands).position(|(h, land)| tour_contains(tour, h.ttl, *land)) {
        skip = skip.min(i);
    }
    let n = (total - skip + 1).min(cap);
    let omitted_after = (total + 1).saturating_sub(skip + n);
    let show_ghost = running && omitted_after == 0;
    if omitted_after > running as usize {
        fb.text_fit(c.x + 90, c.y - 23, 10, FONT_REG, ui::TEXT_FAINT,
            &format!("{} weitere Hops →", omitted_after - running as usize), c.w - 90);
    }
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
        let ghost = show_ghost && i + 1 == n - 1;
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
    let near = |x: f32, y: f32, rad: f32| { let (dx, dy) = (mx as f32 - x, my as f32 - y); dx * dx + dy * dy <= rad * rad };
    {
        let (s, l) = (in_range(sel, 0), in_range(linked, 0));
        let h = near(sx, sy, 17.0);
        if h { own_hover = Some((0, Tip::Origin)); }
        path_focus(fb, sx, sy, 17.0, t, s, l || h, tour_contains(tour, 0, None));
        hits.push((Rect::new(sx as i32 - 16, sy as i32 - 16, 32, 32), Act::TraceSelect(0, 0)));
    }
    let label_w = ((c.w as f32 - 2.0 * margin) / (per_row - 1).max(1) as f32) as i32 - 10;
    for k in 1..n {
        let i = hop_of(k);
        let Some(h) = hops.get(i) else { continue };
        let (x, y) = pos(k);
        let last = reached && i + 1 == hops.len();
        {
            let rad = if h.ip.is_some() && last { 19.0 } else { 13.0 };
            let hv = near(x, y, rad + 2.0);
            if hv { own_hover = Some((h.ttl, Tip::Hop(h.ttl))); }
            path_focus(fb, x, y, rad, t, in_range(sel, h.ttl), in_range(linked, h.ttl) || hv, tour_contains(tour, h.ttl, lands[i]));
            hits.push((Rect::new(x as i32 - 14, y as i32 - 14, 28, 28), Act::TraceSelect(h.ttl, h.ttl)));
        }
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
                // Flag of the registered country in front of the address.
                let land = lands.get(i).copied().flatten();
                let fw = if land.is_some() { 26 } else { 0 };
                let lw = Fb::text_w(&label, 11, FONT_BOLD).min(label_w - fw);
                let lx = x as i32 - (lw + fw) / 2;
                if let Some(cc) = land {
                    geo::draw_flag(fb, lx, y as i32 + rad as i32 + 6, cc);
                }
                fb.text_fit(lx + fw, y as i32 + rad as i32 + 6, 11, FONT_BOLD, ui::TEXT, &label, label_w - fw);
                fb.text_center(x as i32, y as i32 + rad as i32 + 22, 10, FONT_REG, col, &util::fmt_us(h.avg()));
            }
            None => {
                fb.ring(x, y, 8.0, 1.0, ui::TEXT_FAINT, 160);
                fb.text_center(x as i32, y as i32 - 7, 10, FONT_BOLD, ui::TEXT_FAINT, &format!("{}", h.ttl));
                fb.text_center(x as i32, y as i32 + 14, 10, FONT_REG, ui::TEXT_FAINT, "keine Antwort");
            }
        }
    }
    if show_ghost {
        let (x, y) = pos(n - 1);
        let p = (t * 1.5) % 1.0;
        fb.ring(x, y, 6.0 + p * 18.0, 1.4, ui::CYAN, ((1.0 - p) * 220.0) as u32);
        fb.ring(x, y, 7.0, 1.0, ui::CYAN_DIM, 160);
        fb.text_center(x as i32, y as i32 + 16, 10, FONT_REG, ui::CYAN, &format!("TTL {} …", cur));
    }
    if hops.is_empty() && !running {
        fb.text_center(c.x + c.w / 2, c.y + c.h / 2 - 8, 13, FONT_REG, ui::TEXT_FAINT, "Gib ein Ziel ein und starte die Routenverfolgung");
    }
    for (r, a) in hits {
        app.ui.hit(r, a);
    }
    if let Some((ttl, tp)) = own_hover {
        app.trace_hover = Some((ttl, ttl));
        *tip = tp;
    }
}

/// An origin stop may include measured hops at the same place. Unknown
/// locations skipped by the map are excluded from its grouped TTL interval.
fn tour_contains(tour: Option<&geo_db::Stop>, ttl: u8, land: Option<usize>) -> bool {
    tour.map(|s| if ttl == 0 { s.origin } else { s.hops > 0 && land == Some(s.country) && s.first_ttl <= ttl && ttl <= s.last_ttl }).unwrap_or(false)
}

/// Selection lock, hover or automatic camera ring around a route node.
fn path_focus(fb: &mut Fb, x: f32, y: f32, rad: f32, t: f32, selected: bool, lit: bool, touring: bool) {
    if touring {
        fb.glow(x, y, rad + 13.0, ui::GREEN, 0.55);
        fb.ring(x, y, rad + 5.0, 2.2, ui::GREEN, 245);
    }
    if selected {
        let sp = (t * 1.2) % 1.0;
        fb.ring(x, y, rad + 3.0, 1.6, rgb(230, 255, 255), 240);
        fb.ring(x, y, rad + 3.0 + sp * 14.0, 1.2, rgb(160, 235, 255), ((1.0 - sp) * 200.0) as u32);
        let br = rad + 9.0;
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            fb.line(x + sx * br, y + sy * br, x + sx * (br - 6.0), y + sy * br, 1.4, rgb(200, 250, 255), 230, false);
            fb.line(x + sx * br, y + sy * br, x + sx * br, y + sy * (br - 6.0), 1.4, rgb(200, 250, 255), 230, false);
        }
    } else if lit {
        fb.glow(x, y, rad + 10.0, ui::CYAN, 0.35);
        fb.ring(x, y, rad + 3.0, 1.4, rgb(255, 255, 255), 200);
    }
}

/// Hop table column keys (probes are T_P1..T_P1+2).
const T_TTL: u8 = 0;
const T_ADDR: u8 = 1;
const T_NAME: u8 = 2;
const T_P1: u8 = 3;
const T_AVG: u8 = 6; // median
const T_SPREAD: u8 = 7;
const T_LAND: u8 = 8;
const T_AS: u8 = 9;

/// DNS record table column keys.
const R_TYPE: u8 = 0;
const R_NAME: u8 = 1;
const R_TTL: u8 = 2;
const R_DATA: u8 = 3;

fn draw_hop_table(app: &mut App, r: Rect, hops: &[Hop], lands: &[Option<usize>], located: &[Option<crate::geo_city::Located>], running: bool, linked: Option<(u8, u8)>, tour: Option<&geo_db::Stop>, tour_changed: bool) {
    if r.h < 80 {
        return;
    }
    let c = ui::card(&mut app.ui, r, "STATIONEN");
    // Narrow tables show flag + country code, wide ones the German name.
    let long_land = c.w >= 900;
    // Located cities need room: wide tables show "City, Region", narrow ones the city.
    let any_city = located.iter().any(|l| l.is_some());
    let land_w = match (long_land, any_city) { (true, true) => 230, (true, false) => 160, (false, true) => 130, (false, false) => 70 };
    let cols = [("#", 44, T_TTL), ("ADRESSE", 128, T_ADDR), ("HOSTNAME", 0, T_NAME), ("ANBIETER", 0, T_AS), (if any_city { "ORT" } else { "LAND" }, land_w, T_LAND), ("PROBE 1", 68, T_P1), ("PROBE 2", 68, T_P1 + 1), ("PROBE 3", 68, T_P1 + 2), ("MEDIAN", 74, T_AVG), ("STREUUNG", 84, T_SPREAD)];
    // Narrow tables drop the three single probes; median and spread stay.
    let probes = c.w >= 860;
    let shown = |k: u8| probes || !(T_P1..T_P1 + 3).contains(&k);
    let fixed: i32 = cols.iter().filter(|c| shown(c.2)).map(|c| c.1).sum();
    // HOSTNAME and ANBIETER share what the fixed columns leave over.
    let flex = ((c.w - fixed) / 2).max(80);
    let widths: Vec<i32> = cols.iter().map(|c| if !shown(c.2) { 0 } else if c.1 == 0 { flex } else { c.1 }).collect();
    let hdr: Vec<(&str, i32, u8)> = cols.iter().zip(widths.iter()).filter(|(c, _)| shown(c.2)).map(|(c, w)| (c.0, *w, c.2)).collect();
    let sort = app.sorts[ui::SORT_HOPS as usize];
    ui::sort_header(&mut app.ui, c.x, c.y - 4, &hdr, ui::SORT_HOPS, sort);
    // Rows carry their country (index, German name) and provider so sorting keeps them together.
    // The sort key of LAND is "country city" so hops of one country stay together.
    let mut rows: Vec<(Hop, Option<usize>, String, Option<geo_db::AsInfo>, Option<crate::geo_city::Located>)> = hops
        .iter()
        .zip(lands)
        .zip(located)
        .map(|((h, c), l)| {
            let mut key = c.map(geo::name).unwrap_or_default();
            if let Some(l) = l {
                key = format!("{} {}", key, l.place.label());
            }
            (h.clone(), *c, key, h.ip.and_then(geo::asn), l.clone())
        })
        .collect();
    let rtt = |h: &Hop, k: u8| -> u32 { match k { T_AVG => h.median(), T_SPREAD => h.spread(), _ => h.rtts[(k - T_P1) as usize] } };
    let gw = util::net_cfg().gw;
    ui::apply_sort(
        &mut rows,
        sort,
        |(h, _, land, op, _), k| match k {
            T_ADDR => h.ip.is_none(),
            T_NAME => h.name.is_empty(),
            T_LAND => land.is_empty(),
            T_AS => op.is_none(),
            T_P1..=T_SPREAD => rtt(h, k) == u32::MAX,
            _ => false,
        },
        |(a, _, la, oa, _), (b, _, lb, ob, _), k| match k {
            T_TTL => a.ttl.cmp(&b.ttl),
            T_ADDR => a.ip.cmp(&b.ip),
            T_NAME => ui::cmp_ci(&a.name, &b.name),
            T_LAND => ui::cmp_ci(la, lb),
            T_AS => match (oa, ob) { (Some(x), Some(y)) => ui::cmp_ci(&x.name, &y.name).then(x.asn.cmp(&y.asn)), _ => core::cmp::Ordering::Equal },
            T_P1..=T_SPREAD => rtt(a, k).cmp(&rtt(b, k)),
            _ => core::cmp::Ordering::Equal,
        },
    );
    let hops = &rows[..];
    let row_h = 28;
    let list = Rect::new(c.x - 6, c.y + 14, c.w + 12, c.bottom() - c.y - 32);
    let visible = (list.h / row_h).max(1) as usize;
    // Follow the newest hop while running (natural order only, nothing marked).
    let sel = app.trace_sel;
    if running && !sort.active() && sel.is_none() && tour.map_or(true, |s| s.hops == 0) && hops.len() > visible {
        app.trace_scroll = hops.len() - visible;
    }
    // Reveal a clicked selection or a newly visited camera stop. Following
    // a stop only when it changes allows manual scrolling during its stay.
    let reveal = app.trace_reveal || (tour_changed && sel.is_none());
    app.trace_reveal = false;
    if reveal {
        let matches = |i: usize| {
            let (h, land, ..) = &hops[i];
            if sel.is_some() { in_range(sel, h.ttl) } else { tour_contains(tour, h.ttl, *land) }
        };
        if let Some(pos) = (0..hops.len()).find(|&i| matches(i)) {
            let end = (0..hops.len()).rfind(|&i| matches(i)).unwrap_or(pos);
            if pos < app.trace_scroll {
                app.trace_scroll = pos;
            } else if end >= app.trace_scroll + visible {
                app.trace_scroll = (end + 1 - visible).min(pos);
            }
        }
    }
    app.trace_scroll = app.trace_scroll.min(hops.len().saturating_sub(visible));
    app.ui.scrolls.push((list, 2));
    let now = util::now_ms();
    let (mx, my) = (app.ui.mx, app.ui.my);
    let mut row_hits: Vec<(Rect, Act)> = Vec::new();
    let mut hovered: Option<u8> = None;
    let fb = &mut app.ui.fb;
    for (vi, (h, land, _, op, loc)) in hops.iter().skip(app.trace_scroll).take(visible).enumerate() {
        let y = list.y + vi as i32 * row_h;
        let rr = Rect::new(list.x, y, list.w - 8, row_h - 2);
        let own = rr.contains(mx, my);
        if own {
            hovered = Some(h.ttl);
        }
        row_hits.push((rr, Act::TraceSelect(h.ttl, h.ttl)));
        let marked = in_range(sel, h.ttl);
        let lit = own || in_range(linked, h.ttl);
        let touring = tour_contains(tour, h.ttl, *land);
        if marked {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, rgb(14, 80, 130), 200);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 8, 1, ui::CYAN, 160);
            if lit {
                fb.add_rect(rr.x, rr.y, rr.w, rr.h, ui::CYAN, 30);
            }
        } else if touring {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, rgb(15, 66, 49), 220);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 8, 1, ui::GREEN, 190);
            if lit {
                fb.add_rect(rr.x, rr.y, rr.w, rr.h, ui::CYAN, 30);
            }
        } else if lit {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, ui::PANEL_HI, 170);
            fb.rrect_stroke(rr.x, rr.y, rr.w, rr.h, 8, 1, ui::CYAN_DIM, 140);
        } else if vi % 2 == 1 {
            fb.rrect(list.x, y, list.w - 8, row_h - 2, 8, ui::PANEL_HI, 50);
        }
        let age = now.wrapping_sub(h.at);
        if age < 1200 {
            fb.add_rect(list.x, y, list.w - 8, row_h - 2, ui::CYAN, ((1.0 - age as f32 / 1200.0) * 80.0) as u32);
        }
        let ty = y + 7;
        let mut x = c.x;
        fb.text(x, ty, 13, FONT_BOLD, if touring { ui::GREEN } else { ui::CYAN }, &format!("{}", h.ttl));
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
        // Provider: AS number dim, organisation bright (iptoasn.com, bundled).
        match (op, h.ip) {
            (Some(a), _) => {
                let num = format!("AS{}", a.asn);
                let nw = Fb::text_w(&num, 12, FONT_MONO);
                fb.text(x, ty, 12, FONT_MONO, ui::TEXT_FAINT, &num);
                if nw + 40 < widths[3] {
                    fb.text_fit(x + nw + 8, ty, 12, FONT_REG, ui::TEXT, &a.name, widths[3] - nw - 18);
                }
            }
            (None, Some(ip)) if !geo_db::is_public(ip) => fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, "Privat"),
            (None, Some(_)) if geo::asn_loading() => fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, "…"),
            _ => fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, "—"),
        }
        x += widths[3];
        match (land, h.ip) {
            (Some(cc), _) => {
                let fw = geo::draw_flag(fb, x, y + 6, *cc);
                let tx = if fw > 0 { x + fw + 8 } else { x };
                let room = widths[4] - (tx - x) - 10;
                match loc {
                    // City from the host name: firm; from DB-IP: approximate (≈, dimmer).
                    Some(l) => {
                        let (pre, col) = if l.src == crate::geo_city::Src::Hostname { ("", ui::TEXT) } else { ("≈ ", ui::TEXT_DIM) };
                        let city = format!("{}{}", pre, l.place.city);
                        let cw = Fb::text_w(&city, 12, FONT_REG);
                        fb.text_fit(tx, ty, 12, FONT_REG, col, &city, room);
                        let region = &l.place.region;
                        if long_land && !region.is_empty() && *region != l.place.city && cw + 30 < room {
                            fb.text_fit(tx + cw, ty, 12, FONT_REG, ui::TEXT_FAINT, &format!(", {}", region), room - cw);
                        }
                    }
                    None => {
                        let label = if long_land { geo::name(*cc) } else { geo::code_of(*cc) };
                        fb.text_fit(tx, ty, 12, FONT_REG, ui::TEXT, &label, room);
                    }
                }
            }
            (None, Some(ip)) if !geo_db::is_public(ip) => fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, if long_land { "Lokales Netz" } else { "Lokal" }),
            (None, Some(_)) if geo::loading() => fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, "…"),
            _ => fb.text(x, ty, 12, FONT_REG, ui::TEXT_FAINT, "—"),
        }
        x += widths[4];
        for k in 0..3 {
            if !probes {
                break;
            }
            let v = h.rtts[k];
            fb.text(x, ty, 12, FONT_REG, ui::latency_color(v), &if v == u32::MAX { String::from("*") } else { util::fmt_us(v) });
            x += widths[5 + k];
        }
        let med = h.median();
        fb.text(x, ty, 12, FONT_BOLD, ui::latency_color(med), &fmt_opt(med));
        x += widths[8];
        let sp = h.spread();
        fb.text(x, ty, 12, FONT_REG, if sp != diag::LOST && sp > 20_000 { ui::YELLOW } else { ui::TEXT_DIM }, &if sp == diag::LOST { String::from("—") } else { format!("± {}", util::fmt_us(sp)) });
    }
    let harmless = {
        let med: Vec<(u8, u32)> = hops.iter().map(|(h, _, _, _, _)| (h.ttl, h.median())).collect();
        diag_stats::slow_but_harmless(&med)
    };
    fb.text_fit(c.x, c.bottom() - 14, 11, FONT_REG, if harmless.is_empty() { ui::TEXT_FAINT } else { ui::YELLOW }, &diag_stats::hop_hint(&harmless), c.w);
    ui::scrollbar(fb, Rect::new(list.right() - 6, list.y, 4, list.h), hops.len(), visible, app.trace_scroll);
    for (r, a) in row_hits {
        app.ui.hit(r, a);
    }
    if let Some(ttl) = hovered {
        app.trace_hover = Some((ttl, ttl));
    }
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

fn dns_servers() -> [(String, core::net::IpAddr); 4] {
    let cfg = util::net_cfg();
    let mut v6 = [0; 80];
    anyos_std::net::get_ipv6_config(&mut v6);
    let mut dns6 = [0; 16]; dns6.copy_from_slice(&v6[51..67]);
    let router = if cfg.dns != [0; 4] { core::net::IpAddr::V4(cfg.dns.into()) }
        else if dns6 != [0; 16] { core::net::IpAddr::V6(dns6.into()) }
        else { core::net::IpAddr::V4(cfg.gw.into()) };
    [
        (format!("Router · {}", format!("{}", router)), router),
        (String::from("Cloudflare · 1.1.1.1"), core::net::IpAddr::V4([1, 1, 1, 1].into())),
        (String::from("Google · 8.8.8.8"), core::net::IpAddr::V4([8, 8, 8, 8].into())),
        (String::from("Eigener"), crate::address::UNRESOLVED),
    ]
}

pub fn dns_run(app: &mut App) {
    let q = app.field_text(TF_DNS);
    let servers = dns_servers();
    let server = if app.dns_server == 3 {
        match crate::address::Target::parse(&app.field_text(TF_DNS_SERVER)) {
            Ok(ip) if util::validate_target(&ip).is_ok() => ip.ip,
            _ => {
                app.toast("DNS-Server: IPv4 oder IPv6 ohne Link-Local/Zone eingeben");
                return;
            }
        }
    } else {
        servers[app.dns_server.min(2)].1
    };
    // Typing an address selects a reverse lookup automatically.
    let qtype = if crate::address::Target::parse(&q).is_ok() && app.dns_type == dns::T_A { dns::T_PTR } else { app.dns_type };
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
    geo::ensure(&mut app.geo_pool);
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
            Some(Err(e)) => alloc::vec![("SERVER", server_label(server), ui::TEXT), ("STATUS", e.clone(), ui::RED)],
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
                    ("SERVER", server_label(server), ui::TEXT),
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
        // Addresses get their country after the value.
        let addr = if rec.rtype == dns::T_A || rec.rtype == dns::T_AAAA { rec.data.trim().parse::<core::net::IpAddr>().ok() } else { None };
        match addr {
            Some(ip) => {
                // The address keeps its full width; the country name shrinks to its code first.
                let room = widths[3] - 14;
                let full = Fb::text_w(&rec.data, 12, FONT_MONO);
                let long = room - full - 12 >= geo::tag_width(ip, true);
                let tag = geo::tag_width(ip, long);
                let dw = full.min(room - tag - 12).max(room / 2);
                fb.text_fit(x, ty, 12, FONT_MONO, ui::TEXT, &rec.data, dw);
                geo::draw_tag(fb, x + dw + 12, ty, ip, long, room - dw - 12);
            }
            None => fb.text_fit(x, ty, 12, FONT_MONO, ui::TEXT, &rec.data, widths[3] - 14),
        }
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
    geo::draw_attribution(fb, c.x, right.bottom() - 16, c.w);
}

/// Resolver address with the country of a public resolver.
fn server_label(server: core::net::IpAddr) -> String {
    match geo::tag(server) {
        geo::Tag::Country(c) => format!("{}  ·  {}", server, geo::name(c)),
        _ => format!("{}", server),
    }
}

// ── Traceroute settings: geolocation source ─────────────────────────────────

/// One selectable source row (radio style).
fn source_row(app: &mut App, r: Rect, title: &str, lines: &[&str], active: bool, act: Act, available: bool) {
    let hov = available && app.ui.hovered(&r);
    let fb = &mut app.ui.fb;
    if active {
        fb.rrect_glow(r.x, r.y, r.w, r.h, 12, 5, ui::CYAN, 70);
        fb.rrect(r.x, r.y, r.w, r.h, 12, rgb(10, 60, 100), 230);
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 12, 1, ui::CYAN, 200);
    } else {
        fb.rrect(r.x, r.y, r.w, r.h, 12, ui::PANEL_HI, if hov { 220 } else { 150 });
        fb.rrect_stroke(r.x, r.y, r.w, r.h, 12, 1, ui::CYAN_DIM, if hov { 200 } else { 110 });
    }
    // Radio mark.
    let (cx, cy) = ((r.x + 22) as f32, (r.y + 22) as f32);
    fb.ring(cx, cy, 8.0, 1.5, if active { ui::CYAN } else { ui::TEXT_FAINT }, 230);
    if active {
        fb.disc(cx, cy, 4.0, ui::CYAN, 255);
    }
    fb.text_fit(r.x + 42, r.y + 13, 14, FONT_BOLD, if available { ui::TEXT } else { ui::TEXT_FAINT }, title, r.w - 56);
    for (i, l) in lines.iter().enumerate() {
        fb.text_fit(r.x + 42, r.y + 36 + i as i32 * 18, 12, FONT_REG, if i + 1 == lines.len() { ui::TEXT_FAINT } else { ui::TEXT_DIM }, l, r.w - 56);
    }
    if available { app.ui.hit(r, act); }
}

/// One on/off row (checkbox style).
fn check_row(app: &mut App, r: Rect, title: &str, lines: &[&str], on: bool, act: Act, available: bool) {
    let hov = available && app.ui.hovered(&r);
    let fb = &mut app.ui.fb;
    fb.rrect(r.x, r.y, r.w, r.h, 12, if on { rgb(10, 60, 100) } else { ui::PANEL_HI }, if on { 230 } else if hov { 220 } else { 150 });
    fb.rrect_stroke(r.x, r.y, r.w, r.h, 12, 1, if on { ui::CYAN } else { ui::CYAN_DIM }, if on || hov { 200 } else { 110 });
    fb.rrect_stroke(r.x + 14, r.y + 14, 16, 16, 4, 1, if on { ui::CYAN } else { ui::TEXT_FAINT }, 230);
    if on {
        fb.rrect(r.x + 17, r.y + 17, 10, 10, 2, ui::CYAN, 255);
    }
    fb.text_fit(r.x + 42, r.y + 13, 14, FONT_BOLD, if available { ui::TEXT } else { ui::TEXT_FAINT }, title, r.w - 56);
    for (i, l) in lines.iter().enumerate() {
        fb.text_fit(r.x + 42, r.y + 34 + i as i32 * 16, 12, FONT_REG, if i + 1 == lines.len() { ui::TEXT_FAINT } else { ui::TEXT_DIM }, l, r.w - 56);
    }
    if available { app.ui.hit(r, act); }
}

pub fn draw_geo_modal(app: &mut App, w: i32, h: i32) {
    app.ui.hits.clear();
    app.ui.scrolls.clear();
    app.tf_want.fill(None);
    app.graph.rect = None;
    app.ui.fb.texts.clear(); // page text is queued above all pixels; drop it under the modal
    app.ui.fb.blend_rect(0, 0, w, h, rgb(0, 4, 12), 220);
    let mw = 700.min(w - 40);
    let mh = if app.geo_confirm { 470 } else { 560 }.min(h - 40);
    let r = Rect::new((w - mw) / 2, (h - mh) / 2, mw, mh);
    let c = ui::card_opaque(&mut app.ui, r, if app.geo_confirm { "DB-IP LITE AKTIVIEREN" } else { "LÄNDERZUORDNUNG VON IP-ADRESSEN" });
    let stand = |src: u8| match geo::info(src) {
        Some((date, n)) => format!("Stand {} · {} Adressbereiche · nur lokal, es wird nichts gesendet", date, fmt_thousands(n)),
        None if src == geo::SRC_RIR && !geo::loading() => String::from("Ländertabelle fehlt oder ist beschädigt"),
        None => String::from("Wird beim ersten Anzeigen eines Landes geladen"),
    };
    if app.geo_confirm {
        let fb = &mut app.ui.fb;
        let text = [
            (ui::TEXT, "Länder (und auf Wunsch Orte) stammen dann aus „IP to Country/City Lite“ von DB-IP.com."),
            (ui::TEXT_DIM, "Die Daten stehen unter der Lizenz Creative Commons Namensnennung 4.0 (CC BY 4.0)."),
            (ui::TEXT_DIM, "Solange DB-IP aktiv ist, nennt anySonar überall, wo Länder erscheinen, die Quelle:"),
            (ui::CYAN, "      „IP-Geolokalisierung von DB-IP.com (CC BY 4.0)“"),
            (ui::TEXT_DIM, "Die Datei liegt der App bei; Abfragen laufen lokal, es werden keine Adressen gesendet."),
            (ui::TEXT_DIM, "Sie ist eine Schätzung, kann falsch liegen und wird nicht automatisch aktualisiert."),
            (ui::TEXT_FAINT, "Lizenz: creativecommons.org/licenses/by/4.0 · Daten: db-ip.com"),
        ];
        for (i, (col, l)) in text.iter().enumerate() {
            fb.text_fit(c.x, c.y + 12 + i as i32 * 26, 13, if i == 0 { FONT_BOLD } else { FONT_REG }, *col, l, c.w);
        }
        fb.text_fit(c.x, c.y + 12 + 7 * 26 + 8, 12, FONT_REG, ui::YELLOW, "Mit „Zustimmen“ bestätigst du, dass du die Lizenzbedingungen gelesen hast und sie einhältst.", c.w);
        ui::button(&mut app.ui, Rect::new(c.right() - 250 - 132, c.bottom() - 38, 120, 34), "Abbrechen", Act::GeoCancel, BtnStyle::Secondary, true);
        ui::button(&mut app.ui, Rect::new(c.right() - 250, c.bottom() - 38, 250, 34), "Zustimmen und aktivieren", Act::GeoAgree, BtnStyle::Primary, true);
        return;
    }
    let dbip = geo::dbip_active();
    app.ui.fb.text_fit(c.x, c.y + 6, 13, FONT_REG, ui::TEXT_DIM, "Öffentliche Adressen erhalten ihr Land: Traceroute, Verbindungen, öffentliche IP, DNS, Ping und Portscan.", c.w);
    let rir_lines = [
        "Land, in dem der Adressblock registriert ist (RIPE NCC, ARIN, APNIC, LACNIC, AFRINIC).",
        "Öffentliche Daten, keine Zustimmung nötig. Router internationaler Carrier liegen oft daneben.",
    ];
    let rs = stand(geo::SRC_RIR);
    source_row(app, Rect::new(c.x, c.y + 36, c.w, 104), "Regionale Internet-Registries (Standard)", &[rir_lines[0], rir_lines[1], &rs], !dbip, Act::GeoSource(geo::SRC_RIR), true);
    let ds = if !geo::dbip_installed() { String::from("Optionale Ländertabelle nicht installiert") } else if geo::info(geo::SRC_DBIP).is_some() { stand(geo::SRC_DBIP) } else { String::from("Wird nach der Zustimmung geladen") };
    let consent = if geo::DBIP_OK.load(Ordering::Acquire) { "Lizenz zugestimmt (CC BY 4.0)." } else { "Lizenz CC BY 4.0 – vor der Nutzung ist deine Zustimmung nötig." };
    source_row(app, Rect::new(c.x, c.y + 154, c.w, 104), "DB-IP Lite (genauer)", &["Geolokalisierte Länderzuordnung von DB-IP.com, auch für einzelne Netze innerhalb eines Blocks.", consent, &ds], dbip, Act::GeoSource(geo::SRC_DBIP), geo::dbip_installed());
    let city_on = geo::city_active();
    let cstand = match geo::city_info() {
        Some((date, n4, n6)) => format!("Stand {} · {} Adressbereiche · Datei wird gelesen, nicht geladen; nur lokal", date, fmt_thousands((n4 + n6) as usize)),
        None if !geo::city_installed() => String::from("Optionale Städtetabelle nicht installiert"),
        None if geo::DBIP_OK.load(Ordering::Acquire) => String::from("Wird beim nächsten Traceroute geöffnet (ca. 31 MB auf der Platte)"),
        None => String::from("Braucht die Zustimmung zur DB-IP-Lizenz (CC BY 4.0)"),
    };
    check_row(
        app,
        Rect::new(c.x, c.y + 272, c.w, 86),
        "Traceroute: Stadt und Region auch aus DB-IP City Lite",
        &[if geo::hints_installed() { "Ortshinweise aus Router-Namen sind aktiv." } else { "Ortshinweise aus Router-Namen sind nicht installiert." },
          "DB-IP-Orte sind Schätzungen und werden mit der gemessenen Laufzeit verglichen.", &cstand],
        city_on,
        Act::GeoCity, geo::city_installed(),
    );
    app.ui.fb.text_fit(c.x, c.y + 370, 12, FONT_REG, ui::TEXT_FAINT, "Die Quellen nennen das Land einer Adresse, nicht immer den Standort des Routers. Private Adressen haben kein Land.", c.w);
    app.ui.fb.text_fit(c.x, c.y + 390, 12, FONT_REG, ui::TEXT_FAINT, "Karte: Natural Earth (gemeinfrei) · Flaggen: flag-icons (MIT) · Router-Orte: OurAirports (gemeinfrei).", c.w);
    let asn = match geo::asn_info() {
        Some((date, n)) => format!("Anbieter (AS-Nummer): iptoasn.com, gemeinfrei (PDDL), ohne Anmeldung · Stand {} · {} Netzbetreiber", date, fmt_thousands(n)),
        None if !geo::asn_installed() => String::from("Optionale Tabelle für Netzbetreiber nicht installiert"),
        None => String::from("Anbieter (AS-Nummer): iptoasn.com, gemeinfrei (PDDL), ohne Anmeldung · wird bei Bedarf geladen"),
    };
    app.ui.fb.text_fit(c.x, c.y + 410, 12, FONT_REG, ui::TEXT_FAINT, &asn, c.w);
    if geo::DBIP_OK.load(Ordering::Acquire) {
        ui::button(&mut app.ui, Rect::new(c.x, c.bottom() - 38, 230, 34), "Zustimmung widerrufen", Act::GeoRevoke, BtnStyle::Secondary, true);
    }
    ui::button(&mut app.ui, Rect::new(c.right() - 112, c.bottom() - 38, 112, 34), "Schließen", Act::TraceSettingsClose, BtnStyle::Secondary, true);
}

fn fmt_thousands(n: usize) -> String {
    let s = format!("{}", n);
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out
}
