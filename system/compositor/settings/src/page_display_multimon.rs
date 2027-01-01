//! The displays on the Display page.
//!
//! One display shows its resolution and size. With several, a picture of all
//! displays comes first: drag them into place, click one for its settings.
//! Nothing changes before "Apply", and everything goes back by itself unless
//! the user confirms it.
//!
//! What must outlive the closures (displays, positions, controls) is in a
//! static of this module.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::display;
use anyos_std::i18n;
use anyos_std::ui::window;
use libanyui_client as ui;
use libdisplay_client as displayd;
use ui::Widget;

use crate::layout;

// ── Module state ────────────────────────────────────────────────────────────

struct State {
    infos: Vec<display::DisplayInfo>,
    layout_x: Vec<i32>,
    initial_layout_x: Vec<i32>,
    dragging: Option<(usize, i32)>,
    canvas: Option<ui::Canvas>,
    canvas_scale_num: i32,
    canvas_off_x: i32,
    canvas_off_y: i32,
    selected_idx: Option<usize>,
    /// Pixels of the picture for 100 units of the layout
    scale: u32,
    /// Size in pixels that the picture was drawn for
    drawn: (u32, u32),
    global_mode_id: u32,
    /// The buttons and the texts beside them, below the settings and "Advanced"
    apply: Vec<(u32, u32)>,
    output_uis: Vec<OutputUi>,
    pending_confirm: Option<PendingConfirm>,
    hint_id: u32,
    ticks: u32,
    /// Something waits for "Apply"
    changed: bool,
    /// The sizes and the scale that the controls were filled from
    view: (Vec<(u32, u32)>, u32),
}

#[derive(Clone)]
struct OutputUi {
    idx: usize,
    card_id: u32,
    enabled_id: u32,
    res_combo: ui::ComboBox,
    orient_combo: Option<ui::ComboBox>,
    /// The turn that is saved, for a page without that control
    orientation: u32,
    scale_seg_id: u32,
    scale_value_id: u32,
    mirror_combo: Option<ui::ComboBox>,
    resolution_opts: Vec<(u32, u32)>,
}

#[derive(Clone)]
struct PendingConfirm {
    timer_id: u32,
    win_id: u32,
    label_id: u32,
    seconds_left: u32,
    token: u32,
    previous_outputs: Vec<displayd::OutputConfig>,
    previous_global: displayd::GlobalConfig,
}

static mut STATE: Option<State> = None;
fn st() -> &'static mut State {
    unsafe { STATE.as_mut().unwrap() }
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

fn diagonal_inches(info: &display::DisplayInfo) -> u32 {
    let (w, h) = info.physical_mm_pair();
    if w == 0 && h == 0 {
        return 0;
    }
    let d_mm = isqrt_u64((w as u64) * (w as u64) + (h as u64) * (h as u64));
    ((d_mm * 100 / 254 + 5) / 10) as u32
}

/// The name people know it by, and how large it is.
fn friendly_name(info: &display::DisplayInfo) -> String {
    let name = if info.is_primary() || connected() < 2 {
        String::from(i18n::t("Main display"))
    } else {
        i18n::tf("Display {}", &[&format!("{}", info.id + 1)])
    };
    match diagonal_inches(info) {
        0 => name,
        inches => format!("{}   ·   {}″", name, inches),
    }
}

fn connected() -> usize {
    st().infos.iter().filter(|info| info.is_connected()).count()
}

fn effective_size(info: &display::DisplayInfo) -> (u32, u32) {
    let w = if info.current_w > 0 {
        info.current_w
    } else {
        info.preferred_w
    };
    let h = if info.current_h > 0 {
        info.current_h
    } else {
        info.preferred_h
    };
    (w, h)
}

fn resolution_options(info: &display::DisplayInfo) -> Vec<(u32, u32)> {
    // A monitor's preferred resolution is not an upper bound. Only offer
    // real modes reported by this output, including its current boot mode.
    let mut out = display::modes(info.id);
    out.retain(|&(w, h)| w > 0 && h > 0);
    let current = (info.current_w, info.current_h);
    if current.0 != 0 && current.1 != 0 && !out.contains(&current) {
        out.push(current);
        out.sort_unstable();
    }
    out
}

fn build_combo_items(opts: &[(u32, u32)], preferred: (u32, u32)) -> String {
    let mut s = String::new();
    for (i, (w, h)) in opts.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        s.push_str(&format!("{} \u{00D7} {}", w, h));
        if (*w, *h) == preferred {
            s.push_str(&format!("   ({})", i18n::t("Recommended")));
        }
    }
    s
}

fn select_combo_index(opts: &[(u32, u32)], target: (u32, u32)) -> Option<u32> {
    opts.iter().position(|&p| p == target).map(|i| i as u32)
}

/// The size a display takes on the desktop with what is chosen on the page.
fn planned_size(idx: usize) -> (u32, u32) {
    let output = st().output_uis.iter().find(|output| output.idx == idx);
    let size = output
        .and_then(|o| o.resolution_opts.get(o.res_combo.selected_index()? as usize).copied())
        .unwrap_or_else(|| effective_size(&st().infos[idx]));
    let turn = output.map_or(0, |o| o.orient_combo.and_then(|c| c.selected_index()).unwrap_or(o.orientation));
    if display::LayoutEntry::rotation_swaps_dimensions(turn) { (size.1, size.0) } else { size }
}

