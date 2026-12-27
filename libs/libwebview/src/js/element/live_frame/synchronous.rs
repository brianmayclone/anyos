//! Compare child frame geometry, pixels and event ordering with full rebuilds.
//! Timing probes are opt-in and should run in release mode on a single thread.
use super::{tests::parent, *};

fn panel() -> (WebView, usize) {
    panel_with_rows(320, 180, 180)
}

fn panel_with_rows(width: u32, height: u32, rows: usize) -> (WebView, usize) {
    let url = "https://site.test/a/input.html";
    let (mut page, id) = parent();
    // Embedders lay a page out in the size of its frame.
    page.eval_js_for_devtools(&alloc::format!("f.style.width = '{width}px'; f.style.height = '{height}px'; f.style.border = '0'"));
    page.relayout();
    let mut frame = WebView::new_headless(width, height);
    frame.set_url(url);
    frame.add_stylesheet(
        "#panel {height:40px;background:#d67;} #panel.large {height:90px;background:#876;}",
    );
    let mut html = String::from("<body><button id='resize'>resize</button><div id='panel'></div>");
    for _ in 0..rows {
        html.push_str("<div><span>message</span></div>");
    }
    html.push_str("</body>");
    frame.set_html_no_js(&html);
    frame.execute_js(&[String::from(
        r#"
        const panel = document.querySelector('#panel');
        let large = false;
        document.querySelector('#resize').addEventListener('click', () => {
            large = !large;
            panel.className = large ? 'large' : '';
        });
    "#,
    )]);
    assert!(page.attach_child_frame(id, "input.html", url, Box::new(frame)));
    (page, id)
}

fn toggle(page: &mut WebView) -> i32 {
    let value = page.js_runtime.eval_with_dom(
        r#"f.contentDocument.querySelector('#resize').click();
           f.contentDocument.querySelector('#panel').getBoundingClientRect().height"#,
        page.dom_val.as_ref().unwrap(),
    );
    value.to_number() as i32
}

fn paint(frame: &mut LiveFrame) -> alloc::vec::Vec<u32> {
    frame.flush_layout(true);
    frame.page.render_viewport_at(0);
    let mut pixels = alloc::vec![0; 320 * 180];
    frame
        .page
        .snapshot_viewport_pixels(&mut pixels, 320, 180, 0);
    pixels
}

#[test]
fn reversible_changes_match_a_full_layout_at_every_read_and_paint() {
    let (mut page, id) = panel();
    let (mut reference, other) = panel();
    let mut last = None;
    for batch in 0..2 {
        for step in 0..5 {
            reference
                .js_runtime
                .live_frames
                .get_mut(&other)
                .unwrap()
                .page
                .layout_reuse = None;
            let expected = if (batch + step) % 2 == 0 { 90 } else { 40 };
            assert_eq!(toggle(&mut page), expected);
            assert_eq!(toggle(&mut reference), expected);
            let actual = &page.js_runtime.live_frames[&id].page;
            let rebuilt = &reference.js_runtime.live_frames[&other].page;
            assert_eq!(actual.js_runtime.geometry, rebuilt.js_runtime.geometry);
            assert_eq!(actual.total_height(), rebuilt.total_height());
        }
        let actual = paint(page.js_runtime.live_frames.get_mut(&id).unwrap());
        let frame = reference.js_runtime.live_frames.get_mut(&other).unwrap();
        frame.layout_pending = true;
        let rebuilt = paint(frame);
        assert!(actual == rebuilt);
        assert!(last.as_ref() != Some(&actual));
        last = Some(actual);
    }
}

#[test]
fn completed_layout_survives_a_large_detached_node_arena() {
    let (mut page, id) = panel();
    let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
    let dom = frame.page.dom_val.as_mut().unwrap();
    while dom.nodes.len() < 3000 {
        dom.add_node(NodeType::Comment(String::new()), None);
    }
    for height in [90, 40, 90] {
        assert_eq!(toggle(&mut page), height);
    }
    let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
    let panel_id = selector::find_first(frame.page.dom().unwrap(), "#panel").unwrap();
    let (_, replaced) = frame.page.style_reuse.last_pass();
    let restyled: alloc::vec::Vec<_> = replaced.unwrap().iter().map(|(id, _)| *id).collect();
    assert_eq!(restyled, [panel_id]);
    let (mut reference, other) = panel();
    assert_eq!(toggle(&mut reference), 90);
    assert!(paint(frame) == paint(reference.js_runtime.live_frames.get_mut(&other).unwrap()));
}

