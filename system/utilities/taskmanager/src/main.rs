#![no_std]
#![no_main]

mod data;
mod format;
mod graph;
mod graphics;
mod icon_cache;
mod model;
mod processes;
mod settings;
mod types;
mod views;

use alloc::{format, vec::Vec};
use anyos_std::i18n::{t as tr, tf};
use anyos_std::sys;
use data::*;
use format::*;
use libanyui_client as ui;
use model::*;
use types::*;
use ui::Widget;

anyos_std::entry!(main);

struct AppState {
    win: ui::Window,
    sidebar: ui::Canvas,
    detail: ui::Canvas,
    pause: ui::Button,
    interval: ui::DropDown,
    timer: u32,
    heading: ui::Label,
    subtitle: ui::Label,
    table: processes::Table,
    selected: ResourceView,
    paused: bool,
    light: bool,
    last_ms: Option<u32>,
    thread_buf: [u8; THREAD_ENTRY_SIZE * MAX_TASKS],
    prev: PrevTicks,
    cpu: CpuState,
    cpu_history: CpuHistory,
    history: ActivityHistory,
    mem: MemInfo,
    hw: HwInfo,
    graphics: graphics::Graphics,
    net_totals: Option<NetTotals>,
    tasks: Vec<TaskEntry>,
    groups: Groups,
    rates: Usage,
    running: usize,
}

anyos_std::global_app_state!(AppState);

fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();
    let (screen_w, screen_h) = ui::screen_size();
    let (_, _, work_w, work_h) = anyos_std::display::primary_work_area(screen_w, screen_h)
        .unwrap_or((0, 0, screen_w, screen_h.saturating_sub(100)));
    let width = work_w.saturating_sub(64).clamp(536, 1100);
    let height = work_h.saturating_sub(56).clamp(360, 720);
    let win = ui::Window::new(tr("Activity Monitor"), -1, -1, width, height);
    win.set_min_size(536, 360);
    let sidebar = ui::Canvas::new(1, 1);
    let detail = ui::Canvas::new(1, 1);
    let pause = ui::Button::new(tr("Pause"));
    let index = settings::load();
    let interval = ui::DropDown::new(tr("Every 0.5 s|Every 1 s|Every 2 s"));
    interval.set_selected_index(index as u32);
    let heading = ui::Label::new("");
    let subtitle = ui::Label::new("");
    heading.set_font(1);
    heading.set_font_size(21);
    subtitle.set_font_size(12);
    win.add(&sidebar);
    win.add(&detail);
    win.add(&heading);
    win.add(&subtitle);
    win.add(&pause);
    let table = processes::Table::new(&win);
    win.add(&interval);
    let mut cpu = CpuState::new();
    let hw = fetch_hwinfo(&fetch_cpu(&mut cpu));
    unsafe {
        APP = Some(AppState {
            win,
            sidebar,
            detail,
            heading,
            subtitle,
            pause,
            interval,
            timer: 0,
            table,
            selected: ResourceView::Overview,
            paused: false,
            light: ui::theme::is_light(),
            last_ms: None,
            thread_buf: [0; THREAD_ENTRY_SIZE * MAX_TASKS],
            prev: PrevTicks::new(),
            cpu,
            cpu_history: CpuHistory::new(),
            history: ActivityHistory::new(),
            mem: MemInfo::default(),
            hw,
            graphics: graphics::Graphics::default(),
            net_totals: None,
            tasks: Vec::new(),
            groups: Groups::default(),
            rates: Usage::default(),
            running: 0,
        });
    }
    app().win.on_close(|_| ui::quit());
    app().win.on_resize(|_| layout(app()));
    app().pause.on_click(|_| toggle_pause());
    app().sidebar.on_mouse_down(|x, y, button| {
        if button > 1 || x < 6 {
            return;
        }
        let a = app();
        if let Some(view) = views::sidebar_hit(a.sidebar.get_size().1 as i32, y) {
            select(a, view);
        }
    });
    app().detail.on_mouse_down(|x, y, button| {
        let a = app();
        if a.selected == ResourceView::Graphics && button <= 1 {
            let (w, _) = a.detail.get_size();
            if a.graphics.click(w as i32, x, y) {
                render(a);
            }
        }
        if a.selected == ResourceView::Overview && button <= 1 {
            let (w, h) = a.detail.get_size();
            for (rect, view) in views::overview_cards(w as i32, h as i32) {
                if (rect.x..rect.x + rect.w).contains(&x) && (rect.y..rect.y + rect.h).contains(&y)
                {
                    select(a, view);
                    break;
                }
            }
        }
    });
    processes::wire();
    let mut mb = ui::MenuBarBuilder::new()
        .menu(tr("File"))
        .item(1, tr("Quit"), 0)
        .end_menu()
        .menu(tr("View"))
        .item(2, tr("Pause / Resume"), 0)
        .item(10, tr("Overview"), 0)
        .item(11, tr("Processes"), 0)
        .item(12, tr("Processor"), 0)
        .item(13, tr("Memory"), 0)
        .item(14, tr("Storage"), 0)
        .item(15, tr("Network"), 0)
        .item(16, tr("System"), 0)
        .item(17, tr("Graphics"), 0)
        .end_menu();
    let menu = ui::MenuBar::set(app().win.id(), mb.build());
    menu.on_item(|e| match e.item_id {
        1 => ui::quit(),
        2 => toggle_pause(),
        10..=17 => select(app(), ResourceView::from_index((e.item_id - 10) as usize)),
        _ => {}
    });
    sample(app());
    layout(app());
    app().timer = ui::set_timer_raw(settings::INTERVALS[index], tick, 0);
    app().interval.on_selection_changed(|e| {
        let Some(&ms) = settings::INTERVALS.get(e.index as usize) else {
            return;
        };
        let a = app();
        ui::kill_timer(a.timer);
        a.timer = ui::set_timer_raw(ms, tick, 0);
        if !settings::save(ms) {
            ui::show_notification(
                tr("Activity Monitor"),
                tr("Refresh interval changed for this session only"),
                None,
                2500,
            );
        }
    });
    ui::run();
}

