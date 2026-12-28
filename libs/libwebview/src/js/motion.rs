//! Transitions and animations of styles.
use super::*;
use crate::css::{CssValue, Property, Unit};

impl JsRuntime {
    /// Detect CSS property changes between old and new computed styles and
    /// start `ActiveTransition` entries for properties that have a
    /// `transition` definition and whose values changed.
    ///
    /// Call this after re-resolving styles. `nodes` are those that may differ.
    pub(crate) fn start_transitions(
        &mut self,
        dom: &Dom,
        nodes: impl Iterator<Item = usize>,
        before: crate::transitions::Look,
        after: crate::transitions::Look,
    ) {
        // Only elements that are shown before and after have transitions.
        let shown = |node: usize, both: bool| {
            core::iter::successors(Some(node), |&id| dom.nodes.get(id)?.parent)
                .all(|id| after.displays(id) && (!both || before.displays(id)))
        };
        for old in core::mem::take(&mut self.active_transitions) {
            if shown(old.node_id, false) {
                self.active_transitions.push(old);
            } else {
                let elapsed = old.elapsed_ms.saturating_sub(u64::from(old.delay_ms));
                self.note_style_event(old.node_id, "transitioncancel", || style_events::css_name(&old.to_decl.property), elapsed);
            }
        }
        for node_id in nodes {
            let Some(new_s) = after.style(node_id) else { continue };
            if new_s.effects.transitions.iter().all(|known| known.duration_ms == 0 && known.delay_ms == 0) || !shown(node_id, true) {
                continue;
            }
            let Some(old_s) = before.style(node_id) else { continue };

            // For each transition definition on this node, check if the
            // corresponding property changed between old and new styles.
            for tdef in &new_s.effects.transitions {
                if tdef.duration_ms == 0 && tdef.delay_ms == 0 {
                    continue;
                }

                // "all" means every animatable property.
                let props: Vec<Property> = if tdef.property == "all" {
                    ANIMATABLE_PROPERTIES.to_vec()
                } else if let Some(p) = crate::css::parse_property(&tdef.property) {
                    vec![p]
                } else {
                    continue;
                };

                for prop in &props {
                    // Both must exist and differ.
                    let (Some(from), Some(to)) = (computed_style_to_decl(old_s, prop), computed_style_to_decl(new_s, prop))
                        else { continue };
                    if from.value != to.value {
                        self.start_transition(ActiveTransition {
                            node_id,
                            property: tdef.property.clone(),
                            duration_ms: tdef.duration_ms,
                            timing: tdef.timing,
                            delay_ms: tdef.delay_ms,
                            elapsed_ms: 0,
                            started: false,
                            from_decl: Some(from),
                            to_decl: to,
                        });
                    }
                }
            }
        }
    }

    /// Interrupt an in-flight transition at its current value. Keeping the
    /// previous endpoint would let a rapid second state change finish on the
    /// wrong side of a fade.
    pub(crate) fn start_transition(&mut self, mut new: ActiveTransition) {
        let node = new.node_id;
        let property = new.to_decl.property.clone();
        let same = core::mem::discriminant(&property);
        let active = self.active_transitions.iter()
            .position(|tr| tr.node_id == node && core::mem::discriminant(&tr.to_decl.property) == same);
        if let Some(index) = active {
            if self.active_transitions[index].to_decl.value == new.to_decl.value {
                return;
            }
            let old = self.active_transitions.remove(index);
            let elapsed = old.elapsed_ms.saturating_sub(u64::from(old.delay_ms));
            self.note_style_event(node, "transitioncancel", || style_events::css_name(&property), elapsed);
            let duration = u64::from(old.duration_ms.max(1));
            let fraction = (elapsed.min(duration) * 1000 / duration) as i32;
            let t = apply_timing(old.timing, fraction).clamp(0, 1000);
            if let Some(current) = keyframes::between(old.from_decl.as_ref().unwrap_or(&old.to_decl), &old.to_decl, t, None) {
                new.from_decl = Some(current);
            }
            if new.from_decl.as_ref().is_some_and(|from| from.value == new.to_decl.value) {
                return;
            }
        }
        self.note_style_event(node, "transitionrun", || style_events::css_name(&property), 0);
        self.active_transitions.push(new);
    }

