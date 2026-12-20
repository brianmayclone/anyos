//! Statistics tab of the device monitor: charts built from the recorded
//! time series (`devdata`), the port history and the stored TCP/web data.

use crate::devdata::{self, SAMPLE_MIN};
use crate::gfx::{self, rgb, Fb, FONT_BOLD, FONT_MONO, FONT_REG};
use crate::osfp;
use crate::port_history;
use crate::port_log::State;
use crate::scan::Device;
use crate::ui::{self, Act, BtnStyle, Rect};
use crate::{ports, util, App};
use anyos_std::{format, String, Vec};

/// Range choices in minutes (`App::mon_range`).
pub const RANGES: [(&str, u32); 2] = [("24 Stunden", 1440), ("7 Tage", 10080)];

#[derive(Clone, Copy, PartialEq)]
enum Card {
    Tiles,
    Latency,
    Avail,
    Day,
    Histogram,
    Ports,
    Tcp,
    Web,
}

struct Stats {
    /// Samples inside the range, oldest first.
    s: Vec<(u32, u32)>,
    now: u32,
    range: u32,
    online: u32,
    total: u32,
    rtts: Vec<u32>,
    min: u32,
    avg: u32,
    med: u32,
    p95: u32,
    max: u32,
    jitter: u32,
    /// (start minute, length in minutes).
    outages: Vec<(u32, u32)>,
    /// (online, total) per hour of day over all stored samples.
    hours: [(u32, u32); 24],
    /// Latency histogram, bins of `BINS_US`.
    bins: [u32; 8],
}

const BINS_US: [u32; 8] = [1_000, 2_000, 5_000, 10_000, 20_000, 50_000, 100_000, u32::MAX];
const BIN_LABEL: [&str; 8] = ["<1", "<2", "<5", "<10", "<20", "<50", "<100", "≥100"];

fn compute(all: &[(u32, u32)], now: u32, range: u32) -> Stats {
    let from = now.saturating_sub(range);
    let s: Vec<(u32, u32)> = all.iter().copied().filter(|(t, _)| *t >= from).collect();
    let mut st = Stats {
        s: Vec::new(),
        now,
        range,
        online: 0,
        total: s.len() as u32,
        rtts: Vec::new(),
        min: 0,
        avg: 0,
        med: 0,
        p95: 0,
        max: 0,
        jitter: 0,
        outages: Vec::new(),
        hours: [(0, 0); 24],
        bins: [0; 8],
    };
    for (t, c) in all {
        let h = devdata::hour_of(*t) as usize;
        st.hours[h].1 += 1;
        if *c != devdata::S_OFF {
            st.hours[h].0 += 1;
        }
    }
    let mut run: Option<(u32, u32)> = None;
    for (t, c) in &s {
        if *c == devdata::S_OFF {
            run = Some(match run {
                Some((a, _)) => (a, *t),
                None => (*t, *t),
            });
        } else {
            st.online += 1;
            if let Some((a, b)) = run.take() {
                st.outages.push((a, b - a + SAMPLE_MIN));
            }
            if let Some(us) = devdata::code_rtt_us(*c) {
                st.rtts.push(us);
                let bin = BINS_US.iter().position(|e| us < *e).unwrap_or(7);
                st.bins[bin] += 1;
            }
        }
    }
    if let Some((a, b)) = run {
        st.outages.push((a, b - a + SAMPLE_MIN));
    }
    if !st.rtts.is_empty() {
        let mut sorted = st.rtts.clone();
        sorted.sort_unstable();
        st.min = sorted[0];
        st.max = sorted[sorted.len() - 1];
        st.med = sorted[sorted.len() / 2];
        st.p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
        st.avg = (st.rtts.iter().map(|v| *v as u64).sum::<u64>() / st.rtts.len() as u64) as u32;
        if st.rtts.len() > 1 {
            let d: u64 = st.rtts.windows(2).map(|w| (w[0] as i64 - w[1] as i64).unsigned_abs()).sum();
            st.jitter = (d / (st.rtts.len() as u64 - 1)) as u32;
        }
    }
    st.s = s;
    st
}

