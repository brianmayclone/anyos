//! Finding and running the scripts of a page.
use super::*;

impl crate::WebView {
    /// Embedded documents fetch scripts at their parser slots. Modules
    /// share the document's loader and registry with dynamic imports.
    pub fn execute_document_scripts(&mut self) {
        let sources: Vec<String> = self.script_entries().into_iter().map(|entry| match entry {
            ScriptEntry::Inline { text, .. } => text,
            _ => FAILED_SCRIPT.into(),
        }).collect();
        let limits = ScriptExecutionLimits { max_scripts: usize::MAX, max_script_bytes: None, step_limit: None };
        self.execute_page_batch(&sources, limits, &[], true);
    }

    pub(crate) fn execute_page_batch(
        &mut self, scripts: &[String], limits: ScriptExecutionLimits, slots: &[Option<usize>], fetch: bool,
    ) -> bool {
        self.offer_layout();
        let mut dom = match self.dom_val.take() {
            Some(d) => d,
            None => return false,
        };

        let url = self.current_url.clone();
        if fetch {
            self.js_runtime.install_import_map(&dom, &url);
        }
        self.js_runtime
            .execute_with_hook(&dom, &url, scripts, limits, slots, None, fetch);

        // Apply DOM mutations and re-layout.
        let mut changed = false;
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
            changed = true;
        }

        self.dom_val = Some(dom);
        self.apply_script_selection();
        if self.update_canvas_pixels() {
            self.repaint_from_cached_layout();
            changed = true;
        }
        changed
    }
}

impl JsRuntime {
    /// The host resource loader and embedded documents share one map per
    /// document. Only inline maps participate, in document order.
    pub(super) fn install_import_map(&mut self, dom: &Dom, page_url: &str) {
        let vm = self.engine.vm();
        if vm.import_map.is_some() {
            return;
        }
        let mut map = libjs::vm::modules::ImportMap::default();
        let base = dom.base_url(page_url);
        for id in 0..dom.nodes.len() {
            if dom.tag(id) == Some(Tag::Script)
                && dom.attr(id, "type").is_some_and(|kind| kind.trim_ascii().eq_ignore_ascii_case("importmap"))
                && dom.attr(id, "src").is_none() && dom.in_document_tree(id)
            {
                map.read(vm, &dom.text_content(id), base.as_deref().unwrap_or(page_url));
            }
        }
        vm.import_map = Some(map);
    }

    /// Collect all `<script>` entries from the DOM in document order.
    ///
    /// Returns a list of [`ScriptEntry`] — either inline text or external URLs.
    /// The host can then fetch external scripts and pass the resolved texts to
    /// [`execute_script_sources`].
    pub fn collect_script_entries(dom: &Dom) -> Vec<ScriptEntry> {
        let mut entries: Vec<_> = Self::script_nodes(dom).into_iter().map(|(i, mode, src)| {
            if let Some(url) = src {
                ScriptEntry::External { src: String::from(url), mode }
            } else {
                ScriptEntry::Inline { text: dom.text_content(i), mode }
            }
        }).collect();
        // An event attribute can be the document's only script. Run a
        // setup slot so the normal worker instantiates its Window and
        // delivers load after the stylesheet gate.
        if entries.is_empty() && !handler_attributes::of_window(dom).is_empty() {
            entries.push(ScriptEntry::Inline {
                text: String::from(";"),
                mode: ScriptMode::Blocking,
            });
        }
        entries
    }

