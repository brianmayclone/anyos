use crate::{format::*, graph::*, types::*, AppState};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t as tr, tf};
use core::cmp::Reverse;
use libanyui_client as ui;
use ResourceView::*;

fn symbol(view: ResourceView) -> &'static str {
    match view {
        Overview => "layout-dashboard",
        Processes => "list-details",
        Cpu => "cpu",
        Memory => "device-sd-card",
        Disk => "database",
        Network => "world",
        System => "device-desktop",
        Graphics => "cube",
        Sensors => "temperature",
    }
}

fn step(h: i32) -> i32 {
    ((h - 62) / ResourceView::COUNT as i32).clamp(24, 84)
}

pub fn sidebar_hit(h: i32, y: i32) -> Option<ResourceView> {
    let s = step(h);
    let at = y - 49;
    if at < 0 || at % s >= s - 4 || at / s >= ResourceView::COUNT as i32 {
        return None;
    }
    Some(ResourceView::from_index((at / s) as usize))
}

pub fn sidebar(a: &AppState) {
    let tc = ui::theme::colors();
    let cv = Surface::begin(&a.sidebar, tc.sidebar_bg);
    let (w, h) = (cv.w, cv.h);
    if w >= 100 {
        cv.title(17, 16, w - 22, 15, tc.text, tr("Resources"));
    }
    let s = step(h);
    let hist = &a.history;
    for i in 0..ResourceView::COUNT {
        let view = ResourceView::from_index(i);
        let y = 49 + i as i32 * s;
        let active = a.selected == view;
        let color = accent(view);
        if active {
            cv.round(
                Rect::new(8, y, w - 16, s - 4),
                12,
                tc.control_bg,
            );
        }
        let icon = symbol(view);
        let center = y + (s - 4) / 2;
        cv.symbol(17, center - 10, icon, color);
        if w < 100 {
            continue;
        }
        if s < 44 {
            cv.text(42, center - 9, w - 54, 13, tc.text, view.title());
            continue;
        }
        let (value, history, floor) = match view {
            Overview => (
                if a.paused {
                    tr("Paused").into()
                } else {
                    tr("Live").into()
                },
                &hist.cpu,
                100,
            ),
            Processes => (tf("{} tasks", &[&a.tasks.len()]), &hist.process_count, 1),
            Cpu => (format!("{} %", a.cpu.overall_pct), &hist.cpu, 100),
            Memory => (
                pages(a.mem.total_frames.saturating_sub(a.mem.free_frames)),
                &hist.memory,
                100,
            ),
            Disk => (speed(a.rates.io()), &hist.disk_read, 1),
            Network => (speed(a.rates.network()), &hist.net_rx, 1),
            System => (tf("{} cores", &[&a.cpu.num_cpus]), &hist.cpu_freq, 1),
            Graphics => (a.graphics.label(), a.graphics.history(), 1),
            Sensors => (a.sensors.label(), &hist.cpu, 0),
        };
        let narrow = w < 158;
        // One temperature says little about the others, so no curve.
        let spark = if narrow || view == Sensors { 0 } else { (w - 135).min(62) };
        let top = y + (s - 4 - 36) / 2;
        if active {
            cv.title(43, top, w - 59 - spark, 13, tc.text, view.title());
        } else {
            cv.text(43, top, w - 59 - spark, 13, tc.text, view.title());
        }
        cv.text(43, top + 19, w - 59 - spark, 11, tc.text_secondary, &value);
        if spark > 0 {
            let area = Rect::new(w - spark - 19, top + 5, spark, 25);
            let extra = match view {
                Disk => Some(&hist.disk_write),
                Network => Some(&hist.net_tx),
                _ => None,
            };
            let sample = |age| {
                history
                    .get(age)
                    .saturating_add(extra.map_or(0, |h| h.get(age)))
            };
            let max = (0..history.count).map(sample).max().unwrap_or(0).max(floor);
            cv.series(area, max, history.count, sample, color, true);
        }
    }
}