extern "C" fn tick(_: u32, _: u32, _: u64) {
    let a = app();
    let new_theme = a.light != ui::theme::is_light();
    if !a.paused {
        sample(a);
    }
    let expired = a.table.expire_confirmation();
    if new_theme {
        layout(a);
    } else if !a.paused || expired {
        render(a);
    }
}

fn select(a: &mut AppState, view: ResourceView) {
    if a.selected == view {
        return;
    }
    a.table.pending = None;
    a.selected = view;
    if view == ResourceView::System && !a.paused {
        a.hw = fetch_hwinfo(&sys::cpu_frequency_info().unwrap_or_default());
    }
    layout(a);
}

fn toggle_pause() {
    let a = app();
    a.paused = !a.paused;
    a.pause.set_text(if a.paused { tr("Resume") } else { tr("Pause") });
    if !a.paused {
        sample(a);
    }
    render(a);
}

fn layout(a: &mut AppState) {
    let (w, h) = a.win.get_size();
    let side = if w < 490 {
        52
    } else if w < 670 {
        126
    } else if w < 860 {
        164
    } else {
        204
    };
    let width = w.saturating_sub(side);
    let tc = ui::theme::colors();
    a.light = ui::theme::is_light();
    a.win.set_color(tc.window_bg);
    a.sidebar.set_size(side, h);
    let wide = width >= 530;
    a.interval.set_visible(wide);
    a.interval.set_position(w as i32 - 222, 20);
    a.interval.set_size(110, 29);
    a.heading.set_position(side as i32 + 18, 12);
    a.heading
        .set_size(width.saturating_sub(if wide { 250 } else { 130 }), 26);
    a.heading.set_text(a.selected.title());
    a.heading.set_text_color(tc.text);
    a.subtitle.set_position(side as i32 + 19, 40);
    a.subtitle
        .set_size(width.saturating_sub(if wide { 246 } else { 126 }), 20);
    a.subtitle.set_text_color(tc.text_secondary);
    a.pause.set_position(w as i32 - 102, 20);
    a.pause.set_size(84, 29);
    let list = a.selected == ResourceView::Processes;
    a.detail.set_visible(!list);
    a.detail.set_position(side as i32, 66);
    a.detail.set_size(width, h.saturating_sub(66));
    a.table.layout(list, side, width, h);
    render(a);
}