fn pct(a: u32, b: u32) -> u32 {
    if b == 0 { 0 } else { a * 100 / b }
}

fn dur(min: u32) -> String {
    if min >= 1440 {
        format!("{} T {} Std", min / 1440, (min % 1440) / 60)
    } else if min >= 60 {
        format!("{} Std {} Min", min / 60, min % 60)
    } else {
        format!("{} Min", min)
    }
}

fn avail_color(p: u32) -> u32 {
    if p >= 98 { ui::GREEN } else if p >= 90 { ui::YELLOW } else if p >= 60 { ui::ORANGE } else { ui::RED }
}

/// Chart axis maximum in µs for a peak value.
fn nice_top(peak: u32) -> u32 {
    for cand in [2_000u32, 5_000, 10_000, 20_000, 50_000, 100_000, 200_000, 500_000, 1_000_000, 2_000_000] {
        if peak <= cand * 9 / 10 {
            return cand;
        }
    }
    5_000_000
}

fn time_label(min: u32, range: u32) -> String {
    if range > 1440 { format!("{} {}", devdata::weekday(min), devdata::label(min)) } else { devdata::label(min) }
}

/// Tabs and range switch at the top of the detail card; returns the rect below.
pub fn toolbar(app: &mut App, c: Rect) -> Rect {
    let mut x = c.x;
    for (i, label) in ["Daten", "Statistik"].iter().enumerate() {
        let w = Fb::text_w(label, 13, FONT_BOLD) + 30;
        let style = if app.mon_tab as usize == i { BtnStyle::Primary } else { BtnStyle::Secondary };
        ui::button(&mut app.ui, Rect::new(x, c.y, w, 28), label, Act::MonTab(i as u8), style, true);
        x += w + 8;
    }
    if app.mon_tab == 1 {
        let mut rx = c.right();
        for (i, (label, _)) in RANGES.iter().enumerate().rev() {
            let w = Fb::text_w(label, 12, FONT_BOLD) + 24;
            rx -= w;
            let style = if app.mon_range as usize == i { BtnStyle::Primary } else { BtnStyle::Secondary };
            ui::button(&mut app.ui, Rect::new(rx, c.y, w, 28), label, Act::MonRange(i as u8), style, true);
            rx -= 8;
        }
        app.ui.fb.text_right(rx, c.y + 8, 11, FONT_BOLD, ui::TEXT_FAINT, "ZEITRAUM");
    }
    Rect::new(c.x, c.y + 40, c.w, c.h - 40)
}

