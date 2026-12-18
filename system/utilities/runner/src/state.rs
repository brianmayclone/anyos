// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Global application state singleton.

use crate::apps::AppEntry;
use crate::search::SearchResult;
use anyos_std::Vec;
use libanyui_client as ui;

pub enum Launch {
    App(anyos_std::String),
    File(anyos_std::String),
}

pub struct RunnerState {
    pub task_active: bool,
    pub launch: Option<Launch>,
    pub apps: Vec<AppEntry>,
    pub results: Vec<SearchResult>,
    pub selected: usize,
    pub field_id: u32,
    pub canvas: ui::Canvas,
    pub win: ui::Window,
    pub current_height: u32,
    pub extra:u32,
    pub first: usize,
    pub end: usize,
    pub width: u32,
    pub limit: u32,
    /// True when a searchd query was skipped (rate-limited).
    pub pending_query: bool,
    /// Timestamp of last searchd query (for rate-limiting).
    pub last_searchd_time: u32,
}

static mut STATE: Option<RunnerState> = None;

pub fn init(
    apps: Vec<AppEntry>,
    field_id: u32,
    canvas: ui::Canvas,
    win: ui::Window,
    width: u32,
    limit: u32,
) {
    unsafe {
        STATE = Some(RunnerState {
            launch: None,
            task_active: false,
            apps,
            results: Vec::new(),
            selected: 0,
            first: 0,
            end: 0,
            width,
            limit,
            field_id,
            canvas,
            win,
            extra:0,
            current_height: crate::render::SEARCH_HEIGHT,
            pending_query: false,
            last_searchd_time: 0,
        });
    }
}

pub fn get() -> &'static mut RunnerState {
    unsafe { STATE.as_mut().unwrap() }
}