/// Where the displays were left. Positions count from the main display, one
/// that was never placed is on the right.
fn init_layout_x() {
    let client = displayd::DisplaydClient::connect();
    let xs = st().infos.iter().map(|info| {
        let saved = client.as_ref().and_then(|c| c.get_output_config(info.edid_hash));
        match saved.map_or(0, |cfg| cfg.virtual_x) {
            _ if info.is_primary() => 0,
            0 => i32::MAX / 2 + info.id as i32,
            x => x,
        }
    });
    st().layout_x = xs.collect();
    if let Some(client) = client {
        client.disconnect();
    }
}

/// Whether the display is switched on, as chosen on the page.
fn is_on(idx: usize) -> bool {
    st().output_uis.iter().find(|output| output.idx == idx)
        .map_or(true, |o| o.enabled_id == 0 || ui::Control::from_id(o.enabled_id).get_state() != 0)
}

/// Put the displays side by side in their present order, without gaps, and the
/// main one at the origin. One that is switched off comes last, so that the
/// pointer can cross between the others.
fn arrange() {
    let state = st();
    let mut order: Vec<usize> = (0..state.infos.len()).filter(|&i| state.infos[i].is_connected()).collect();
    order.sort_by_key(|&i| (!is_on(i), state.layout_x[i].saturating_add(planned_size(i).0 as i32 / 2)));
    let mut x = 0;
    for &i in &order {
        state.layout_x[i] = x;
        x += planned_size(i).0 as i32;
    }
    let origin = order.iter().find(|&&i| state.infos[i].is_primary()).or(order.first());
    let origin = origin.map_or(0, |&i| state.layout_x[i]);
    for i in order {
        state.layout_x[i] -= origin;
    }
}

/// A choice on the page changed: the picture follows.
fn edited() {
    arrange();
    set_changed(true);
    draw();
}

fn active_global_mode_is_mirror() -> bool {
    st().infos
        .iter()
        .any(|info| info.is_connected() && info.is_mirror())
}

fn current_global_config() -> displayd::GlobalConfig {
    let mut g = displayd::GlobalConfig::default();
    g.mirror_mode = if active_global_mode_is_mirror() { 1 } else { 0 };
    if let Some(primary) = st()
        .infos
        .iter()
        .find(|info| info.is_connected() && info.is_primary())
    {
        g.primary_edid_hash = primary.edid_hash;
    } else if let Some(first) = st().infos.iter().find(|info| info.is_connected()) {
        g.primary_edid_hash = first.edid_hash;
    }
    g
}

fn output_config_from_info(idx: usize, info: &display::DisplayInfo) -> displayd::OutputConfig {
    // Start from whatever displayd has persisted so the rollback
    // baseline (used by the Keep/Revert dialog) matches what the user
    // was looking at before they edited. Falls back to defaults derived
    // from the live OutputInfo when displayd has no record yet.
    let persisted = displayd::DisplaydClient::connect().and_then(|c| {
        let cfg = c.get_output_config(info.edid_hash);
        c.disconnect();
        cfg
    });
    let mut cfg = persisted.unwrap_or_else(displayd::OutputConfig::default);
    cfg.edid_hash = info.edid_hash;
    if cfg.mode_w == 0 || cfg.mode_h == 0 {
        let (w, h) = effective_size(info);
        cfg.mode_w = w;
        cfg.mode_h = h;
    }
    if cfg.mode_refresh_mhz == 0 {
        cfg.mode_refresh_mhz = if info.refresh_mhz > 0 {
            info.refresh_mhz
        } else {
            60_000
        };
    }
    if cfg.scale_percent == 0 {
        cfg.scale_percent = ui::theme::get_scale_factor();
    }
    cfg.enabled = if info.is_connected() { 1 } else { 0 };
    cfg.virtual_x = st().initial_layout_x.get(idx).copied().unwrap_or(0);
    cfg.virtual_y = 0;
    cfg.mirror_of_hash = if info.mirror_of == display::LayoutEntry::NO_MIRROR {
        0
    } else {
        st().infos
            .iter()
            .find(|target| target.id == info.mirror_of)
            .map(|target| target.edid_hash)
            .unwrap_or(0)
    };
    cfg
}

fn capture_current_configs() -> Vec<displayd::OutputConfig> {
    let mut out = Vec::new();
    let n = st().infos.len();
    for idx in 0..n {
        let info = st().infos[idx];
        if info.edid_hash != 0 {
            out.push(output_config_from_info(idx, &info));
        }
    }
    out
}

fn mirror_target_hash(ui: &OutputUi, state: u32) -> u64 {
    if state == 0 {
        return 0;
    }
    let mut nth = 1u32;
    for (j, info) in st().infos.iter().enumerate() {
        if j == ui.idx || !info.is_connected() {
            continue;
        }
        if nth == state {
            return info.edid_hash;
        }
        nth += 1;
    }
    0
}

