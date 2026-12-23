//! Paint-only keyframes. A frame either reuses the entire box tree or
//! goes through ordinary layout. Never mix old geometry with new dimensions.
use super::{
    css::{CssValue, Declaration, Property},
    LayoutBox, WebView,
};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

#[derive(Default)]
struct Paint {
    opacity: Option<i32>,
    background: Option<u32>,
    matched: bool,
    visibility_changed: bool,
}

impl Paint {
    fn set(&mut self, property: &Property, value: &CssValue) -> bool {
        match (property, value) {
            (Property::Opacity, CssValue::Number(v)) => {
                self.opacity = Some((*v).clamp(0, 100) * 255 / 100)
            }
            (Property::BackgroundColor, CssValue::Color(c)) => self.background = Some(*c),
            _ => return false,
        }
        true
    }
}

impl WebView {
    // Style writes from requestAnimationFrame and Element.animate use the
    // same batched paint path as keyframes. Keep the underlying cascade
    // cache in sync so an unrelated resize cannot reset the last JS frame.
    pub(super) fn paint_script_frame(&mut self, mutations: &[super::js::DomMutation]) -> bool {
        let mut updates = BTreeMap::<usize, Paint>::new();
        for mutation in mutations {
            let super::js::DomMutation::SetStyleProperty {
                node_id,
                property,
                value,
            } = mutation
            else {
                return false;
            };
            let Ok(id) = usize::try_from(*node_id) else {
                return false;
            };
            let property = match property.as_str() {
                "opacity" => Property::Opacity,
                "background-color" => Property::BackgroundColor,
                _ => return false,
            };
            let value = super::css::parse_value(&property, value);
            if !updates.entry(id).or_default().set(&property, &value) {
                return false;
            }
        }
        if !self.patch_frame(&mut updates) {
            return false;
        }
        for (id, paint) in updates {
            if let Some(style) = alloc::sync::Arc::make_mut(&mut self.resolved_styles_cache).get_mut(id) {
                if let Some(opacity) = paint.opacity {
                    style.opacity = opacity;
                }
                if let Some(color) = paint.background {
                    style.background_color = color;
                }
            }
        }
        true
    }

    /// The part of a frame that can show. A spinner in a hidden player turns
    /// forever, and each of its frames would lay out the whole page. Frames
    /// that move other content count, and so does the end of an animation.
    pub(super) fn seen_animations(&self, frame: &[(usize, Vec<Declaration>)]) -> Vec<(usize, Vec<Declaration>)> {
        let quiet = |declarations: &[Declaration]| !declarations.is_empty()
            && declarations.iter().all(|declaration| match (&declaration.property, &declaration.value) {
                (Property::Opacity | Property::BackgroundColor | Property::Color | Property::BorderColor, _) => true,
                (Property::Transform, CssValue::Keyword(text)) => super::js::stays_in_place(text),
                _ => false,
            });
        let (Some(root), Some(dom)) = (self.layout_root.as_ref(), self.dom()) else { return frame.to_vec() };
        if self.js_runtime.animation_ended
            || self.inline_sheets_dirty || self.keyframes_dirty
            || !self.js_runtime.mutations.is_empty()
            || self.resolved_styles_cache.len() != dom.nodes.len()
            || !frame.iter().any(|(_, declarations)| quiet(declarations))
        {
            return frame.to_vec();
        }
        let hidden = |id: usize| {
            let mut at = Some(id);
            while let Some(node) = at {
                let Some(style) = self.resolved_styles_cache.get(node) else { return false };
                if matches!(style.display, super::style::Display::None) {
                    return true;
                }
                at = dom.nodes[node].parent;
            }
            false
        };
        let mut seen: Vec<_> = frame.iter()
            .filter(|(id, declarations)| !quiet(declarations) || !hidden(*id))
            .cloned()
            .collect();
        if seen.iter().any(|(_, declarations)| quiet(declarations)) {
            // Whether each animated element with a box is near the viewport.
            let mut boxes: BTreeMap<usize, bool> = BTreeMap::new();
            let animated = seen.iter().map(|(id, _)| *id).collect();
            self.locate(root, 0, false, &animated, &mut boxes);
            seen.retain(|(id, declarations)| !quiet(declarations) || boxes.get(id) != Some(&false));
        }
        seen
    }

