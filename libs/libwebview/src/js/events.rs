//! Events: whom they reach, and the objects that describe them.
use super::*;

impl JsRuntime {
    /// Resolve script focus after any virtual node ids have been committed.
    pub fn keyboard_target(&mut self, dom: &Dom) -> Option<usize> {
        self.focused_element(dom).or_else(|| dom.active_modal()).or_else(|| dom.find_body())
    }

    /// The actual focus, excluding the keyboard fallback to the body or modal.
    pub(crate) fn focused_element(&mut self, dom: &Dom) -> Option<usize> {
        let doc = self.engine.get_global("document");
        let active = doc.get_property("__activeElement");
        let id = element::extract_node_id_pub(&active);
        let resolved = usize::try_from(id).ok().or_else(|| self.real_node_ids.get(id));
        if let Some(dialog) = dom.active_modal() {
            return resolved.filter(|&target| dom.within(target, dialog));
        }
        if let Some(target) = resolved {
            let mut cursor = Some(target);
            while let Some(index) = cursor {
                let node = dom.nodes.get(index)?;
                if index == 0 {
                    return Some(target);
                }
                cursor = node.parent;
            }
            doc.set_hidden_property("__activeElement".into(), JsValue::Null);
        }
        None
    }

    /// Dispatch an event per the W3C DOM Events Level 3 algorithm (§10.3).
    ///
    /// Three phases in order:
    /// 1. **Capture** (eventPhase=1) — listeners registered with `capture:true`,
    ///    fired from the document root down to the parent of `node_id`.
    /// 2. **At-target** (eventPhase=2) — all listeners on `node_id` itself,
    ///    regardless of the capture flag.
    /// 3. **Bubble** (eventPhase=3) — listeners registered with `capture:false`,
    ///    fired from the parent of `node_id` up to the root.
    ///    Skipped when `bubbles` is false (focus, blur, scroll, load, …).
    ///
    /// Returns `true` when the default action should proceed (`preventDefault()`
    /// was not called), `false` when it was cancelled.
    pub fn dispatch_event(
        &mut self,
        dom: &Dom,
        node_id: usize,
        event_name: &str,
        data: &EventData,
    ) -> bool {
        // Build the event path root-first: [root, …, parent, target].
        // Per spec §10.3 step 3 this is the "event path" used for all three phases.
        let path: Vec<usize> = {
            let mut chain = Vec::new();
            let mut cur = Some(node_id);
            while let Some(id) = cur {
                chain.push(id);
                cur = dom.nodes.get(id).and_then(|n| n.parent);
            }
            chain.reverse(); // now root → target
            chain
        };

        // Installed listeners stay immutable throughout dispatch, while the
        // bridge collects additions and removals. Filter in registration
        // order once instead of rescanning every unrelated handler for every
        // ancestor during both capture and bubbling.
        let forced = self.forced_turn();
        let listeners: Vec<_> = self.event_listeners.iter()
            .filter(|listener| listener.on_path(&path, event_name))
            // The load of an element never visits the window.
            .filter(|listener| event_name != "load" || listener.node_id != usize::MAX)
            .collect();
        let escape = matches!(data, EventData::Keyboard { key_code: 27, .. });
        let dismiss = if event_name == "keydown" && escape { dom.active_modal() } else { None };
        let popovers = self.native_api_initialized && element::popover::concerned(dom, &path, event_name, escape);
        // Only native edits set the user-input flag used by length constraints.
        // Script dispatch of an input event does not go through this path.
        let edited = event_name == "input" && matches!(data, EventData::Input { .. });
        if !edited && !popovers && listeners.is_empty() && dismiss.is_none() && !matches!(data, EventData::Submit { .. } | EventData::DialogSubmit { .. } | EventData::MoveFocus { .. }) {
            return true;
        }

        // Whether this event type bubbles by default.
        // (focus/blur/scroll/load do not bubble — they have focused-capture semantics.)
        let bubbles = !matches!(
            event_name,
            "focus" | "blur" | "scroll" | "load" | "unload" | "error" | "volumechange" | "mouseenter" | "mouseleave"
                | "pointerenter" | "pointerleave"
        );
        let cancelable = !matches!(event_name, "scroll" | "load" | "unload" | "volumechange");

        // A standalone event gets its own execution budget. The preceding
        // script and older events may already have consumed theirs.
        self.engine.vm().steps = 0;
        // Set up bridge so DOM-access and event-control native functions work.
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
            forced,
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

        // Build the event object with full W3C properties.
        let target_el = element::make_element(self.engine.vm(), node_id as i64);
        if edited {
            target_el.set_hidden_property("\0userEdited".into(), JsValue::Bool(true));
        }
        let (submission, valid) = match data {
            EventData::Submit { submitter } | EventData::DialogSubmit { submitter } => {
                let guard = element::form_owner::Submission::begin(&target_el);
                let valid = guard.is_some()
                    && element::form_owner::validate(self.engine.vm(), &target_el, *submitter);
                (guard, valid)
            }
            _ => (None, true),
        };
        let entries = element::live_event_path(self.engine.vm(), &target_el, node_id, true);
        if popovers && !escape {
            element::popover::input(self.engine.vm(), "beside", &target_el);
        }
        let evt = build_event_object(self.engine.vm(), event_name, data, target_el.clone(), bubbles, cancelable);
        evt.set_property("composedPath".into(), native_fn("composedPath", element::composed_path));
        // Capture runs from the window down. The target receives both sets of
        // listeners. Each ancestor sees a view scoped to its shadow boundary.
        let mut deliver = |entry: &element::EventPathEntry, phase: u8| {
            let mut matching = listeners.iter().filter(|listener| {
                listener.node_id == entry.key && (phase == 2 || listener.capture == (phase == 1))
            }).peekable();
            if !bridge.immediate_stopped && matching.peek().is_some() {
                element::expose_event_path(&evt, &entries, entry, phase as f64);
                for listener in matching {
                    listener.invoke(self.engine.vm(), &evt, &entry.node);
                    if bridge.immediate_stopped {
                        break;
                    }
                }
            }
            !bridge.propagation_stopped && !bridge.immediate_stopped
        };
        if let EventData::MoveFocus { to } = data {
            element::move_focus(self.engine.vm(), entries[0].node.clone(), *to);
            {
                let active = self.engine.get_global("document").get_property("__activeElement");
                if active.is_object() {
                    let id = element::extract_node_id_pub(&active);
                    box_scroll::reveal(self.engine.vm(), id, "nearest", "nearest", Some(false));
                }
            }
        } else if valid && entries.iter().skip(1).rev().all(|entry| deliver(entry, 1))
            && deliver(&entries[0], 2) && bubbles
        {
            for entry in entries.iter().skip(1) {
                if !deliver(entry, 3) {
                    break;
                }
            }
        }
        element::clear_event_path(&evt, &entries);
        drop(submission);
        let allowed = valid && !evt.get_property("defaultPrevented").to_boolean();

        if let EventData::DialogSubmit { submitter } = data {
            if allowed {
                element::finish_dialog_form(self.engine.vm(), node_id as i64, *submitter);
            }
        }
        let used = popovers && allowed
            && element::popover::input(self.engine.vm(), if escape { "escape" } else { "click" }, &target_el);
        if let Some(id) = dismiss.filter(|_| allowed && !used) {
            element::cancel_dialog(self.engine.vm(), id);
        }

        // Preserve the child bridge through the microtask checkpoint.
        self.engine.vm().drain_microtasks();
        drop(hooks);

        // Collect all side-effects from the dispatch.
        self.active_style_animations.extend(bridge.pending_style_animations);
        self.collect_engine_console();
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
        if !bridge.cancelled_timers.is_empty() {
            self.timers.retain(|t| !bridge.cancelled_timers.contains(&t.id));
        }
        extend_pending_timers(&mut self.timers, bridge.timers);
        self.engine.vm().userdata = core::ptr::null_mut();
        self.storages.save();

        allowed
    }

