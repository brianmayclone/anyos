//! Logical viewport dimensions and physical pixels per CSS pixel.
use super::*;

impl JsRuntime {
    pub fn set_viewport(&mut self, width: u32, height: u32) {
        self.set_scaled_viewport(width, height, self.scale_percent);
    }

    pub fn set_scaled_viewport(&mut self, width: u32, height: u32, scale_percent: u32) {
        let (w, h) = (width.max(1), height.max(1));
        let scale = if scale_percent == 0 { 100 } else { scale_percent };
        if (w, h) != (self.viewport_width, self.viewport_height) {
            self.viewport_width = w;
            self.page_width = w as i32;
            self.viewport_height = h;
            self.intersections.borrow_mut().invalidate();
        } else if scale == self.scale_percent {
            return;
        }
        self.scale_percent = scale;
        if !self.native_api_initialized {
            return;
        }
        let vm = self.engine.vm();
        let win = vm.get_global("window");
        for (key, value) in [
            ("innerWidth", w as f64),
            ("innerHeight", h as f64),
            ("devicePixelRatio", scale as f64 / 100.0),
        ] {
            win.set_property(key.into(), JsValue::Number(value));
            vm.set_global(key, JsValue::Number(value));
        }
        // Layout may still have the document borrowed. Invoke handlers on
        // the next timer turn with the new geometry available.
        if self.timers.len() < MAX_PENDING_TIMERS {
            let id = self.next_timer_id;
            self.next_timer_id += 1;
            self.timers.push(PendingTimer {
                id, callback: native_fn("viewportResize", dispatch_resize),
                this_arg: win, args: Vec::new(), delay_ms: 0, repeat: false,
                elapsed_ms: 0, kind: TimerKind::Ordinary,
            });
        }
    }
}

#[test]
fn window_scale_is_available_on_first_script_and_after_reload() {
    let dom = crate::html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    for (scale, expected) in [(100, "1"), (150, "1.5"), (200, "2")] {
        if scale != 100 {
            runtime.set_scaled_viewport(640, 480, scale);
        }
        runtime.reset();
        runtime.execute_script_sources(&dom, "https://example.test/", &[
            "console.log(window.devicePixelRatio === devicePixelRatio, devicePixelRatio)".into()
        ]);
        assert_eq!(runtime.console.join("|"), alloc::format!("true {expected}"));
    }
}

#[test]
fn resize_preserves_the_scale_and_reports_scale_only_changes_once() {
    let dom = crate::html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.set_scaled_viewport(640, 480, 150);
    runtime.execute_script_sources(&dom, "https://example.test/", &[
        "window.addEventListener('resize', () => console.log(window.innerWidth, innerHeight, window.devicePixelRatio, devicePixelRatio))".into()
    ]);
    runtime.set_scaled_viewport(640, 480, 200);
    runtime.set_scaled_viewport(640, 480, 200);
    runtime.tick(&dom, 16);
    runtime.set_viewport(320, 240);
    runtime.tick(&dom, 16);
    assert_eq!(runtime.console.join("|"), "640 480 2 2|320 240 2 2");
}