#[test]
fn stylesheet_hover_focus_and_structure_invalidate_reversible_changes() {
    let (mut page, id) = panel();
    assert_eq!(toggle(&mut page), 90);
    assert_eq!(toggle(&mut page), 40);
    let child = &mut page.js_runtime.live_frames.get_mut(&id).unwrap().page;
    child.add_stylesheet("#panel.large{height:111px} #panel.large:hover{height:120px} #panel.large:focus{height:130px}");
    assert_eq!(toggle(&mut page), 111);
    assert_eq!(toggle(&mut page), 40);
    let child = &mut page.js_runtime.live_frames.get_mut(&id).unwrap().page;
    let node = selector::find_first(child.dom().unwrap(), "#panel").unwrap();
    child.set_hovered_node(Some(node));
    assert_eq!(toggle(&mut page), 120);
    assert_eq!(toggle(&mut page), 40);
    let child = &mut page.js_runtime.live_frames.get_mut(&id).unwrap().page;
    child.set_focused_node(Some(node), true);
    assert_eq!(toggle(&mut page), 130);
    assert_eq!(toggle(&mut page), 40);
    let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
    frame
        .page
        .js_runtime
        .mutations
        .push(crate::js::DomMutation::SetTextContent {
            node_id: node as i64,
            text: String::from("new label"),
        });
    frame.commit_changes();
    let nodes = frame.page.dom().unwrap().nodes.len();
    assert_eq!(toggle(&mut page), 130);
    assert_eq!(
        page.js_runtime.live_frames[&id]
            .page
            .js_runtime
            .geometry
            .len(),
        nodes
    );
}

#[test]
fn font_changes_size_and_timers_terminate_layout_reuse() {
    use alloc::sync::Arc;
    let (mut page, id) = panel();
    for action in 0..3 {
        assert_eq!(toggle(&mut page), 90);
        let earlier = page.js_runtime.live_frames[&id]
            .page
            .resolved_styles_cache
            .clone();
        assert_eq!(toggle(&mut page), 40);
        let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
        match action {
            0 => frame.page.register_web_font("fixture", 123),
            1 => frame.page.resize(410, 200),
            _ => frame.run_timers(8, 2),
        }
        assert_eq!(toggle(&mut page), 90);
        assert!(!Arc::ptr_eq(
            &earlier,
            &page.js_runtime.live_frames[&id].page.resolved_styles_cache
        ));
        assert_eq!(toggle(&mut page), 40);
    }
}

#[test]
fn reading_endpoints_preserves_lazy_identity_and_live_collections() {
    let mut page = WebView::new_headless(320, 180);
    page.set_html_no_js("<body><div>first<span>a</span><b>second</b><i>third</i>last</div></body>");
    page.execute_js(&[String::from("const row = document.querySelector('div');")]);
    let dom = page.dom_val.as_ref().unwrap();
    let count = page.js_runtime.element_wrappers.len();
    let first = page.js_runtime.eval_with_dom(
        "row.childElementCount === 3 && row.firstChild.data === 'first' && row.lastChild.length === 4",
        dom,
    );
    assert!(first.to_boolean(), "{first:?}");
    assert_eq!(page.js_runtime.element_wrappers.len(), count + 2);
    let value = page.js_runtime.eval_with_dom(
        r#"
        const element = row.firstElementChild, text = row.lastChild;
        const list = row.childNodes;
        row.removeChild(text);
        row.lastChild === row.lastElementChild && row.lastChild.tagName === 'I' &&
        list.length === 4 && list[1] === element && element === row.children[0] &&
        row.firstChild instanceof Text && text.nodeValue === 'last'
    "#,
        dom,
    );
    assert!(value.to_boolean(), "{value:?}");
}

#[test]
fn delegated_events_keep_capture_target_and_bubble_order() {
    let (mut page, id) = parent();
    let url = "https://site.test/a/input.html";
    let mut child = WebView::new_headless(320, 180);
    child.set_url(url);
    child.set_html_no_js("<body><div><button></button></div><aside></aside></body>");
    child.execute_js(&[String::from(
        r#"
        const parentNode = document.querySelector('div');
        const button = document.querySelector('button');
        let seen = '';
        const record = e => { seen += e.eventPhase; };
        document.querySelector('aside').addEventListener('click', record);
        parentNode.addEventListener('click', record, true);
        parentNode.addEventListener('click', record);
        button.addEventListener('click', record);
        button.addEventListener('change', record);
        window.sequence = () => seen;
    "#,
    )]);
    assert!(page.attach_child_frame(id, "input.html", url, Box::new(child)));
    let value = page.js_runtime.eval_with_dom(
        "f.contentDocument.querySelector('button').click(); f.contentWindow.sequence()",
        page.dom_val.as_ref().unwrap(),
    );
    assert_eq!(value.to_js_string(), "123");
}

