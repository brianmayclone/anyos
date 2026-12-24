use super::*;

impl Renderer {
    fn emit_select_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        x: i32,
        y: i32,
        parent: &ui::View,
    ) {
        let node_id = bx.node_id.unwrap_or(0);
        let w = bx.width;
        let h = bx.height;
        // The page shows the list; the widget only takes the choice.
        let bg = 0;
        let fg = self.default_control_fg(bx);
        let use_listbox = bx.form.multiple || bx.form.size > 1;
        if let Some(fc) = self.find_control_mut(node_id, kind) {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            ctrl.set_color(bg);
            ctrl.set_text_color(fg);
            ctrl.set_enabled(!bx.form.disabled);
            let items = bx.form.options.as_deref().unwrap_or("");
            if fc.items != items {
                fc.items = String::from(items);
                let mut text = String::from(if bx.form.multiple { "multi:" } else { "" });
                text.push_str(items);
                ctrl.set_text(&text);
            }
            // Without a choice no row is marked.
            if !bx.form.multiple
                && ctrl.get_state() != bx.form.selected_index as u32
            {
                ctrl.set_state(bx.form.selected_index as u32);
            }
            Self::update_control_bounds(fc, x, y, w, h);
            return;
        }

        let items = bx.form.options.as_deref().unwrap_or("");
        let id = if use_listbox {
            let prefix = if bx.form.multiple { "multi:" } else { "" };
            let mut lb_items = String::from(prefix);
            lb_items.push_str(items);
            let lb = ui::ListBox::new(&lb_items);
            lb.set_position(x, y);
            lb.set_size(w as u32, h as u32);
            lb.set_color(bg);
            lb.set_text_color(fg);
            if !bx.form.multiple {
                lb.set_selected_index(bx.form.selected_index as u32);
            }
            lb.set_enabled(!bx.form.disabled);
            parent.add(&lb);
            lb.id()
        } else {
            let dd = ui::DropDown::new(items);
            dd.set_position(x, y);
            dd.set_size(w as u32, h as u32);
            dd.set_color(bg);
            dd.set_text_color(fg);
            if bx.form.selected_index >= 0 {
                dd.set_selected_index(bx.form.selected_index as u32);
            }
            dd.set_enabled(!bx.form.disabled);
            parent.add(&dd);
            dd.id()
        };

        self.watch_text(id);
        self.push_form_control(id, node_id, kind, x, y, w, h);
        if let Some(fc) = self.form_controls.last_mut() {
            fc.items = String::from(items);
        }
    }

    fn emit_range_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        x: i32,
        y: i32,
        parent: &ui::View,
    ) {
        let node_id = bx.node_id.unwrap_or(0);
        let w = bx.width;
        let h = bx.height;
        if bx.appearance_none {
            self.track_canvas_only_control(kind, node_id, x, y, w, h, Some(HitKind::Range(node_id)));
            return;
        }

        let accent = self.effective_accent_color(bx);
        if let Some(fc) = self.find_control_mut(node_id, kind) {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            ctrl.set_color(accent);
            ctrl.set_enabled(!bx.form.disabled);
            Self::update_control_bounds(fc, x, y, w, h);
            return;
        }

        let pct_i: u32 = bx
            .form
            .value
            .as_deref()
            .and_then(|s| {
                if s == "X" {
                    Some(100u32)
                } else {
                    s.parse::<u32>().ok().map(|v| v / 10)
                }
            })
            .unwrap_or(50);
        let slider = ui::Slider::new(pct_i);
        slider.set_position(x, y);
        slider.set_size(w as u32, h as u32);
        slider.set_color(accent);
        slider.set_enabled(!bx.form.disabled);
        parent.add(&slider);
        self.watch_text(slider.id());
        self.push_form_control(slider.id(), node_id, kind, x, y, w, h);
    }

    fn emit_color_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        x: i32,
        y: i32,
        parent: &ui::View,
    ) {
        let node_id = bx.node_id.unwrap_or(0);
        let w = bx.width;
        let h = bx.height;
        if bx.appearance_none {
            self.track_canvas_only_control(kind, node_id, x, y, w, h, Some(HitKind::ColorInput(node_id)));
            return;
        }

        if let Some(fc) = self.find_control_mut(node_id, kind) {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            Self::update_control_bounds(fc, x, y, w, h);
            return;
        }

        let cw = ui::ColorWell::new();
        cw.set_position(x, y);
        cw.set_size(w as u32, h as u32);
        let val = bx.form.value.as_deref().unwrap_or("#000000");
        let color = parse_color_value(val);
        cw.set_selected_color(color);
        if bx.form.disabled {
            cw.set_enabled(false);
        }
        parent.add(&cw);
        self.watch_text(cw.id());
        self.push_form_control(cw.id(), node_id, kind, x, y, w, h);
    }
}