fn output_config_from_controls(ui_state: &OutputUi) -> displayd::OutputConfig {
    let info = st().infos[ui_state.idx];
    let res_idx = ui_state.res_combo.selected_index().unwrap_or(0) as usize;
    let (w, h) = ui_state
        .resolution_opts
        .get(res_idx)
        .copied()
        .unwrap_or_else(|| effective_size(&info));
    let mut cfg = displayd::OutputConfig::default();
    cfg.edid_hash = info.edid_hash;
    cfg.enabled = if ui_state.enabled_id == 0 || ui::Control::from_id(ui_state.enabled_id).get_state() != 0 {
        1
    } else {
        0
    };
    cfg.orientation = ui_state.orient_combo.and_then(|c| c.selected_index()).unwrap_or(ui_state.orientation);
    cfg.mode_w = w;
    cfg.mode_h = h;
    cfg.mode_refresh_mhz = if info.refresh_mhz > 0 {
        info.refresh_mhz
    } else {
        60_000
    };
    cfg.scale_percent = scale_of(ui::Control::from_id(ui_state.scale_seg_id).get_state());
    cfg.fractional_scale = u32::from(cfg.scale_percent % 100 != 0);
    cfg.virtual_x = st().layout_x.get(ui_state.idx).copied().unwrap_or(0);
    cfg.virtual_y = 0;
    cfg.mirror_of_hash = mirror_target_hash(
        ui_state,
        ui_state.mirror_combo.and_then(|m| m.selected_index()).unwrap_or(0),
    );
    cfg
}

/// The slider has nine steps from 100 % to 300 %.
fn scale_of(position: u32) -> u32 {
    100 + (position.min(100) * 8 + 50) / 100 * 25
}

fn slider_position(scale: u32) -> u32 {
    (scale.clamp(100, 300) - 100) / 25 * 25 / 2
}

/// Something waits for "Apply", or nothing does any more.
fn set_changed(changed: bool) {
    st().changed = changed;
    for &(button, _) in &st().apply {
        ui::Control::from_id(button).set_enabled(changed);
    }
    if changed {
        set_status(i18n::t("Changes are applied together."));
    }
}

fn set_status(text: &str) {
    for &(_, label) in &st().apply {
        ui::Control::from_id(label).set_text(text);
    }
}

/// Show a layout. Nothing is saved before the user keeps it.
fn try_configs(outputs: &[displayd::OutputConfig], global: &displayd::GlobalConfig) -> Option<u32> {
    let client = displayd::DisplaydClient::connect()?;
    let answer = client.preview(global, outputs);
    client.disconnect();
    if let Err(status) = answer {
        anyos_std::println!("settings: display change refused: {}", status);
    }
    answer.ok()
}

/// Keep the widgets and drag layout aligned with the actual rollback, so
/// pressing Apply again cannot silently reapply a rejected mode or scale.
fn restore_controls(outputs: &[displayd::OutputConfig], global: &displayd::GlobalConfig) {
    let state = st();
    state.layout_x.clone_from(&state.initial_layout_x);
    if state.global_mode_id != 0 {
        ui::Control::from_id(state.global_mode_id).set_state(global.mirror_mode);
    }
    for output in &state.output_uis {
        let hash = state.infos[output.idx].edid_hash;
        let Some(cfg) = outputs.iter().find(|cfg| cfg.edid_hash == hash) else { continue; };
        if let Some(idx) = select_combo_index(&output.resolution_opts, (cfg.mode_w, cfg.mode_h)) {
            output.res_combo.set_selected_index(Some(idx));
        }
        ui::Control::from_id(output.scale_seg_id).set_state(slider_position(cfg.scale_percent));
        ui::Control::from_id(output.scale_value_id).set_text(&format!("{} %", cfg.scale_percent));
        if let Some(orient) = output.orient_combo {
            orient.set_selected_index(Some(cfg.orientation));
        }
        if output.enabled_id != 0 {
            ui::Control::from_id(output.enabled_id).set_state(cfg.enabled);
        }
        if let Some(mirror) = output.mirror_combo {
            let index = state.infos.iter().enumerate()
                .filter(|(i, o)| *i != output.idx && o.is_connected())
                .position(|(_, o)| o.edid_hash == cfg.mirror_of_hash)
                .map(|n| n as u32 + 1).unwrap_or(0);
            mirror.set_selected_index(Some(index));
        }
    }
    set_changed(false);
    draw();
}

/// Close the question. What was shown before it, and the token of the trial.
fn close_confirm() -> Option<PendingConfirm> {
    let pending = st().pending_confirm.take()?;
    ui::kill_timer(pending.timer_id);
    ui::Window::from_id(pending.win_id).destroy();
    Some(pending)
}

pub(crate) fn rollback_pending() {
    if unsafe { STATE.is_none() } { return; }
    let Some(pending) = close_confirm() else {
        return;
    };
    if finish(|client| client.cancel(pending.token)) == Some(0) {
        restore_controls(&pending.previous_outputs, &pending.previous_global);
        set_status(i18n::t("Display changes were reverted."));
    } else {
        settle(i18n::t("Display changes were reverted."));
    }
}

fn finish(ask: impl FnOnce(&displayd::DisplaydClient) -> Option<u32>) -> Option<u32> {
    let client = displayd::DisplaydClient::connect()?;
    let status = ask(&client);
    client.disconnect();
    status
}