    fn script_nodes(dom: &Dom) -> Vec<(usize, ScriptMode, Option<&str>)> {
        let mut entries = Vec::new();
        for i in 0..dom.nodes.len() {
            if let NodeType::Element {
                tag: Tag::Script,
                attrs,
            } = &dom.nodes[i].node_type
            {
                if !dom.in_document_tree(i) {
                    continue;
                }
                // Check type attribute — skip non-JS types.
                let kind = attrs.iter().find(|a| a.name == "type")
                    .map(|t| t.value.trim_ascii()).unwrap_or("");
                let is_module = kind.eq_ignore_ascii_case("module");
                if !kind.is_empty() && !is_module && !javascript_mime_essence(kind) {
                    continue;
                }
                // Surf loads modules. Legacy classic-script fallbacks
                // must be excluded before fetching and assigning indices.
                if !is_module && attrs.iter().any(|a| a.name.eq_ignore_ascii_case("nomodule")) {
                    continue;
                }
                let src = attrs
                    .iter()
                    .find(|a| a.name == "src")
                    .map(|a| a.value.as_str());
                let has_async = attrs.iter().any(|a| a.name == "async");
                let has_defer = attrs.iter().any(|a| a.name == "defer");
                // Without src both attributes have no effect on a classic script.
                let mode = if is_module {
                    // Module scripts are deferred by default and must execute
                    // through the module loader so imports, exports, and
                    // once-per-module evaluation semantics are preserved.
                    ScriptMode::Module
                } else if has_async && src.is_some() {
                    ScriptMode::Async
                } else if has_defer && src.is_some() {
                    ScriptMode::Defer
                } else {
                    ScriptMode::Blocking
                };
                if src.is_some_and(str::is_empty)
                    || (src.is_none() && dom.get(i).children.is_empty()) {
                    continue;
                }
                entries.push((i, mode, src));
            }
        }
        // Parser-blocking scripts run first, then the deferred ones, each
        // group in document order. Async scripts depend on nobody.
        entries.sort_by_key(|(_, mode, _)| match mode {
            ScriptMode::Blocking => 0,
            ScriptMode::Defer | ScriptMode::Module => 1,
            ScriptMode::Async => 2,
        });
        entries
    }

    /// Execute pre-resolved script sources (inline or fetched external).
    ///
    /// Call this after the host has resolved all [`ScriptEntry::External`] URLs
    /// into actual source text.  Pass each script's text in the `scripts` slice
    /// (in document order).
    ///
    /// * `url` — the current page URL, used to populate `window.location` /
    ///   `document.location` inside the JS environment.
    pub fn execute_script_sources(&mut self, dom: &Dom, url: &str, scripts: &[String]) {
        self.execute_script_sources_with_limits(
            dom,
            url,
            scripts,
            ScriptExecutionLimits::default(),
        );
    }

    pub fn execute_script_sources_with_limits(
        &mut self,
        dom: &Dom,
        url: &str,
        scripts: &[String],
        limits: ScriptExecutionLimits,
    ) {
        self.execute_indexed_sources(dom, url, scripts, limits, &[]);
    }

    /// Set up the window before the first script. Element objects made
    /// earlier would lack the DOM interfaces for the life of the page.
    pub(crate) fn prepare_window(&mut self, dom: &Dom, url: &str) {
        if !self.native_api_initialized || self.native_api_url != url {
            self.execute_indexed_sources(dom, url, &[String::from(";")], ScriptExecutionLimits::default(), &[None]);
        }
    }

    /// Keep a link to the original script node when asynchronous fetches
    /// run out of order or a failed fetch was skipped by the host.
    pub(crate) fn execute_indexed_sources(
        &mut self,
        dom: &Dom,
        url: &str,
        scripts: &[String],
        limits: ScriptExecutionLimits,
        slots: &[Option<usize>],
    ) {
        self.execute_with_hook(dom, url, scripts, limits, slots, None, false);
    }

