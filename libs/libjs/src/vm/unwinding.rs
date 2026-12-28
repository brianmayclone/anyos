//! Errors on their way to a handler, and iterators they close.
use super::*;

impl Vm {
    pub(super) fn close_iterator_on_abrupt(&mut self, iter: &JsValue, original_exc: JsValue) -> JsValue {
        let return_fn = self.get_property_invoking_getter(iter, "return");
        if let Some(close_exc) = self.last_exception.take() {
            return close_exc;
        }
        if let Some(close_exc) = self.pending_exception.take() {
            return close_exc;
        }
        if matches!(return_fn, JsValue::Undefined | JsValue::Null) {
            return original_exc;
        }
        if !return_fn.is_function() {
            return self.make_type_error("IteratorClose return method is not callable");
        }

        let result = self.call_value(&return_fn, &[], iter.clone());
        let close_threw = self
            .last_exception
            .take()
            .or_else(|| self.pending_exception.take());

        // Per IteratorClose, an original throw completion wins over errors from
        // the return() call itself once return() has been invoked.
        if !matches!(original_exc, JsValue::Undefined) {
            return original_exc;
        }

        if let Some(close_exc) = close_threw {
            return close_exc;
        }
        if !matches!(
            result,
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
        ) {
            return self.make_type_error("IteratorClose return() must return an object");
        }
        original_exc
    }

    pub(super) fn is_active_iterator_candidate(&self, val: &JsValue) -> bool {
        match val {
            JsValue::Object(obj) => {
                if obj.borrow().internal_tag.as_deref() == Some("__iterator__") {
                    return true;
                }
                self.get_property_with_proto(val, "next").is_function()
            }
            JsValue::Array(_) | JsValue::Function(_) => {
                self.get_property_with_proto(val, "next").is_function()
            }
            _ => false,
        }
    }

    pub(super) fn close_iterators_in_stack_range(&mut self, start: usize) {
        if start >= self.stack.len() {
            return;
        }
        let values: Vec<JsValue> = self.stack[start..].to_vec();
        for val in values.iter().rev() {
            if !self.is_active_iterator_candidate(val) {
                continue;
            }
            let _ = self.close_iterator_on_abrupt(val, JsValue::Undefined);
            let _ = self.pending_exception.take();
            let _ = self.last_exception.take();
        }
    }

