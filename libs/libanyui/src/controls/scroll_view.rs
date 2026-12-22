use crate::control::{Control, ControlBase, ControlKind, EventResponse};

#[path = "scroll_metrics.rs"]
mod metrics;
use metrics::{BAR_W, BAR_PAD, BAR_EXTENT, THUMB_W};
/// Minimum thumb height in pixels.
const MIN_THUMB: i32 = 20;
const WHEEL_STEP_PX: i32 = 44;
const KINETIC_FP: i32 = 256;
const KINETIC_WHEEL_IMPULSE_FP: i32 = 1300 * KINETIC_FP;
const KINETIC_MAX_VELOCITY_FP: i32 = 9000 * KINETIC_FP;
const KINETIC_STOP_VELOCITY_FP: i32 = 28 * KINETIC_FP;
const KINETIC_FRICTION_NUM: i32 = 86;
const KINETIC_FRICTION_DEN: i32 = 100;

pub struct ScrollView {
    pub(crate) base: ControlBase,
    pub(crate) scroll_x: i32,
    pub(crate) scroll_y: i32,
    /// Scroll offsets represented by the last completed render into the
    /// window back buffer. The event loop uses this to fast-scroll by moving
    /// existing pixels and painting only newly exposed bands.
    pub(crate) rendered_scroll_x: i32,
    pub(crate) rendered_scroll_y: i32,
    /// Old viewport pixels include a child that has since been detached.
    pub(crate) content_changed: bool,
    /// Total content width (computed from children bounds).
    pub(crate) content_width: u32,
    /// Total content height (computed from children bounds).
    pub(crate) content_height: u32,
    /// True while the user is dragging the scrollbar thumb.
    dragging_v_thumb: bool,
    dragging_h_thumb: bool,
    /// Mouse-Y offset from thumb top when drag started.
    drag_anchor: i32,
    /// The pointer is somewhere over this view or its content.
    pointer_inside: bool,
    /// Scrollbars stay out of sight until the pointer enters the view.
    reveal: crate::motion::Tween,
    reveal_pending: bool,
    /// Only the scrollbar strips need painting, not the content.
    pub(crate) bars_changed: bool,
    kinetic_velocity_y_fp: i32,
    kinetic_remainder_y_fp: i32,
    kinetic_last_ms: u32,
}

impl ScrollView {
    pub fn new(base: ControlBase) -> Self {
        Self {
            base,
            scroll_x: 0,
            scroll_y: 0,
            rendered_scroll_x: 0,
            rendered_scroll_y: 0,
            content_changed: false,
            content_width: 0,
            content_height: 0,
            dragging_v_thumb: false,
            dragging_h_thumb: false,
            drag_anchor: 0,
            pointer_inside: false,
            reveal: crate::motion::Tween::default(),
            reveal_pending: true,
            bars_changed: false,
            kinetic_velocity_y_fp: 0,
            kinetic_remainder_y_fp: 0,
            kinetic_last_ms: 0,
        }
    }

    /// Apply a vertical scroll delta (positive = down), clamped to the
    /// current scrollable range. Called by the framework during drag
    /// auto-scroll; safe to invoke even when there is nothing to scroll.
    pub(crate) fn apply_scroll_delta(&mut self, dy: i32) -> bool {
        if dy == 0 {
            return false;
        }
        let max_scroll = self.max_scroll_y();
        let prev = self.scroll_y;
        self.scroll_y = (self.scroll_y + dy).max(0).min(max_scroll);
        if self.scroll_y != prev {
            self.base.state = self.scroll_y as u32;
            self.base.mark_dirty();
            true
        } else {
            false
        }
    }

    pub(crate) fn apply_scroll_delta_x(&mut self, dx: i32) -> bool {
        if dx == 0 {
            return false;
        }
        let max_scroll = self.max_scroll_x();
        let prev = self.scroll_x;
        self.scroll_x = (self.scroll_x + dx).max(0).min(max_scroll);
        if self.scroll_x != prev {
            self.base.mark_dirty();
            true
        } else {
            false
        }
    }

    pub fn scroll_offsets(&self) -> (i32, i32) {
        (self.scroll_x, self.scroll_y)
    }

