//! The clock of a page: timers, frames and the tasks between them.
use super::*;

impl JsRuntime {
    /// Advance timers by `delta_ms` and execute any that are due.
    /// Returns the number of timers fired.
    pub fn tick(&mut self, dom: &Dom, delta_ms: u64) -> usize {
        self.tick_with_budget(dom, delta_ms, usize::MAX)
    }

    pub(super) fn run_microtask_checkpoint(&mut self, dom: &Dom) -> bool {
        if !self.has_pending_microtasks() {
            return false;
        }

        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
            eprintln!("[js-dom-debug] drain microtasks");
        }

        let queued = self.mutations.len();
        let mut bridge = DomBridge {
            dom: dom as *const Dom,
            media_viewport: (self.viewport_width, self.viewport_height, self.scale_percent),
            mutations: core::mem::take(&mut self.mutations), pending: Default::default(), base: Default::default(),
            event_listeners: Vec::new(),
            focus: None,
            installed_event_listeners: &self.event_listeners as *const Vec<EventListener>,
            next_virtual_id: self.next_virtual_id,
            virtual_nodes: core::mem::take(&mut self.virtual_nodes),
            real_node_ids: core::mem::take(&mut self.real_node_ids),
            geometry: self.geometry.clone(), prepared: self.prepared.clone(),
            stuck: self.stuck.clone(),
            measurement: measurement::PendingLayout::new(self),
            forced: self.forced_turn(),
            completed_animations: self.completed_animations.clone(),
            sheet_cache: None,
            mouse_pointer: self.mouse_pointer.clone(),
            media: self.media.clone(),
            pictures: self.pictures.clone(),
            history: self.history.clone(),
            abort_links: self.abort_links.clone(),
            intersections: self.intersections.clone(),
            observers: self.observers.clone(),
            canvases: self.canvases.clone(), workers: self.workers.clone(), locks: self.locks.clone(), fonts: self.fonts.clone(),
            element_wrappers: core::mem::take(&mut self.element_wrappers),
            popup: self.popup.clone(),
            printing: self.printing.clone(),
            parent_messages: self.parent_messages.clone(),
            live_frames: core::mem::take(&mut self.live_frames),
            has_documents: self.has_documents,
            http_get: self.http_get.clone(),
            pending_http_requests: Vec::new(),
            pending_navigation_requests: Vec::new(),
            timers: Vec::new(),
            cancelled_timers: Vec::new(),
            next_timer_id: self.next_timer_id,
            propagation_stopped: false,
            immediate_stopped: false,
            event_sources: self.event_sources.clone(),
            sockets: self.sockets.clone(),
            remove_listeners: BTreeSet::new(),
            pending_style_animations: Vec::new(),
            motion_final_styles: Vec::new(),
        };
        self.engine.vm().userdata = &mut bridge as *mut DomBridge as *mut u8;
        let hooks = unsafe { HookScope::enter(core::ptr::addr_of_mut!(bridge)) };