    /// Signal an exception from a native Rust function.
    ///
    /// The exception is stored in `pending_exception` and processed by
    /// `invoke_function`/`new_object` after the native call returns.
    pub fn throw_native(&mut self, val: JsValue) {
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_NATIVE_THROW").is_some() {
            let name = val.get_property("name").to_js_string();
            let message = val.get_property("message").to_js_string();
            let callers = self
                .frames
                .iter()
                .rev()
                .take(8)
                .map(|frame| {
                    alloc::format!(
                        "{}@{}",
                        frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()),
                        frame.ip
                    )
                })
                .collect::<Vec<_>>()
                .join(" <- ");
            std::eprintln!(
                "[libjs-debug] native throw: {}: {} this={} stack=[{}]",
                name,
                message,
                self.current_this.to_js_string(),
                callers
            );
        }
        self.pending_exception = Some(val);
    }

    /// Create a `TypeError` object (for use in native function throws).
    pub fn make_syntax_error(&self, message: &str) -> JsValue {
        native_error::make(self, "SyntaxError", message)
    }

    pub fn make_type_error(&self, message: &str) -> JsValue {
        native_error::make(self, "TypeError", message)
    }

    /// Create a generic `Error` object.
    pub fn make_error(&self, message: &str) -> JsValue {
        native_error::make(self, "Error", message)
    }

    /// Create a `RangeError` object.
    pub fn make_range_error(&self, message: &str) -> JsValue {
        native_error::make(self, "RangeError", message)
    }

    /// Create a `URIError` object.
    pub fn make_uri_error(&self, message: &str) -> JsValue {
        native_error::make(self, "URIError", message)
    }

    /// Create a `ReferenceError` object.
    pub fn make_reference_error(&self, message: &str) -> JsValue {
        native_error::make(self, "ReferenceError", message)
    }

    pub(super) fn handle_exception(&mut self, val: JsValue) -> bool {
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_TRACE_EXCEPTIONS").is_some() {
            let callers = self.frames.iter().rev().take(12).map(|frame| {
                alloc::format!("{}@{}", frame.chunk.name.as_ref().map_or("<script>", |n| n.as_str()), frame.ip)
            }).collect::<Vec<_>>().join(" <- ");
            eprintln!("[libjs] exception {} [{callers}]", self.describe_exception(&val));
            if std::env::var_os("LIBJS_TRACE_EXCEPTIONS").is_some_and(|mode| mode == "code") {
                for frame in self.frames.iter().rev().take(6) {
                    let text = frame.chunk.source.text().unwrap_or("");
                    eprintln!("    {}", text.chars().take(400).collect::<String>().replace('\n', " "));
                }
            }
        }
        // Log boolean/null/number exceptions — unusual and likely a bug indicator
        if matches!(&val, JsValue::Bool(_) | JsValue::Null) {
            let stack_info = self.frame_stack_summary(8);
            self.log_engine(&format!(
                "[libjs] UNUSUAL exception: {:?} [{}]",
                val, stack_info
            ));
        }
        // Only use try handlers that belong to the current run scope.
        // The saved depth is the caller's frame count. A handler at exactly
        // that depth must wait until the native bridge returns and propagates
        // the exception, or its catch value gets overwritten by the result.
        // An async function turns what leaves it into a rejected promise. The
        // caller never sees it, whatever handlers it has.
        let boundary = self.frames.iter().skip(self.run_target_depth)
            .rposition(|frame| frame.chunk.is_async && !frame.chunk.is_generator)
            .map(|at| at + self.run_target_depth);
        if let Some(handler) = self.try_handlers.last() {
            if handler.frame_depth > boundary.unwrap_or(self.run_target_depth) {
                #[cfg(feature = "host")]
                {
                    if std::env::var_os("LIBJS_DEBUG_CAUGHT").is_some() {
                        use std::sync::atomic::{AtomicUsize, Ordering};
                        static CAUGHT_DEBUG_COUNT: AtomicUsize = AtomicUsize::new(0);
                        if CAUGHT_DEBUG_COUNT.fetch_add(1, Ordering::Relaxed) < 32 {
                            let detail = self.describe_exception(&val);
                            let stack_info = self.frame_stack_summary(8);
                            self.log_engine(&format!(
                                "[libjs] DEBUG caught exception: {} [{}]",
                                detail, stack_info
                            ));
                        }
                    }
                }
                let handler = self.try_handlers.pop().unwrap();
                self.close_iterators_in_stack_range(handler.stack_depth);
                self.last_exception = None;
                self.stack.truncate(handler.stack_depth);
                while self.frames.len() > handler.frame_depth {
                    self.frames.pop();
                }
                if let Some(frame) = self.frames.last_mut() {
                    frame.ip = handler.catch_ip;
                }
                val.push_to(&mut self.stack);
                return true;
            }
        }

        if let Some(at) = boundary {
            let stack_base = self.frames[at].stack_base;
            self.close_iterators_in_stack_range(stack_base);
            while self.try_handlers.last().is_some_and(|handler| handler.frame_depth > at) {
                self.try_handlers.pop();
            }
            self.frames.truncate(at);
            self.last_exception = None;
            self.stack.truncate(stack_base);
            self.stack.push(native_promise::make_rejected_promise(self, val));
            return true;
        }

        let detail = self.describe_exception(&val);
        let stack_info = self.frame_stack_summary(8);
        if let Some(frame) = self.frames.last() {
            self.close_iterators_in_stack_range(frame.stack_base);
        }
        self.log_engine(&format!(
            "[libjs] WARN: unhandled exception: {} [{}]",
            detail, stack_info
        ));
        self.last_exception = Some(val);
        false
    }
}