    /// Register `@keyframes` animation starts for every node whose computed
    /// style requests an animation that is not already running.
    ///
    /// Call this after `execute_scripts()` / relayout when styles change.
    pub fn start_animations(&mut self, dom: &crate::dom::Dom, styles: &[crate::style::ComputedStyle]) {
        // Only rendered elements run animations: `display: none` on the
        // element or around it ends them, and so does removal.
        let rendered = |mut node: usize| loop {
            if styles.get(node).is_none_or(|s| s.display == crate::style::Display::None) {
                return false;
            }
            match dom.nodes[node].parent {
                Some(parent) => node = parent,
                None => return node == 0,
            }
        };
        // One without a duration can still set its end.
        let runs = |animation: &crate::style::AnimationDef| animation.duration_ms > 0 || animation.fill_forwards;
        let present = |node: usize, name: &str| styles.get(node).is_some_and(|s|
            s.effects.animations.iter().any(|a| a.name == name && runs(a))) && rendered(node);
        let mut cancelled = Vec::new();
        self.active_animations.retain(|a| {
            let stays = present(a.node_id, &a.keyframe_name);
            if !stays && a.started {
                cancelled.push((a.node_id, a.keyframe_name.clone(), a.elapsed_ms.saturating_sub(u64::from(a.delay_ms))));
            }
            stays
        });
        for (node, name, elapsed) in cancelled {
            self.note_style_event(node, "animationcancel", || name, elapsed);
        }
        self.completed_animations.retain(|(node, name, _)| present(*node, name));
        for (node_id, style) in styles.iter().enumerate() {
            if style.effects.animations.is_empty() || !rendered(node_id) {
                continue;
            }
            'anim: for adef in &style.effects.animations {
                if adef.name.is_empty() || !runs(adef) {
                    continue;
                }
                if self.completed_animations.iter().any(|(node, name, _)|
                    *node == node_id && *name == adef.name)
                {
                    continue;
                }
                // Check if this animation is already running for this node.
                for active in &self.active_animations {
                    if active.node_id == node_id && active.keyframe_name == adef.name {
                        continue 'anim;
                    }
                }
                self.active_animations.push(ActiveAnimation {
                    node_id,
                    keyframe_name: adef.name.clone(),
                    duration_ms: adef.duration_ms.max(1),
                    timing: adef.timing,
                    delay_ms: adef.delay_ms,
                    iteration_count: adef.iteration_count,
                    alternate: adef.alternate,
                    reverse: adef.reverse,
                    fill_forwards: adef.fill_forwards,
                    fill_backwards: adef.fill_backwards,
                    elapsed_ms: 0,
                    current_iteration: 0,
                    started: false,
                });
            }
        }
    }

    /// Advance native Web Animations API animations created by Element.animate().
    ///
    /// These animations write only compositor-friendly inline style properties
    /// (`opacity`, `transform`) into the normal mutation path. That keeps the
    /// implementation cheap and lets the existing incremental relayout/paint
    /// path decide how much needs to be refreshed.
    pub fn advance_style_animations(&mut self, delta_ms: u64) -> usize {
        if self.active_style_animations.is_empty() {
            return 0;
        }

        let mut changed = 0usize;
        let mut keep = Vec::new();
        let animations = core::mem::take(&mut self.active_style_animations);
        for mut anim in animations {
            let state = anim.handle.get_property("playState").to_js_string();
            let cancelled = !anim.promise.strict_eq(&anim.handle.get_property("finished"));
            if !cancelled && state == "paused" {
                keep.push(anim);
                continue;
            }
            if anim.node_id < 0 {
                if let Some(real) = self.real_node_ids.get(anim.node_id) {
                    anim.node_id = real as i64;
                }
            }
            anim.elapsed_ms = anim.elapsed_ms.saturating_add(delta_ms);
            let active_elapsed = anim.elapsed_ms.saturating_sub(anim.delay_ms);
            let duration = anim.duration_ms.max(1);
            let iteration = active_elapsed / duration;
            let iteration_count = if anim.iterations == 0 {
                u64::MAX
            } else {
                anim.iterations as u64
            };
            let finished = cancelled || state == "finished" || iteration >= iteration_count;
            if !cancelled && state != "finished" {
                let elapsed = if finished {
                    anim.delay_ms.saturating_add(anim.duration_ms.saturating_mul(iteration_count))
                } else { anim.elapsed_ms };
                anim.handle.set_property("currentTime".into(), JsValue::Number(elapsed as f64));
                if finished {
                    anim.handle.set_property("playState".into(), JsValue::String("finished".into()));
                    libjs::vm::native_promise::settle_host_promise(
                        self.engine.vm(), &anim.promise, Ok(anim.handle.clone()),
                    );
                    let id = self.next_timer_id;
                    self.next_timer_id += 1;
                    push_pending_timer(&mut self.timers,
                        element::animation::event_task(id, anim.handle.clone(), "finish"));
                }
            }
            let local_elapsed = if finished {
                duration
            } else {
                active_elapsed % duration
            };
            let t = if !finished && anim.elapsed_ms < anim.delay_ms {
                0.0
            } else {
                (local_elapsed as f32 / duration as f32).clamp(0.0, 1.0)
            };

            if cancelled || (finished && !anim.fill_forwards) {
                for (property, enabled, value) in [
                    ("opacity", anim.from_opacity.is_some(), &anim.original_opacity),
                    ("transform", anim.from_transform.is_some(), &anim.original_transform),
                ] {
                    if enabled {
                        self.mutations.push(DomMutation::SetStyleProperty {
                            node_id: anim.node_id,
                            property: String::from(property),
                            value: value.clone(),
                        });
                        changed += 1;
                    }
                }
            } else {
                if let (Some(from), Some(to)) = (anim.from_opacity, anim.to_opacity) {
                    let value = from + (to - from) * t;
                    self.mutations.push(DomMutation::SetStyleProperty {
                        node_id: anim.node_id,
                        property: String::from("opacity"),
                        value: format!("{}", value.clamp(0.0, 1.0)),
                    });
                    changed += 1;
                }
                if let (Some(from), Some(to)) = (&anim.from_transform, &anim.to_transform) {
                    let value = interpolate_transform_value(from, to, (t * 1000.0) as i32)
                        .unwrap_or_else(|| if t >= 1.0 { to.clone() } else { from.clone() });
                    self.mutations.push(DomMutation::SetStyleProperty {
                        node_id: anim.node_id,
                        property: String::from("transform"),
                        value,
                    });
                    changed += 1;
                }
            }

            if !finished {
                keep.push(anim);
            }
        }
        self.active_style_animations = keep;
        changed
    }

    /// Advance all active animations and transitions by `delta_ms`.
    ///
    /// Returns a Vec of `(node_id, Vec<Declaration>)` — style overrides to
    /// apply on top of computed styles before the next relayout.
    /// Returns `true` if any animation is still running (relayout needed).
    pub fn advance_animations(
        &mut self,
        delta_ms: u64,
        keyframe_sets: &[KeyframeSet],
        // Without values of animations.
        styles: &[crate::style::ComputedStyle],
    ) -> (bool, Vec<(NodeId, Vec<Declaration>)>) {
        let mut overrides: Vec<(NodeId, Vec<Declaration>)> = Vec::new();
        let mut any_active = false;
        let mut ended = false;

        // ── Keyframe animations ──────────────────────────────────────────────
        let mut events = Vec::new();
        let completed = &mut self.completed_animations;
        self.active_animations.retain_mut(|anim| {
            let Some(kf) = keyframe_sets.iter().find(|k| k.name == anim.keyframe_name) else {
                // A missing @keyframes rule must not keep the browser awake.
                // A new stylesheet will re-register the animation on restyle.
                return false;
            };
            let duration = u64::from(anim.duration_ms);
            if duration == 0 {
                return false;
            }
            anim.elapsed_ms = anim.elapsed_ms.saturating_add(delta_ms);
            let delay = u64::from(anim.delay_ms);
            if anim.elapsed_ms < delay && !anim.fill_backwards {
                return true;
            }
            let elapsed = anim.elapsed_ms.saturating_sub(delay);
            let iterations = u64::from(anim.iteration_count);
            let finished = iterations > 0 && elapsed >= duration * iterations;
            // A tick can cross the delay and several iteration boundaries.
            // Sample the *end* of the last iteration at a finite endpoint.
            let (iteration, progress) = if finished {
                (iterations - 1, 1000)
            } else {
                (elapsed / duration, ((elapsed % duration) * 1000 / duration) as i32)
            };
            if anim.elapsed_ms >= delay {
                let name = &anim.keyframe_name;
                if !core::mem::replace(&mut anim.started, true) {
                    events.push((anim.node_id, "animationstart", name.clone(), 0));
                } else if iteration as u32 != anim.current_iteration {
                    events.push((anim.node_id, "animationiteration", name.clone(), duration * iteration));
                }
                if finished {
                    events.push((anim.node_id, "animationend", name.clone(), duration * iterations));
                }
            }
            anim.current_iteration = iteration as u32;
            let reverse = anim.reverse ^ (anim.alternate && iteration % 2 == 1);
            let t = if reverse { 1000 - progress } else { progress };
            let decls = if finished && !anim.fill_forwards {
                // An empty override asks the renderer to restore base style.
                Vec::new()
            } else {
                keyframes::values(kf, anim.node_id, styles, anim.timing, t)
            };
            ended |= finished;
            if finished {
                completed.push((anim.node_id, anim.keyframe_name.clone(), decls.clone()));
            }
            if finished || !decls.is_empty() {
                overrides.push((anim.node_id, decls));
            }
            !finished
        });
        any_active |= !self.active_animations.is_empty();

        // ── CSS transitions ──────────────────────────────────────────────────
        let transitions = core::mem::take(&mut self.active_transitions);
        let mut keep_transitions = Vec::new();
        for mut tr in transitions {
            tr.elapsed_ms += delta_ms;
            let elapsed = tr.elapsed_ms.saturating_sub(tr.delay_ms as u64);
            let t_raw = if tr.elapsed_ms < u64::from(tr.delay_ms) { 0 } else {
                if tr.duration_ms == 0 { 1000 } else { ((elapsed * 1000) / u64::from(tr.duration_ms)).min(1000) as i32 }
            };
            let t = apply_timing(tr.timing, t_raw).clamp(0, 1000);
            let mut report = |event, elapsed| events.push((tr.node_id, event, style_events::css_name(&tr.to_decl.property), elapsed));
            if tr.elapsed_ms >= u64::from(tr.delay_ms) && !core::mem::replace(&mut tr.started, true) {
                report("transitionstart", 0);
            }
            if t_raw >= 1000 {
                report("transitionend", u64::from(tr.duration_ms));
            }

            let decl = keyframes::between(tr.from_decl.as_ref().unwrap_or(&tr.to_decl), &tr.to_decl, t, None);
            if let Some(d) = decl {
                overrides.push((tr.node_id, vec![d]));
            }

            if t_raw < 1000 {
                any_active = true;
                keep_transitions.push(tr);
            } else {
                ended = true;
            }
        }
        self.active_transitions = keep_transitions;
        for (node, event, name, elapsed) in events {
            self.note_style_event(node, event, || name, elapsed);
        }
        self.animation_ended = ended;

        (any_active, overrides)
    }
}