    fn locate(&self, bx: &LayoutBox, parent_y: i32, unsure: bool, animated: &BTreeSet<usize>, boxes: &mut BTreeMap<usize, bool>) {
        let y = parent_y.saturating_add(bx.y);
        // The position of these on the screen depends on more than the flow.
        let unsure = unsure || bx.is_fixed || bx.is_sticky;
        if let Some(id) = bx.node_id.filter(|id| animated.contains(id)) {
            let above = bx.subtree_top.min(0).saturating_neg();
            let below = bx.subtree_bottom.max(bx.height).max(1);
            // Turned or enlarged content reaches beyond its box.
            let reach = above.saturating_add(below).max(bx.width);
            let near = unsure || bx.subtree_has_viewport_positioned || self.y_range_intersects_viewport(
                y.saturating_sub(above).saturating_sub(reach),
                above.saturating_add(below).saturating_add(reach.saturating_mul(2)),
            );
            *boxes.entry(id).or_default() |= near;
        }
        let unsure = unsure || (bx.node_id.is_none_or(|id| !animated.contains(&id))
            && (bx.transform_rotate != 0 || bx.transform_sx != 1000 || bx.transform_sy != 1000));
        for child in &bx.children {
            self.locate(child, y.saturating_sub(bx.scroll_top), unsure, animated, boxes);
        }
    }

    pub(super) fn paint_animation_frame(&mut self, frame: &[(usize, Vec<Declaration>)]) -> bool {
        let mut updates = BTreeMap::<usize, Paint>::new();
        for (id, declarations) in frame {
            // Empty means restoring the underlying (possibly inherited) style.
            if declarations.is_empty() {
                return false;
            }
            let update = updates.entry(*id).or_default();
            for decl in declarations {
                if !update.set(&decl.property, &decl.value) {
                    return false;
                }
            }
        }
        self.patch_frame(&mut updates)
    }

    fn patch_frame(&mut self, updates: &mut BTreeMap<usize, Paint>) -> bool {
        if self.inline_sheets_dirty || self.keyframes_dirty || !self.js_runtime.mutations.is_empty()
        {
            return false;
        }
        let Some(root) = self.layout_root.as_mut() else {
            return false;
        };
        // A single walk handles all animated nodes, including multiple
        // fragments of the same element. Use subtree bounds for opacity.
        let mut ranges = Vec::new();
        if !apply(root, 0, false, updates, &mut ranges) || updates.values().any(|u| !u.matched) {
            return false;
        }
        // Two animations at opposite ends must not invalidate every tile
        // in between. Merge overlaps before the renderer searches by row.
        ranges.sort_unstable();
        ranges.dedup_by(|next, prev| {
            if next.0 <= prev.1 {
                prev.1 = prev.1.max(next.1);
                true
            } else {
                false
            }
        });
        if updates.values().any(|paint| paint.visibility_changed) {
            self.renderer.sync_control_opacity(root);
        }
        self.renderer.refresh_paint_ranges(root, &ranges);
        if ranges
            .iter()
            .any(|&(y, bottom)| self.y_range_intersects_viewport(y, bottom.saturating_sub(y)))
        {
            self.pending_tiles = true;
        }
        true
    }
}