pub fn overview_cards(width: i32, height: i32) -> [(Rect, ResourceView); 4] {
    let gap = if width < 530 { 10 } else { 14 };
    let w = (width - 32 - gap) / 2;
    let h = (height - 18 - gap) / 2;
    [
        (Rect::new(16, 2, w, h), Cpu),
        (Rect::new(16 + w + gap, 2, w, h), Memory),
        (Rect::new(16, h + gap + 2, w, h), Disk),
        (Rect::new(16 + w + gap, h + gap + 2, w, h), Network),
    ]
}

pub fn details(a: &AppState) {
    let s = Surface::begin(&a.detail, ui::theme::colors().window_bg);
    let b = Rect::new(16, 2, s.w - 32, s.h - 18);
    if a.selected == Graphics {
        a.graphics.draw(&s, b);
        return;
    }
    if a.selected == Sensors {
        a.sensors.draw(&s, b);
        return;
    }
    if b.w < 300 || b.h < 210 || (a.selected != Overview && b.h < 240) {
        if a.selected == Overview {
            let entries = [
                ("Processor", format!("{} %", a.cpu.overall_pct)),
                (
                    "Memory",
                    pages(a.mem.total_frames.saturating_sub(a.mem.free_frames)),
                ),
                ("Storage", speed(a.rates.io())),
                ("Network", speed(a.rates.network())),
            ];
            for (i, (k, v)) in entries.iter().enumerate() {
                let y = b.y + i as i32 * 28;
                s.text(b.x, y, 80, 12, s.theme.text_secondary, tr(k));
                s.right(b.x + 80, y, b.w - 80, 12, s.theme.text, v);
            }
        } else if b.h >= 90 {
            activity(&s, a, b, a.selected);
        }
        return;
    }
    match a.selected {
        Overview => {
            for (card, view) in overview_cards(s.w, s.h) {
                activity(&s, a, card, view);
            }
        }
        Cpu => {
            let hero = Rect {
                h: (b.h * 43 / 100).max(108),
                ..b
            };
            activity(&s, a, hero, Cpu);
            cores(&s, a, remaining(b, hero.h));
        }
        Memory => memory(&s, a, b),
        Disk | Network => rates(&s, a, b),
        System => system(&s, a, b),
        Processes | Graphics | Sensors => {}
    }
}

fn remaining(b: Rect, used: i32) -> Rect {
    Rect {
        y: b.y + used + 12,
        h: b.h - used - 12,
        ..b
    }
}

fn activity(s: &Surface, a: &AppState, b: Rect, view: ResourceView) {
    let mem = &a.mem;
    let h = &a.history;
    let (label, value, note, line, other, min) = match view {
        Cpu => (
            "Processor",
            format!("{} %", a.cpu.overall_pct),
            tf("{} cores   ·   {}", &[&a.cpu.num_cpus, &mhz(a.cpu.avg_freq_mhz)]),
            &h.cpu,
            None,
            100,
        ),
        Memory => (
            "Memory",
            pages(mem.total_frames.saturating_sub(mem.free_frames)),
            tf("{}% of {} used", &[&h.memory.get(0), &pages(mem.total_frames)]),
            &h.memory,
            None,
            100,
        ),
        Disk => (
            "Storage",
            speed(a.rates.read),
            tf("Write {}", &[&speed(a.rates.write)]),
            &h.disk_read,
            Some(&h.disk_write),
            1,
        ),
        Network => (
            "Network",
            speed(a.rates.rx),
            tf("Send {}", &[&speed(a.rates.tx)]),
            &h.net_rx,
            Some(&h.net_tx),
            1,
        ),
        System => (
            "CPU clock",
            mhz(a.cpu.avg_freq_mhz),
            tf("Maximum {}", &[&mhz(a.cpu.max_freq_mhz)]),
            &h.cpu_freq,
            None,
            a.cpu.max_freq_mhz.max(1) as u64,
        ),
        _ => return,
    };
    chart(s, b, label, &value, &note, view, min, line, other);
}