/// Linear interpolation for i32 fixed-point values.
#[inline]
pub(super) fn lerp_i32(a: i32, b: i32, t: i32) -> i32 {
    (i64::from(a) + (i64::from(b) - i64::from(a)) * i64::from(t) / 1000) as i32
}

/// Per-channel linear interpolation for packed ARGB colors.
pub(super) fn lerp_color(a: u32, b: u32, t: i32) -> u32 {
    let la = [
        (a >> 24) & 0xFF,
        (a >> 16) & 0xFF,
        (a >> 8) & 0xFF,
        a & 0xFF,
    ];
    let lb = [
        (b >> 24) & 0xFF,
        (b >> 16) & 0xFF,
        (b >> 8) & 0xFF,
        b & 0xFF,
    ];
    let mut out = 0u32;
    for i in 0..4 {
        let v = lerp_i32(la[i] as i32 * 100, lb[i] as i32 * 100, t) / 100;
        out = (out << 8) | (v.clamp(0, 255) as u32);
    }
    out
}

#[derive(Clone, Copy)]
pub(super) struct TransformParts {
    tx: i32,
    ty: i32,
    tx_pct: i32,
    ty_pct: i32,
    sx: i32,
    sy: i32,
    rotate: i32,
}

impl TransformParts {
    fn identity() -> Self {
        Self {
            tx: 0,
            ty: 0,
            tx_pct: 0,
            ty_pct: 0,
            sx: 1000,
            sy: 1000,
            rotate: 0,
        }
    }
}