pub fn draw(app: &mut App, c: Rect, d: &Device) {
    let now = devdata::now_min();
    let rec = devdata::get(d);
    let samples: Vec<(u32, u32)> = rec.as_ref().map(|r| r.samples.clone()).unwrap_or_default();
    let range = RANGES[(app.mon_range as usize).min(RANGES.len() - 1)].1;
    let st = compute(&samples, now, range);
    let evidence = if d.evidence.is_empty() { rec.as_ref().map(|r| r.evidence.clone()).unwrap_or_default() } else { d.evidence.clone() };
    let pages = if d.pages.is_empty() { rec.as_ref().map(|r| r.pages.clone()).unwrap_or_default() } else { d.pages.clone() };

    if samples.is_empty() && evidence.is_empty() && pages.is_empty() && port_history::host(d.ip).is_none() {
        let fb = &mut app.ui.fb;
        fb.text(c.x, c.y + 8, 14, FONT_BOLD, ui::TEXT_DIM, "Noch keine Verlaufsdaten");
        fb.text_fit(c.x, c.y + 32, 12, FONT_REG, ui::TEXT_FAINT, "Der Monitor zeichnet alle 10 Minuten einen Messpunkt auf, solange der Sonar-Scan läuft.", c.w);
        ui::button(&mut app.ui, Rect::new(c.x, c.y + 60, 150, 32), "Sonar öffnen", Act::MonJump(d.ip, crate::page_device::J_SCAN), BtnStyle::Primary, true);
        return;
    }

    // Card rows: (cards, height).
    let wide = c.w >= 720;
    let mut rows: Vec<(Vec<Card>, i32)> = alloc::vec![(alloc::vec![Card::Tiles], 90), (alloc::vec![Card::Latency], 240)];
    let pairs = [(Card::Avail, Card::Day), (Card::Histogram, Card::Ports), (Card::Tcp, Card::Web)];
    for (a, b) in pairs {
        if wide {
            rows.push((alloc::vec![a, b], 206));
        } else {
            rows.push((alloc::vec![a], 206));
            rows.push((alloc::vec![b], 206));
        }
    }
    let gap = 12;
    // Scroll in rows; the last row stays reachable.
    let mut max_scroll = rows.len();
    let mut used = 0;
    while max_scroll > 0 && used + rows[max_scroll - 1].1 + gap <= c.h + gap {
        used += rows[max_scroll - 1].1 + gap;
        max_scroll -= 1;
    }
    app.mon_scroll = app.mon_scroll.min(max_scroll);
    app.ui.scrolls.push((c, crate::page_device::SCROLL_ID));
    let mut y = c.y;
    let mut shown = 0;
    for (cards, h) in rows.iter().skip(app.mon_scroll) {
        if y + h > c.bottom() {
            break;
        }
        shown += 1;
        let cw = (c.w - 12 - (cards.len() as i32 - 1) * gap) / cards.len() as i32;
        for (i, card) in cards.iter().enumerate() {
            let r = Rect::new(c.x + i as i32 * (cw + gap), y, cw, *h);
            match card {
                Card::Tiles => tiles(app, r, &st, c.w),
                Card::Latency => latency(app, r, &st),
                Card::Avail => avail(app, r, &st),
                Card::Day => day(app, r, &st),
                Card::Histogram => histogram(app, r, &st),
                Card::Ports => port_card(app, r, d),
                Card::Tcp => tcp_card(app, r, &evidence, d),
                Card::Web => web_card(app, r, &pages, d),
            }
        }
        y += h + gap;
    }
    ui::scrollbar(&mut app.ui.fb, Rect::new(c.right() - 4, c.y, 4, c.h), rows.len(), shown.max(1), app.mon_scroll);
}

fn tiles(app: &mut App, r: Rect, st: &Stats, _w: i32) {
    let tw = (r.w - 12 - 3 * 12) / 4;
    let up = pct(st.online, st.total);
    let longest = st.outages.iter().map(|o| o.1).max().unwrap_or(0);
    let items: [(&str, String, u32, String); 4] = [
        ("VERFÜGBARKEIT", if st.total == 0 { String::from("—") } else { format!("{} %", up) }, if st.total == 0 { ui::TEXT_FAINT } else { avail_color(up) }, format!("{} von {} Messpunkten", st.online, st.total)),
        ("Ø LATENZ", if st.rtts.is_empty() { String::from("—") } else { util::fmt_us(st.avg) }, if st.rtts.is_empty() { ui::TEXT_FAINT } else { ui::latency_color(st.avg) }, if st.rtts.is_empty() { String::from("keine Messwerte") } else { format!("min {} · max {}", util::fmt_us(st.min), util::fmt_us(st.max)) }),
        ("JITTER", if st.rtts.len() < 2 { String::from("—") } else { util::fmt_us(st.jitter) }, if st.rtts.len() < 2 { ui::TEXT_FAINT } else { ui::latency_color(st.jitter * 3) }, if st.rtts.is_empty() { String::from("—") } else { format!("Median {} · 95 % {}", util::fmt_us(st.med), util::fmt_us(st.p95)) }),
        ("AUSFÄLLE", format!("{}", st.outages.len()), if st.outages.is_empty() { ui::GREEN } else { ui::ORANGE }, if st.outages.is_empty() { String::from("keine im Zeitraum") } else { format!("längster {}", dur(longest)) }),
    ];
    for (i, (l, v, c, sub)) in items.iter().enumerate() {
        ui::stat_tile(&mut app.ui, Rect::new(r.x + i as i32 * (tw + 12), r.y, tw, r.h - 4), l, v, *c, sub);
    }
}

