use super::*;

impl Renderer {
    fn emit_form_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        transparent: bool,
        x: i32,
        y: i32,
        parent: &ui::View,
        submit_cb: Option<ui::Callback>,
        submit_cb_ud: u64,
    ) {
        match kind {
            FormFieldKind::TextInput | FormFieldKind::Password => {
                self.emit_text_input_control(kind, bx, x, y, parent, submit_cb, submit_cb_ud);
            }
            FormFieldKind::Textarea => self.emit_textarea_control(kind, bx, x, y, parent),
            FormFieldKind::Number => {
                self.emit_number_control(kind, bx, x, y, parent, submit_cb, submit_cb_ud);
            }
            FormFieldKind::Date
            | FormFieldKind::Time
            | FormFieldKind::DatetimeLocal
            | FormFieldKind::Month
            | FormFieldKind::Week => self.emit_date_like_control(kind, bx, x, y, parent),
            // The page paints them, and a click arrives like any other.
            FormFieldKind::Checkbox | FormFieldKind::Radio => {
                self.track_canvas_only_control(kind, bx.node_id.unwrap_or(0), x, y, bx.width, bx.height, None);
            }
            FormFieldKind::Select => self.emit_select_control(kind, bx, x, y, parent),
            FormFieldKind::Range => self.emit_range_control(kind, bx, x, y, parent),
            FormFieldKind::Color => self.emit_color_control(kind, bx, x, y, parent),
            FormFieldKind::Submit | FormFieldKind::ButtonEl => {
                self.push_hit_only_control(kind, bx, x, y, HitKind::Submit(bx.node_id.unwrap_or(0)));
            }
            FormFieldKind::Reset => {
                self.push_hit_only_control(kind, bx, x, y, HitKind::Reset(bx.node_id.unwrap_or(0)));
            }
            FormFieldKind::Hidden => self.track_hidden_control(kind, bx, x, y),
            FormFieldKind::File => self.track_file_input_control(kind, bx, x, y),
            FormFieldKind::Progress | FormFieldKind::Meter => {}
        }

        self.sync_control_visibility(bx, kind, transparent);
    }

    // Widget surfaces are composited above the tiles. Match a fully
    // transparent subtree without recreating controls or losing values.
    fn sync_control_visibility(&mut self, bx: &LayoutBox, kind: FormFieldKind, transparent: bool) {
        if let Some(fc) = self.find_control_mut(bx.node_id.unwrap_or(0), kind) {
            if fc.control_id != 0 && fc.transparent != transparent {
                fc.transparent = transparent;
                if !fc.covered {
                    ui::Control::from_id(fc.control_id).set_visible(!transparent);
                }
            }
        }
    }

    /// Paint-only opacity transitions skip the usual widget walks.
    pub(crate) fn sync_control_opacity(&mut self, root: &LayoutBox) {
        fn visit(renderer: &mut Renderer, bx: &LayoutBox, transparent: bool) {
            let transparent = transparent || bx.opacity <= 0;
            if let Some(kind) = bx.form_field {
                renderer.sync_control_visibility(bx, kind, transparent);
            }
            for child in &bx.children {
                visit(renderer, child, transparent);
            }
        }
        if self.form_controls.iter().any(|fc| fc.control_id != 0) {
            visit(self, root, false);
        }
    }
}