/// The trial ended without a clear answer. Show the layout that displayd has
/// saved, whichever it is, and read the page from it. `done` is only said
/// once that layout is really there.
fn settle(done: &str) {
    let status = finish(|client| client.reapply_layout());
    // With other displays than before, `follow` builds the page again.
    if same_displays() {
        let state = st();
        for live in display::list(16) {
            if let Some(info) = state.infos.iter_mut().find(|info| info.id == live.id) {
                *info = live;
            }
        }
        init_layout_x();
        st().initial_layout_x = st().layout_x.clone();
        restore_controls(&capture_current_configs(), &current_global_config());
        arrange();
        st().initial_layout_x = st().layout_x.clone();
        draw();
    }
    set_status(if status == Some(0) {
        done
    } else {
        i18n::t("Could not restore the previous display settings.")
    });
}

fn confirm_pending() {
    let Some(pending) = close_confirm() else {
        return;
    };
    let status = finish(|client| client.keep(pending.token));
    if status != Some(0) {
        anyos_std::println!("settings: display change not confirmed: {:?}", status);
        // Without any answer it may be saved. The page then shows what is.
        settle(if status.is_some() { i18n::t("Display changes were reverted.") } else { "" });
        return;
    }
    let state = st();
    state.initial_layout_x.clone_from(&state.layout_x);
    for live in display::list(16) {
        if let Some(info) = state.infos.iter_mut().find(|info| info.id == live.id) {
            *info = live;
        }
    }
    state.view = current_view();
    set_changed(false);
    draw();
    set_status(i18n::t("Display changes applied."));
}

extern "C" fn confirm_revert_clicked(_control_id: u32, _event_type: u32, _userdata: u64) {
    rollback_pending();
}

extern "C" fn confirm_keep_clicked(_control_id: u32, _event_type: u32, _userdata: u64) {
    confirm_pending();
}

fn show_confirm_window(
    token: u32,
    previous_outputs: Vec<displayd::OutputConfig>,
    previous_global: displayd::GlobalConfig,
) {
    let win = ui::Window::new_with_flags(
        i18n::t("Keep display settings?"),
        -1,
        -1,
        360,
        150,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_ALWAYS_ON_TOP,
    );
    win.set_color(layout::card_bg());
    let title = ui::Label::new(i18n::t("Keep these display settings?"));
    title.set_position(18, 16);
    title.set_size(320, 22);
    title.set_font_size(15);
    title.set_text_color(layout::text());
    win.add(&title);

    let msg = ui::Label::new(i18n::t("Reverting automatically in 10 seconds."));
    msg.set_position(18, 46);
    msg.set_size(320, 22);
    msg.set_text_color(layout::text_dim());
    win.add(&msg);
    let label_id = msg.id();

    let revert = ui::Button::new(i18n::t("Revert"));
    revert.set_position(158, 102);
    revert.set_size(86, 30);
    win.add(&revert);
    let keep = ui::Button::new(i18n::t("Keep"));
    keep.set_position(254, 102);
    keep.set_size(86, 30);
    keep.set_color(layout::accent());
    win.add(&keep);

    // Enter takes the safe choice when the picture cannot be read.
    ui::Control::from_id(revert.id()).focus();
    ui::Control::from_id(revert.id()).on_click_raw(confirm_revert_clicked, 0);
    ui::Control::from_id(keep.id()).on_click_raw(confirm_keep_clicked, 0);
    ui::Control::from_id(win.id()).on_event_raw(ui::EVENT_CLOSE, confirm_revert_clicked, 0);

    let timer_id = ui::set_timer(1000, || {
        let Some(pending) = st().pending_confirm.as_mut() else {
            return;
        };
        if pending.seconds_left == 0 {
            rollback_pending();
            return;
        }
        pending.seconds_left -= 1;
        if pending.seconds_left == 0 {
            rollback_pending();
        } else {
            ui::Control::from_id(pending.label_id).set_text(&format!(
                "{} {} {}",
                i18n::t("Reverting automatically in"),
                pending.seconds_left,
                i18n::t("seconds.")
            ));
        }
    });

    st().pending_confirm = Some(PendingConfirm {
        timer_id,
        win_id: win.id(),
        label_id,
        seconds_left: 10,
        token,
        previous_outputs,
        previous_global,
    });
}

fn apply_pending_settings() {
    if st().pending_confirm.is_some() {
        return;
    }
    let previous_outputs = capture_current_configs();
    let previous_global = current_global_config();
    let mut outputs = Vec::new();
    for ui_state in st().output_uis.clone() {
        outputs.push(output_config_from_controls(&ui_state));
    }
    let mut global = displayd::GlobalConfig::default();
    global.mirror_mode =
        if st().global_mode_id != 0 && ui::Control::from_id(st().global_mode_id).get_state() == 1 {
            1
        } else {
            0
        };
    if let Some(primary) = st()
        .infos
        .iter()
        .find(|info| info.is_connected() && info.is_primary())
    {
        global.primary_edid_hash = primary.edid_hash;
    } else if let Some(first) = st().infos.iter().find(|info| info.is_connected()) {
        global.primary_edid_hash = first.edid_hash;
    }
    if let Some(token) = try_configs(&outputs, &global) {
        set_status(i18n::t("Confirm the display change."));
        show_confirm_window(token, previous_outputs, previous_global);
    } else {
        // displayd takes a layout as a whole or leaves everything as it was.
        restore_controls(&previous_outputs, &previous_global);
        set_status(i18n::t("Could not apply display settings."));
    }
}