fn latency(app: &mut App, r: Rect, st: &Stats) {
    let c = ui::card(&mut app.ui, r, "LATENZ-VERLAUF");
    let plot = Rect::new(c.x + 52, c.y + 4, c.w - 62, c.h - 28);
    if plot.w < 60 || plot.h < 40 {
        return;
    }
    let fb = &mut app.ui.fb;
    let top = nice_top(st.max.max(1000));
    for k in 0..=4 {
        let y = plot.y + plot.h - plot.h * k / 4;
        fb.hline(plot.x, y, plot.w, ui::GRID, if k == 0 { 120 } else { 45 });
        fb.text_right(plot.x - 8, y - 7, 10, FONT_REG, ui::TEXT_FAINT, &util::fmt_us(top / 4 * k as u32));
    }
    let t0 = st.now.saturating_sub(st.range);
    let xs = |t: u32| -> f32 { plot.x as f32 + (t.saturating_sub(t0)) as f32 / st.range as f32 * plot.w as f32 };
    for k in 0..=4u32 {
        let t = t0 + st.range / 4 * k;
        let x = xs(t) as i32;
        fb.vline(x, plot.y, plot.h, ui::GRID, 22);
        let l = time_label(t, st.range);
        let lw = Fb::text_w(&l, 10, FONT_REG);
        fb.text((x - lw / 2).clamp(plot.x - 10, plot.right() - lw), plot.bottom() + 6, 10, FONT_REG, ui::TEXT_FAINT, &l);
    }
    if st.s.is_empty() {
        fb.text_center(plot.x + plot.w / 2, plot.y + plot.h / 2 - 8, 13, FONT_REG, ui::TEXT_FAINT, "Keine Messpunkte im Zeitraum");
        return;
    }
    let ypos = |us: u32| -> f32 { plot.bottom() as f32 - (us.min(top) as f32 / top as f32) * plot.h as f32 };
    if !st.rtts.is_empty() {
        let ay = ypos(st.avg) as i32;
        let mut xx = plot.x;
        while xx < plot.right() {
            fb.hline(xx, ay, 8, ui::YELLOW, 110);
            xx += 14;
        }
        fb.text(plot.x + 6, ay - 15, 10, FONT_BOLD, ui::YELLOW, "Ø");
    }
    let slot = (SAMPLE_MIN as f32 / st.range as f32 * plot.w as f32).max(2.0);
    let mut prev: Option<(u32, f32, f32)> = None;
    for (t, code) in &st.s {
        let x = xs(*t);
        match devdata::code_rtt_us(*code) {
            Some(us) => {
                let y = ypos(us);
                let col = ui::latency_color(us);
                if let Some((pt, px, py)) = prev {
                    if t - pt <= SAMPLE_MIN * 3 {
                        let h = (plot.bottom() as f32 - y.min(py)).max(1.0) as i32;
                        fb.blend_rect(px as i32, y.min(py) as i32, (x - px).max(1.0) as i32 + 1, h, ui::CYAN, 20);
                        fb.line(px, py, x, y, 1.7, col, 235, false);
                    }
                }
                if st.s.len() < 80 {
                    fb.disc(x, y, 2.2, col, 255);
                }
                prev = Some((*t, x, y));
            }
            None if *code == devdata::S_OFF => {
                fb.blend_rect(x as i32 - (slot / 2.0) as i32, plot.y, slot as i32, plot.h, ui::RED, 55);
                prev = None;
            }
            None => {
                // Online but no latency value.
                fb.disc(x, plot.bottom() as f32 - 4.0, 2.0, ui::TEXT_DIM, 200);
                prev = None;
            }
        }
    }
    // Head marker of the newest sample.
    if let Some((_, x, y)) = prev {
        fb.glow(x, y, 14.0, ui::CYAN, 0.6);
        fb.disc(x, y, 3.0, ui::CYAN, 255);
    }
}