fn chart(
    s: &Surface,
    b: Rect,
    label: &str,
    value: &str,
    note: &str,
    view: ResourceView,
    min: u64,
    line: &MetricHistory,
    other: Option<&MetricHistory>,
) {
    let tc = s.theme;
    s.card(b);
    let r = if b.w >= 274 && b.h >= 192 {
        b.inset(18, 16)
    } else {
        b.inset(14, 10)
    };
    let small = r.h < 152 || r.w < 246;
    let color = accent(view);
    let second = if view == Network {
        accent(Cpu)
    } else {
        accent(Memory)
    };
    let title = match view {
        Disk => "Storage · Read",
        Network => "Network · Receive",
        _ => label,
    };
    if small {
        s.round(Rect::new(r.x, r.y + 5, 8, 8), 4, color);
        s.title(r.x + 14, r.y, r.w - 16, 12, tc.text, tr(title));
    } else {
        s.round(Rect::new(r.x, r.y, 30, 30), 9, mix(tc.card_bg, color, 38));
        s.symbol(
            r.x + 6,
            r.y + 6,
            if label == "Swap" {
                "arrows-exchange"
            } else if label == "Kernel heap" {
                "stack-2"
            } else {
                symbol(view)
            },
            color,
        );
        s.title(r.x + 40, r.y + 4, r.w - 42, 15, tc.text, tr(title));
    }
    let top = if small { 44 } else { 72 };
    let f = if small { 18 } else { 27 };
    s.text(
        r.x,
        r.y + if small { 19 } else { 34 },
        r.w,
        f,
        tc.text,
        value,
    );
    let off = if other.is_some() { 12 } else { 0 };
    if off > 0 {
        s.round(Rect::new(r.x, r.y + top + 4, 7, 7), 4, second);
    }
    s.text(
        r.x + off,
        r.y + top,
        r.w - off,
        if small { 11 } else { 12 },
        tc.text_secondary,
        note,
    );
    let peak = line.max().max(other.map_or(0, |h| h.max()));
    let max = if view == Cpu {
        peak.max(1).div_ceil(10) * 10
    } else {
        min.max(peak)
    };
    let legend = r.h >= 175;
    let bottom = if legend { 24 } else { 5 };
    let y = top + if small { 20 } else { 27 };
    s.plot(
        Rect::new(r.x, r.y + y, r.w, r.h - y - bottom),
        max,
        line,
        color,
        other.map(|l| (l, second)),
    );
    if legend {
        let baseline = r.y + r.h - 14;
        let tick = if other.is_some() {
            if peak == 0 {
                tr("Idle").into()
            } else {
                tf("Peak {}", &[&speed(peak)])
            }
        } else if view == System {
            tf("Up to {}", &[&mhz(max as u32)])
        } else {
            format!("0–{} %", max)
        };
        let caption = match line.count {
            0 => tr("Collecting data").into(),
            1 => tr("1 sample").into(),
            n => tf("{} samples", &[&n]),
        };
        s.text(r.x, baseline, r.w / 2, 11, tc.text_secondary, &caption);
        s.right(
            r.x + r.w / 2,
            baseline,
            r.w / 2,
            11,
            tc.text_secondary,
            &tick,
        );
    }
}

fn cores(s: &Surface, a: &AppState, b: Rect) {
    let tc = s.theme;
    let n = a.cpu.num_cpus.min(MAX_CPUS as u32) as i32;
    let cols = (b.w / 155).clamp(1, n).max((n as u32).isqrt() as i32);
    let rows = (n + cols - 1) / cols;
    let gap = if n > 16 { 3 } else { 9 };
    let w = (b.w + gap) / cols - gap;
    let h = (b.h + gap) / rows - gap;
    for i in 0..n {
        let index = i as usize;
        let r = Rect::new(b.x + i % cols * (w + gap), b.y + i / cols * (h + gap), w, h);
        let v = a.cpu.core_pct[index];
        let c = accent(Cpu);
        if h < 42 || w < 88 {
            s.round(r, 4, mix(tc.card_bg, c, 20 + v * 2));
            if h >= 14 {
                s.text(
                    r.x + 3,
                    r.y + (h - 13) / 2,
                    w - 5,
                    10,
                    tc.text,
                    &format!("{} · {} %", i, v),
                );
            }
            continue;
        }
        s.card(r);
        let r = r.inset(10, 6);
        s.text(r.x, r.y, r.w - 34, 12, tc.text, &format!("CPU {}", i));
        s.right(r.x + r.w - 42, r.y, 42, 12, c, &format!("{} %", v));
        let y = if r.h >= 70 {
            s.text(
                r.x,
                r.y + 18,
                r.w,
                11,
                tc.text_secondary,
                &mhz(a.cpu.core_freq_mhz[index]),
            );
            36
        } else {
            20
        };
        s.series(
            Rect::new(r.x, r.y + y, r.w, r.h - y - 3),
            100,
            a.cpu_history.count,
            |age| a.cpu_history.get(index, age) as u64,
            c,
            true,
        );
    }
}