        self.engine
            .set_step_limit(configured_timer_callback_step_limit());
        self.engine.vm().steps = 0;
        self.engine.vm().drain_microtasks();

        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
            if let Some(ref exc) = self.engine.vm().last_exception {
                eprintln!(
                    "[js-dom-debug] microtask exception: {}",
                    js_exception_summary(exc)
                );
            }
            if let Some(ref exc) = self.engine.vm().pending_exception {
                eprintln!(
                    "[js-dom-debug] microtask pending exception: {}",
                    js_exception_summary(exc)
                );
            }
        }

        self.engine.vm().last_exception = None;
        self.engine.vm().pending_exception = None;
        self.engine.vm().frames.clear();
        self.engine.vm().stack.clear();

        drop(hooks);
        self.collect_engine_console();
        for log_msg in self.engine.vm().engine_log.iter() {
            js_trace!("[js] microtask: {}", log_msg);
        }
        self.engine.vm().engine_log.clear();

        let produced_work = bridge.mutations.len() != queued
            || !bridge.event_listeners.is_empty()
            || !bridge.remove_listeners.is_empty()
            || !bridge.pending_http_requests.is_empty()
            || !bridge.pending_navigation_requests.is_empty()
            || bridge.sockets.borrow().requests() != 0
            || !bridge.pending_style_animations.is_empty()
            || !bridge.motion_final_styles.is_empty()
            || !bridge.timers.is_empty();

        self.mutations = bridge.mutations;
        self.virtual_nodes = bridge.virtual_nodes;
        self.next_virtual_id = bridge.next_virtual_id;
        self.real_node_ids = bridge.real_node_ids;
        self.element_wrappers = bridge.element_wrappers;
        self.live_frames = bridge.live_frames;
        self.has_documents = bridge.has_documents;
        self.event_listeners.extend(bridge.event_listeners);
        self.apply_remove_listeners(&bridge.remove_listeners);
        self.pending_http_requests
            .extend(bridge.pending_http_requests);
        self.pending_navigation_requests
            .extend(bridge.pending_navigation_requests);
        self.next_timer_id = bridge.next_timer_id;
        self.active_style_animations
            .extend(bridge.pending_style_animations);
        if !bridge.cancelled_timers.is_empty() {
            self.timers.retain(|t| !bridge.cancelled_timers.contains(&t.id));
        }
        extend_pending_timers(&mut self.timers, bridge.timers);
        self.engine.vm().userdata = core::ptr::null_mut();
        self.storages.save();

        produced_work
    }

    /// Advance timers by `delta_ms`, executing at most `max_callbacks` due
    /// callbacks. Due timers beyond the budget remain queued for the next host
    /// tick so timer-heavy pages cannot monopolize the UI thread.
    pub fn tick_with_budget(&mut self, dom: &Dom, delta_ms: u64, max_callbacks: usize) -> usize {
        self.tick_with_http_burst(dom, delta_ms, max_callbacks, 0)
    }

    /// The detached worker can spend spare transport slots on overdue
    /// timers. Ordinary foreground ticks keep their strict callback cap.
    pub(crate) fn tick_with_http_burst(
        &mut self, dom: &Dom, delta_ms: u64, max_callbacks: usize, extra_http: usize,
    ) -> usize {
        self.total_elapsed_ms = self.total_elapsed_ms.saturating_add(delta_ms);
        let document = self.engine.vm().get_global("document");
        document.get_property("timeline").set_property(
            "currentTime".into(), JsValue::Number(self.total_elapsed_ms as f64),
        );
        self.submit_late(dom);
        for frame in self.live_frames.values_mut() {
            if frame.has_pending_js_work() {
                frame.run_timers(delta_ms, max_callbacks);
            }
        }

        self.drain_frame_messages(dom);
        self.run_workers(dom, delta_ms, max_callbacks);

        // Event handlers run on the JS worker, never in the network or UI
        // callback. Ignore an obsolete completion after a source change.
        let mut fired = usize::from(max_callbacks > 0 && self.deliver_popup_message(dom));
        // A burst of completed HTTP requests must leave time for timers and images.
        let extra = if max_callbacks > 2 { extra_http } else { 0 };
        let burst_limit = max_callbacks.saturating_add(extra);
        let start = if extra > 0 { anyos_std::sys::uptime_ms() } else { 0 };
        if let Some(queue) = self.xhr_queue().filter(|queue| queue.pending()).cloned() {
            while fired < max_callbacks.min(2) + extra {
                if fired >= 2 && anyos_std::sys::uptime_ms().wrapping_sub(start) >= 8 {
                    break;
                }
                let Some((target, reply)) = queue.next() else { break };
                if let xhr_async::Target::Late(serial) = target {
                    self.late.finish(serial, reply);
                    fired += 1;
                    continue;
                }
                self.run_with_dom(dom, |engine| target.complete(engine.vm(), reply));
                fired += 1;
            }
        }
        let http_extra = fired.saturating_sub(2);
        let max_callbacks = max_callbacks.saturating_add(http_extra);
        // A stream of completed images can fill every worker turn. Leave
        // one slot for an already-due timer, while still allowing media
        // callbacks to advance. Untimed idle work does not reserve a slot.
        let reserve_timer = max_callbacks.saturating_sub(fired) > 1
            && (!self.image_events.is_empty() || self.has_pending_media_events() || !self.scroll_events.is_empty())
            && self.timers.iter().any(|timer| {
                let elapsed = timer.elapsed_ms.saturating_add(delta_ms);
                elapsed >= timer.delay_ms && timer.kind.idle_timeout(elapsed) != Some(false)
            });
        let event_budget = max_callbacks - usize::from(reserve_timer);
        while fired < event_budget && self.dispatch_opening(dom) {
            fired += 1;
        }
        while fired < event_budget && self.dispatch_metadata(dom) {
            fired += 1;
        }
        while fired < event_budget {
            let Some(event) = self.video_events.pop_front() else { break };
            self.dispatch_video_update(dom, event);
            fired += 1;
        }
        // Events queued from a listener belong to the next task turn.
        let volume_count = self.media.borrow().volume_events.len();
        for _ in 0..volume_count.min(event_budget.saturating_sub(fired)) {
            let Some(key) = self.media.borrow_mut().volume_events.pop_front() else { break };
            if let Some(id) = self.resolve_style_node(key).filter(|&id| id < dom.nodes.len()) {
                self.dispatch_event(dom, id, "volumechange", &EventData::None);
            }
            fired += 1;
        }
        while fired < event_budget {
            let Some((id, _)) = self.scroll_events.pop_first() else { break };
            if id < dom.nodes.len() && self.has_event_listener_for_node_path(dom, id, "scroll") {
                self.dispatch_event(dom, id, "scroll", &EventData::None);
                fired += 1;
            }
        }
        // Events queued by a listener belong to the next turn.
        for _ in 0..self.style_events.len().min(event_budget.saturating_sub(fired)) {
            fired += usize::from(self.deliver_style_event(dom));
        }
        if fired < event_budget && self.deliver_page_scroll(dom) {
            fired += 1;
        }
        // Share the detached worker's short burst with image completions.
        // Coalescing their DOM writes saves full style and layout passes.
        let image_limit = event_budget.saturating_add(extra - http_extra);
        while fired < image_limit && !self.image_events.is_empty() {
            if fired >= event_budget && anyos_std::sys::uptime_ms().wrapping_sub(start) >= 8 {
                break;
            }
            let Some(id) = self.image_events.pop_front() else { break };
            let Some((url, event)) = self.image_outcomes.get(&id) else { continue };
            if id < dom.nodes.len() && dom.requested_image_source(id).is_some_and(|s| s.url == url) {
                let event = *event;
                self.dispatch_event(dom, id, event, &EventData::None);
                fired += 1;
            }
        }
        let max_callbacks = max_callbacks.saturating_add(fired.saturating_sub(event_budget));
        if fired < event_budget && self.intersections.borrow().dirty {
            let viewport = [self.viewport_width, self.viewport_height];
            let time = self.total_elapsed_ms;
            self.run_with_dom(dom, |engine| intersection::sample(engine.vm(), viewport, time));
            fired += 1;
        }
        while fired < event_budget && self.deliver_stage(dom) {
            fired += 1;
        }
        if self.timers.is_empty() {
            self.run_microtask_checkpoint(dom);
            return fired;
        }

        let mut keep = Vec::new();
        let timers = core::mem::take(&mut self.timers);

        // Advance elapsed time for every timer first, then run due timers in
        // order of how overdue they are. Processing in registration order
        // starved late-registered timers (e.g. a news ticker registered after
        // dozens of analytics intervals) whenever the per-tick callback
        // budget was exhausted: the same early timers won every tick.
        let mut slots: Vec<Option<PendingTimer>> = timers
            .into_iter()
            .map(|mut t| {
                t.elapsed_ms = t.elapsed_ms.saturating_add(delta_ms);
                Some(t)
            })
            .collect();
        let mut order: Vec<usize> = (0..slots.len()).collect();
        let mut idle_end = None;
        order.sort_by_key(|&i| match &slots[i] {
            Some(t) if t.elapsed_ms >= t.delay_ms => {
                // Pending idle work follows ordinary tasks. Once a timeout
                // expires, order it by how long that timeout is overdue.
                let due = match t.kind {
                    TimerKind::Idle(ms) if ms == 0 || t.elapsed_ms < ms as u64 => return i64::MAX - 1,
                    TimerKind::Idle(ms) => ms as u64,
                    _ => t.delay_ms,
                };
                -(t.elapsed_ms.saturating_sub(due).min(i64::MAX as u64) as i64)
            }
            _ => i64::MAX,
        });

        let mut catch_up_start = None;
        for idx in order {
            let Some(mut t) = slots[idx].take() else {
                continue;
            };
            if t.elapsed_ms >= t.delay_ms {
                let idle = t.kind.idle_timeout(t.elapsed_ms);
                // A video workload can consume most of a turn in HTTP and
                // media events. Use only remaining burst slots for overdue
                // ordinary tasks, preserving deadline order and snapshot
                // semantics. Don't chain expensive callbacks indefinitely.
                let catch_up = fired >= max_callbacks && fired < burst_limit
                    && t.kind == TimerKind::Ordinary
                    && t.elapsed_ms.saturating_sub(t.delay_ms) >= 100
                    && {
                        let now = anyos_std::sys::uptime_ms();
                        now.wrapping_sub(*catch_up_start.get_or_insert(now)) < 4
                    };
                if (fired >= max_callbacks && !catch_up) || (idle == Some(false)
                    && window::idle::exhausted(*idle_end.get_or_insert_with(window::idle::turn_end))) {
                    keep.push(t);
                    continue;
                }
                // Timer is due — execute callback.
                #[cfg(feature = "host")]
                if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
                    eprintln!(
                        "[js-dom-debug] fire timer id={} delay={} raf={} elapsed={}",
                        t.id, t.delay_ms, t.kind == TimerKind::AnimationFrame, t.elapsed_ms
                    );
                }
                let mut bridge = DomBridge {
                    dom: dom as *const Dom,
                    media_viewport: (self.viewport_width, self.viewport_height, self.scale_percent),
                    mutations: core::mem::take(&mut self.mutations), pending: Default::default(), base: Default::default(),
                    event_listeners: Vec::new(),
                    focus: None,
                    installed_event_listeners: &self.event_listeners as *const Vec<EventListener>,
                    next_virtual_id: self.next_virtual_id,
                    virtual_nodes: core::mem::take(&mut self.virtual_nodes),
                    real_node_ids: core::mem::take(&mut self.real_node_ids),
                    geometry: self.geometry.clone(), prepared: self.prepared.clone(),
                    stuck: self.stuck.clone(),
                    measurement: measurement::PendingLayout::new(self),
            forced: self.forced_turn(),
            completed_animations: self.completed_animations.clone(),
                    sheet_cache: None,
                    mouse_pointer: self.mouse_pointer.clone(),
                    media: self.media.clone(),
            pictures: self.pictures.clone(),
                    history: self.history.clone(),
                    abort_links: self.abort_links.clone(),
                    intersections: self.intersections.clone(),
                    observers: self.observers.clone(),
                    canvases: self.canvases.clone(), workers: self.workers.clone(), locks: self.locks.clone(), fonts: self.fonts.clone(),
                    element_wrappers: core::mem::take(&mut self.element_wrappers),
                    popup: self.popup.clone(),
                    printing: self.printing.clone(),
                    parent_messages: self.parent_messages.clone(),
                    live_frames: core::mem::take(&mut self.live_frames),
                    has_documents: self.has_documents,
                    http_get: self.http_get.clone(),
                    pending_http_requests: Vec::new(),
                    pending_navigation_requests: Vec::new(),
                    timers: Vec::new(),
                    cancelled_timers: Vec::new(),
                    next_timer_id: self.next_timer_id,
                    propagation_stopped: false,
                    immediate_stopped: false,
                    event_sources: self.event_sources.clone(),
                    sockets: self.sockets.clone(),
                    remove_listeners: BTreeSet::new(),
                    pending_style_animations: Vec::new(),
                    motion_final_styles: Vec::new(),
                };
                self.engine.vm().userdata = &mut bridge as *mut DomBridge as *mut u8;
                let hooks = unsafe { HookScope::enter(core::ptr::addr_of_mut!(bridge)) };

                // Use the same browser-like default as scripts. Host tests may
                // still set LIBJS_TIMER_CALLBACK_STEP_LIMIT for diagnostics.
                self.engine
                    .set_step_limit(configured_timer_callback_step_limit());
                self.engine.vm().steps = 0;
                // Native rendering steps (e.g. Animation.finished) may have
                // settled promises between tasks. Run their reactions with a
                // live DOM bridge before the next task can dispatch events.
                self.engine.vm().drain_microtasks();
                // rAF callbacks receive a DOMHighResTimeStamp (W3C spec).
                let frame_time = [JsValue::Number(self.total_elapsed_ms as f64)];
                if option_env!("SURF_TRACE_FRAMES").is_some() && !bridge.live_frames.is_empty() {
                    anyos_std::println!("[js-timer] id={} raf={}",t.id,t.kind == TimerKind::AnimationFrame);
                }
                let deadline;
                let cb_args = if let Some(expired) = idle {
                    deadline = [window::idle::deadline(self.engine.vm(), idle_end.unwrap_or(0.), expired)];
                    &deadline[..]
                } else if t.kind == TimerKind::AnimationFrame {
                    &frame_time[..]
                } else {
                    t.args.as_slice()
                };
                self.engine
                    .vm()
                    .call_value(&t.callback, cb_args, t.this_arg.clone());

                // Drain microtask queue after each macrotask (ECMAScript spec:
                // all microtasks run to completion before the next macrotask).
                self.engine.vm().drain_microtasks();

                #[cfg(feature = "host")]
                if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
                    if let Some(ref exc) = self.engine.vm().last_exception {
                        eprintln!(
                            "[js-dom-debug] timer id={} exception: {}",
                            t.id,
                            js_exception_summary(exc)
                        );
                    }
                    if let Some(ref exc) = self.engine.vm().pending_exception {
                        eprintln!(
                            "[js-dom-debug] timer id={} pending exception: {}",
                            t.id,
                            js_exception_summary(exc)
                        );
                    }
                }

                // Report uncaught callback errors before the next timer resets
                // the execution stack. Do not lose errors on the guest worker.
                errors::settle(self.engine.vm(), &alloc::format!("timer {}", t.id));
                self.engine.vm().frames.clear();
                self.engine.vm().stack.clear();

                drop(hooks);
                self.collect_engine_console();
                // Print engine log from timer callback for diagnostics
                for log_msg in self.engine.vm().engine_log.iter() {
                    js_trace!("[js] timer: {}", log_msg);
                }
                self.engine.vm().engine_log.clear();
                // The embedding event loop knows whether this document is
                // visible. Keep callback deadlines intact here: the same
                // function may schedule successive chunks of foreground work.
                // New timers run in a later tick, never in the current snapshot.
                self.mutations = bridge.mutations;
                self.virtual_nodes = bridge.virtual_nodes;
                self.next_virtual_id = bridge.next_virtual_id;
                self.real_node_ids = bridge.real_node_ids;
                self.element_wrappers = bridge.element_wrappers;
                self.live_frames = bridge.live_frames;
                self.has_documents = bridge.has_documents;
                self.event_listeners.extend(bridge.event_listeners);
                self.pending_http_requests
                    .extend(bridge.pending_http_requests);
                self.pending_navigation_requests
                    .extend(bridge.pending_navigation_requests);
                self.next_timer_id = bridge.next_timer_id;
                self.active_style_animations
                    .extend(bridge.pending_style_animations);
                self.apply_remove_listeners(&bridge.remove_listeners);
                // clearInterval may cancel the current callback or another
                // one already in this tick's snapshot.
                if !bridge.cancelled_timers.is_empty() {
                    let ids = &bridge.cancelled_timers;
                    t.repeat &= !ids.contains(&t.id);
                    keep.retain(|timer| !ids.contains(&timer.id));
                    for slot in &mut slots {
                        if slot.as_ref().is_some_and(|timer| ids.contains(&timer.id)) {
                            *slot = None;
                        }
                    }
                }
                // New timers created during callback.
                extend_pending_timers(&mut keep, bridge.timers);
                self.engine.vm().userdata = core::ptr::null_mut();
                self.storages.save();

                fired += 1;

                if t.repeat {
                    t.elapsed_ms = 0;
                    keep.push(t);
                }
            } else {
                keep.push(t);
            }
        }
        // A navigation detaches the old contentDocument synchronously.
        // Destroy its JS heap on the worker before handing state to the UI.
        if self.live_frames.values().any(|frame|!frame.is_current()) {
            let start=anyos_std::sys::uptime_ms();
            if option_env!("SURF_TRACE_FRAMES").is_some() {
                anyos_std::println!("[js-frame] releasing detached frame");
            }
            self.live_frames.retain(|_,frame|frame.is_current());
            if option_env!("SURF_TRACE_FRAMES").is_some() {
                anyos_std::println!("[js-frame] release elapsed={}ms",anyos_std::sys::uptime_ms().wrapping_sub(start));
            }
        }
        self.timers = keep;
        self.run_microtask_checkpoint(dom);
        fired
    }

    /// Whether observers wait for the next layout.
    pub(crate) fn awaits_layout(&self) -> bool {
        self.intersections.borrow().dirty
    }

    /// Whether the next turn follows at once.
    pub(crate) fn has_due_task(&self) -> bool {
        self.has_pending_microtasks() || self.next_timer_delay_ms().is_some_and(|delay| delay <= 1)
    }

    pub fn next_timer_delay_ms(&self) -> Option<u64> {
        if self.popup_pending() || self.intersections.borrow().dirty || self.late.pending() || self.window_load_pending || self.page_scroll_pending || self.has_pending_media_events()
            || !self.image_events.is_empty() || !self.scroll_events.is_empty() || self.has_style_events() {
            return Some(0);
        }
        self.timers
            .iter()
            .map(|timer| timer.delay_ms.saturating_sub(timer.elapsed_ms))
            .chain(self.live_frames.values().filter_map(|frame| frame.next_timer_delay_ms()))
            .chain(self.workers_delay_ms())
            .chain(self.xhr_queue().filter(|queue| queue.pending()).map(|queue| if queue.ready() { 0 } else { 16 }))
            .min()
    }
}