fn avail(app: &mut App, r: Rect, st: &Stats) {
    let c = ui::card(&mut app.ui, r, "ERREICHBARKEIT");
    let up = pct(st.online, st.total);
    let col = if st.total == 0 { ui::TEXT_FAINT } else { avail_color(up) };
    let cx = c.x as f32 + 46.0;
    let cy = c.y as f32 + 52.0;
    let fb = &mut app.ui.fb;
    fb.glow(cx, cy, 52.0, col, 0.18);
    fb.ring(cx, cy, 38.0, 7.0, ui::CYAN_DIM, 70);
    if st.total > 0 {
        let span = (up as f32 / 100.0 * gfx::TAU).max(0.05);
        fb.arc(cx, cy, 38.0, 7.0, -gfx::PI / 2.0, span, col, 240, false);
    }
    let t = if st.total == 0 { String::from("—") } else { format!("{} %", up) };
    fb.text_center(cx as i32, cy as i32 - 9, 17, FONT_BOLD, col, &t);
    // Facts next to the donut.
    let fx = c.x + 108;
    let last_out = st.outages.last().map(|o| format!("{} ({})", time_label(o.0, st.range), dur(o.1))).unwrap_or_else(|| String::from("keine"));
    fb.text(fx, c.y + 8, 11, FONT_BOLD, ui::TEXT_FAINT, "AUSFÄLLE");
    fb.text(fx, c.y + 23, 14, FONT_BOLD, if st.outages.is_empty() { ui::GREEN } else { ui::ORANGE }, &format!("{}", st.outages.len()));
    fb.text(fx, c.y + 48, 11, FONT_BOLD, ui::TEXT_FAINT, "LETZTER AUSFALL");
    fb.text_fit(fx, c.y + 63, 13, FONT_REG, ui::TEXT, &last_out, c.w - 112);
    // Timeline strip: one cell per time bucket.
    let sx = c.x;
    let sw = c.w;
    let sy = c.y + c.h - 54;
    fb.text(sx, sy - 16, 11, FONT_BOLD, ui::TEXT_FAINT, "ZEITLEISTE");
    let cells = ((sw / 5).max(1) as u32).min(st.range / SAMPLE_MIN).max(1);
    let t0 = st.now.saturating_sub(st.range);
    let bucket = (st.range / cells).max(1);
    let cw = sw as f32 / cells as f32;
    for i in 0..cells {
        let (a, b) = (t0 + i * bucket, t0 + (i + 1) * bucket);
        let (mut on, mut tot) = (0u32, 0u32);
        for (t, code) in st.s.iter().filter(|(t, _)| *t >= a && *t < b) {
            let _ = t;
            tot += 1;
            if *code != devdata::S_OFF {
                on += 1;
            }
        }
        let color = if tot == 0 { rgb(30, 60, 90) } else { avail_color(pct(on, tot)) };
        let alpha = if tot == 0 { 90 } else { 220 };
        let x = sx + (i as f32 * cw) as i32;
        fb.blend_rect(x, sy, (cw as i32 - 1).max(1), 22, color, alpha);
    }
    fb.text(sx, sy + 28, 10, FONT_REG, ui::TEXT_FAINT, &time_label(t0, st.range));
    fb.text_right(sx + sw, sy + 28, 10, FONT_REG, ui::TEXT_FAINT, "jetzt");
}