    pub(crate) fn rendered_scroll_offsets(&self) -> (i32, i32) {
        (self.rendered_scroll_x, self.rendered_scroll_y)
    }

    pub(crate) fn sync_rendered_scroll_offsets(&mut self) {
        self.content_changed = false;
        self.bars_changed = false;
        self.rendered_scroll_x = self.scroll_x;
        self.rendered_scroll_y = self.scroll_y;
    }

    pub fn set_scroll_offsets(&mut self, x: i32, y: i32) -> bool {
        let max_scroll_x = self.max_scroll_x();
        let max_scroll_y = self.max_scroll_y();
        let next_x = x.max(0).min(max_scroll_x);
        let next_y = y.max(0).min(max_scroll_y);
        if self.scroll_x == next_x && self.scroll_y == next_y {
            return false;
        }
        self.stop_kinetic_scroll();
        self.scroll_x = next_x;
        self.scroll_y = next_y;
        self.base.state = self.scroll_y as u32;
        self.base.mark_dirty();
        true
    }

    pub(crate) fn vertical_bar_rect(&self) -> Option<(i32, i32, u32, u32)> {
        self.scrollbar_metrics()?;
        let (view_w, view_h) = self.viewport_size();
        let w = self.base.w.saturating_sub(view_w);
        if w == 0 || view_h == 0 {
            return None;
        }
        Some((view_w as i32, 0, w, view_h))
    }

    pub(crate) fn horizontal_bar_rect(&self) -> Option<(i32, i32, u32, u32)> {
        self.h_scrollbar_metrics()?;
        let (view_w, view_h) = self.viewport_size();
        let h = self.base.h.saturating_sub(view_h);
        if h == 0 || view_w == 0 {
            return None;
        }
        Some((0, view_h as i32, view_w, h))
    }

    pub(crate) fn viewport_size(&self) -> (u32, u32) {
        let mut has_v = false;
        let mut has_h = false;
        for _ in 0..3 {
            let view_w = self
                .base
                .w
                .saturating_sub(if has_v { BAR_EXTENT } else { 0 });
            let view_h = self
                .base
                .h
                .saturating_sub(if has_h { BAR_EXTENT } else { 0 });
            let next_v = self.content_height > view_h && view_h > 4;
            let next_h = self.content_width > view_w && view_w > 4;
            if next_v == has_v && next_h == has_h {
                return (view_w, view_h);
            }
            has_v = next_v;
            has_h = next_h;
        }
        (
            self.base
                .w
                .saturating_sub(if has_v { BAR_EXTENT } else { 0 }),
            self.base
                .h
                .saturating_sub(if has_h { BAR_EXTENT } else { 0 }),
        )
    }

    /// Returns (track_h, thumb_h, max_scroll) if the scrollbar is visible.
    fn scrollbar_metrics(&self) -> Option<(i32, i32, i32)> {
        let (_, h) = self.viewport_size();
        if self.content_height <= h || h <= 4 {
            return None;
        }
        let track_h = (h - 4) as i32;
        let thumb_h =
            ((h as u64 * track_h as u64) / self.content_height as u64).max(MIN_THUMB as u64) as i32;
        let max_scroll = (self.content_height - h) as i32;
        Some((track_h, thumb_h, max_scroll))
    }

    fn h_scrollbar_metrics(&self) -> Option<(i32, i32, i32)> {
        let (w, _) = self.viewport_size();
        if self.content_width <= w || w <= 4 {
            return None;
        }
        let track_w = (w - 4) as i32;
        let thumb_w =
            ((w as u64 * track_w as u64) / self.content_width as u64).max(MIN_THUMB as u64) as i32;
        let max_scroll = (self.content_width - w) as i32;
        Some((track_w, thumb_w, max_scroll))
    }

    /// Y position of thumb top, relative to this control's top.
    fn thumb_y(&self, track_h: i32, thumb_h: i32, max_scroll: i32) -> i32 {
        let frac = if max_scroll > 0 {
            (self.scroll_y as i64 * (track_h - thumb_h) as i64 / max_scroll as i64) as i32
        } else {
            0
        };
        BAR_PAD + frac.max(0).min(track_h - thumb_h)
    }