pub(super) fn native_set_timeout(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let delay = args
        .get(1)
        .map(|v| v.to_number().max(0.0) as u64)
        .unwrap_or(0);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
            eprintln!("[js-dom-debug] setTimeout id={} delay={}", id, delay);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: args.iter().skip(2).cloned().collect(),
                delay_ms: delay,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

pub(super) fn native_set_interval(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let delay = args
        .get(1)
        .map(|v| v.to_number().max(1.0) as u64)
        .unwrap_or(10);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
            eprintln!("[js-dom-debug] setInterval id={} delay={}", id, delay);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: args.iter().skip(2).cloned().collect(),
                delay_ms: delay,
                repeat: true,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

pub(super) fn native_set_immediate(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
            eprintln!("[js-dom-debug] setImmediate id={}", id);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: args.iter().skip(1).cloned().collect(),
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::Ordinary,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

pub(super) fn native_clear_timeout(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = args.first().map(|v| v.to_number() as u32).unwrap_or(0);
    if let Some(bridge) = get_bridge(vm) {
        bridge.timers.retain(|t| t.id != id);
        if id > 0 && id < bridge.next_timer_id && !bridge.cancelled_timers.contains(&id) {
            bridge.cancelled_timers.push(id);
        }
    }
    JsValue::Undefined
}

pub(super) fn native_clear_interval(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    native_clear_timeout(vm, args)
}

pub(super) fn native_request_animation_frame(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Treat as a ~16ms setTimeout (60fps) with DOMHighResTimeStamp callback.
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_TIMERS") {
            eprintln!("[js-dom-debug] requestAnimationFrame id={}", id);
        }
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback,
                this_arg: JsValue::Undefined,
                args: Vec::new(),
                delay_ms: 16,
                repeat: false,
                elapsed_ms: 0,
                kind: TimerKind::AnimationFrame,
            },
        );
        return JsValue::Number(id as f64);
    }
    JsValue::Number(0.0)
}

pub(super) fn push_pending_timer(queue: &mut Vec<PendingTimer>, timer: PendingTimer) {
    if queue.len() >= MAX_PENDING_TIMERS {
        let overflow = queue.len() + 1 - MAX_PENDING_TIMERS;
        queue.drain(0..overflow);
    }
    queue.push(timer);
}

pub(super) fn extend_pending_timers(queue: &mut Vec<PendingTimer>, timers: Vec<PendingTimer>) {
    if timers.is_empty() {
        return;
    }
    let incoming_len = timers.len();
    if incoming_len >= MAX_PENDING_TIMERS {
        queue.clear();
        queue.extend(timers.into_iter().skip(incoming_len - MAX_PENDING_TIMERS));
        return;
    }
    if queue.len() + incoming_len > MAX_PENDING_TIMERS {
        let overflow = queue.len() + incoming_len - MAX_PENDING_TIMERS;
        queue.drain(0..overflow);
    }
    queue.extend(timers);
}