fn day(app: &mut App, r: Rect, st: &Stats) {
    let c = ui::card(&mut app.ui, r, "TAGESPROFIL (ALLE GESPEICHERTEN TAGE)");
    let fb = &mut app.ui.fb;
    let plot = Rect::new(c.x + 30, c.y + 4, c.w - 36, c.h - 38);
    if plot.w < 100 {
        return;
    }
    for k in 0..=2 {
        let y = plot.y + plot.h - plot.h * k / 2;
        fb.hline(plot.x, y, plot.w, ui::GRID, if k == 0 { 120 } else { 45 });
        fb.text_right(plot.x - 6, y - 7, 10, FONT_REG, ui::TEXT_FAINT, &format!("{}", k * 50));
    }
    let bw = plot.w as f32 / 24.0;
    for h in 0..24usize {
        let (on, tot) = st.hours[h];
        let x = plot.x + (h as f32 * bw) as i32;
        if tot > 0 {
            let p = pct(on, tot);
            let bh = (plot.h as f32 * p as f32 / 100.0).max(2.0) as i32;
            fb.rrect(x + 1, plot.bottom() - bh, (bw as i32 - 3).max(2), bh, 2, avail_color(p), 200);
        } else {
            fb.blend_rect(x + 1, plot.bottom() - 2, (bw as i32 - 3).max(2), 2, ui::TEXT_FAINT, 120);
        }
        if h % 6 == 0 {
            fb.text(x, plot.bottom() + 6, 10, FONT_REG, ui::TEXT_FAINT, &format!("{:02}", h));
        }
    }
    fb.text_right(plot.right(), plot.bottom() + 6, 10, FONT_REG, ui::TEXT_FAINT, "Uhr · % online");
}

fn histogram(app: &mut App, r: Rect, st: &Stats) {
    let c = ui::card(&mut app.ui, r, "LATENZ-VERTEILUNG (MS)");
    let fb = &mut app.ui.fb;
    let plot = Rect::new(c.x + 4, c.y + 16, c.w - 8, c.h - 50);
    let peak = st.bins.iter().copied().max().unwrap_or(0);
    if peak == 0 || plot.w < 80 {
        fb.text(c.x, c.y + 20, 12, FONT_REG, ui::TEXT_FAINT, "Keine Latenzwerte im Zeitraum");
        return;
    }
    fb.hline(plot.x, plot.bottom(), plot.w, ui::GRID, 120);
    let bw = plot.w as f32 / 8.0;
    for (i, n) in st.bins.iter().enumerate() {
        let x = plot.x + (i as f32 * bw) as i32;
        let bh = if *n == 0 { 0 } else { ((plot.h as f32) * *n as f32 / peak as f32).max(3.0) as i32 };
        let upper = BINS_US[i].min(200_000);
        let col = ui::latency_color(upper / 2);
        if bh > 0 {
            fb.rrect(x + 3, plot.bottom() - bh, (bw as i32 - 6).max(3), bh, 3, col, 210);
            fb.text_center(x + bw as i32 / 2, plot.bottom() - bh - 15, 11, FONT_BOLD, ui::TEXT_DIM, &format!("{}", n));
        }
        fb.text_center(x + bw as i32 / 2, plot.bottom() + 8, 10, FONT_REG, ui::TEXT_FAINT, BIN_LABEL[i]);
    }
}