fn memory(s: &Surface, a: &AppState, b: Rect) {
    let m = &a.mem;
    let hero = Rect {
        h: b.h * 42 / 100,
        ..b
    };
    activity(s, a, hero, Memory);
    let row = remaining(b, hero.h);
    let bottom = if row.h >= 191 { 68 } else { 0 };
    let card = Rect {
        w: (b.w - 12) / 2,
        h: row.h - bottom,
        ..row
    };
    chart(
        s,
        card,
        "Kernel heap",
        &bytes(m.heap_used as u64),
        &tf("{}% of {}", &[&a.history.heap.get(0), &bytes(m.heap_total as u64)]),
        Memory,
        100,
        &a.history.heap,
        None,
    );
    let used = m.swap_total_pages.saturating_sub(m.swap_free_pages);
    let note = if m.swap_areas > 0 {
        tf("{}% of {}", &[&a.history.swap.get(0), &pages(m.swap_total_pages)])
    } else {
        tr("No swap configured").into()
    };
    chart(
        s,
        Rect {
            x: card.x + card.w + 12,
            ..card
        },
        "Swap",
        &pages(used),
        &note,
        Memory,
        100,
        &a.history.swap,
        None,
    );
    if bottom != 0 {
        metrics(
            s,
            remaining(row, card.h),
            [
                ("Used", pages(m.total_frames.saturating_sub(m.free_frames))),
                ("Free", pages(m.free_frames)),
                ("Swap used", pages(used)),
                ("Swap free", pages(m.swap_free_pages)),
            ],
        );
    }
}

fn metrics(s: &Surface, r: Rect, values: [(&str, String); 4]) {
    let tc = s.theme;
    s.card(r);
    let width = r.w / 4;
    for (i, (k, v)) in values.iter().enumerate() {
        let x = r.x + 10 + i as i32 * width;
        s.text(x, r.y + 8, width - 13, 11, tc.text_secondary, tr(k));
        s.text(x, r.y + 26, width - 13, 13, tc.text, v);
    }
}

fn rates(s: &Surface, a: &AppState, b: Rect) {
    let tc = s.theme;
    let network = a.selected == Network;
    let hero = Rect {
        h: (b.h * 46 / 100).max(114),
        ..b
    };
    activity(s, a, hero, a.selected);
    let mut bottom = remaining(b, hero.h);
    if network {
        if let Some(net) = a.net_totals {
            metrics(
                s,
                Rect { h: 56, ..bottom },
                [
                    ("RX packets", format!("{}", net.rx_packets)),
                    ("TX packets", format!("{}", net.tx_packets)),
                    (
                        "Errors",
                        format!(
                            "{}",
                            net.rx_errors
                                .saturating_add(net.tx_errors)
                                .saturating_add(net.tcp_conn_errors as u64)
                        ),
                    ),
                    ("Open TCP", format!("{}", net.tcp_curr_established)),
                ],
            );
            bottom = remaining(bottom, 56);
        }
    }
    s.card(bottom);
    let r = bottom.inset(12, 9);
    let w = (r.w / 4).min(155);
    s.text(r.x, r.y, r.w - 2 * w, 12, tc.text, tr("Top processes"));
    s.right(
        r.x + r.w - 2 * w,
        r.y,
        w,
        12,
        tc.text_secondary,
        if network { tr("Receive") } else { tr("Read speed") },
    );
    s.right(
        r.x + r.w - w,
        r.y,
        w,
        12,
        tc.text_secondary,
        if network { tr("Send") } else { tr("Write speed") },
    );
    let total = |r: &DisplayRow| {
        if network {
            r.usage.network()
        } else {
            r.usage.io()
        }
    };
    let mut active: Vec<_> = a.groups.rows.iter().filter(|r| total(r) > 0).collect();
    active.sort_unstable_by_key(|r| Reverse(total(r)));
    if active.is_empty() {
        s.text(
            r.x,
            r.y + 23,
            r.w,
            12,
            tc.text_secondary,
            tr("No activity in the latest sample"),
        );
    }
    for (i, row) in active
        .into_iter()
        .take((r.h / 23 - 1).max(0) as usize)
        .enumerate()
    {
        let y = r.y + 23 + i as i32 * 23;
        let u = row.usage;
        let (read, write) = if network {
            (u.rx, u.tx)
        } else {
            (u.read, u.write)
        };
        s.text(
            r.x,
            y,
            r.w - 2 * w,
            12,
            tc.text,
            a.tasks[row.task_idx].name(),
        );
        s.right(r.x + r.w - 2 * w, y, w, 12, tc.text, &speed(read));
        s.right(r.x + r.w - w, y, w, 12, tc.text, &speed(write));
    }
}