pub(super) fn interpolate_transform_value(from: &str, to: &str, t: i32) -> Option<String> {
    let a = parse_transform_parts(from)?;
    let b = parse_transform_parts(to)?;
    let tx = lerp_i32(a.tx, b.tx, t);
    let ty = lerp_i32(a.ty, b.ty, t);
    let tx_pct = lerp_i32(a.tx_pct, b.tx_pct, t);
    let ty_pct = lerp_i32(a.ty_pct, b.ty_pct, t);
    let sx = lerp_i32(a.sx, b.sx, t).max(1);
    let sy = lerp_i32(a.sy, b.sy, t).max(1);
    let rotate = lerp_i32(a.rotate, b.rotate, t);
    Some(format!(
        "translate({}px, {}px) translate({}%, {}%) scale({}, {}) rotate({}deg)",
        tx / 100,
        ty / 100,
        tx_pct / 100,
        ty_pct / 100,
        sx as f32 / 1000.0,
        sy as f32 / 1000.0,
        rotate as f32 / 100.0
    ))
}

/// Whether a transform leaves its element where it is.
pub(crate) fn is_transform(text: &str) -> bool {
    parse_transform_parts(text).is_some()
}

pub(crate) fn stays_in_place(transform: &str) -> bool {
    parse_transform_parts(transform).is_some_and(|parts| {
        (parts.tx, parts.ty, parts.tx_pct, parts.ty_pct) == (0, 0, 0, 0)
            && parts.sx.abs() <= 2000 && parts.sy.abs() <= 2000
    })
}