    pub fn has_event_listener_for_node_path(
        &self,
        dom: &Dom,
        node_id: usize,
        event_name: &str,
    ) -> bool {
        let mut path = Vec::new();
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            path.push(id);
            cur = dom.nodes.get(id).and_then(|n| n.parent);
        }
        self.event_listeners.iter().any(|listener| listener.on_path(&path, event_name))
    }

    /// Apply pending removeEventListener requests collected during JS execution.
    pub(super) fn apply_remove_listeners(&mut self, removals: &BTreeSet<u64>) {
        if !removals.is_empty() {
            self.event_listeners.retain(|l| !removals.contains(&l.registration));
        }
    }
}

pub(super) fn dispatch_resize(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    window_notice(vm, "resize")
}

pub(super) fn window_notice(vm: &mut Vm, name: &str) -> JsValue {
    let win = vm.get_global("window");
    let event = build_event_object(vm, name, &EventData::None, win.clone(), false, false);
    let callbacks = element::synthetic_event_callbacks(vm, usize::MAX, name, None);
    let handler = vm.get_property_invoking_getter(&win, &alloc::format!("on{name}"));
    if !callbacks.iter().any(|cb| cb.callback.strict_eq(&handler)) {
        call_event_listener(vm, &handler, &event, &win);
    }
    for cb in callbacks {
        cb.invoke(vm, &event, &win);
    }
    JsValue::Undefined
}