#[test]
fn proxy_methods_are_shared_but_style_and_class_views_are_per_element() {
    let (mut page, _) = panel();
    let value = page.js_runtime.eval_with_dom(
        r#"const doc = f.contentDocument;
           const a = doc.querySelector('#panel'), b = doc.querySelector('#resize');
           a.setAttribute('class','important');
           const list = a.classList, style = a.style;
           style.color = 'red';
           const first = list.contains('important');
           a.setAttribute('class','urgent');
           a.click === b.click && a.style === style &&
           b.style !== style && b.style.color !== 'red' &&
           first && a.classList === list && list.contains('urgent') &&
           !b.classList.contains('urgent')"#,
        page.dom_val.as_ref().unwrap(),
    );
    assert!(value.to_boolean(), "{value:?}");
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn forced_child_layout_timing() {
    for _ in 0..5 {
        let (mut page, _) = panel();
        let dom = page.dom_val.as_ref().unwrap();
        let start = std::time::Instant::now();
        let result = page.js_runtime.eval_with_dom(
            r#"
            const doc = f.contentDocument;
            const panel = doc.querySelector('#panel');
            let sum = 0;
            for (let i=0; i<50; i++) {
                doc.querySelector('#resize').click();
                sum += panel.getBoundingClientRect().height;
            }
            sum
        "#,
            dom,
        );
        std::eprintln!("forced layout: {:?} result={:?}", start.elapsed(), result);
        assert_eq!(result.to_number(), 3250.0);
    }
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn child_event_timing() {
    let url = "https://site.test/a/input.html";
    let (mut page, id) = parent();
    let mut frame = WebView::new_headless(320, 180);
    frame.set_url(url);
    let mut html = String::from("<body><main><div><div><div><div><div><button>run</button>");
    for _ in 0..1800 {
        html.push_str("<span>item</span>");
    }
    html.push_str("</div></div></div></div></div></main></body>");
    frame.set_html_no_js(&html);
    frame.execute_js(&[String::from(
        r#"
        let runs = 0;
        const button = document.querySelector('button');
        const main = document.querySelector('main');
        const fail = () => { runs = -1; };
        for (const row of document.querySelectorAll('span')) {
            row.addEventListener('click', fail);
            row.addEventListener('change', fail);
        }
        main.addEventListener('click', () => { runs++; }, true);
        button.addEventListener('click', () => { runs++; });
        main.addEventListener('click', () => { runs++; });
        window.count = () => runs;
    "#,
    )]);
    assert!(frame.js_runtime.event_listeners.len() >= 3603);
    assert!(page.attach_child_frame(id, "input.html", url, Box::new(frame)));
    for n in 1..=5 {
        let start = std::time::Instant::now();
        let result = page.js_runtime.eval_with_dom(
            r#"(() => {
                const button = f.contentDocument.querySelector('button');
                for (let i=0; i<200; i++) button.click();
                return f.contentWindow.count();
            })()"#,
            page.dom_val.as_ref().unwrap(),
        );
        std::eprintln!(
            "dispatch through ancestors: {:?} result={:?}",
            start.elapsed(),
            result
        );
        assert_eq!(result.to_number(), (600 * n) as f64);
    }
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn sync_child_dom_timing() {
    let url = "https://site.test/a/input.html";
    for _ in 0..5 {
        let (mut page, id) = parent();
        let mut frame = WebView::new_headless(320, 180);
        frame.set_url(url);
        let mut html = String::from("<body><section>");
        for _ in 0..1800 {
            html.push_str("<div class='row'><label>name</label><span>item</span></div>");
        }
        html.push_str("</section><button id='add'></button><ul></ul></body>");
        frame.set_html_no_js(&html);
        frame.execute_js(&[String::from(
            r#"
            const list = document.querySelector('ul');
            const add = document.querySelector('#add');
            let n = 0;
            add.addEventListener('click', () => {
                const row = document.createElement('li');
                row.className = 'card';
                row.appendChild(document.createTextNode('row ' + (++n)));
                list.appendChild(row);
            });
            window.count = () => n;
            window.walk = () => {
                let length = 0;
                for (let child of document.querySelectorAll('label'))
                    length += child.firstChild.length;
                return length;
            };
        "#,
        )]);
        assert!(page.attach_child_frame(id, "input.html", url, Box::new(frame)));
        let dom = page.dom_val.as_ref().unwrap();
        for (name, code, count) in [
            ("wrap text", "f.contentWindow.walk()", 7200),
            (
                "query from parent",
                "f.contentDocument.querySelectorAll('.row').length",
                1800,
            ),
            (
                "dispatch",
                r#"
                const add = f.contentDocument.querySelector('#add');
                for (let i=0; i<100; i++) add.click();
                f.contentWindow.count()
            "#,
                100,
            ),
            (
                "query again",
                r#"
                let count = 0;
                for (let i=0; i<100; i++)
                    count += f.contentDocument.querySelectorAll('.card').length;
                count
            "#,
                10000,
            ),
        ] {
            let start = std::time::Instant::now();
            let result = page.js_runtime.eval_with_dom(code, dom);
            std::eprintln!("{name}: {:?} result={:?}", start.elapsed(), result);
            assert_eq!(result.to_number(), count as f64);
        }
    }
}

fn click_in_detached_page(page: &mut WebView) -> JsExecutionState {
    // Events of loading would otherwise be due before the picture.
    while page.next_js_task_delay_ms().is_some_and(|delay| delay <= 1) {
        page.run_timers_with_budget(1, 8);
    }
    let mut state = page.take_js_execution_state().unwrap();
    state.execute_script_source(String::from(
        "f.contentDocument.querySelector('#resize').click();",
    ));
    state
}

#[test]
fn detached_paint_matches_inline_and_publishes_only_at_commit() {
    let (mut page, id) = panel();
    let (mut reference, other) = panel();
    let key = crate::iframe_snapshot_key(id);
    let mut state = click_in_detached_page(&mut page);
    let inline = click_in_detached_page(&mut reference);
    assert!(state.runtime.live_frames[&id].layout_pending);
    assert_eq!(state.prepare_child_snapshots(), 1);
    assert_eq!(state.prepare_child_snapshots(), 0);
    assert!(state.has_only_visual_style_updates());
    assert!(!page.has_decoded_image(&key));
    let frame = &state.runtime.live_frames[&id];
    assert!(!frame.dirty && !frame.layout_pending && !frame.paint_pending);
    let buffer = frame.prepared.as_ref().unwrap().pixels.as_ptr();
    assert!(page.finish_js_execution_state(state));
    assert!(reference.finish_js_execution_state(inline));
    let image = page.images.get_ref(&key).unwrap();
    assert_eq!(image.pixels.as_ptr(), buffer);
    let target = reference.images.get_ref(&crate::iframe_snapshot_key(other)).unwrap();
    assert!(image.pixels == target.pixels);
    assert_eq!(
        page.js_runtime.live_frames[&id].page.js_runtime.geometry,
        reference.js_runtime.live_frames[&other].page.js_runtime.geometry
    );
    assert!(!page.update_child_pixels());
}

#[test]
fn pictures_wait_for_due_tasks_but_not_for_long() {
    let (mut page, id) = panel();
    let mut state = click_in_detached_page(&mut page);
    state.execute_script_source(String::from("setTimeout(function () {}, 0)"));
    assert_eq!(state.prepare_child_snapshots(), 0);
    assert!(state.runtime.live_frames[&id].dirty);
    std::thread::sleep(std::time::Duration::from_millis(FRAME_MS as u64 + 4));
    assert_eq!(state.prepare_child_snapshots(), 1);

    state.execute_script_source(String::from("f.contentDocument.querySelector('#resize').click()"));
    assert_eq!(state.prepare_child_snapshots(), 0);
    state.run_worker_tasks(1, 8);
    assert_eq!(state.prepare_child_snapshots(), 1);

    // Observers of the frame may only see a finished layout.
    state.execute_script_source(String::from("f.contentDocument.querySelector('#resize').click(); setTimeout(function () {}, 0)"));
    state.runtime.live_frames[&id].page.js_runtime.intersections.borrow_mut().dirty = true;
    assert_eq!(state.prepare_child_snapshots(), 1);
    state.run_worker_tasks(1, 8);
    state.prepare_child_snapshots();

    // Nobody has to wait for a task of later.
    state.execute_script_source(String::from("f.contentDocument.querySelector('#resize').click(); setTimeout(function () {}, 500)"));
    assert_eq!(state.prepare_child_snapshots(), 1);
}

#[test]
fn detached_paint_respects_geometry_reads_and_later_edits() {
    let (mut page, id) = panel();
    let mut state = click_in_detached_page(&mut page);
    let height = state.runtime.eval_with_dom(
        "f.contentDocument.querySelector('#panel').getBoundingClientRect().height",
        &state.dom,
    );
    assert_eq!(height.to_number(), 90.);
    assert_eq!(state.prepare_child_snapshots(), 1);
    let earlier = state.runtime.live_frames[&id].prepared.as_ref().unwrap().pixels.clone();
    state.execute_script_source(String::from(
        "f.contentDocument.querySelector('#resize').click();",
    ));
    assert!(page.finish_js_execution_state(state));
    let pixels = &page.images.get_ref(&crate::iframe_snapshot_key(id)).unwrap().pixels;
    assert!(*pixels != earlier);
    let height = page.js_runtime.eval_with_dom(
        "f.contentDocument.querySelector('#panel').getBoundingClientRect().height",
        page.dom_val.as_ref().unwrap(),
    );
    assert_eq!(height.to_number(), 40.);
}

#[test]
fn detached_paint_cannot_replace_a_navigated_or_sandboxed_frame() {
    for (name, value) in [("src", "elsewhere.html"), ("srcdoc", "<p>new</p>"), ("sandbox", "")] {
        let (mut page, id) = panel();
        let mut state = click_in_detached_page(&mut page);
        // Mutations to the parent are not committed until the UI owns it again.
        state.runtime.mutations.push(crate::js::DomMutation::SetAttribute {
            node_id: id as i64,
            name: name.into(),
            value: value.into(),
        });
        assert_eq!(state.prepare_child_snapshots(), 1);
        assert!(!state.has_only_visual_style_updates());
        page.finish_js_execution_state(state);
        assert!(!page.has_decoded_image(&crate::iframe_snapshot_key(id)), "{name}");
        assert!(!page.js_runtime.live_frames.contains_key(&id), "{name}");
    }
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn child_paint_handoff_time() {
    let (mut page, id) = panel_with_rows(1024, 768, 2000);
    // Alternate the order so both paths measure both panel states.
    for i in 0..15 {
        for detached in [i % 2 == 0, i % 2 != 0] {
            let mut state = click_in_detached_page(&mut page);
            let start = std::time::Instant::now();
            if detached {
                assert_eq!(state.prepare_child_snapshots(), 1);
            }
            let ui_start = std::time::Instant::now();
            assert!(page.finish_js_execution_state(state));
            let ui_time = ui_start.elapsed();
            let total = start.elapsed();
            assert!(page.has_decoded_image(&crate::iframe_snapshot_key(id)));
            std::eprintln!(
                "handoff detached={detached} ui_ns={} total_ns={}",
                ui_time.as_nanos(),
                total.as_nanos()
            );
        }
    }
}

fn sparse_panel() -> (WebView, usize) {
    let (mut page, id) = panel();
    let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
    // Disconnected nodes keep their JavaScript IDs. The live subtree and
    // computed appearance must remain identical to those of panel().
    let dom = frame.page.dom_val.as_mut().unwrap();
    for _ in 0..PROJECTION_THRESHOLD {
        dom.add_node(NodeType::Comment(String::new()), None);
    }
    (page, id)
}

#[test]
fn projected_reads_match_fully_painted_child_pixels() {
    let (mut page, id) = sparse_panel();
    let (mut control, other) = panel();
    for count in [1, 3, 2] {
        for _ in 0..count {
            assert_eq!(toggle(&mut page), toggle(&mut control));
            let frame = &page.js_runtime.live_frames[&id];
            assert!(frame.projection.is_some());
            assert!(frame.paint_pending);
        }
        let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
        frame.prepare_snapshot(id);
        assert!(!frame.paint_pending);
        let reference = control.js_runtime.live_frames.get_mut(&other).unwrap();
        reference.prepare_snapshot(other);
        assert!(frame.prepared.as_ref().unwrap().pixels == reference.prepared.as_ref().unwrap().pixels);
    }
}

#[test]
fn projection_follows_moved_inserted_and_removed_nodes() {
    let (mut page, id) = sparse_panel();
    let (mut control, other) = panel();
    let mut before = String::new();
    let steps = [
        "late = d.createElement('section'); late.style.height = '33px'; d.body.insertBefore(late, d.body.firstChild)",
        "d.body.appendChild(d.querySelector('#panel'))",
        "late.textContent = 'some words'; late.style.height = '51px'",
        "d.body.removeChild(d.body.children[7]); d.body.removeChild(late)",
        "d.body.children[5].innerHTML = '<p>one</p><p>two</p>'",
        "sheet = d.createElement('style'); sheet.textContent = 'p {height: 70px}'; d.body.appendChild(sheet)",
        "sheet.textContent = 'p {height: 20px}'; d.body.insertBefore(late, d.querySelector('#panel'))",
        "sheet.sheet.insertRule('p {height: 23px !important}', 0)",
        "extra = new CSSStyleSheet(); extra.replaceSync('button {height: 61px}'); d.adoptedStyleSheets = [extra]",
        "d.body.removeChild(sheet)",
        "d.body.insertBefore(sheet, d.body.firstChild)",
    ];
    // The child changes its own document, the parent reads all boxes.
    let install = alloc::format!(
        "var d = document, late, sheet, extra, steps = [{}]; \
         d.querySelector('span').addEventListener('click', function() {{ steps.shift()(); }});",
        steps.map(|step| alloc::format!("function() {{ {step} }}")).join(",")
    );
    for (page, id) in [(&mut page, id), (&mut control, other)] {
        let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
        frame.page.execute_js(&[install.clone()]);
    }
    for step in steps {
        let read = |page: &mut WebView| {
            let script = "(function() { try { \
                 var d = f.contentDocument, out = ''; \
                 globalThis.trigger = globalThis.trigger || d.querySelector('span'); trigger.click(); \
                 var all = d.querySelectorAll('*'); \
                 for (var i = 0; i < all.length; i++) { \
                     var r = all[i].getBoundingClientRect(); \
                     out += all[i].tagName + [r.left, r.top, r.width, r.height] + ';'; \
                 } return out; } catch (e) { return String(e); } })()";
            page.js_runtime.eval_with_dom(script, page.dom_val.as_ref().unwrap()).to_js_string()
        };
        let boxes = read(&mut page);
        assert!(boxes.len() > 1000, "{step}: {boxes}");
        assert_eq!(boxes, read(&mut control), "{step}");
        assert_ne!(boxes, before, "{step}");
        before = boxes;
        assert!(page.js_runtime.live_frames[&id].projection.is_some());
    }
    let frame = page.js_runtime.live_frames.get_mut(&id).unwrap();
    frame.prepare_snapshot(id);
    let reference = control.js_runtime.live_frames.get_mut(&other).unwrap();
    reference.prepare_snapshot(other);
    assert!(frame.prepared.as_ref().unwrap().pixels == reference.prepared.as_ref().unwrap().pixels);
}

#[test]
#[ignore = "manual timing, run in release mode"]
fn projected_geometry_timing() {
    let (mut page, id) = sparse_panel();
    for _ in 0..7 {
        let start = std::time::Instant::now();
        for step in 0..40 {
            assert_eq!(toggle(&mut page), if step % 2 == 0 { 90 } else { 40 });
        }
        page.js_runtime.live_frames.get_mut(&id).unwrap().prepare_snapshot(id);
        eprintln!("40 projected reads and one paint: {:?}", start.elapsed());
    }
}

#[test]
fn child_microtasks_wait_until_the_parent_script_has_finished() {
    let url = "https://site.test/a/input.html";
    let (mut page, id) = parent();
    let mut child = WebView::new_headless(320, 180);
    child.set_url(url);
    child.set_html_no_js("<body><button>go</button></body>");
    child.execute_js(&[String::from(
        r#"
        let seen = '';
        document.querySelector('button').addEventListener('click', () => {
            seen += 'c';
            Promise.resolve().then(() => { seen += 'm'; }).then(() => { seen += 'n'; });
        });
        window.sequence = () => seen;
    "#,
    )]);
    assert!(page.attach_child_frame(id, "input.html", url, Box::new(child)));
    let mut run = |code: &str| {
        page.js_runtime.eval_with_dom(code, page.dom_val.as_ref().unwrap()).to_js_string()
    };
    let button = "f.contentDocument.querySelector('button')";
    let during = run(&alloc::format!(
        "{button}.click(); {button}.click(); f.contentWindow.sequence()"
    ));
    assert_eq!(during, "cc");
    assert_eq!(run("f.contentWindow.sequence()"), "ccmmnn");
}