// ── Canvas drawing ──────────────────────────────────────────────────────────

fn recalc_canvas_scale(cw: i32, ch: i32) {
    // While a display is dragged, the others stay where they are.
    if st().dragging.is_some() {
        return;
    }
    let mut left = i32::MAX;
    let mut right = i32::MIN;
    let mut max_h: i32 = 1;
    for (i, info) in st().infos.iter().enumerate() {
        if !info.is_connected() {
            continue;
        }
        let (w, h) = planned_size(i);
        left = left.min(st().layout_x[i]);
        right = right.max(st().layout_x[i] + w as i32);
        max_h = max_h.max(h as i32);
    }
    let total_w = right.saturating_sub(left);
    if total_w <= 0 {
        st().canvas_scale_num = 1;
        st().canvas_off_x = 0;
        st().canvas_off_y = 0;
        return;
    }
    let margin = 16;
    let avail_w = (cw - 2 * margin).max(1);
    let avail_h = (ch - 2 * margin).max(1);
    let scale_w = (avail_w * 1000) / total_w;
    let scale_h = (avail_h * 1000) / max_h;
    let scale = scale_w.min(scale_h).max(1);
    let render_w = total_w * scale / 1000;
    let render_h = max_h * scale / 1000;
    st().canvas_scale_num = scale;
    st().canvas_off_x = margin + (avail_w - render_w) / 2 - left * scale / 1000;
    st().canvas_off_y = margin + (avail_h - render_h) / 2;
}

/// Draw the picture again, if there is one.
fn draw() {
    if let Some(canvas) = &st().canvas {
        render_canvas(canvas);
    }
}

/// Give the picture the pixels of the screen, so that it stays sharp. True if it
/// has to be drawn again. It may have grown with the window by itself.
fn fit_canvas(canvas: &ui::Canvas) -> bool {
    let scale = ui::theme::get_scale_factor().max(100);
    let (w, h) = canvas.get_size();
    let size = (ui::dpi::scale_size(w, scale), ui::dpi::scale_size(h, scale));
    let pixels = (canvas.get_stride(), canvas.get_height());
    if w == 0 || (pixels == size && st().drawn == size) {
        return false;
    }
    st().scale = scale;
    pixels == size || canvas.set_pixel_size(size.0, size.1)
}

fn round_rect(canvas: &ui::Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
    let r = r.min(w / 2).min(h / 2);
    canvas.fill_rect(x + r, y, (w - 2 * r) as u32, h as u32, color);
    canvas.fill_rect(x, y + r, w as u32, (h - 2 * r) as u32, color);
    for (cx, cy) in [(x + r, y + r), (x + w - r - 1, y + r), (x + r, y + h - r - 1), (x + w - r - 1, y + h - r - 1)] {
        canvas.fill_circle(cx, cy, r, color);
    }
}

fn render_canvas(canvas: &ui::Canvas) {
    let tc = ui::theme::colors();
    canvas.clear(tc.card_bg);
    let cw = canvas.get_stride() as i32;
    let ch = canvas.get_height() as i32;
    st().drawn = (cw as u32, ch as u32);
    recalc_canvas_scale(cw, ch);
    let px = |units: i32| units * st().scale as i32 / 100;
    for (i, info) in st().infos.iter().enumerate() {
        let Some((x, y, w, h)) = place(i, info) else { continue };
        let chosen = Some(i) == st().selected_idx;
        // A gap keeps displays apart that touch each other.
        let (x, y, w, h) = (x + px(2), y, (w - px(4)).max(1), h);
        round_rect(canvas, x, y, w, h, px(8), if chosen { tc.accent } else { tc.control_bg });
        if info.is_primary() {
            // The menu bar marks the main display.
            let bar = if chosen { 0xFFFFFFFF } else { tc.text_secondary };
            canvas.fill_rect(x + px(10), y + px(7), (w - px(20)).max(1) as u32, px(3) as u32, bar);
        }
        let ink = if chosen {
            0xFFFFFFFF
        } else if is_on(i) {
            tc.text
        } else {
            tc.text_disabled
        };
        let size = planned_size(i);
        for (text, font, height, dy) in [
            (format!("{}", i + 1), 1, 20, -11),
            (format!("{} \u{00D7} {}", size.0, size.1), 0, 11, 13),
        ] {
            let height = px(height) as u16;
            let (tw, th) = window::font_measure(font, height, &text);
            if tw as i32 + px(8) < w {
                canvas.draw_text(x + (w - tw as i32) / 2, y + h / 2 + px(dy) - th as i32 / 2, ink, font.into(), height, &text);
            }
        }
    }
}