fn apply(
    bx: &mut LayoutBox,
    parent_y: i32,
    rotated_parent: bool,
    updates: &mut BTreeMap<usize, Paint>,
    ranges: &mut Vec<(i32, i32)>,
) -> bool {
    let y = parent_y.saturating_add(bx.y);
    if let Some(update) = bx.node_id.and_then(|id| updates.get_mut(&id)) {
        // Viewport-positioned descendants and scaled / rotated content
        // extend outside the ordinary document-space dirty band.
        if bx.is_fixed
            || bx.is_sticky
            || bx.subtree_has_viewport_positioned
            || rotated_parent
            || bx.subtree_has_rotation
            || bx.transform_sx != 1000
            || bx.transform_sy != 1000
            || !bx.box_shadows.is_empty()
        {
            return false;
        }
        update.matched = true;
        let opacity = update.opacity.unwrap_or(bx.opacity);
        let background = update.background.unwrap_or(bx.bg_color);
        if bx.opacity != opacity || bx.bg_color != background {
            update.visibility_changed |= (bx.opacity <= 0) != (opacity <= 0);
            bx.opacity = opacity;
            bx.bg_color = background;
            // Opacity animations create a stacking context for their duration.
            bx.creates_stacking_context |= update.opacity.is_some();
            ranges.push((
                y.saturating_add(bx.subtree_top.min(0)),
                y.saturating_add(bx.subtree_bottom.max(bx.height).max(1)),
            ));
        }
    }
    for child in &mut bx.children {
        if !apply(child, y, rotated_parent || bx.transform_rotate != 0, updates, ranges) {
            return false;
        }
    }
    true
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    fn node(view: &WebView, id: &str) -> usize {
        let dom = view.dom().unwrap();
        (0..dom.nodes.len())
            .find(|&n| dom.attr(n, "id") == Some(id))
            .unwrap()
    }

    fn box_for(bx: &LayoutBox, node: usize) -> Option<&LayoutBox> {
        if bx.node_id == Some(node) {
            return Some(bx);
        }
        bx.children.iter().find_map(|child| box_for(child, node))
    }

    fn opacity(view: &WebView) -> i32 {
        box_for(view.layout_root_ref().unwrap(), node(view, "box"))
            .unwrap()
            .opacity
    }

    fn page(animation: &str) -> WebView {
        let mut view = WebView::new(240, 160);
        view.set_html_no_js(&format!("<style>@keyframes lights {{ from {{ opacity: 0; }} to {{ opacity: 1; }} }} #box {{ width:100px;height:60px;background-color:red; animation:{animation}; }}</style><div id='box'></div>"));
        view
    }

    fn pixel(view: &mut WebView, id: &str) -> u32 {
        let (x, y, w, h) = view.node_bounds(node(view, id)).unwrap();
        let width = view.viewport_width as usize;
        let height = view.viewport_height as usize;
        let mut pixels = vec![0; width * height];
        view.render_viewport_at(0);
        view.snapshot_viewport_pixels(&mut pixels, width, height, 0);
        pixels[(y + h / 2) as usize * width + (x + w / 2) as usize]
    }

    fn layouts(view: &mut WebView, ticks: usize) -> u64 {
        let before = view.layout_passes;
        for _ in 0..ticks {
            view.tick_visual_only(16);
        }
        view.layout_passes - before
    }

    #[test]
    fn a_spinner_that_does_not_show_costs_no_layout() {
        let css = "@keyframes spin { to { transform: rotate(360deg) } } @keyframes grow { to { width: 90px } }
            @keyframes slide { from { transform: translateY(-3000px) } to { transform: none } }
            i { display: block; width: 40px; height: 40px; background: red; animation: spin 1s linear infinite }";
        let page = |body: &str| {
            let mut view = WebView::new(240, 160);
            view.set_html_no_js(&format!("<style>{css}</style>{body}"));
            view.tick_visual_only(16);
            view
        };
        assert_eq!(layouts(&mut page("<div style='display:none'><i></i></div>"), 5), 0);
        assert_eq!(layouts(&mut page("<div style='height:3000px'></div><i></i>"), 5), 0);
        for body in [
            "<i></i>",
            "<div style='height:3000px'></div><i style='position:fixed;top:0'></i>",
            "<div style='height:3000px'></div><i style='animation-name:grow'></i>",
            "<div style='height:3000px'></div><i style='animation-name:slide'></i>",
        ] {
            assert_eq!(layouts(&mut page(body), 5), 5, "{body}");
        }
        // The end has to reach the page, wherever the element is.
        let mut view = page("<div style='height:3000px'></div><i style='animation:spin 100ms forwards'></i>");
        assert_eq!(layouts(&mut view, 20), 1);
    }

    #[test]
    fn interrupted_control_fade_ends_at_the_new_opacity() {
        let mut view = WebView::new(240, 160);
        view.set_html_no_js(r#"<style>
            #box {width:100px;height:60px;background-color:red;
                transition:opacity .6s linear;opacity:0}
            .show #box {opacity:1}
        </style><div id="player"><div id="box"></div></div>"#);
        view.execute_js(&["document.getElementById('player').classList.add('show')".into()]);
        view.relayout();
        view.tick_visual_only(300);
        let half = opacity(&view);
        assert!((120..=135).contains(&half), "half={half}");
        view.execute_js(&["document.getElementById('player').classList.remove('show')".into()]);
        view.relayout();
        view.tick_visual_only(100);
        assert!(opacity(&view) < half);
        view.tick_visual_only(600);
        assert_eq!(opacity(&view), 0);
    }

    #[test]
    fn paint_frames_update_pixels_without_rebuilding_sibling_boxes() {
        let mut view = page("lights 1s linear infinite alternate");
        let retained = view.layout_root_ref().unwrap().children.as_ptr();
        view.tick_visual_only(250);
        let first = pixel(&mut view, "box");
        assert_eq!(opacity(&view), 63);
        view.tick_visual_only(500);
        assert_eq!(opacity(&view), 191);
        assert_ne!(first, pixel(&mut view, "box"));
        assert_eq!(retained, view.layout_root_ref().unwrap().children.as_ptr());
        // Skip a whole boundary. The first sampled frame of the reverse
        // iteration must already use the reversed direction.
        view.tick_visual_only(500);
        assert_eq!(opacity(&view), 191);
    }

    #[test]
    fn delay_direction_completion_and_fill_survive_restyle() {
        let mut view = page("lights 1s linear 200ms 2 alternate-reverse both");
        view.tick_visual_only(100);
        assert_eq!(opacity(&view), 255);
        view.tick_visual_only(350);
        assert_eq!(opacity(&view), 191);
        view.tick_visual_only(1750);
        assert_eq!(opacity(&view), 255);
        assert!(view.js_runtime.active_animations.is_empty());
        view.relayout();
        assert_eq!(opacity(&view), 255);
        assert!(view.js_runtime.active_animations.is_empty());

        let mut view = page("lights 1s linear reverse forwards");
        view.tick_visual_only(1100);
        assert_eq!(opacity(&view), 0);
        view.relayout();
        assert_eq!(opacity(&view), 0);

        let mut view = page("lights 1s linear reverse");
        view.tick_visual_only(500);
        assert_eq!(opacity(&view), 127);
        view.tick_visual_only(500);
        assert_eq!(opacity(&view), 255);
        assert!(view.js_runtime.active_animations.is_empty());
    }

    #[test]
    fn cancel_sibling_frame_and_self_interval() {
        let mut view = WebView::new_headless(240, 160);
        view.set_html(
            "<script>
            var calls=0;
            var once=setInterval(function(){calls++;clearInterval(once);},5);
            requestAnimationFrame(function(){calls++;cancelAnimationFrame(later);});
            var later=requestAnimationFrame(function(){calls+=100;});
            var abandoned=setTimeout(function(){calls+=1000;},12);
        </script>",
        );
        view.eval_js_for_devtools("clearTimeout(abandoned)");
        for _ in 0..3 {
            view.tick(16);
        }
        assert_eq!(view.js_runtime.eval("calls").to_number(), 2.);
        assert!(!view.has_timers());
    }

    #[test]
    fn concurrent_views_do_not_share_dom_targets_or_viewport() {
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for i in 1..=4 {
                let barrier = &start;
                scope.spawn(move || {
                    let mut view = WebView::new(i * 100, 160);
                    barrier.wait();
                    view.set_html(&format!(
                        r#"
                        <div id="box" style="width: 50vw; height: 12px"></div>
                        <script>
                            var box=document.getElementById("box");
                            var frames=0;
                            function step() {{
                                box.style.setProperty("opacity","0.{i}");
                                if (++frames < 12) requestAnimationFrame(step);
                            }}
                            requestAnimationFrame(step);
                        </script>
                    "#
                    ));
                    for _ in 0..12 {
                        view.tick(16);
                    }
                    view.relayout();
                    assert_eq!(
                        view.node_bounds(node(&view, "box")).unwrap().2,
                        i as i32 * 50
                    );
                    assert_eq!(opacity(&view), i as i32 * 255 / 10);
                    let style = view
                        .dom()
                        .unwrap()
                        .attr(node(&view, "box"), "style")
                        .unwrap();
                    assert_eq!(style.matches("opacity").count(), 1);
                });
            }
        });
    }

    #[test]
    fn virtual_element_replacement_and_removal_reach_layout() {
        let mut view = WebView::new(240, 160);
        view.set_html(
            r#"<style>#box {opacity:0.2}</style><div id="root"></div>
                     <script>
                     var e=document.createElement("div");
                     e.id="box";
                     e.style.width="120px"; e.style.height="60px";
                     document.getElementById("root").appendChild(e);
                     requestAnimationFrame(function(){
                         e.style.setProperty("opacity","80%");
                         requestAnimationFrame(function(){ e.style.removeProperty("opacity"); });
                     });
                     </script>"#,
        );
        view.tick(16);
        assert_eq!(opacity(&view), 204);
        view.tick(16);
        assert_eq!(opacity(&view), 51);
    }

    #[test]
    fn offline_fixture_animates_both_tracks_through_worker_state() {
        let mut view = WebView::new(800, 600);
        view.set_html(include_str!("../../../tests/browser/frames.html"));
        let mut samples = Vec::new();
        for n in 1..=60 {
            let mut work = view.take_js_execution_state().unwrap();
            assert_eq!(work.run_timers_with_budget(16, 4), 1);
            view.finish_js_execution_state(work);
            view.tick_visual_only(16);
            if n == 5 || n == 55 {
                samples.push([pixel(&mut view, "css"), pixel(&mut view, "js")]);
            }
        }
        let style = view
            .dom()
            .unwrap()
            .attr(node(&view, "js"), "style")
            .unwrap();
        assert_eq!(style.matches("opacity").count(), 1, "{style}");
        let count = view.dom().unwrap().text_content(node(&view, "out"));
        assert!(count.contains("60"), "{count}");
        assert_ne!(samples[0][0], samples[1][0]);
        assert_ne!(samples[0][1], samples[1][1]);
    }
}