pub(super) fn parse_transform_parts(s: &str) -> Option<TransformParts> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return Some(TransformParts::identity());
    }

    let mut out = TransformParts::identity();
    let mut pos = 0usize;
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }

        let name_start = pos;
        while pos < bytes.len() && bytes[pos] != b'(' && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let name = core::str::from_utf8(&bytes[name_start..pos]).ok()?;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= bytes.len() || bytes[pos] != b'(' {
            return None;
        }
        pos += 1;
        let args_start = pos;
        let mut depth = 1u32;
        while pos < bytes.len() && depth > 0 {
            match bytes[pos] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            pos += 1;
        }
        if depth != 0 {
            return None;
        }
        let args = core::str::from_utf8(&bytes[args_start..pos.saturating_sub(1)]).ok()?;
        let parts: Vec<&str> = if args.contains(',') {
            args.split(',').map(str::trim).collect()
        } else {
            args.split_whitespace().collect()
        };
        match name.to_ascii_lowercase().as_str() {
            "translate" | "translate3d" => {
                if let Some(x) = parts.first() {
                    let (px, pct) = parse_transform_length_component(x)?;
                    out.tx += px;
                    out.tx_pct += pct;
                }
                if let Some(y) = parts.get(1) {
                    let (px, pct) = parse_transform_length_component(y)?;
                    out.ty += px;
                    out.ty_pct += pct;
                }
            }
            "translatex" => {
                let (px, pct) =
                    parse_transform_length_component(parts.first().copied().unwrap_or("0"))?;
                out.tx += px;
                out.tx_pct += pct;
            }
            "translatey" => {
                let (px, pct) =
                    parse_transform_length_component(parts.first().copied().unwrap_or("0"))?;
                out.ty += px;
                out.ty_pct += pct;
            }
            "scale" => {
                let sx = parse_scale_component(parts.first().copied().unwrap_or("1"))?;
                let sy = if let Some(v) = parts.get(1) {
                    parse_scale_component(v)?
                } else {
                    sx
                };
                out.sx = out.sx * sx / 1000;
                out.sy = out.sy * sy / 1000;
            }
            "scalex" => {
                out.sx =
                    out.sx * parse_scale_component(parts.first().copied().unwrap_or("1"))? / 1000
            }
            "scaley" => {
                out.sy =
                    out.sy * parse_scale_component(parts.first().copied().unwrap_or("1"))? / 1000
            }
            "rotate" | "rotatez" => {
                out.rotate += parse_angle_component(parts.first().copied().unwrap_or("0"))?;
            }
            _ => return None,
        }
    }
    Some(out)
}