/// Where a connected display is in the picture: left, top, width, height.
fn place(i: usize, info: &display::DisplayInfo) -> Option<(i32, i32, i32, i32)> {
    let (w, h) = planned_size(i);
    if !info.is_connected() || w == 0 || h == 0 {
        return None;
    }
    let scale = st().canvas_scale_num.max(1);
    let x = st().canvas_off_x + st().layout_x[i] * scale / 1000;
    Some((x, st().canvas_off_y, (w as i32 * scale / 1000).max(20), (h as i32 * scale / 1000).max(15)))
}

fn canvas_to_virtual_x(cx: i32) -> i32 {
    let scale = st().canvas_scale_num.max(1);
    ((cx - st().canvas_off_x) * 1000 + scale / 2) / scale
}

fn output_at_canvas(cx: i32, cy: i32) -> Option<usize> {
    st().infos.iter().enumerate().find_map(|(i, info)| {
        let (x, y, w, h) = place(i, info)?;
        (cx >= x && cx < x + w && cy >= y && cy < y + h).then_some(i)
    })
}

/// Show the settings of the display that is chosen in the picture.
fn select(idx: usize) {
    st().selected_idx = Some(idx);
    for output in &st().output_uis {
        ui::Control::from_id(output.card_id).set_visible(output.idx == idx);
    }
}

/// Called again and again while the page is open. True if the displays are
/// others than before, or show another size or scale, and the page was built again.
pub(crate) fn follow() -> bool {
    let Some(state) = (unsafe { (*core::ptr::addr_of_mut!(STATE)).as_mut() }) else { return false };
    if let (Some(canvas), None) = (&state.canvas, &state.dragging) {
        if fit_canvas(canvas) {
            render_canvas(canvas);
        }
    }
    state.ticks = state.ticks.wrapping_add(1);
    if state.ticks % 4 != 0 {
        return false;
    }
    // A window of a virtual machine can change its size, and a trial that
    // displayd took back reaches the scale of this program a moment later.
    let stale = !state.changed && state.pending_confirm.is_none() && state.view != current_view();
    if same_displays() && !stale {
        return false;
    }
    // This also closes an open question: its displays are others now.
    crate::invalidate_all_pages();
    true
}

fn current_view() -> (Vec<(u32, u32)>, u32) {
    let sizes = display::list(16).iter().map(|info| (info.current_w, info.current_h)).collect();
    (sizes, ui::theme::get_scale_factor())
}

fn same_displays() -> bool {
    let known = |infos: &[display::DisplayInfo]| -> Vec<(u32, u64)> {
        infos.iter().filter(|i| i.is_connected()).map(|i| (i.id, i.edid_hash)).collect()
    };
    known(&display::list(16)) == known(&st().infos)
}

/// Ask the graphics driver for displays that were plugged in.
fn detect() {
    if st().pending_confirm.is_some() {
        return;
    }
    if let Some(client) = displayd::DisplaydClient::connect() {
        client.probe_hotplug();
        client.disconnect();
    }
    if same_displays() {
        set_hint(i18n::t("No other display was found. The graphics driver may support only one."));
    } else {
        crate::invalidate_all_pages();
    }
}

// ── Build ───────────────────────────────────────────────────────────────────

/// Build the part of the page for the displays. Without any display that the
/// driver reports, there is nothing to choose.
pub(crate) fn build(panel: &ui::View) {
    let infos = display::list(16);
    let none = infos.is_empty();
    // Also without any display: the controls of the page before are gone.
    unsafe {
        STATE = Some(State {
            infos,
            layout_x: Vec::new(),
            initial_layout_x: Vec::new(),
            dragging: None,
            canvas: None,
            canvas_scale_num: 1,
            canvas_off_x: 0,
            canvas_off_y: 0,
            selected_idx: None,
            scale: 100,
            drawn: (0, 0),
            global_mode_id: 0,
            apply: Vec::new(),
            output_uis: Vec::new(),
            pending_confirm: None,
            hint_id: 0,
            ticks: 0,
            changed: false,
            view: current_view(),
        });
    }
    if none {
        return;
    }
    init_layout_x();
    arrange();
    st().initial_layout_x = st().layout_x.clone();

    let connected = connected();
    let main = st().infos.iter().position(|i| i.is_connected() && i.is_primary())
        .or_else(|| st().infos.iter().position(|i| i.is_connected()));
    if connected > 1 {
        layout::section_title(panel, i18n::t("Displays"));
        st().selected_idx = main;
        build_picture(panel);
    }

    // ── Per-output detail cards ─────────────────────────────────────────
    let n = st().infos.len();
    for idx in 0..n {
        if !st().infos[idx].is_connected() {
            continue;
        }
        build_output_card(panel, idx);
    }

    if let (true, Some(main)) = (connected > 1, main) {
        select(main);
        arrange();
        st().initial_layout_x = st().layout_x.clone();
        draw();
        build_apply_row(&layout::build_auto_card(panel));
    }
    if connected == 1 {
        layout::section_title(panel, i18n::t("Multiple displays"));
        let card = layout::build_auto_card(panel);
        build_search_row(&card, i18n::t("Connect another display to extend or mirror this one."));
    }
}

/// The mouse counts in units of the layout, the picture in pixels.
fn pixels(x: i32, y: i32) -> (i32, i32) {
    let scale = st().scale as i32;
    (x * scale / 100, y * scale / 100)
}