fn system(s: &Surface, a: &AppState, b: Rect) {
    let tc = s.theme;
    let hw = &a.hw;
    let mut r = b;
    if b.h >= 396 {
        let hero = Rect {
            h: (b.h - 260).min(b.h * 44 / 100),
            ..b
        };
        activity(s, a, hero, System);
        r = remaining(b, hero.h);
    }
    s.card(r);
    let r = r.inset(14, 12);
    fn label(raw: &[u8]) -> &str {
        core::str::from_utf8(raw.split(|&v| v == 0).next().unwrap_or(&[]))
            .unwrap_or(tr("Unknown"))
            .trim()
    }
    s.text(r.x, r.y, r.w, 15, tc.text, label(&hw.brand));
    let mut features = [0; 64];
    let entries = [
        ("Vendor", label(&hw.vendor).into()),
        ("Cores", format!("{}", hw.cpu_count)),
        (
            "Boot",
            if hw.boot_mode == 1 {
                "UEFI".into()
            } else {
                "BIOS".into()
            },
        ),
        (
            "Display",
            format!("{}×{} ×{}", hw.fb_width, hw.fb_height, hw.fb_bpp),
        ),
        ("Average", mhz(hw.cpu_freq_mhz)),
        ("Peak", mhz(hw.max_freq_mhz)),
        ("Core sum", mhz(hw.total_cpu_freq_mhz)),
        ("Fastest", mhz(*hw.core_freq_mhz.iter().max().unwrap_or(&0))),
        ("TSC", mhz(hw.tsc_mhz)),
        ("Driver", power_driver_name(hw.power_driver).into()),
        ("RAM", bytes(hw.total_mem_mib as u64 * 1024 * 1024)),
        ("Available", bytes(hw.free_mem_mib as u64 * 1024 * 1024)),
        ("Profile", power_profile_name(hw.power_profile).into()),
        ("Scale", format!("{} %", ui::theme::get_scale_factor())),
    ];
    let step = ((r.h - 35) / 8).min(32);
    let width = r.w / 2;
    let key = if width < 230 { 66 } else { 96 };
    for (i, (k, v)) in entries.iter().enumerate() {
        let x = r.x + (i as i32 % 2) * width;
        let y = r.y + 32 + (i as i32 / 2) * step;
        s.text(x, y, key - 4, 12, tc.text_secondary, tr(k));
        s.text(x + key, y, width - key - 4, 12, tc.text, v);
    }
    s.text(
        r.x,
        r.y + 32 + step * 7,
        key,
        12,
        tc.text_secondary,
        tr("Features"),
    );
    s.text(
        r.x + key,
        r.y + 32 + step * 7,
        r.w - key,
        12,
        tc.text,
        fmt_power_features(&mut features, hw.power_features),
    );
}