    fn thumb_x(&self, track_w: i32, thumb_w: i32, max_scroll: i32) -> i32 {
        let frac = if max_scroll > 0 {
            (self.scroll_x as i64 * (track_w - thumb_w) as i64 / max_scroll as i64) as i32
        } else {
            0
        };
        BAR_PAD + frac.max(0).min(track_w - thumb_w)
    }

    /// Set scroll_y from a thumb-top position (inverse of thumb_y).
    fn set_scroll_from_thumb(
        &mut self,
        thumb_top: i32,
        track_h: i32,
        thumb_h: i32,
        max_scroll: i32,
    ) {
        let clamped = thumb_top.max(0).min(track_h - thumb_h);
        let new_scroll = if track_h > thumb_h {
            (clamped as i64 * max_scroll as i64 / (track_h - thumb_h) as i64) as i32
        } else {
            0
        };
        self.stop_kinetic_scroll();
        self.scroll_y = new_scroll.max(0).min(max_scroll);
        self.base.state = self.scroll_y as u32;
    }

    fn set_scroll_x_from_thumb(
        &mut self,
        thumb_left: i32,
        track_w: i32,
        thumb_w: i32,
        max_scroll: i32,
    ) {
        let clamped = thumb_left.max(0).min(track_w - thumb_w);
        let new_scroll = if track_w > thumb_w {
            (clamped as i64 * max_scroll as i64 / (track_w - thumb_w) as i64) as i32
        } else {
            0
        };
        self.stop_kinetic_scroll();
        self.scroll_x = new_scroll.max(0).min(max_scroll);
    }

    fn max_scroll_y(&self) -> i32 {
        let (_, view_h) = self.viewport_size();
        if self.content_height > view_h {
            (self.content_height - view_h) as i32
        } else {
            0
        }
    }

    fn max_scroll_x(&self) -> i32 {
        let (view_w, _) = self.viewport_size();
        if self.content_width > view_w {
            (self.content_width - view_w) as i32
        } else {
            0
        }
    }

    fn stop_kinetic_scroll(&mut self) {
        self.kinetic_velocity_y_fp = 0;
        self.kinetic_remainder_y_fp = 0;
        self.kinetic_last_ms = 0;
    }

    fn start_kinetic_scroll(&mut self, impulse_fp: i32) {
        let now = crate::syscall::uptime_ms();
        self.kinetic_velocity_y_fp = self
            .kinetic_velocity_y_fp
            .saturating_add(impulse_fp)
            .max(-KINETIC_MAX_VELOCITY_FP)
            .min(KINETIC_MAX_VELOCITY_FP);
        self.kinetic_last_ms = now;
    }

    fn has_kinetic_scroll(&self) -> bool {
        self.kinetic_velocity_y_fp != 0 || self.kinetic_remainder_y_fp != 0
    }

    fn advance_kinetic_scroll(&mut self, now_ms: u32) -> bool {
        if self.kinetic_velocity_y_fp == 0 {
            return false;
        }

        let elapsed = now_ms.wrapping_sub(self.kinetic_last_ms);
        let dt = elapsed.max(1).min(50);
        self.kinetic_last_ms = now_ms;

        let delta_fp = ((self.kinetic_velocity_y_fp as i64 * dt as i64) / 1000) as i32;
        self.kinetic_remainder_y_fp = self.kinetic_remainder_y_fp.saturating_add(delta_fp);
        let dy = self.kinetic_remainder_y_fp / KINETIC_FP;
        self.kinetic_remainder_y_fp -= dy * KINETIC_FP;

        let moved = if dy != 0 {
            self.apply_scroll_delta(dy)
        } else {
            false
        };
        if dy != 0 && !moved {
            self.stop_kinetic_scroll();
            return false;
        }

        let steps = ((dt + 15) / 16).max(1).min(4);
        for _ in 0..steps {
            self.kinetic_velocity_y_fp =
                self.kinetic_velocity_y_fp * KINETIC_FRICTION_NUM / KINETIC_FRICTION_DEN;
        }

        if abs_i32(self.kinetic_velocity_y_fp) < KINETIC_STOP_VELOCITY_FP
            && abs_i32(self.kinetic_remainder_y_fp) < KINETIC_FP
        {
            self.stop_kinetic_scroll();
        }

        moved
    }
}