fn port_card(app: &mut App, r: Rect, d: &Device) {
    let c = ui::card(&mut app.ui, r, "PORT-AKTIVITÄT");
    let Some(h) = port_history::host(d.ip) else {
        app.ui.fb.text(c.x, c.y + 6, 12, FONT_REG, ui::TEXT_FAINT, "Noch nie gescannt");
        ui::button(&mut app.ui, Rect::new(c.x, c.y + 32, 140, 30), "Ports scannen", Act::MonJump(d.ip, crate::page_device::J_PORTS), BtnStyle::Primary, true);
        return;
    };
    let changes: usize = h.ports.iter().map(|p| p.events.len()).sum();
    app.ui.fb.text_fit(c.x, c.y + 2, 11, FONT_REG, ui::TEXT_DIM, &format!("{} Scans · {} Zustandswechsel · {} Ports je offen", h.scans, changes, h.ports.len()), c.w);
    let mut list: Vec<_> = h.ports.iter().collect();
    list.sort_by(|a, b| b.open_count.cmp(&a.open_count));
    let peak = list.first().map(|p| p.open_count).unwrap_or(1).max(1);
    let row = 22;
    let rows = ((c.h - 24) / row).max(1) as usize;
    if list.is_empty() {
        app.ui.fb.text(c.x, c.y + 30, 12, FONT_REG, ui::TEXT_FAINT, "In keinem Scan wurde ein Port offen gefunden");
    }
    for (i, p) in list.iter().take(rows).enumerate() {
        let y = c.y + 24 + i as i32 * row;
        let name = ports::service_name(p.port, if p.udp { ports::Proto::Udp } else { ports::Proto::Tcp });
        let label = format!("{} {}{}", if p.udp { "UDP" } else { "TCP" }, p.port, if name.is_empty() { String::new() } else { format!(" {}", name) });
        let open_now = p.last_state == State::Open;
        let col = if open_now { ui::TEAL } else { ui::TEXT_FAINT };
        let fb = &mut app.ui.fb;
        fb.text_fit(c.x, y + 3, 11, FONT_BOLD, if open_now { ui::TEXT } else { ui::TEXT_DIM }, &label, 120);
        let bx = c.x + 126;
        let bwmax = (c.w - 126 - 70).max(20);
        let bw = (bwmax as u32 * p.open_count / peak).max(4) as i32;
        fb.rrect(bx, y + 4, bwmax, 10, 5, ui::CYAN_DIM, 40);
        fb.rrect(bx, y + 4, bw, 10, 5, col, 220);
        fb.text_right(c.right(), y + 3, 11, FONT_BOLD, col, &format!("{}×", p.open_count));
        app.ui.hit(Rect::new(c.x, y, c.w, row), Act::HistOpen(crate::port_history::address_key(d.ip), p.port, p.udp));
    }
}

fn tcp_card(app: &mut App, r: Rect, evidence: &[osfp::Syn], d: &Device) {
    let c = ui::card(&mut app.ui, r, "TCP-BEOBACHTUNGEN");
    if evidence.is_empty() {
        app.ui.fb.text_fit(c.x, c.y + 6, 12, FONT_REG, ui::TEXT_FAINT, if d.is_self { "Für dieses Gerät gibt es keine Beobachtungen" } else { "Noch keine TCP-Header beobachtet" }, c.w);
        if !d.is_self {
            ui::button(&mut app.ui, Rect::new(c.x, c.y + 32, 140, 30), "Ports scannen", Act::MonJump(d.ip, crate::page_device::J_PORTS), BtnStyle::Primary, true);
        }
        return;
    }
    // Gauge: observed TTL against the stack's start value.
    let last = &evidence[evidence.len() - 1];
    let start = osfp::initial_ttl(last.ttl);
    let cx = c.x as f32 + 52.0;
    let cy = c.y as f32 + 62.0;
    let frac = last.ttl as f32 / start as f32;
    let fb = &mut app.ui.fb;
    fb.arc(cx, cy, 40.0, 8.0, gfx::PI, gfx::PI, ui::CYAN_DIM, 70, false);
    fb.arc(cx, cy, 40.0, 8.0, gfx::PI, (gfx::PI * frac).max(0.05), ui::CYAN, 235, false);
    fb.text_center(cx as i32, cy as i32 - 22, 17, FONT_BOLD, ui::TEXT, &format!("{}", last.ttl));
    fb.text_center(cx as i32, cy as i32 + 6, 10, FONT_REG, ui::TEXT_FAINT, &format!("TTL · Start {}", start));
    fb.text_center(cx as i32, cy as i32 + 22, 10, FONT_REG, ui::TEXT_DIM, &format!("≈ {} Hops", start.saturating_sub(last.ttl)));
    // One row per observation.
    let tx = c.x + 112;
    let row = 22;
    let rows = (c.h / row).max(1) as usize;
    let wmax = evidence.iter().map(|e| e.window).max().unwrap_or(1).max(1) as u32;
    for (i, e) in evidence.iter().rev().take(rows).enumerate() {
        let y = c.y + i as i32 * row;
        let o = osfp::parse_options(&e.opts);
        let mut meta = String::new();
        if !o.layout.is_empty() {
            meta.push_str(&o.layout);
        }
        if let Some(m) = o.mss {
            meta.push_str(&format!(" MSS {}", m));
        }
        if let Some(w) = o.wscale {
            meta.push_str(&format!(" WS {}", w));
        }
        if e.df {
            meta.push_str(" DF");
        }
        let fb = &mut app.ui.fb;
        let bw = ((c.w - 112 - 150).max(20) as u32 * e.window as u32 / wmax).max(3) as i32;
        fb.rrect(tx, y + 6, bw, 8, 4, if e.rich { ui::TEAL } else { ui::CYAN_DIM }, 200);
        fb.text(tx, y + 2, 10, FONT_MONO, ui::TEXT, &format!("{}", e.window));
        fb.text_fit(tx + bw + 8, y + 3, 10, FONT_REG, ui::TEXT_FAINT, &format!("TTL {}{}", e.ttl, meta), c.right() - tx - bw - 8);
    }
}

