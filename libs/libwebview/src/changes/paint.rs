//! Changes that only need painting.
use super::*;

impl WebView {
    fn parse_opacity_value(value: &str) -> Option<i32> {
        let s = value.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(percent) = s.strip_suffix('%') {
            let p = percent.trim().parse::<i32>().ok()?;
            return Some(((p * 255) / 100).clamp(0, 255));
        }
        let f = s.parse::<f32>().ok()?;
        Some((f.clamp(0.0, 1.0) * 255.0) as i32)
    }

    fn apply_paint_only_mutation_to_layout(mutation: &js::DomMutation, root: &mut LayoutBox) {
        let js::DomMutation::SetStyleProperty {
            node_id,
            property,
            value,
        } = mutation
        else {
            return;
        };

        layout::change(root, |bx| bx.node_id == Some(*node_id as usize), |bx| {
            match property.trim().to_ascii_lowercase().as_str() {
                "color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.color = c;
                    }
                }
                "background" | "background-color" => {
                    if value.trim().eq_ignore_ascii_case("transparent") {
                        bx.bg_color = 0;
                    } else if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.bg_color = c;
                    }
                }
                "opacity" => {
                    if let Some(opacity) = Self::parse_opacity_value(value) {
                        bx.opacity = opacity;
                    }
                }
                "border-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_color = c;
                        bx.border_top_color = c;
                        bx.border_right_color = c;
                        bx.border_bottom_color = c;
                        bx.border_left_color = c;
                    }
                }
                "border-top-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_top_color = c;
                    }
                }
                "border-right-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_right_color = c;
                    }
                }
                "border-bottom-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_bottom_color = c;
                    }
                }
                "border-left-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.border_left_color = c;
                    }
                }
                "outline-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.effects.outline_color = c;
                    }
                }
                "text-decoration-color" => {
                    if let Some(c) = crate::css::try_parse_color_pub(value) {
                        bx.text_decoration_color = c;
                    }
                }
                _ => {}
            }
        });
    }

    pub(crate) fn apply_paint_only_mutations_to_layout(mutations: &[js::DomMutation], root: &mut LayoutBox) {
        for mutation in mutations {
            Self::apply_paint_only_mutation_to_layout(mutation, root);
        }
    }

    fn apply_form_state_mutation_to_layout(
        dom: &dom::Dom,
        mutation: &js::DomMutation,
        root: &mut LayoutBox,
    ) {
        let (node_id, name) = match mutation {
            js::DomMutation::SetAttribute { node_id, name, .. }
            | js::DomMutation::RemoveAttribute { node_id, name } => (*node_id, name.as_str()),
            _ => return,
        };
        let Ok(node_id) = usize::try_from(node_id) else {
            return;
        };
        if node_id >= dom.nodes.len() {
            return;
        }

        let attr = name.trim().to_ascii_lowercase();
        let select_update = if attr == "selected" && dom.tag(node_id) == Some(dom::Tag::Option) {
            Self::select_node_for_option(dom, node_id)
                .map(|select_id| (select_id, Self::selected_index_for_select(dom, select_id)))
        } else {
            None
        };
        let select = select_update.map(|(select_id, _)| select_id);
        layout::change(root, |bx| bx.node_id.is_some_and(|id| id == node_id || Some(id) == select),
            |bx| Self::apply_form_state_to_layout_box(dom, node_id, attr.as_str(), select_update, bx));
    }

    fn apply_form_state_to_layout_box(
        dom: &dom::Dom,
        node_id: usize,
        attr: &str,
        select_update: Option<(usize, i32)>,
        bx: &mut LayoutBox,
    ) {
        if bx.node_id == Some(node_id) {
            match attr {
                "value" => {
                    bx.form.value = dom.attr(node_id, "value").map(String::from);
                    if matches!(
                        bx.form_field,
                        Some(
                            FormFieldKind::TextInput
                                | FormFieldKind::Password
                                | FormFieldKind::Number
                                | FormFieldKind::File
                        )
                    ) {
                        bx.text = bx.form.value.clone();
                    }
                }
                "checked" => {
                    if matches!(
                        bx.form_field,
                        Some(FormFieldKind::Checkbox | FormFieldKind::Radio)
                    ) {
                        bx.form.checked = dom.attr(node_id, "checked").is_some();
                    }
                }
                _ => {}
            }
        }

        if let Some((select_id, selected_idx)) = select_update {
            if bx.node_id == Some(select_id) && bx.form_field == Some(FormFieldKind::Select) {
                bx.form.selected_index = selected_idx;
                if let Some(options) = bx.form.options.as_ref() {
                    bx.text = options
                        .split('|')
                        .nth(selected_idx.max(0) as usize)
                        .map(String::from);
                }
            }
        }
    }

    pub(crate) fn apply_form_state_mutations_to_layout(
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
        root: &mut LayoutBox,
    ) {
        for mutation in mutations {
            Self::apply_form_state_mutation_to_layout(dom, mutation, root);
        }
    }

    fn form_state_visual_node_id(dom: &dom::Dom, mutation: &js::DomMutation) -> Option<usize> {
        match mutation {
            js::DomMutation::SetAttribute { node_id, name, .. }
            | js::DomMutation::RemoveAttribute { node_id, name } => {
                let node_id = usize::try_from(*node_id).ok()?;
                if node_id >= dom.nodes.len() {
                    return None;
                }
                if name.eq_ignore_ascii_case("selected")
                    && dom.tag(node_id) == Some(dom::Tag::Option)
                {
                    Self::select_node_for_option(dom, node_id).or(Some(node_id))
                } else {
                    Some(node_id)
                }
            }
            _ => None,
        }
    }

    fn paint_mutation_visual_node_id(dom: &dom::Dom, mutation: &js::DomMutation) -> Option<usize> {
        match mutation {
            js::DomMutation::SetScrollTop { node_id, .. }
            | js::DomMutation::SetScrollLeft { node_id, .. } => usize::try_from(*node_id).ok(),
            js::DomMutation::SetStyleProperty { node_id, .. } => usize::try_from(*node_id).ok(),
            js::DomMutation::SetAttribute { .. } | js::DomMutation::RemoveAttribute { .. } => {
                Self::form_state_visual_node_id(dom, mutation)
            }
            _ => None,
        }
    }

    pub(crate) fn y_range_intersects_viewport(&self, y: i32, h: i32) -> bool {
        let viewport_top = self.scroll_state_y();
        let viewport_bottom = viewport_top + self.viewport_height.max(1) as i32;
        let margin = (self.viewport_height.max(1) as i32 / 4).clamp(96, 384);
        let y0 = y;
        let y1 = y.saturating_add(h.max(1));
        y0 < viewport_bottom + margin && y1 > viewport_top - margin
    }

    fn paint_mutation_y_range(
        &self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
    ) -> Option<(i32, i32)> {
        let mut y0 = i32::MAX;
        let mut y1 = i32::MIN;
        for mutation in mutations {
            let node_id = Self::paint_mutation_visual_node_id(dom, mutation)?;
            let (_, y, _, h) = self.node_bounds(node_id)?;
            y0 = y0.min(y);
            y1 = y1.max(y.saturating_add(h.max(1)));
        }
        if y0 == i32::MAX || y1 <= y0 {
            None
        } else {
            Some((y0, y1 - y0))
        }
    }

    pub(crate) fn refresh_paint_mutation_tiles(
        &mut self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
    ) -> bool {
        let Some((y, h)) = self.paint_mutation_y_range(dom, mutations) else {
            return false;
        };
        let Some(root) = self.layout_root.as_ref() else {
            return false;
        };
        self.renderer.refresh_paint_y_range(root, y, h);
        if self.y_range_intersects_viewport(y, h) {
            self.pending_tiles = true;
        }
        true
    }
}