fn abs_i32(v: i32) -> i32 {
    if v < 0 {
        v.saturating_neg()
    } else {
        v
    }
}

impl Control for ScrollView {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::ScrollView
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y) = (p.x, p.y);

        // No track: the area behind the thumb belongs to the content. The
        // event loop has already painted its background.
        let tc = crate::theme::colors();
        let across = crate::theme::scale(THUMB_W);
        let inset = BAR_PAD + (BAR_W - THUMB_W) as i32 / 2;
        let shown = self.reveal.value(self.pointer_inside);
        if shown == 0 {
            return;
        }
        let thumb = |active| {
            let color = if active { tc.text_secondary } else { tc.scrollbar };
            crate::theme::with_alpha(color, shown)
        };
        let (view_w, view_h) = self.viewport_size();
        if let Some((track_h, thumb_h, max_scroll)) = self.scrollbar_metrics() {
            crate::draw::fill_rounded_rect(
                surface,
                x + crate::theme::scale_i32(view_w as i32 + inset),
                y + crate::theme::scale_i32(self.thumb_y(track_h, thumb_h, max_scroll)),
                across,
                crate::theme::scale(thumb_h as u32),
                across / 2,
                thumb(self.dragging_v_thumb),
            );
        }
        if let Some((track_w, thumb_w, max_scroll)) = self.h_scrollbar_metrics() {
            crate::draw::fill_rounded_rect(
                surface,
                x + crate::theme::scale_i32(self.thumb_x(track_w, thumb_w, max_scroll)),
                y + crate::theme::scale_i32(view_h as i32 + inset),
                crate::theme::scale(thumb_w as u32),
                across,
                across / 2,
                thumb(self.dragging_h_thumb),
            );
        }
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        let show = self.pointer_inside || self.dragging_v_thumb || self.dragging_h_thumb;
        let step = self.reveal.advance(now, show, if show { 120 } else { 260 });
        self.reveal_pending = false;
        let has_bar = self.scrollbar_metrics().is_some() || self.h_scrollbar_metrics().is_some();
        self.bars_changed |= step.changed && has_bar;
        // The strips are painted on their own; the content stays valid.
        crate::motion::Step { changed: false, active: step.active }
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn scrollbar_hit_x(&self) -> Option<i32> {
        if self.scrollbar_metrics().is_some() {
            Some(self.viewport_size().0 as i32)
        } else {
            None
        }
    }

    fn scrollbar_hit_y(&self) -> Option<i32> {
        if self.h_scrollbar_metrics().is_some() {
            Some(self.viewport_size().1 as i32)
        } else {
            None
        }
    }

    fn is_drag_autoscroll_target(&self) -> bool {
        let (view_w, view_h) = self.viewport_size();
        self.content_height > view_h || self.content_width > view_w
    }

    fn drag_autoscroll(&mut self, delta_x: i32, delta_y: i32) -> bool {
        self.apply_scroll_delta_x(delta_x) | self.apply_scroll_delta(delta_y)
    }

    fn handle_mouse_down(&mut self, local_x: i32, local_y: i32, _button: u32) -> EventResponse {
        if let Some((track_w, thumb_w, max_scroll)) = self.h_scrollbar_metrics() {
            let hit_y = self.viewport_size().1 as i32;
            if local_y >= hit_y {
                let tx = self.thumb_x(track_w, thumb_w, max_scroll);
                if local_x >= tx && local_x < tx + thumb_w {
                    self.dragging_h_thumb = true;
                    self.drag_anchor = local_x - tx;
                } else {
                    self.dragging_h_thumb = true;
                    self.drag_anchor = thumb_w / 2;
                    let new_left = local_x - thumb_w / 2 - BAR_PAD;
                    self.set_scroll_x_from_thumb(new_left, track_w, thumb_w, max_scroll);
                }
                return EventResponse::CHANGED;
            }
        }
        if let Some((track_h, thumb_h, max_scroll)) = self.scrollbar_metrics() {
            let hit_x = self.viewport_size().0 as i32;
            if local_x >= hit_x {
                let ty = self.thumb_y(track_h, thumb_h, max_scroll);
                if local_y >= ty && local_y < ty + thumb_h {
                    // Click on thumb — start drag, remember offset within thumb.
                    self.dragging_v_thumb = true;
                    self.drag_anchor = local_y - ty;
                } else {
                    // Click on track — jump so thumb centres on click, then start drag.
                    self.dragging_v_thumb = true;
                    self.drag_anchor = thumb_h / 2;
                    let new_top = local_y - thumb_h / 2 - BAR_PAD;
                    self.set_scroll_from_thumb(new_top, track_h, thumb_h, max_scroll);
                }
                return EventResponse::CHANGED;
            }
        }
        EventResponse::IGNORED
    }

    fn handle_mouse_move(&mut self, local_x: i32, local_y: i32) -> EventResponse {
        if self.dragging_h_thumb {
            if let Some((track_w, thumb_w, max_scroll)) = self.h_scrollbar_metrics() {
                let new_left = local_x - self.drag_anchor - BAR_PAD;
                self.set_scroll_x_from_thumb(new_left, track_w, thumb_w, max_scroll);
                return EventResponse::CHANGED;
            }
        }
        if self.dragging_v_thumb {
            if let Some((track_h, thumb_h, max_scroll)) = self.scrollbar_metrics() {
                let new_top = local_y - self.drag_anchor - BAR_PAD;
                self.set_scroll_from_thumb(new_top, track_h, thumb_h, max_scroll);
                return EventResponse::CHANGED;
            }
        }
        EventResponse::IGNORED
    }

    fn handle_mouse_up(&mut self, _local_x: i32, _local_y: i32, _button: u32) -> EventResponse {
        if self.dragging_v_thumb || self.dragging_h_thumb {
            self.dragging_v_thumb = false;
            self.dragging_h_thumb = false;
            self.reveal_pending = true;
            self.base.mark_dirty();
            return EventResponse::CONSUMED;
        }
        EventResponse::IGNORED
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let dy = -delta * WHEEL_STEP_PX;
        if !self.apply_scroll_delta(dy) {
            self.stop_kinetic_scroll();
            return EventResponse::CONSUMED;
        }
        self.start_kinetic_scroll(-delta * KINETIC_WHEEL_IMPULSE_FP);
        EventResponse::CHANGED
    }
}

