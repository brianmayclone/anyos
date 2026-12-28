//! Async functions and generators that stop and go on.
use super::*;

impl Vm {
    pub(super) fn register_async_continuation(
        &mut self,
        frame: CallFrame,
        stack_snapshot: Vec<JsValue>,
        try_handlers: Vec<TryHandler>,
        target_promise: JsValue,
    ) -> usize {
        let id = self.next_continuation_id;
        self.next_continuation_id = id.wrapping_add(1);
        self.async_continuations.insert(id, AsyncContinuation {
            frame,
            stack_snapshot,
            try_handlers,
            target_promise,
        });
        id
    }

    pub(super) fn resume_async_continuation(&mut self, id: usize, value: JsValue, rejected: bool) {
        let Some(mut cont) = self.async_continuations.remove(&id) else {
            return;
        };

        let saved_stack = core::mem::take(&mut self.stack);
        let saved_frames = core::mem::take(&mut self.frames);
        let saved_try_handlers = core::mem::take(&mut self.try_handlers);
        let saved_target = self.run_target_depth;

        cont.frame.stack_base = 0;
        self.stack = cont.stack_snapshot;
        self.try_handlers = cont.try_handlers;
        self.frames.push(cont.frame);
        self.run_target_depth = 0;

        let result = if rejected {
            if self.handle_exception(value) {
                self.run()
            } else {
                let exc = self.last_exception.take().unwrap_or(JsValue::Undefined);
                native_promise::make_rejected_promise(self, exc)
            }
        } else {
            self.stack.push(value);
            self.run()
        };
        native_promise::settle_chained_result(self, &cont.target_promise, result);

        self.stack = saved_stack;
        self.frames = saved_frames;
        self.try_handlers = saved_try_handlers;
        self.run_target_depth = saved_target;
    }

    /// Leaves the running generator body so that it can go on later.
    pub(super) fn suspend_generator(&mut self, value: JsValue, pause: native_generator::Pause) {
        let depth = self.frames.len();
        let frame = self.frames.pop().unwrap();
        let stack = self.stack.split_off(frame.stack_base);
        // A suspended generator can resume at a different stack depth. Its
        // handlers must not catch errors in the caller.
        let mut handlers = Vec::new();
        while self.try_handlers.last().is_some_and(|h| h.frame_depth >= depth) {
            let mut handler = self.try_handlers.pop().unwrap();
            handler.stack_depth -= frame.stack_base;
            handlers.push(handler);
        }
        self.pending_generator_yield = Some(native_generator::GeneratorResult::Suspended {
            value, pause, ip: frame.ip, locals: frame.locals, stack, handlers,
        });
    }

    /// Run a generator function's bytecode from a saved state until Yield or Return.
    /// Uses the main `run()` loop by pushing a frame and using `run_target_depth`.
    pub fn run_generator_step(
        &mut self,
        chunk: Rc<Chunk>,
        start_ip: usize,
        locals: Vec<LocalSlot>,
        upvalue_cells: Captures,
        this_val: JsValue,
        stack_snapshot: Vec<JsValue>,
        send_value: JsValue,
        handlers: Vec<TryHandler>,
    ) -> native_generator::GeneratorResult {
        // Push the send_value onto the snapshot stack (result of `yield` expression)
        let stack_base = self.stack.len();
        for v in &stack_snapshot {
            self.stack.push(v.clone());
        }
        if start_ip > 0 {
            // Not the first call — push the sent value as the yield expression result
            send_value.push_to(&mut self.stack);
        }

        let frame = CallFrame {
            chunk,
            ip: start_ip,
            stack_base,
            locals,
            upvalue_cells,
            with_scopes: Vec::new(),
            captured_with_scope_len: 0,
            this_val,
            global_this: false,
            is_constructor: false,
            bind_super_receiver: false,
            all_args: Vec::new(),
            self_ref: JsValue::Undefined,
            new_target: JsValue::Undefined,
            after: Default::default(),
        };
        let frame_depth = self.frames.len();
        self.frames.push(frame);

        let handler_base = self.try_handlers.len();
        for mut handler in handlers.into_iter().rev() {
            handler.frame_depth = frame_depth + 1;
            handler.stack_depth += stack_base;
            self.try_handlers.push(handler);
        }

        // Use the main run loop
        let saved_target = self.run_target_depth;
        self.run_target_depth = frame_depth;
        let result = self.run();
        self.run_target_depth = saved_target;

        self.try_handlers.truncate(handler_base);
        self.frames.truncate(frame_depth);
        if let Some(suspended) = self.pending_generator_yield.take() {
            return suspended;
        }

        if let Some(exc) = self.pending_exception.take() {
            self.stack.truncate(stack_base);
            return native_generator::GeneratorResult::Threw(exc);
        }

        if let Some(exc) = self.last_exception.take() {
            self.stack.truncate(stack_base);
            return native_generator::GeneratorResult::Threw(exc);
        }

        // Normal return or exception
        self.stack.truncate(stack_base);
        native_generator::GeneratorResult::Returned(result)
    }

    pub fn run_generator_prologue(
        &mut self,
        chunk: Rc<Chunk>,
        locals: Vec<LocalSlot>,
        upvalue_cells: Captures,
        this_val: JsValue,
        callee: JsValue,
        all_args: Vec<JsValue>,
    ) -> Result<(usize, Vec<LocalSlot>, Vec<JsValue>), JsValue> {
        let stack_base = self.stack.len();
        let frame = CallFrame {
            chunk,
            ip: 0,
            stack_base,
            locals,
            upvalue_cells,
            with_scopes: Vec::new(),
            captured_with_scope_len: 0,
            this_val,
            global_this: false,
            is_constructor: false,
            bind_super_receiver: false,
            all_args,
            self_ref: callee,
            new_target: JsValue::Undefined,
            after: Default::default(),
        };
        let frame_depth = self.frames.len();
        self.frames.push(frame);

        let saved_target = self.run_target_depth;
        self.run_target_depth = frame_depth;
        let _ = self.run();
        self.run_target_depth = saved_target;

        if let Some((start_ip, start_locals, start_stack)) = self.pending_generator_start.take() {
            self.stack.truncate(stack_base);
            return Ok((start_ip, start_locals, start_stack));
        }
        if let Some(exc) = self.pending_exception.take() {
            self.stack.truncate(stack_base);
            return Err(exc);
        }
        if let Some(exc) = self.last_exception.take() {
            self.stack.truncate(stack_base);
            return Err(exc);
        }

        self.stack.truncate(stack_base);
        Ok((0, Vec::new(), Vec::new()))
    }
}