/// All displays as they stand beside each other, and how they work together.
fn build_picture(panel: &ui::View) {
    let card = layout::build_auto_card(panel);
    const CW: u32 = 552;
    const CH: u32 = 170;
    let canvas = ui::Canvas::new(CW, CH);
    canvas.set_dock(ui::DOCK_TOP);
    canvas.set_size(CW, CH);
    canvas.set_margin(20, 12, 20, 4);
    canvas.set_interactive(true);
    card.add(&canvas);
    st().canvas = Some(canvas.clone());
    fit_canvas(&canvas);
    render_canvas(&canvas);

    let canvas_for_down = canvas.clone();
    canvas.on_mouse_down(move |cx, cy, _btn| {
        let (cx, cy) = pixels(cx, cy);
        if let Some(idx) = output_at_canvas(cx, cy) {
            let virt_click = canvas_to_virtual_x(cx);
            let offset = virt_click - st().layout_x[idx];
            st().dragging = Some((idx, offset));
            select(idx);
            render_canvas(&canvas_for_down);
        }
    });
    let canvas_for_move = canvas.clone();
    canvas.on_mouse_move(move |cx, cy| {
        let (cx, _) = pixels(cx, cy);
        if let Some((idx, offset)) = st().dragging {
            let virt_x = canvas_to_virtual_x(cx) - offset;
            if st().layout_x[idx] != virt_x {
                st().layout_x[idx] = virt_x;
                set_changed(true);
            }
            render_canvas(&canvas_for_move);
        }
    });
    let canvas_for_up = canvas.clone();
    canvas.on_mouse_up(move |_cx, _cy, _btn| {
        if st().dragging.take().is_some() {
            arrange();
            render_canvas(&canvas_for_up);
        }
    });

    build_search_row(&card, i18n::t("Drag to rearrange"));
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, i18n::t("Display mode"), false);
    let mode = ui::SegmentedControl::new(&format!("{}|{}", i18n::t("Extend"), i18n::t("Mirror")));
    mode.set_dock(ui::DOCK_FILL);
    mode.set_margin(196, 8, 0, 8);
    mode.set_size(220, 28);
    mode.set_state(active_global_mode_is_mirror() as u32);
    mode.on_active_changed(|_| set_changed(true));
    st().global_mode_id = mode.id();
    row.add(&mode);
}

/// Short texts stand beside the button, longer ones take two lines.
fn set_hint(text: &str) {
    let hint = ui::Control::from_id(st().hint_id);
    let top = if ui::measure_text(text, 0, 12).0 > 300 { 7 } else { 16 };
    hint.set_margin(0, top, 0, 5);
    hint.set_text(text);
}

/// A hint, and the button that looks for displays again.
fn build_search_row(card: &ui::Card, text: &str) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 48);
    row.set_margin(20, 2, 20, 2);
    let caption = i18n::t("Detect displays");
    let button = ui::Button::new(caption);
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size((ui::measure_text(caption, 0, 13).0 + 32).max(120), 30);
    button.set_margin(12, 9, 0, 9);
    button.on_click(|_| detect());
    row.add(&button);
    let hint = ui::Label::new("");
    hint.set_dock(ui::DOCK_FILL);
    hint.set_font_size(12);
    hint.set_text_color(layout::text_dim());
    row.add(&hint);
    st().hint_id = hint.id();
    set_hint(text);
    card.add(&row);
}

/// How the displays are turned. Rarely needed, so it is not with the others.
pub(crate) fn build_orientation(panel: &ui::View) {
    if unsafe { STATE.is_none() } || st().output_uis.is_empty() {
        return;
    }
    let card = layout::build_auto_card(panel);
    let several = st().output_uis.len() > 1;
    for n in 0..st().output_uis.len() {
        let output = &mut st().output_uis[n];
        if n > 0 {
            layout::build_separator(&card);
        }
        let name = if several {
            format!("{} {}", i18n::t("Orientation"), output.idx + 1)
        } else {
            String::from(i18n::t("Orientation"))
        };
        let row = layout::build_setting_row(&card, &name, n == 0);
        let turn = ui::ComboBox::new();
        turn.set_dock(ui::DOCK_FILL);
        turn.set_margin(196, 8, 0, 8);
        turn.set_size(280, 28);
        turn.set_items(&format!(
            "{}|{}|{}|{}",
            i18n::t("Landscape"),
            i18n::t("Portrait"),
            i18n::t("Landscape (flipped)"),
            i18n::t("Portrait (flipped)")
        ));
        turn.set_selected_index(Some(output.orientation));
        turn.on_selection_changed(|_| edited());
        row.add(&turn);
        output.orient_combo = Some(turn);
    }
    build_apply_row(&card);
}

/// "Apply" for everything that was changed on the page.
fn build_apply_row(card: &ui::Card) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 48);
    row.set_margin(20, 2, 20, 2);
    let caption = i18n::t("Apply");
    let button = ui::Button::new(caption);
    button.set_dock(ui::DOCK_RIGHT);
    button.set_size((ui::measure_text(caption, 0, 13).0 + 32).max(120), 30);
    button.set_margin(12, 9, 0, 9);
    button.set_enabled(false);
    button.on_click(|_| apply_pending_settings());
    row.add(&button);
    let status = ui::Label::new("");
    status.set_dock(ui::DOCK_FILL);
    status.set_margin(0, 14, 0, 14);
    status.set_font_size(12);
    status.set_text_color(layout::text_dim());
    row.add(&status);
    st().apply.push((button.id(), status.id()));
    card.add(&row);
}