pub fn scroll_offsets(controls: &[alloc::boxed::Box<dyn Control>], id: u32) -> (i32, i32) {
    let Some(idx) = crate::control::find_idx(controls, id) else {
        return (0, 0);
    };
    let Some(sv) = crate::control::cast_ref::<ScrollView>(&controls[idx], ControlKind::ScrollView)
    else {
        return (0, 0);
    };
    sv.scroll_offsets()
}

pub fn has_active_kinetic_scrolls(controls: &[alloc::boxed::Box<dyn Control>]) -> bool {
    controls.iter().any(|control| {
        if control.kind() != ControlKind::ScrollView {
            return false;
        }
        crate::control::cast_ref::<ScrollView>(control, ControlKind::ScrollView)
            .map(|sv| sv.has_kinetic_scroll())
            .unwrap_or(false)
    })
}

pub fn advance_kinetic_scrolls(
    controls: &mut [alloc::boxed::Box<dyn Control>],
    now_ms: u32,
    moved_ids: &mut alloc::vec::Vec<u32>,
) -> bool {
    let mut any_active = false;
    for control in controls.iter_mut() {
        if control.kind() != ControlKind::ScrollView {
            continue;
        }
        let Some(sv) = crate::control::cast_mut::<ScrollView>(control, ControlKind::ScrollView)
        else {
            continue;
        };
        if !sv.has_kinetic_scroll() {
            continue;
        }
        any_active = true;
        let id = sv.base.id;
        if sv.advance_kinetic_scroll(now_ms) {
            moved_ids.push(id);
        }
    }
    any_active
}

pub fn viewport_size(controls: &[alloc::boxed::Box<dyn Control>], id: u32) -> (u32, u32) {
    let Some(idx) = crate::control::find_idx(controls, id) else {
        return (0, 0);
    };
    let Some(sv) = crate::control::cast_ref::<ScrollView>(&controls[idx], ControlKind::ScrollView)
    else {
        return (0, 0);
    };
    sv.viewport_size()
}

