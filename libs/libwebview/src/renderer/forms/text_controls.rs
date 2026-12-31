use super::*;

impl Renderer {
    fn emit_text_input_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        x: i32,
        y: i32,
        parent: &ui::View,
        submit_cb: Option<ui::Callback>,
        submit_cb_ud: u64,
    ) {
        let node_id = bx.node_id.unwrap_or(0);
        // The page shows border and background.
        let bg = 0;
        let fg = self.default_control_fg(bx);
        let (x, w) = bx.text_editor_bounds(x);
        let h = bx.height;
        let font_size = form_control_font_size(bx);

        if let Some(fc) = self
            .form_controls
            .iter_mut()
            .find(|fc| fc.node_id == node_id && fc.kind == kind)
        {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            ctrl.set_color(bg);
            ctrl.set_text_color(fg);
            ctrl.set_font_size(font_size);
            ctrl.set_textfield_placeholder(shown_hint(bx).unwrap_or(""));
            if let Some(ref val) = bx.form.value {
                let mut buf = [0u8; 8];
                if ctrl.get_text(&mut buf) == 0 && !val.is_empty() {
                    ctrl.set_text(val);
                }
            }
            ctrl.set_enabled(!bx.form.disabled);
            fc.seen = true;
            fc.doc_x = x;
            fc.doc_y = y;
            fc.doc_w = w;
            fc.doc_h = h;
            return;
        }

        let mut captures_tab = false;
        let id = if let Some(ref suggestions) = bx.form.datalist {
            let atf = ui::AutoCompleteTextField::new();
            atf.set_position(x, y);
            atf.set_size(w as u32, h as u32);
            atf.set_color(bg);
            atf.set_text_color(fg);
            atf.set_font_size(font_size);
            atf.set_enabled(!bx.form.disabled);
            atf.set_suggestions(suggestions);
            if let Some(ph) = shown_hint(bx) {
                atf.set_placeholder(ph);
            }
            if let Some(ref val) = bx.form.value {
                atf.set_text(val);
            }
            if let Some(cb) = submit_cb {
                atf.on_submit_raw(cb, submit_cb_ud);
            }
            parent.add(&atf);
            atf.id()
        } else {
            let tf = ui::TextField::new();
            captures_tab = self.tab_navigation && tf.set_capture_tab(true);
            if kind == FormFieldKind::Password {
                tf.set_password_mode(true);
            }
            tf.set_position(x, y);
            tf.set_size(w as u32, h as u32);
            tf.set_color(bg);
            tf.set_text_color(fg);
            tf.set_font_size(font_size);
            tf.set_enabled(!bx.form.disabled);
            if let Some(ph) = shown_hint(bx) {
                tf.set_placeholder(ph);
            }
            if let Some(ref val) = bx.form.value {
                tf.set_text(val);
            }
            if let Some(cb) = submit_cb {
                tf.on_submit_raw(cb, submit_cb_ud);
            }
            parent.add(&tf);
            tf.id()
        };
        self.watch_text(id);

        self.form_controls.push(FormControl {
            captures_tab,
            control_id: id,
            node_id,
            kind,
            items: String::new(),
            seen: true,
            covered: false,
            transparent: false,
            doc_x: x,
            doc_y: y,
            doc_w: w,
            doc_h: h,
        });
    }

    fn emit_textarea_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        x: i32,
        y: i32,
        parent: &ui::View,
    ) {
        let node_id = bx.node_id.unwrap_or(0);
        // The page shows border and background.
        let bg = 0;
        let fg = self.default_control_fg(bx);
        let w = bx.width;
        let h = bx.height;
        let font_size = form_control_font_size(bx);

        if let Some(fc) = self
            .form_controls
            .iter_mut()
            .find(|fc| fc.node_id == node_id && fc.kind == kind)
        {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            ctrl.set_color(bg);
            ctrl.set_text_color(fg);
            ctrl.set_font_size(font_size);
            ctrl.set_enabled(!bx.form.disabled);
            fc.seen = true;
            fc.doc_x = x;
            fc.doc_y = y;
            fc.doc_w = w;
            fc.doc_h = h;
            return;
        }

        let ta = ui::TextArea::new();
        ta.set_position(x, y);
        ta.set_size(w as u32, h as u32);
        ta.set_color(bg);
        ta.set_text_color(fg);
        ta.set_font_size(font_size);
        if let Some(ref val) = bx.form.value {
            ta.set_text(val);
        }
        ta.set_enabled(!bx.form.disabled);
        parent.add(&ta);
        let id = ta.id();
        self.watch_text(id);

        self.form_controls.push(FormControl {
            captures_tab: false,
            control_id: id,
            node_id,
            kind,
            items: String::new(),
            seen: true,
            covered: false,
            transparent: false,
            doc_x: x,
            doc_y: y,
            doc_w: w,
            doc_h: h,
        });
    }

    /// Report what a user does in a text control to the embedder, which
    /// passes it on to `WebView::control_input`.
    fn watch_text(&self, id: u32) {
        let Some(callback) = self.submit_cb else { return };
        let control = ui::Control::from_id(id);
        for event in [ui::EVENT_FOCUS, ui::EVENT_BLUR, ui::EVENT_KEY, ui::EVENT_KEY_UP, ui::EVENT_CHANGE] {
            control.on_event_raw(event, callback, self.submit_cb_ud);
        }
    }

    fn emit_number_control(
        &mut self,
        kind: FormFieldKind,
        bx: &LayoutBox,
        x: i32,
        y: i32,
        parent: &ui::View,
        submit_cb: Option<ui::Callback>,
        submit_cb_ud: u64,
    ) {
        let node_id = bx.node_id.unwrap_or(0);
        let bg = 0;
        let fg = self.default_control_fg(bx);
        let (x, w) = bx.text_editor_bounds(x);
        let h = bx.height;
        let font_size = form_control_font_size(bx);

        if let Some(fc) = self
            .form_controls
            .iter_mut()
            .find(|fc| fc.node_id == node_id && fc.kind == kind)
        {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            ctrl.set_color(bg);
            ctrl.set_text_color(fg);
            ctrl.set_font_size(font_size);
            ctrl.set_enabled(!bx.form.disabled);
            fc.seen = true;
            fc.doc_x = x;
            fc.doc_y = y;
            fc.doc_w = w;
            fc.doc_h = h;
            return;
        }

        let tf = ui::TextField::new();
        let captures_tab = self.tab_navigation && tf.set_capture_tab(true);
        tf.set_position(x, y);
        tf.set_size(w as u32, h as u32);
        tf.set_color(bg);
        tf.set_text_color(fg);
        tf.set_font_size(font_size);
        if let Some(ph) = shown_hint(bx) {
            tf.set_placeholder(ph);
        }
        if let Some(ref val) = bx.form.value {
            tf.set_text(val);
        }
        tf.set_enabled(!bx.form.disabled);
        if let Some(cb) = submit_cb {
            tf.on_submit_raw(cb, submit_cb_ud);
        }
        parent.add(&tf);
        let id = tf.id();
        self.watch_text(id);

        self.form_controls.push(FormControl {
            captures_tab,
            control_id: id,
            node_id,
            kind,
            items: String::new(),
            seen: true,
            covered: false,
            transparent: false,
            doc_x: x,
            doc_y: y,
            doc_w: w,
            doc_h: h,
        });
    }

    fn emit_date_like_control(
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
        // The page shows border and background.
        let (bg, fg, font_size) = (0, self.default_control_fg(bx), form_control_font_size(bx));

        if let Some(fc) = self
            .form_controls
            .iter_mut()
            .find(|fc| fc.node_id == node_id && fc.kind == kind)
        {
            let ctrl = ui::Control::from_id(fc.control_id);
            ctrl.set_position(x, y);
            ctrl.set_size(w as u32, h as u32);
            ctrl.set_color(bg);
            ctrl.set_text_color(fg);
            ctrl.set_font_size(font_size);
            ctrl.set_enabled(!bx.form.disabled);
            fc.seen = true;
            fc.doc_x = x;
            fc.doc_y = y;
            fc.doc_w = w;
            fc.doc_h = h;
            return;
        }

        let control_id = match kind {
            FormFieldKind::Time => {
                let tp = ui::TimePicker::new();
                if let Some(ref val) = bx.form.value {
                    if let Some((h, m)) = parse_time_value(val) {
                        tp.set_time(h, m);
                    }
                }
                tp.set_position(x, y);
                tp.set_size(w as u32, h as u32);
                tp.set_enabled(!bx.form.disabled);
                parent.add(&tp);
                tp.id()
            }
            FormFieldKind::Date | FormFieldKind::Month | FormFieldKind::Week => {
                let dp = ui::DatePicker::new();
                if let Some(ref val) = bx.form.value {
                    dp.set_state(crate::forms::values::parse_value_to_packed(val, kind));
                }
                dp.set_position(x, y);
                dp.set_size(w as u32, h as u32);
                dp.set_enabled(!bx.form.disabled);
                parent.add(&dp);
                dp.id()
            }
            _ => {
                let dtp = ui::DateTimePicker::new();
                if let Some(ref val) = bx.form.value {
                    if let (Some((y, mo, d)), Some((h, mi))) = (
                        parse_date_value(val.split('T').next().unwrap_or("")),
                        val.split('T').nth(1).and_then(parse_time_value),
                    ) {
                        dtp.set_datetime(d, mo, y, h, mi);
                    }
                }
                dtp.set_position(x, y);
                dtp.set_size(w as u32, h as u32);
                dtp.set_enabled(!bx.form.disabled);
                parent.add(&dtp);
                dtp.id()
            }
        };

        let control = ui::Control::from_id(control_id);
        control.set_color(bg);
        control.set_text_color(fg);
        control.set_font_size(font_size);
        let captures_tab = self.tab_navigation && control.set_capture_tab(true);
        self.watch_text(control_id);
        if let Some(callback) = self.submit_cb {
            control.on_event_raw(ui::EVENT_SUBMIT, callback, self.submit_cb_ud);
        }
        self.form_controls.push(FormControl {
            captures_tab,
            control_id,
            node_id,
            kind,
            items: String::new(),
            seen: true,
            covered: false,
            transparent: false,
            doc_x: x,
            doc_y: y,
            doc_w: w,
            doc_h: h,
        });
    }
}

fn form_control_font_size(bx: &LayoutBox) -> u32 {
    bx.font_size.px().clamp(10, 32) as u32
}

/// Pages hide the hint with a transparent color, usually below a label that
/// takes its place.
fn shown_hint(bx: &LayoutBox) -> Option<&str> {
    let hidden = bx.effects.part.is_some_and(|part| part.color >> 24 == 0);
    bx.form.placeholder.as_deref().filter(|_| !hidden)
}