    pub(crate) fn execute_with_hook(
        &mut self,
        dom: &Dom,
        url: &str,
        scripts: &[String],
        limits: ScriptExecutionLimits,
        slots: &[Option<usize>],
        mut hook: Option<libjs::StatementHook>,
        fetch: bool,
    ) {
        if scripts.is_empty() {
            return;
        }

        let total_bytes: usize = scripts.iter().map(|s| s.len()).sum();
        js_trace!(
            "[js] {} script(s) to execute, {} bytes total",
            scripts.len(),
            total_bytes
        );

        // Browsers do not reject large application bundles after a fixed VM
        // instruction count. Surf runs page JavaScript on a worker, so the
        // default budget is effectively unbounded; host tests may still set a
        // diagnostic limit via LIBJS_SCRIPT_STEP_LIMIT.
        let script_step_limit = limits
            .step_limit
            .unwrap_or_else(configured_script_step_limit);
        self.engine.set_step_limit(script_step_limit);

        // Set up DOM bridge via userdata.
        js_trace!(
            "[js] setup begin: url={} scripts={} next_timer_id={} cookies_len={}",
            url,
            scripts.len(),
            self.next_timer_id,
            self.cookies.len()
        );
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
        js_trace!(
            "[js] setup bridge ready: mutations={} listeners={} pending_http={} timers={}",
            bridge.mutations.len(),
            bridge.event_listeners.len(),
            bridge.pending_http_requests.len(),
            bridge.timers.len()
        );
        self.engine.vm().userdata = &mut bridge as *mut DomBridge as *mut u8;
        js_trace!(
            "[js] setup userdata installed: frames={} stack={} vm_userdata_set=true",
            self.engine.vm().frames.len(),
            self.engine.vm().stack.len()
        );

        // Set up native host objects (document, window, etc.) once per navigation.
        if !self.native_api_initialized || self.native_api_url != url {
            js_trace!("[js] setup native api begin");
            self.setup_native_api(dom, url, &self.cookies.clone());
            self.native_api_initialized = true;
            self.script_slots = Self::script_nodes(dom).into_iter().map(|(id, mode, _)| (id, mode)).collect();
            self.native_api_url = String::from(url);
            js_trace!(
                "[js] setup native api done: console_msgs={} engine_logs={}",
                self.engine.console_output().len(),
                self.engine.vm().engine_log.len()
            );
        } else {
            js_trace!("[js] setup native api reuse: url={}", url);
            let doc = self.engine.vm().get_global("document");
            if !doc.is_undefined() && self.http_get.as_ref().is_none_or(|h| h.first_party.is_none()) {
                doc.set_property(
                    String::from("cookie"),
                    JsValue::String(self.cookies.clone().into()),
                );
            }
        }

        // Enable property-write interception.
        js_trace!("[js] setup mutation interception begin");
        let hooks = unsafe { HookScope::enter(core::ptr::addr_of_mut!(bridge)) };
        js_trace!(
            "[js] setup mutation interception done: mutation_target=true virtual_nodes_target=true"
        );

        self.shelf.open(self.engine.vm(), &extract_origin(url));

        // Execute each script (with limits to keep UI responsive).
        // The numbers of the host count the scripts of the parsed document.
        // Scripts may have changed, moved or removed some of them since.
        let nodes = core::mem::take(&mut self.script_slots);
        let script_count = scripts.len().min(limits.max_scripts);
        for (idx, script) in scripts.iter().take(script_count).enumerate() {
            #[cfg(feature = "host")]
            if std::env::var_os("LIBWEBVIEW_DEBUG_SCRIPT_GLOBALS").is_some() {
                let d = self.engine.vm().get_global("__d").type_of();
                let d_stub = self.engine.vm().get_global("__d_stub").type_of();
                let require_lazy = self.engine.vm().get_global("requireLazy").type_of();
                anyos_std::println!(
                    "[js-debug] before #{}: __d={} __d_stub={} requireLazy={}",
                    idx,
                    d,
                    d_stub,
                    require_lazy
                );
            }
            if limits
                .max_script_bytes
                .map(|max| script.len() > max)
                .unwrap_or(false)
            {
                anyos_std::println!(
                    "[js] skipping script #{} ({} bytes — too large)",
                    idx,
                    script.len()
                );
                continue;
            }
            // Reset step counter and engine state before each script.
            js_trace!(
                "[js] prepare #{} begin: bytes={} frames={} stack={} last_exc={} pending_exc={}",
                idx,
                script.len(),
                self.engine.vm().frames.len(),
                self.engine.vm().stack.len(),
                self.engine.vm().last_exception.is_some(),
                self.engine.vm().pending_exception.is_some()
            );
            self.engine.vm().steps = 0;
            self.engine.vm().last_exception = None;
            self.engine.set_step_limit(script_step_limit);
            // Clear any leftover call frames from an aborted script.
            self.engine.vm().frames.clear();
            self.engine.vm().stack.clear();
            js_trace!(
                "[js] prepare #{} reset done: frames={} stack={} step_limit={}",
                idx,
                self.engine.vm().frames.len(),
                self.engine.vm().stack.len(),
                self.engine.vm().step_limit
            );
            js_trace!(
                "[js] eval #{}: {} bytes (frames={} stack={})",
                idx,
                script.len(),
                self.engine.vm().frames.len(),
                self.engine.vm().stack.len()
            );
            let slot = slots.get(idx).copied().unwrap_or(Some(idx));
            let doc = self.engine.vm().get_global("document");
            let external = slot.and_then(|slot| nodes.get(slot)).map(|(id, _)| *id)
                .filter(|id| dom.tag(*id) == Some(Tag::Script) && dom.attr(*id, "src").is_some());
            let current = match slot.and_then(|slot| nodes.get(slot)) {
                Some((id, mode)) if !matches!(mode, ScriptMode::Module) && dom.tag(*id) == Some(Tag::Script) => {
                    element::make_element(self.engine.vm(), *id as i64)
                }
                _ => JsValue::Null,
            };
            if let Some((_, mode)) = slot.and_then(|slot| nodes.get(slot)) {
                ready::before_script(self.engine.vm(), mode);
            }
            if fetch {
                if let Some((id, ScriptMode::Module)) = slot.and_then(|slot| nodes.get(slot)) {
                    // The module loader delivers load/error once the graph
                    // settles. Never evaluate module source as a classic script.
                    doc.set_property("currentScript".into(), JsValue::Null);
                    webapi::modules::from_document(self.engine.vm(), dom, *id, script);
                    // The embedded transport is synchronous. Let its promises
                    // settle before starting the next deferred script.
                    self.engine.vm().drain_microtasks();
                    continue;
                }
            }
            // A host-supplied failure must never trigger a second request.
            let fetched = if fetch && !current.is_null() {
                external.and_then(|id| {
                    let src = dom.attr(id, "src")?.trim_ascii();
                    if src.is_empty() || dom.attr(id, "crossorigin")
                        .is_some_and(|mode| mode.eq_ignore_ascii_case("use-credentials"))
                    {
                        return None;
                    }
                    element::parser_script(self.engine.vm(), &current, src)
                })
            } else {
                None
            };
            let script = fetched.as_ref().map_or(script.as_str(), |source| source.text().as_ref());
            let failed = script == FAILED_SCRIPT;
            // Only a script the parser waits for can add to the source text.
            let blocking = matches!(slot.and_then(|slot| nodes.get(slot)), Some((_, ScriptMode::Blocking)));
            doc.set_hidden_property("__parserScript".into(), if blocking { current.clone() } else { JsValue::Null });
            let address = element::script_address(self.engine.vm(), &current);
            doc.set_property(String::from("currentScript"), current);
            let outer = libjs::vm::modules::enter_script(self.engine.vm(), &address, script);
            let result = match (hook.take(), slot) {
                _ if failed => JsValue::Undefined,
                (Some(callback), Some(index)) => self.engine.eval_debug(script, index as u32, callback),
                _ => self.engine.eval_shared(script),
            };
            libjs::vm::modules::leave_script(self.engine.vm(), outer);
            doc.set_property(String::from("currentScript"), JsValue::Null);
            let finish = self.engine.vm().get_property_with_proto(&doc, "__endWrite");
            if blocking && finish.is_function() {
                self.engine.vm().call_value(&finish, &[], doc.clone());
            }
            doc.set_hidden_property("__parserScript".into(), JsValue::Null);

            // --- Per-script diagnostics ---
            let steps_used = self.engine.vm().steps;
            let hit_limit = steps_used > self.engine.vm().step_limit;
            if hit_limit {
                anyos_std::println!(
                    "[js] !! script #{} HIT STEP LIMIT ({}/{}) — execution aborted",
                    idx,
                    steps_used,
                    self.engine.vm().step_limit
                );
            } else {
                js_trace!(
                    "[js] script #{} completed: {} steps (limit {})",
                    idx,
                    steps_used,
                    self.engine.vm().step_limit
                );
            }

            // Check for unhandled exceptions.
            if self.engine.vm().last_exception.is_some() {
                anyos_std::println!("[js] !! script #{} EXCEPTION", idx);
                // The next script runs fresh, also after a failing handler.
                self.engine.vm().steps = 0;
                errors::settle(self.engine.vm(), "script");
            }

            // Print engine log messages from this script.
            {
                let logs = &self.engine.vm().engine_log;
                if !logs.is_empty() {
                    for log_msg in logs.iter() {
                        js_trace!("[js] engine #{}: {}", idx, log_msg);
                    }
                    self.engine.vm().engine_log.clear();
                }
            }

            // The parser goes on only after the handlers of its script.
            if let Some(id) = external {
                self.engine.vm().steps = 0;
                let element = element::make_element(self.engine.vm(), id as i64);
                element::script_done(self.engine.vm(), element, if failed { "error" } else { "load" });
                if self.engine.vm().last_exception.is_some() {
                    self.engine.vm().steps = 0;
                    errors::settle(self.engine.vm(), "script event");
                }
            }

            // Flush console output after each script.
            for msg in self.engine.console_output() {
                js_trace!("[js] console #{}: {}", idx, msg);
                push_console_message(&mut self.console, msg.clone());
            }
            self.engine.clear_console();

            // Print first 80 chars of result if not undefined.
            if !matches!(result, JsValue::Undefined) {
                let r = alloc::format!("{:?}", result);
                let truncated = if r.len() > 80 { &r[..80] } else { &r };
                js_trace!("[js] result #{}: {}", idx, truncated);
            }

            self.install_immediate_scheduler_fast_path();
            self.install_serverjs_define_fast_path();

            #[cfg(feature = "host")]
            if std::env::var_os("LIBWEBVIEW_DEBUG_SCRIPT_EVAL").is_some() {
                let module_count = self.engine.eval(
                    "try{typeof require==='function'&&typeof require('__debug')==='object'?Object.keys(require('__debug').modulesMap||{}).length:-1}catch(e){-2}",
                );
                self.engine.vm().last_exception = None;
                self.engine.vm().pending_exception = None;
                self.engine.vm().frames.clear();
                self.engine.vm().stack.clear();

                let pending_sjs = self.engine.eval(
                    "try{document.querySelectorAll('script[data-sjs]:not([data-processed])').length}catch(e){-1}",
                );
                self.engine.vm().last_exception = None;
                self.engine.vm().pending_exception = None;
                self.engine.vm().frames.clear();
                self.engine.vm().stack.clear();

                let step_limit = self.engine.vm().step_limit;
                let last_exc = self.engine.vm().last_exception.is_some();
                let pending_exc = self.engine.vm().pending_exception.is_some();
                anyos_std::println!(
                    "[js-debug] after #{}: bytes={} steps={} limit={} last_exc={} pending_exc={} modules={:?} pending_sjs={:?}",
                    idx,
                    script.len(),
                    steps_used,
                    step_limit,
                    last_exc,
                    pending_exc,
                    module_count,
                    pending_sjs
                );
            }
        }
        self.script_slots = nodes;
        if scripts.len() > script_count {
            anyos_std::println!(
                "[js] skipped {} script(s) (limit={})",
                scripts.len() - script_count,
                limits.max_scripts
            );
        }

        self.install_serverjs_define_fast_path();
        self.install_serverjs_root_fast_path();

        // Disable interception.
        drop(hooks);

        self.mutations = bridge.mutations;
        self.virtual_nodes = bridge.virtual_nodes;
        self.next_virtual_id = bridge.next_virtual_id;
        self.real_node_ids = bridge.real_node_ids;
        self.element_wrappers = bridge.element_wrappers;
        self.live_frames = bridge.live_frames;
        self.has_documents = bridge.has_documents;
        // Scripts share one document. Keep handlers registered by earlier slots.
        self.event_listeners.extend(bridge.event_listeners);
        self.apply_remove_listeners(&bridge.remove_listeners);
        self.pending_http_requests = bridge.pending_http_requests;
        self.pending_navigation_requests = bridge.pending_navigation_requests;
        self.next_timer_id = bridge.next_timer_id;
        if !bridge.cancelled_timers.is_empty() {
            self.timers.retain(|t| !bridge.cancelled_timers.contains(&t.id));
        }
        extend_pending_timers(&mut self.timers, bridge.timers);
        self.active_style_animations
            .extend(bridge.pending_style_animations);
        self.engine.vm().userdata = core::ptr::null_mut();
        self.storages.save();
        crate::debug_surf!(
            "[js] execute_script_sources complete: {} mutations, {} listeners",
            self.mutations.len(),
            self.event_listeners.len()
        );
    }

    /// Execute all `<script>` tags in the DOM (inline only, skips external).
    ///
    /// This is the legacy method — prefer [`execute_script_sources`] with
    /// [`collect_script_entries`] for full external script support.
    ///
    /// * `url` — the current page URL, used to populate `window.location` /
    ///   `document.location` inside the JS environment.
    pub fn execute_scripts(&mut self, dom: &Dom, url: &str) {
        let entries = Self::collect_script_entries(dom);
        let (slots, scripts): (Vec<_>, Vec<String>) = entries
            .into_iter()
            .enumerate()
            .filter_map(|(slot, entry)| match entry {
                ScriptEntry::Inline { text, .. } => Some((Some(slot), text)),
                ScriptEntry::External { .. } => None,
            })
            .unzip();
        self.execute_indexed_sources(dom, url, &scripts, ScriptExecutionLimits::default(), &slots);
    }
}