/// Extent of the visible children, measured from the top left corner.
fn measure(controls: &[alloc::boxed::Box<dyn Control>], idx: usize) -> (u32, u32) {
    let (mut right, mut bottom) = (0i32, 0i32);
    for &child in &controls[idx].base().children {
        if let Some(i) = crate::control::find_idx(controls, child) {
            let b = controls[i].base();
            if b.visible {
                right = right.max(b.x + b.w as i32);
                bottom = bottom.max(b.y + b.h as i32);
            }
        }
    }
    (right as u32, bottom as u32)
}

/// Record the content size right after layout. Returns true if a vertical
/// scrollbar appeared or vanished: docked children then need another width.
pub fn remeasure(controls: &mut [alloc::boxed::Box<dyn Control>], idx: usize) -> bool {
    let (w, h) = measure(controls, idx);
    let Some(sv) =
        crate::control::cast_mut::<ScrollView>(&mut controls[idx], ControlKind::ScrollView)
    else {
        return false;
    };
    let before = sv.viewport_size().0;
    sv.content_width = w;
    sv.content_height = h;
    before != sv.viewport_size().0
}

/// Colour of the strip next to the viewport, so that a scrollbar looks like
/// part of its content. An explicit colour wins over the docked content.
pub fn background(controls: &[alloc::boxed::Box<dyn Control>], idx: usize) -> Option<u32> {
    let own = controls[idx].base();
    if own.color_set {
        return Some(own.color);
    }
    own.children
        .iter()
        .filter_map(|&id| crate::control::find_idx(controls, id))
        .map(|i| controls[i].base())
        .find(|b| b.visible && b.dock != crate::control::DockStyle::None)
        .filter(|b| b.color_set)
        .map(|b| b.color)
}

/// Update content_height for all ScrollViews (called from event_loop after layout).
pub fn update_scroll_bounds(controls: &mut [alloc::boxed::Box<dyn Control>]) {
    for i in 0..controls.len() {
        if controls[i].kind() == ControlKind::ScrollView {
            let (content_width, content_height) = measure(controls, i);
            let Some(sv) =
                crate::control::cast_mut::<ScrollView>(&mut controls[i], ControlKind::ScrollView)
            else {
                continue;
            };
            sv.content_width = content_width;
            sv.content_height = content_height;
            let (view_w, view_h) = sv.viewport_size();
            let max_scroll_x = if sv.content_width > view_w {
                (sv.content_width - view_w) as i32
            } else {
                0
            };
            let max_scroll = if sv.content_height > view_h {
                (sv.content_height - view_h) as i32
            } else {
                0
            };
            sv.scroll_x = sv.scroll_x.min(max_scroll_x).max(0);
            sv.scroll_y = sv.scroll_y.min(max_scroll).max(0);
            if sv.scroll_y == 0 || sv.scroll_y == max_scroll {
                sv.stop_kinetic_scroll();
            }
            sv.base.state = sv.scroll_y as u32;
        }
    }
}

/// Tell every scroll view whether the pointer is over it. `hovered` is the
/// deepest control below the pointer. Returns true if any view changed.
pub fn track_pointer(
    controls: &mut [alloc::boxed::Box<dyn Control>],
    hovered: Option<u32>,
) -> bool {
    let mut inside = alloc::vec::Vec::new();
    let mut next = hovered;
    while let Some(i) = next.and_then(|id| crate::control::find_idx(controls, id)) {
        if controls[i].kind() == ControlKind::ScrollView {
            inside.push(controls[i].id());
        }
        next = Some(controls[i].parent_id()).filter(|&id| id != 0);
    }
    let mut changed = false;
    for control in controls.iter_mut() {
        if let Some(sv) = crate::control::cast_mut::<ScrollView>(control, ControlKind::ScrollView) {
            let now_inside = inside.contains(&sv.base.id);
            if sv.pointer_inside != now_inside {
                sv.pointer_inside = now_inside;
                sv.reveal_pending = true;
                changed = true;
            }
        }
    }
    changed
}

/// (needs a motion step, needs its strips painted)
pub fn bar_state(control: &alloc::boxed::Box<dyn Control>) -> (bool, bool) {
    crate::control::cast_ref::<ScrollView>(control, ControlKind::ScrollView)
        .map_or((false, false), |sv| (sv.reveal_pending, sv.bars_changed))
}