fn sample(a: &mut AppState) {
    let now = sys::uptime_ms();
    let elapsed = a.last_ms.map_or(0, |t| now.wrapping_sub(t));
    a.graphics.sample(elapsed);
    let before = a.cpu.total_sched_ticks;
    let freq = fetch_cpu(&mut a.cpu);
    let dt = a.cpu.total_sched_ticks.wrapping_sub(before);
    let count = sys::sysinfo(1, &mut a.thread_buf) as usize;
    let count = if count <= MAX_TASKS { count } else { 0 };
    decode_tasks(
        &a.thread_buf[..count * THREAD_ENTRY_SIZE],
        &mut a.prev,
        dt,
        elapsed,
        &mut a.tasks,
    );
    a.groups.rebuild(&a.tasks);
    a.running = a
        .tasks
        .iter()
        .filter(|t| t.usage.state == 1 && !t.name().starts_with("idle"))
        .count();
    if let Some(mem) = fetch_memory() {
        a.mem = mem;
    }
    if a.selected == ResourceView::System {
        a.hw = fetch_hwinfo(&freq);
    }
    a.rates = Usage::default();
    for t in &a.tasks {
        a.rates.read = a.rates.read.saturating_add(t.usage.read);
        a.rates.write = a.rates.write.saturating_add(t.usage.write);
        a.rates.rx = a.rates.rx.saturating_add(t.usage.rx);
        a.rates.tx = a.rates.tx.saturating_add(t.usage.tx);
    }
    let net = fetch_net_totals();
    if let (Some(n), Some(p)) = (net, a.net_totals) {
        let rx = rate(n.rx_bytes, p.rx_bytes, elapsed);
        let tx = rate(n.tx_bytes, p.tx_bytes, elapsed);
        a.rates.rx = rx;
        a.rates.tx = tx;
    }
    a.net_totals = net;
    a.last_ms = Some(now);
    let m = &a.mem;
    a.cpu_history.push(&a.cpu);
    a.history.cpu.push(a.cpu.overall_pct as u64);
    a.history.cpu_freq.push(a.cpu.avg_freq_mhz as u64);
    a.history
        .memory
        .push(percent(m.total_frames.saturating_sub(m.free_frames), m.total_frames) as u64);
    a.history
        .heap
        .push(percent(m.heap_used, m.heap_total) as u64);
    a.history.swap.push(percent(
        m.swap_total_pages.saturating_sub(m.swap_free_pages),
        m.swap_total_pages,
    ) as u64);
    // A rate needs two snapshots. Leave the graph empty until then.
    if elapsed > 0 {
        a.history.disk_read.push(a.rates.read);
        a.history.disk_write.push(a.rates.write);
        a.history.net_rx.push(a.rates.rx);
        a.history.net_tx.push(a.rates.tx);
    }
    a.history.process_count.push(a.groups.rows.len() as u64);
}

fn render(a: &mut AppState) {
    let label = if a.paused { tr("Paused") } else { tr("Live") };
    let suffix = match a.selected {
        ResourceView::Processes => tf("{} processes   ·   {} threads", &[&a.groups.rows.len(), &a.tasks.len()]),
        ResourceView::Cpu => tf("{} cores   ·   {}", &[&a.cpu.num_cpus, &mhz(a.cpu.avg_freq_mhz)]),
        ResourceView::Memory => tf("{} total memory", &[&pages(a.mem.total_frames)]),
        ResourceView::Disk => tr("File I/O by process").into(),
        ResourceView::Network => tr("Throughput and connections").into(),
        ResourceView::System => tr("Hardware and display").into(),
        ResourceView::Graphics => a.graphics.label(),
        ResourceView::Overview => tf("{} processes   ·   {} running", &[&a.groups.rows.len(), &a.running]),
    };
    a.subtitle.set_text(&format!("{}   ·   {}", label, suffix));
    views::sidebar(a);
    if a.selected == ResourceView::Processes {
        a.table.refresh(&a.tasks, &a.groups);
    } else {
        views::details(a);
    }
}