pub(super) fn parse_transform_length_component(s: &str) -> Option<(i32, i32)> {
    let s = s.trim();
    if s == "0" || s == "+0" || s == "-0" {
        return Some((0, 0));
    }
    if let Some(v) = s.strip_suffix('%') {
        return Some((0, (v.trim().parse::<f32>().ok()? * 100.0) as i32));
    }
    let number = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix("rem"))
        .or_else(|| s.strip_suffix("em"))
        .unwrap_or(s)
        .trim()
        .parse::<f32>()
        .ok()?;
    Some(((number * 100.0) as i32, 0))
}

pub(super) fn parse_scale_component(s: &str) -> Option<i32> {
    Some((s.trim().parse::<f32>().ok()? * 1000.0) as i32)
}

pub(super) fn parse_angle_component(s: &str) -> Option<i32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("deg") {
        Some((v.trim().parse::<f32>().ok()? * 100.0) as i32)
    } else if let Some(v) = s.strip_suffix("turn") {
        Some((v.trim().parse::<f32>().ok()? * 36000.0) as i32)
    } else if let Some(v) = s.strip_suffix("rad") {
        Some((v.trim().parse::<f32>().ok()? * 18000.0 / core::f32::consts::PI) as i32)
    } else {
        Some((s.parse::<f32>().ok()? * 100.0) as i32)
    }
}

/// Properties that are commonly animatable via CSS transitions.
/// When `transition-property: all` is used, we check these.
pub(super) const ANIMATABLE_PROPERTIES: &[Property] = &[
    Property::Opacity,
    Property::Color,
    Property::BackgroundColor,
    Property::BorderColor,
    Property::Width,
    Property::Height,
    Property::MaxWidth,
    Property::MaxHeight,
    Property::MinWidth,
    Property::MinHeight,
    Property::MarginTop,
    Property::MarginRight,
    Property::MarginBottom,
    Property::MarginLeft,
    Property::PaddingTop,
    Property::PaddingRight,
    Property::PaddingBottom,
    Property::PaddingLeft,
    Property::BorderWidth,
    Property::BorderRadius,
    Property::FontSize,
    Property::LineHeight,
    Property::Top,
    Property::Right,
    Property::Bottom,
    Property::Left,
    Property::FlexGrow,
    Property::FlexShrink,
    Property::LetterSpacing,
    Property::WordSpacing,
    Property::TextIndent,
    Property::RowGap,
    Property::ColumnGap,
    Property::Order,
    Property::ZIndex,
    Property::Transform,
    Property::Visibility,
];

/// A size that depends on its container, as hundredths of px and percent.
pub(super) fn relative_size((px, percent): (i32, i32)) -> CssValue {
    if px == 0 { CssValue::Percentage(percent) } else { CssValue::Calc(px, percent) }
}

