// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! UI construction and event handling — Spotlight-style launcher.

use crate::search::SearchResult;
use crate::{apps, render, search, searchd, state};
use libanyui_client as ui;
use ui::Widget;

const BLUR_RADIUS: u32 = 18;
const FONT_SIZE: u32 = 23;
const MAX_HEIGHT: u32 = 500;

/// How often the search looks for more programs and files (ms).
const TICK_MS: u32 = 30;

pub fn build() {
    let (sw, sh) = ui::screen_size();
    let width = sw.saturating_sub(40).clamp(240, 580);
    let limit = sh.saturating_sub(120).clamp(170, MAX_HEIGHT);
    let x = (sw.saturating_sub(width) / 2) as i32;
    let y = (sh.saturating_sub(render::SEARCH_HEIGHT) / 2) as i32;

    let win = ui::Window::new_with_flags(
        "",
        x,
        y,
        width,
        render::SEARCH_HEIGHT,
        ui::WIN_FLAG_BORDERLESS
            | ui::WIN_FLAG_NOT_RESIZABLE
            | ui::WIN_FLAG_ALWAYS_ON_TOP
            // The search belongs to the desktop. It is no program of its own.
            | ui::WIN_FLAG_SKIP_TASKBAR
            | ui::WIN_FLAG_SHADOW
            | ui::WIN_FLAG_NO_MINIMIZE
            | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_color(0x00_000000);
    ui::set_blur_behind(&win, BLUR_RADIUS);
    ui::set_glass(&win, 0, 0, 0, 0, 20);

    let canvas = ui::Canvas::new(width, limit);
    canvas.set_position(0, 0);
    win.add(&canvas);

    render::draw(&canvas, width, render::SEARCH_HEIGHT, 0, &[], &[], 0);
    canvas.on_click(|_| on_canvas_click());

    let field = ui::TextField::new();
    field.set_size(width - 134, 46);
    field.set_max_length(4096);
    field.set_position(54, 7);
    field.set_color(0);
    field.set_text_color(render::ink());
    field.set_font_size(FONT_SIZE);
    field.set_placeholder(anyos_std::i18n::t("Search apps and files"));
    win.add(&field);

    let field_id = field.id();
    state::init(field_id, canvas, win, width, limit);

    field.on_text_changed(|_| on_query_changed());
    field.on_submit(|_| on_submit());
    win.on_key_down(|e| match e.keycode {
        ui::KEY_ESCAPE => crate::task::cancel(),
        _ if state::get().task_active => (),
        ui::KEY_UP => move_selection(-1),
        ui::KEY_DOWN => move_selection(1),
        _ => {}
    });

    let mut glassy = ui::theme::glassy_active();
    ui::set_timer(TICK_MS, move || {
        if state::get().task_active {
            return;
        }
        let active = ui::theme::glassy_active();
        if active != glassy {
            glassy = active;
            redraw();
        }
        on_tick();
    });

    // A click elsewhere closes the search, but never a running task.
    win.on_blur(|_| {
        if !state::get().task_active {
            crate::task::cancel();
        }
    });
    win.on_close(|_| {
        crate::task::cancel();
    });
    field.focus();
}

fn on_query_changed() {
    if state::get().task_active {
        return;
    }
    let s = state::get();
    let query = read_query(s.field_id);

    s.submit_after_scan = false;
    // Files found before stay if they still fit, so the list does not jump.
    s.files.retain(|file| search::contains_ci(file.name.as_bytes(), query.trim().as_bytes()));
    show_results(&query);
    s.selected = 0;
    s.first = 0;
    redraw();
    ask_for_files(&query);
}

fn show_results(query: &str) {
    let s = state::get();
    s.results = if query.trim().is_empty() {
        s.files.clear();
        Default::default()
    } else {
        search::filter_all(&s.apps, &s.files, query)
    };
    if s.selected >= s.results.len() {
        s.selected = 0;
    }
}

/// One question at a time. The next one follows with the text of then.
fn ask_for_files(query: &str) {
    let s = state::get();
    if s.asked.is_none() && search::wants_files(query) {
        s.asked = searchd::Query::send(query);
    }
}

fn on_tick() {
    let s = state::get();
    if let Some(apps) = s.scan.as_mut().and_then(|scan| scan.step()) {
        s.scan = None;
        s.apps = apps;
        show_results(&read_query(s.field_id));
        redraw();
        if s.submit_after_scan {
            on_submit();
            return;
        }
    }
    let Some(asked) = &mut s.asked else { return };
    let answer = asked.poll();
    if matches!(answer, searchd::Answer::Waiting) {
        return;
    }
    let query = read_query(s.field_id);
    let current = asked.text == query;
    s.asked = None;
    match answer {
        searchd::Answer::Files(files) if current => {
            s.files = files;
            show_results(&query);
            redraw();
        }
        _ => ask_for_files(&query),
    }
}

fn read_query(field_id: u32) -> anyos_std::String {
    let ctrl = ui::Control::from_id(field_id);
    let mut buf = [0u8; 4097];
    let len = ctrl.get_text(&mut buf) as usize;
    let text = core::str::from_utf8(&buf[..len.min(buf.len())]).unwrap_or("");
    anyos_std::String::from(text)
}

fn move_selection(delta: i32) {
    let s = state::get();
    if s.results.is_empty() {
        return;
    }
    let count = s.results.len() as i32;
    s.selected = (s.selected as i32 + delta).rem_euclid(count) as usize;
    redraw();
}

fn on_submit() {
    if state::get().task_active {
        return;
    }
    let s = state::get();
    if s.scan.is_some() {
        s.submit_after_scan = true;
        return;
    }
    if let Some(result) = s.results.get(s.selected) {
        s.launch = Some(match result {
            SearchResult::Task => {
                let query = read_query(s.field_id);
                if !crate::intent::candidate(&query) {
                    return;
                }
                s.task_active = true;
                crate::task::begin(s, query);
                return;
            }
            SearchResult::App { app_idx } => state::Launch::App(s.apps[*app_idx].path.clone()),
            SearchResult::File { path, .. } => state::Launch::File(path.clone()),
        });
        ui::quit();
    }
}

fn on_canvas_click() {
    if state::get().task_active {
        return;
    }
    let s = state::get();
    let (_mx, my, _btn) = s.canvas.get_mouse();
    if let Some(idx) = render::hit_test(&s.results[s.first..s.end], my - s.extra as i32) {
        s.selected = s.first + idx;
        on_submit();
    }
}

fn redraw() {
    let s = state::get();
    let field = ui::Control::from_id(s.field_id);
    let lines = field.textfield_wrap_lines((s.limit.saturating_sub(155) / 28 + 1).clamp(1, 8));
    let extra = lines.saturating_sub(1) * 28;
    field.set_size(s.width - 134, 46 + extra);
    s.extra = extra;
    let new_h = (render::calc_height(&s.results) + extra).min(s.limit);
    s.first = s.first.min(s.selected);
    while s.first < s.selected
        && render::calc_height(&s.results[s.first..=s.selected]) + extra > new_h
    {
        s.first += 1;
    }
    let mut end = s.first;
    while end < s.results.len() && render::calc_height(&s.results[s.first..=end]) + extra <= new_h {
        if let SearchResult::App { app_idx } = s.results[end] {
            let item = &mut s.apps[app_idx];
            item.icon.get_or_insert_with(|| apps::load_icon(&item.path));
        }
        end += 1;
    }
    s.end = end;
    // The icons are loaded: the window grows together with its content.
    if new_h != s.current_height {
        let (sw, sh) = ui::screen_size();
        s.win.resize(s.width, new_h);
        s.win.move_to(
            (sw.saturating_sub(s.width) / 2) as i32,
            (sh.saturating_sub(new_h) / 2) as i32,
        );
        s.current_height = new_h;
    }
    render::draw(
        &s.canvas,
        s.width,
        new_h,
        extra,
        &s.results[s.first..end],
        &s.apps,
        s.selected - s.first,
    );
}

pub fn resume_search() {
    let s = state::get();
    s.task_active = false;
    s.current_height = 0;
    s.canvas.set_visible(true);
    let field = ui::Control::from_id(s.field_id);
    field.set_visible(true);
    field.focus();
    field.set_textfield_cursor(read_query(s.field_id).len() as u32);
    on_query_changed();
}