/// Set a property of an event that a copied one has already.
pub(super) fn fill(event: &JsValue, name: &str, value: JsValue) {
    if let JsValue::Object(event) = event {
        element::put(&mut event.borrow_mut(), name, value);
    }
}

pub(super) fn set_related_target(vm: &mut Vm, event: &JsValue, related: Option<usize>) {
    let related = related.map_or(JsValue::Null, |id| element::make_element(vm, id as i64));
    fill(event, "relatedTarget", related);
}

/// Build a fully-populated W3C event object for `dispatch_event`.
///
/// Sets the common `Event` interface properties and then overlays the
/// type-specific properties from `data` (MouseEvent, KeyboardEvent, …).
pub(super) fn build_event_object(
    vm: &mut Vm,
    event_name: &str,
    data: &EventData,
    target: JsValue,
    bubbles: bool,
    cancelable: bool,
) -> JsValue {
    let class = match data {
        EventData::Mouse { .. } => "MouseEvent",
        EventData::Keyboard { .. } => "KeyboardEvent",
        EventData::Input { .. } => "InputEvent",
        EventData::Focus { .. } => "FocusEvent",
        EventData::Wheel { .. } => "WheelEvent",
        EventData::Pointer { .. } => "PointerEvent",
        EventData::Style { transition, .. } => if *transition { "TransitionEvent" } else { "AnimationEvent" },
        EventData::DialogSubmit { .. } | EventData::Submit { .. } => "SubmitEvent",
        EventData::MoveFocus { .. } => "Event",
        EventData::None => match event_name {
            "click" => "MouseEvent",
            "message" => "MessageEvent",
            "popstate" => "PopStateEvent",
            "focus" | "blur" | "focusin" | "focusout" => "FocusEvent",
            _ => "Event",
        },
    };
    // Events of a kind have the same properties. The later ones are copies.
    let kind = alloc::format!("\0{class}{}", matches!(data, EventData::None | EventData::MoveFocus { .. }));
    let known = get_bridge(vm).and_then(|bridge| bridge.element_wrappers.template(&kind));
    let first = known.is_none();
    let evt = match known {
        Some(event) => JsValue::Object(Rc::new(RefCell::new(event))),
        None => window::event_instance(vm, class),
    };

    // ── W3C Event interface (common to all events) ───────────────────────
    fill(&evt,
        "type",
        JsValue::String(String::from(event_name).into()),
    );
    fill(&evt, "target", target.clone());
    fill(&evt, "currentTarget", target);
    fill(&evt, "bubbles", JsValue::Bool(bubbles));
    fill(&evt, "cancelable", JsValue::Bool(cancelable));
    fill(&evt, "defaultPrevented", JsValue::Bool(false));
    fill(&evt, "composed", JsValue::Bool(true));
    fill(&evt, "isTrusted", JsValue::Bool(true));
    fill(&evt, "timeStamp", JsValue::Number(0.0));
    // eventPhase: 0=NONE before dispatch; updated per phase inside dispatch_event.
    fill(&evt, "eventPhase", JsValue::Number(0.0));
    // ── Type-specific properties ─────────────────────────────────────────
    match data {
        EventData::None | EventData::MoveFocus { .. } => {}
        EventData::Style { transition, name, elapsed_ms } => {
            let key = if *transition { "propertyName" } else { "animationName" };
            fill(&evt, key, JsValue::String(name.clone().into()));
            fill(&evt, "elapsedTime", JsValue::Number(*elapsed_ms as f64 / 1000.0));
            fill(&evt, "pseudoElement", JsValue::String("".into()));
        }
        EventData::DialogSubmit { submitter } | EventData::Submit { submitter } => {
            let button = submitter.map(|id| element::make_element(vm, id)).unwrap_or(JsValue::Null);
            fill(&evt, "submitter", button);
        }

        EventData::Mouse {
            client_x,
            client_y,
            page_x,
            page_y,
            screen_x,
            screen_y,
            offset_x,
            offset_y,
            related,
            button,
            buttons,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
            detail,
        } => {
            fill(&evt, "detail", JsValue::Number(*detail as f64));
            fill(&evt, "clientX", JsValue::Number(*client_x));
            fill(&evt, "clientY", JsValue::Number(*client_y));
            fill(&evt, "pageX", JsValue::Number(*page_x));
            fill(&evt, "pageY", JsValue::Number(*page_y));
            fill(&evt, "screenX", JsValue::Number(*screen_x));
            fill(&evt, "screenY", JsValue::Number(*screen_y));
            fill(&evt, "offsetX", JsValue::Number(*offset_x));
            fill(&evt, "offsetY", JsValue::Number(*offset_y));
            fill(&evt, "x", JsValue::Number(*client_x));
            fill(&evt, "y", JsValue::Number(*client_y));
            fill(&evt, "button", JsValue::Number(*button as f64));
            fill(&evt, "buttons", JsValue::Number(*buttons as f64));
            fill(&evt, "ctrlKey", JsValue::Bool(*ctrl_key));
            fill(&evt, "shiftKey", JsValue::Bool(*shift_key));
            fill(&evt, "altKey", JsValue::Bool(*alt_key));
            fill(&evt, "metaKey", JsValue::Bool(*meta_key));
            fill(&evt, "movementX", JsValue::Number(0.0));
            fill(&evt, "movementY", JsValue::Number(0.0));
            set_related_target(vm, &evt, *related);
        }

        EventData::Keyboard {
            key,
            code,
            key_code,
            which,
            char_code,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
            repeat,
            is_composing,
        } => {
            fill(&evt, "key", JsValue::String(key.clone().into()));
            fill(&evt, "code", JsValue::String(code.clone().into()));
            fill(&evt, "keyCode", JsValue::Number(*key_code as f64));
            fill(&evt, "which", JsValue::Number(*which as f64));
            fill(&evt, "charCode", JsValue::Number(*char_code as f64));
            fill(&evt, "ctrlKey", JsValue::Bool(*ctrl_key));
            fill(&evt, "shiftKey", JsValue::Bool(*shift_key));
            fill(&evt, "altKey", JsValue::Bool(*alt_key));
            fill(&evt, "metaKey", JsValue::Bool(*meta_key));
            fill(&evt, "repeat", JsValue::Bool(*repeat));
            fill(&evt, "isComposing", JsValue::Bool(*is_composing));
            fill(&evt, "location", JsValue::Number(0.0));
            fill(&evt,
                "DOM_KEY_LOCATION_STANDARD",
                JsValue::Number(0.0),
            );
            fill(&evt, "DOM_KEY_LOCATION_LEFT", JsValue::Number(1.0));
            fill(&evt, "DOM_KEY_LOCATION_RIGHT", JsValue::Number(2.0));
            fill(&evt,
                "DOM_KEY_LOCATION_NUMPAD",
                JsValue::Number(3.0),
            );
            // getModifierState stub.
            fill(&evt,
                "getModifierState",
                native_fn("getModifierState", |_, _| JsValue::Bool(false)),
            );
        }

        EventData::Input {
            data: input_data,
            input_type,
            is_composing,
        } => {
            fill(&evt,
                "data",
                match input_data {
                    Some(s) => JsValue::String(s.clone().into()),
                    None => JsValue::Null,
                },
            );
            fill(&evt,
                "inputType",
                JsValue::String(input_type.clone().into()),
            );
            fill(&evt, "isComposing", JsValue::Bool(*is_composing));
            // dataTransfer is null for plain text input.
            fill(&evt, "dataTransfer", JsValue::Null);
        }

        EventData::Focus { related_target_id } => {
            // relatedTarget is the element losing focus (focusin) or gaining it (focusout).
            fill(&evt, "relatedTarget", JsValue::Null);
            let _ = related_target_id; // exposed as Null for now; caller may set via DOM
        }

        EventData::Wheel {
            delta_x,
            delta_y,
            delta_z,
            delta_mode,
            client_x,
            client_y,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
        } => {
            fill(&evt, "deltaX", JsValue::Number(*delta_x));
            fill(&evt, "deltaY", JsValue::Number(*delta_y));
            fill(&evt, "deltaZ", JsValue::Number(*delta_z));
            fill(&evt,
                "deltaMode",
                JsValue::Number(*delta_mode as f64),
            );
            fill(&evt, "DOM_DELTA_PIXEL", JsValue::Number(0.0));
            fill(&evt, "DOM_DELTA_LINE", JsValue::Number(1.0));
            fill(&evt, "DOM_DELTA_PAGE", JsValue::Number(2.0));
            // WheelEvent extends MouseEvent.
            fill(&evt, "clientX", JsValue::Number(*client_x));
            fill(&evt, "clientY", JsValue::Number(*client_y));
            fill(&evt, "ctrlKey", JsValue::Bool(*ctrl_key));
            fill(&evt, "shiftKey", JsValue::Bool(*shift_key));
            fill(&evt, "altKey", JsValue::Bool(*alt_key));
            fill(&evt, "metaKey", JsValue::Bool(*meta_key));
            fill(&evt, "button", JsValue::Number(0.0));
            fill(&evt, "buttons", JsValue::Number(0.0));
        }

        EventData::Pointer {
            client_x,
            client_y,
            page_x,
            page_y,
            screen_x,
            screen_y,
            pointer_id,
            pointer_type,
            pressure,
            tilt_x,
            tilt_y,
            is_primary,
            related,
            button,
            buttons,
            ctrl_key,
            shift_key,
            alt_key,
            meta_key,
        } => {
            // PointerEvent extends MouseEvent.
            fill(&evt, "clientX", JsValue::Number(*client_x));
            fill(&evt, "clientY", JsValue::Number(*client_y));
            fill(&evt, "pageX", JsValue::Number(*page_x));
            fill(&evt, "pageY", JsValue::Number(*page_y));
            fill(&evt, "screenX", JsValue::Number(*screen_x));
            fill(&evt, "screenY", JsValue::Number(*screen_y));
            fill(&evt, "button", JsValue::Number(*button as f64));
            fill(&evt, "buttons", JsValue::Number(*buttons as f64));
            fill(&evt, "ctrlKey", JsValue::Bool(*ctrl_key));
            fill(&evt, "shiftKey", JsValue::Bool(*shift_key));
            fill(&evt, "altKey", JsValue::Bool(*alt_key));
            fill(&evt, "metaKey", JsValue::Bool(*meta_key));
            // PointerEvent-specific.
            fill(&evt,
                "pointerId",
                JsValue::Number(*pointer_id as f64),
            );
            fill(&evt,
                "pointerType",
                JsValue::String(pointer_type.clone().into()),
            );
            fill(&evt, "pressure", JsValue::Number(*pressure));
            fill(&evt, "tangentialPressure", JsValue::Number(0.0));
            fill(&evt, "tiltX", JsValue::Number(*tilt_x));
            fill(&evt, "tiltY", JsValue::Number(*tilt_y));
            fill(&evt, "twist", JsValue::Number(0.0));
            fill(&evt, "isPrimary", JsValue::Bool(*is_primary));
            fill(&evt, "width", JsValue::Number(1.0));
            fill(&evt, "height", JsValue::Number(1.0));
            set_related_target(vm, &evt, *related);
            fill(&evt,
                "getCoalescedEvents",
                native_fn("getCoalescedEvents", |_, _| make_array(Vec::new())),
            );
            fill(&evt,
                "getPredictedEvents",
                native_fn("getPredictedEvents", |_, _| make_array(Vec::new())),
            );
        }
    }

    if let (true, JsValue::Object(event)) = (first, &evt) {
        let mut copy = event.borrow().clone();
        for value in copy.properties.values_mut() {
            // Do not keep elements of the page.
            if matches!(value.value, JsValue::Object(_)) {
                value.value = JsValue::Null;
            }
        }
        if let Some(bridge) = get_bridge(vm) {
            bridge.element_wrappers.add_template(kind, copy);
        }
    }
    evt
}