/// Extract a `Declaration` from a `ComputedStyle` for a given `Property`.
///
/// Returns `None` for properties we don't track / can't interpolate.
pub(super) fn computed_style_to_decl(
    s: &crate::style::ComputedStyle,
    prop: &Property,
) -> Option<crate::css::Declaration> {
    let value = match prop {
        Property::Opacity => CssValue::Number((s.opacity * 100 + 127) / 255),
        Property::Color => CssValue::Color(s.color),
        Property::BackgroundColor => CssValue::Color(s.background_color),
        Property::BorderColor => CssValue::Color(s.border_color),
        Property::Width => match s.width {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Height => match s.height {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::MaxWidth => match s.max_width {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::MaxHeight => match (s.max_height, s.mixed.max_height_calc) {
            (Some(v), _) => CssValue::Length(v * 100, Unit::Px),
            (None, Some(calc)) => relative_size(calc),
            (None, None) => return None,
        },
        Property::MinWidth => CssValue::Length(s.min_width * 100, Unit::Px),
        Property::MinHeight => match s.mixed.min_height_calc {
            Some(calc) => relative_size(calc),
            None => CssValue::Length(s.min_height * 100, Unit::Px),
        },
        Property::MarginTop => CssValue::Length(s.margin_top * 100, Unit::Px),
        Property::MarginRight => CssValue::Length(s.margin_right * 100, Unit::Px),
        Property::MarginBottom => CssValue::Length(s.margin_bottom * 100, Unit::Px),
        Property::MarginLeft => CssValue::Length(s.margin_left * 100, Unit::Px),
        Property::PaddingTop => CssValue::Length(s.padding_top * 100, Unit::Px),
        Property::PaddingRight => CssValue::Length(s.padding_right * 100, Unit::Px),
        Property::PaddingBottom => CssValue::Length(s.padding_bottom * 100, Unit::Px),
        Property::PaddingLeft => CssValue::Length(s.padding_left * 100, Unit::Px),
        Property::BorderWidth => CssValue::Length(s.border_top.width * 100, Unit::Px),
        Property::BorderRadius => CssValue::Length(s.border_radius * 100, Unit::Px),
        Property::FontSize => CssValue::Length(s.font_size.in_hundredths(), Unit::Px),
        Property::LineHeight => CssValue::Length(s.line_height * 100, Unit::Px),
        Property::Top => match s.top {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Right => match s.right_offset {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Bottom => match s.bottom_offset {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::Left => match s.left_offset {
            Some(v) => CssValue::Length(v * 100, Unit::Px),
            None => return None,
        },
        Property::FlexGrow => CssValue::Number(s.flex_grow),
        Property::FlexShrink => CssValue::Number(s.flex_shrink),
        Property::LetterSpacing => CssValue::Length(s.letter_spacing, Unit::Px),
        Property::WordSpacing => CssValue::Length(s.word_spacing * 100, Unit::Px),
        Property::TextIndent => CssValue::Length(s.text_indent * 100, Unit::Px),
        Property::RowGap => CssValue::Length(s.row_gap * 100, Unit::Px),
        Property::ColumnGap => CssValue::Length(s.column_gap * 100, Unit::Px),
        Property::Order => CssValue::Number(s.order),
        Property::Visibility => CssValue::Keyword(String::from(match s.visibility {
            crate::style::Visibility::Visible => "visible",
            crate::style::Visibility::Hidden => "hidden",
            crate::style::Visibility::Collapse => "collapse",
        })),
        Property::ZIndex => CssValue::Number(s.z_index),
        Property::Transform => CssValue::Keyword(format!(
            "translate({}px, {}px) translate({}%, {}%) scale({}, {}) rotate({}deg)",
            s.effects.transform_tx,
            s.effects.transform_ty,
            s.effects.transform_tx_pct / 100,
            s.effects.transform_ty_pct / 100,
            s.effects.transform_sx as f32 / 1000.0,
            s.effects.transform_sy as f32 / 1000.0,
            s.effects.transform_rotate as f32 / 100.0
        )),
        _ => return None,
    };
    Some(crate::css::Declaration {
        property: prop.clone(),
        value,
        important: false,
    })
}