fn build_output_card(panel: &ui::View, idx: usize) {
    let info = st().infos[idx];
    let card = layout::build_auto_card(panel);

    // Pull the persisted config (orientation, scale, fractional, …)
    // before building widgets so each widget can be initialized with
    // the right value. If displayd has no record yet the call returns
    // None and we use defaults.
    let persisted = displayd::DisplaydClient::connect().and_then(|c| {
        let cfg = c.get_output_config(info.edid_hash);
        c.disconnect();
        cfg
    });

    // Header row: name + enabled toggle
    let hdr = layout::build_setting_row(&card, &friendly_name(&info), true);
    let enabled_default = persisted
        .map(|p| p.enabled != 0)
        .unwrap_or(info.is_connected());
    let multiple = connected() > 1;
    // The main display cannot be switched off.
    let enabled_id = if multiple && !info.is_primary() {
        let toggle = layout::add_toggle_to_row(&hdr, enabled_default);
        toggle.on_checked_changed(|_| edited());
        toggle.id()
    } else {
        0
    };

    layout::build_separator(&card);

    // Resolution combo
    let res_row = layout::build_setting_row(&card, i18n::t("Resolution"), false);
    let opts = resolution_options(&info);
    let res_combo = ui::ComboBox::new();
    res_combo.set_dock(ui::DOCK_FILL);
    res_combo.set_margin(196, 8, 0, 8);
    res_combo.set_size(280, 28);
    res_combo.set_items(&build_combo_items(&opts, (info.preferred_w, info.preferred_h)));
    let cur = match persisted {
        Some(p) if opts.contains(&(p.mode_w, p.mode_h)) => (p.mode_w, p.mode_h),
        _ => (info.current_w, info.current_h),
    };
    if let Some(i) = select_combo_index(&opts, cur) {
        res_combo.set_selected_index(Some(i));
    }
    res_combo.on_selection_changed(|_| edited());
    res_row.add(&res_combo);

    layout::build_separator(&card);

    // From 100 % to 300 % in steps of 25. The value of the main display is the
    // one that all programs use.
    let scale_row = layout::build_setting_row(&card, i18n::t("Scale"), false);
    let saved_scale = persisted.map(|p| p.scale_percent).filter(|v| *v >= 100).unwrap_or_else(ui::theme::get_scale_factor);
    let value = ui::Label::new(&format!("{} %", saved_scale));
    value.set_dock(ui::DOCK_RIGHT);
    value.set_size(56, 20);
    value.set_margin(0, 12, 0, 12);
    value.set_font_size(13);
    value.set_text_color(layout::text());
    value.set_text_align(ui::TEXT_ALIGN_RIGHT);
    scale_row.add(&value);
    let slider = ui::Slider::new(slider_position(saved_scale));
    slider.set_dock(ui::DOCK_FILL);
    slider.set_margin(196, 10, 12, 10);
    slider.set_size(280, 24);
    slider.on_value_changed(move |e| {
        value.set_text(&format!("{} %", scale_of(e.value)));
        set_changed(true);
    });
    scale_row.add(&slider);

    // With two displays "Extend" and "Mirror" above say it all.
    let mirror_combo = if connected() > 2 {
        layout::build_separator(&card);
    // Per-output mirror target. "Extend" leaves this output independent;
    // choosing another display persists mirror_of for mixed 3-monitor setups.
    let mirror_row = layout::build_setting_row(&card, i18n::t("Use as"), false);
    let mut mirror_items = String::from(i18n::t("Extend"));
    let mut selected_mirror = 0u32;
    let mut mirror_idx = 1u32;
    for (j, other) in st().infos.iter().enumerate() {
        if j != idx && other.is_connected() {
            mirror_items.push('|');
            mirror_items.push_str(&format!("{} {}", i18n::t("Mirror Display"), j + 1));
            if info.mirror_of != display::LayoutEntry::NO_MIRROR && info.mirror_of == other.id {
                selected_mirror = mirror_idx;
            }
            mirror_idx += 1;
        }
    }
    let mirror_combo = ui::ComboBox::new();
    mirror_combo.set_dock(ui::DOCK_FILL);
    mirror_combo.set_margin(196, 8, 0, 8);
    mirror_combo.set_size(280, 28);
    mirror_combo.set_items(&mirror_items);
    mirror_combo.set_selected_index(Some(selected_mirror));
    mirror_combo.on_selection_changed(|_| set_changed(true));
    mirror_row.add(&mirror_combo);
        Some(mirror_combo)
    } else { None };

    if !multiple {
        build_apply_row(&card);
    }

    st().output_uis.push(OutputUi {
        idx,
        card_id: card.id(),
        enabled_id,
        res_combo,
        orient_combo: None,
        orientation: persisted.map_or(0, |p| p.orientation.min(3)),
        scale_seg_id: slider.id(),
        scale_value_id: value.id(),
        mirror_combo,
        resolution_opts: opts,
    });
}