/// Cancellation belongs to the event, even before dispatch. A listener can
/// cancel another event without changing the enclosing click's default action.
pub(super) fn native_prevent_default(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if vm.current_this.get_property("cancelable").to_boolean() {
        vm.current_this.set_property("defaultPrevented".into(), JsValue::Bool(true));
    }
    JsValue::Undefined
}

/// `event.stopPropagation()` — stops the event from moving to the next node.
///
/// Remaining listeners on the *current* node still fire.
/// Per W3C DOM Events §10.3 step 6.3.
pub(super) fn native_stop_propagation(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        bridge.propagation_stopped = true;
    }
    JsValue::Undefined
}

pub(super) fn listener_capture(vm: &mut Vm, args: &[JsValue]) -> bool {
    match args.get(2) {
        Some(JsValue::Bool(b)) => *b,
        Some(o) if o.is_object() => vm.get_property_invoking_getter(o, "capture").to_boolean(),
        _ => false,
    }
}

pub(super) fn listener_options(vm: &mut Vm, args: &[JsValue]) -> (bool, bool) {
    let capture = listener_capture(vm, args);
    let once = args.get(2).is_some_and(|o| {
        o.is_object() && vm.get_property_invoking_getter(o, "once").to_boolean()
    });
    (capture, once)
}

/// Generic `removeEventListener(event, callback [, capture])` native function.
///
/// Schedules removal via `DomBridge.remove_listeners`.  The actual removal
/// from `JsRuntime.event_listeners` happens after execution completes.
pub(super) fn native_remove_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = arg_string(vm, args, 0);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let capture = listener_capture(vm, args);
    let node_id = if window_event_receiver(vm) {
        usize::MAX
    } else {
        event_listener_node_key(event_target_node_id(vm))
    };
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.listeners_of(node_id).find(|l| {
            !l.inline && l.event == event
                && l.capture == capture && l.callback.strict_eq(&callback)
        }).map(|l| l.registration);
        if let Some(id) = id {
            bridge.remove_listener(id);
        }
    }
    JsValue::Undefined
}

/// `event.stopImmediatePropagation()` — stops all further listeners immediately.
///
/// Unlike `stopPropagation`, this also prevents remaining listeners on the
/// *current* node from being called.  Per W3C DOM Events §10.3 step 6.4.
pub(super) fn native_stop_immediate_propagation(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        bridge.propagation_stopped = true;
        bridge.immediate_stopped = true;
    }
    JsValue::Undefined
}