fn web_card(app: &mut App, r: Rect, pages: &[crate::devid::Page], d: &Device) {
    let c = ui::card(&mut app.ui, r, "WEB-ANTWORTEN");
    if pages.is_empty() {
        app.ui.fb.text_fit(c.x, c.y + 6, 12, FONT_REG, ui::TEXT_FAINT, if d.is_self { "Für dieses Gerät werden keine Seiten abgerufen" } else { "Noch keine Weboberfläche abgerufen" }, c.w);
        if !d.is_self {
            ui::button(&mut app.ui, Rect::new(c.x, c.y + 32, 140, 30), "Ports scannen", Act::MonJump(d.ip, crate::page_device::J_PORTS), BtnStyle::Primary, true);
        }
        return;
    }
    let row = 44;
    let rows = (c.h / row).max(1) as usize;
    for (i, p) in pages.iter().take(rows).enumerate() {
        let y = c.y + i as i32 * row;
        let rr = Rect::new(c.x - 6, y, c.w + 12, row - 4);
        let hov = app.ui.hovered(&rr);
        let fb = &mut app.ui.fb;
        if hov {
            fb.rrect(rr.x, rr.y, rr.w, rr.h, 8, ui::PANEL_HI, 150);
        }
        let col = match p.status {
            200..=299 => ui::GREEN,
            300..=399 => ui::YELLOW,
            400..=599 => ui::RED,
            _ => ui::TEXT_FAINT,
        };
        let head = format!("{} :{}", if p.https { "HTTPS" } else { "HTTP" }, p.port);
        fb.text(c.x, y + 4, 12, FONT_BOLD, ui::TEXT, &head);
        let hw = Fb::text_w(&head, 12, FONT_BOLD);
        ui::pill(fb, c.x + hw + 10, y + 1, &if p.status == 0 { String::from("—") } else { format!("{}", p.status) }, col);
        let sub = if p.title.is_empty() { p.server.clone() } else if p.server.is_empty() { p.title.clone() } else { format!("{} · {}", p.title, p.server) };
        fb.text_fit(c.x, y + 24, 11, FONT_REG, ui::TEXT_DIM, &sub, c.w - 4);
        app.ui.hit(rr, Act::DeviceWeb(d.ip, p.port));
    }
}
