//! Exercise the real CSS, layout, display-list and tile paths without the network.
use crate::WebView;
use std::time::Instant;

fn stripes(rows: usize) -> String {
    format!(
        "<style>
        html,body {{padding:0;margin:0}}
        .a,.b {{height:128px;background-color:#164169}}
        .b {{background-color:#037a67}}
        .pulse {{height:20px;width:32px;background-color:#dd1200;animation:fade 1s linear infinite}}
        @keyframes fade {{from {{opacity:0.1}} to {{opacity:0.9}}}}
        </style><body>{}</body>",
        "<div class=a><div class=pulse></div></div><div class=b></div>".repeat(rows / 2)
    )
}

fn finish_layout(view: &mut WebView) {
    for _ in 0..24 {
        if !view.deferred_layout_upgrade_needed(view.total_height()) {
            return;
        }
        view.upgrade_deferred_layout();
    }
    panic!("progressive layout did not converge");
}

fn verify(view: &WebView, y: i32, pixels: &mut [u32]) {
    let width = view.page_width as usize;
    let gutter = if view.headless { 0 } else { crate::scroll_metrics::BAR_EXTENT as usize };
    assert_eq!(width + gutter, view.viewport_width as usize);
    let pixels = &mut pixels[..width * view.viewport_height as usize];
    view.snapshot_viewport_pixels(pixels, width, view.viewport_height as usize, y);
    for (dy, row) in pixels.chunks_exact(width).enumerate() {
        let doc_y = y as usize + dy;
        let expected = [0xff164169, 0xff037a67][(doc_y / 128) % 2];
        // The animated area occupies the first 32 pixels only.
        if let Some(x) = (32..width).find(|&x| row[x] != expected) {
            panic!(
                "scroll {y}, pixel ({x},{doc_y}) was {:#x}, expected {expected:#x}",
                row[x]
            );
        }
    }
}

#[test]
fn one_frame_scroll_has_all_pixels_on_long_animated_page() {
    let (w, h) = (160, 601);
    let mut view = WebView::new(w, h);
    view.set_html_no_js(&stripes(1536));
    finish_layout(&mut view);
    assert_eq!(view.total_height(), 196608);
    let mut pixels = vec![0; (w * h) as usize];
    let bottom = view.total_height() - h as i32;
    let jumps = [32767, 65534, 131075, bottom, 201, 179000, 0];
    for y in (0..4096).step_by(53).chain(jumps) {
        view.scroll_view().set_state(y as u32);
        view.render_scroll_frame_at(y);
        verify(&view, y, &mut pixels);
        assert!(view.tick_visual_only(16));
        verify(&view, y, &mut pixels);
    }
}

#[test]
fn progressive_scroll_preserves_layout_budget_while_js_worker_owns_dom() {
    let (w, h) = (900, 600);
    let mut view = WebView::new(w, h);
    view.set_html_no_js(&stripes(1536));
    let mut pixels = vec![0; (w * h) as usize];
    for _ in 0..24 {
        let y = view.total_height() - h as i32;
        if !view.deferred_layout_upgrade_needed(y) {
            break;
        }
        let style_budget = view.deferred_style_node_budget;
        let layout_budget = view.deferred_layout_budget_px;
        let worker = view.take_js_execution_state().unwrap();
        view.scroll_view().set_state(y as u32);
        view.render_scroll_frame_at(y);
        view.upgrade_deferred_layout();
        assert_eq!(view.deferred_style_node_budget, style_budget);
        assert_eq!(view.deferred_layout_budget_px, layout_budget);
        verify(&view, y, &mut pixels);
        view.finish_js_execution_state(worker);
        view.upgrade_deferred_layout();
        view.render_scroll_frame_at(y);
        verify(&view, y, &mut pixels);
    }
    assert_eq!(view.total_height(), 196608);
}

#[test]
fn small_scroll_viewport_covers_crossing_tile_boundaries() {
    let (w, h) = (80, 73);
    let mut view = WebView::new_headless(w, h);
    view.set_html_no_js(&stripes(60));
    let mut pixels = vec![0; (w * h) as usize];
    for y in [0, 252, 512, 767, 891, 1023, 5000, 254] {
        view.render_scroll_frame_at(y);
        verify(&view, y, &mut pixels);
    }
}

#[test]
#[ignore = "timing probe"]
fn animated_scroll_time() {
    let (w, h) = (1024, 768);
    let mut view = WebView::new(w, h);
    view.set_html_no_js(&stripes(1536));
    finish_layout(&mut view);
    let mut pixels = vec![0; (w * h) as usize];
    let mut samples = Vec::new();
    for y in (0..1920)
        .step_by(32)
        .chain((0..180000).step_by(3000))
        .chain((0..180000).rev().step_by(3000))
    {
        let start = Instant::now();
        view.scroll_view().set_state(y as u32);
        view.render_scroll_frame_at(y);
        assert!(view.tick_visual_only(16));
        samples.push(start.elapsed().as_micros());
        verify(&view, y, &mut pixels);
    }
    samples.sort_unstable();
    println!(
        "animated scroll {} frames in us: p50 {} p95 {} max {}",
        samples.len(),
        samples[samples.len() / 2],
        samples[samples.len() * 95 / 100],
        samples.last().unwrap()
    );
}

#[test]
fn body_wallpaper_and_translucent_offset_image_survive_rasterization() {
    let mut view = WebView::new(120, 80);
    view.set_html_no_js(
        "<style>html,body{margin:0;width:100%;height:100%}
        body{background-image:url(hero);background-size:cover;background-position:center}
        img{position:absolute;left:45px;top:4px;opacity:0.5;width:20px;height:20px}
        </style><body><img src='icon'></body>",
    );
    view.add_image("hero", vec![0xff0000ff; 16], 4, 4);
    view.add_image("icon", vec![0xffff0000; 16], 4, 4);
    view.relayout();
    let mut pixels = vec![0; 120 * 80];
    view.snapshot_viewport_pixels(&mut pixels, 120, 80, 0);
    for (x, y) in [(0, 0), (119, 79), (44, 8), (65, 8), (10, 10)] {
        assert_eq!(pixels[y * 120 + x], 0xff0000ff, "wallpaper at {x},{y}");
    }
    let pixel = pixels[10 * 120 + 50];
    assert!((125..=130).contains(&(pixel & 255)), "{pixel:08x}");
    assert!((125..=130).contains(&((pixel >> 16) & 255)), "{pixel:08x}");
}

#[test]
fn backdrop_blurs_the_clipped_background_without_adding_white() {
    let mut view = WebView::new(120, 80);
    view.set_html_no_js(
        "<style>html,body{margin:0;width:100%;height:100%;background:#000}
        #stripe{height:80px;width:60px;background:#ff0000}
        #glass{position:absolute;left:40px;top:15px;width:40px;height:40px;backdrop-filter:blur(4px)}
        </style><body><div id=stripe></div><div id=glass></div></body>",
    );
    let mut pixels = vec![0; 120 * 80];
    view.snapshot_viewport_pixels(&mut pixels, 120, 80, 0);
    assert_eq!(pixels[30 * 120 + 70], 0xff000000);
    assert_eq!(pixels[10 * 120 + 60], 0xff000000);
    assert_eq!(pixels[30 * 120 + 45], 0xffff0000);
    let edge = pixels[30 * 120 + 60];
    assert_eq!(edge & 0xffff, 0);
    assert!((1..255).contains(&((edge >> 16) & 255)), "{edge:08x}");
}

#[test]
fn viewport_overflow_propagates_from_body_unless_html_overrides_it() {
    for (html, body, expected) in [
        ("", "overflow:hidden", 240),
        ("overflow:hidden", "", 240),
        ("overflow:auto", "overflow:hidden", 1200),
        ("", "overflow-x:hidden", 1200),
    ] {
        let mut view = WebView::new(360, 240);
        view.set_html_no_js(&format!(
            "<html><head><style>html,body{{padding:0;margin:0}}html{{{html}}}body{{{body}}}</style></head>\
             <body><div style='height:1200px'></div></body></html>"
        ));
        assert_eq!(view.total_height(), expected, "html={html} body={body}");
    }
}

#[test]
fn nested_flex_rows_have_no_trailing_gap() {
    let mut view = WebView::new(340, 240);
    view.set_html_no_js(
        "<style>body{margin:0}div{display:flex;align-items:center;gap:10px}
         i{width:12px;height:12px}</style>
         <body><div><div><i></i><i></i></div></div></body>",
    );
    let root = view.layout_root_ref().unwrap();
    assert_eq!(root.children[0].height, 12);
    assert_eq!(root.children[0].children[0].height, 12);
}

#[test]
fn background_radius_clips_the_box_independently_of_the_bitmap_size() {
    let mut view = WebView::new(96, 64);
    view.set_html_no_js(
        "<style>body{margin:0;background:#204080}
         div{width:32px;height:32px;border-radius:16px;background-image:url(icon);
             background-repeat:no-repeat;background-position:center}
         </style><body><div></div></body>",
    );
    for size in [50, 12, 32] {
        view.add_image("icon", vec![0xffff0000; (size * size) as usize], size, size);
        view.relayout();
        let mut pixels = vec![0; 96 * 64];
        view.snapshot_viewport_pixels(&mut pixels, 96, 64, 0);
        for (x, y) in [(0, 0), (31, 0), (0, 31), (31, 31)] {
            assert_eq!(pixels[y * 96 + x], 0xff204080, "size {size}, corner {x},{y}");
        }
        assert_eq!(pixels[16 * 96 + 16], 0xffff0000);
        assert_eq!(pixels[10 * 96 + 10], 0xffff0000, "inner corner of size {size}");
    }
}

#[test]
fn gradient_inside_rounded_window_retains_alpha_and_corner_clip() {
    let mut view = WebView::new(96, 80);
    view.set_html_no_js(
        "<style>body{margin:0;background:#204080}
         main{width:80px;height:72px;border-radius:12px;overflow:hidden}
         div{width:20px;height:20px;border-radius:999px;
             background:linear-gradient(180deg,rgba(255,255,255,.5),rgba(255,255,255,.5))}
         </style><body><main><div></div></main></body>",
    );
    let mut pixels = vec![0; 96 * 80];
    view.snapshot_viewport_pixels(&mut pixels, 96, 80, 0);
    assert_eq!(pixels[19], 0xff204080);
    for p in [pixels[10 * 96 + 10], pixels[96 + 10]] {
        assert!((141..=145).contains(&((p >> 16) & 255)), "{p:08x}");
        assert!((189..=193).contains(&(p & 255)), "{p:08x}");
    }
}

#[test]
fn font_lists_resolve_case_quotes_and_style_without_losing_fallback_order() {
    let mut view = WebView::new(360, 240);
    view.register_system_font("FALLBACK", 4);
    view.register_web_font("Example", 17);
    view.register_web_font_with_style("Example", 700, true, 19);
    view.set_html_no_js("<body>Hi</body>");
    assert_eq!(crate::lookup_web_font(" 'eXample' "), Some(17));
    assert_eq!(crate::lookup_web_font("unknown, Fallback, EXAMPLE"), Some(4));
    assert_eq!(crate::lookup_web_font_variant("Unknown, \"EXAMPLE\"", 700, true), Some(19));
    assert_eq!(crate::lookup_web_font("'aHEM'"), Some(crate::SYNTHETIC_AHEM_FONT_ID));
}

#[test]
fn navigation_preserves_platform_fonts_and_discards_document_overrides() {
    let mut view = WebView::new(360, 240);
    view.register_system_font("monospace", 4);
    view.navigate_clear();
    view.set_html_no_js("<body><code>Hello</code></body>");
    assert_eq!(crate::lookup_web_font("Unknown, monospace"), Some(4));
    assert!(!view.has_web_font_style("monospace", 400, false));
    view.register_web_font("monospace", 25);
    assert_eq!(view.web_font_id("monospace"), Some(25));
    view.navigate_clear();
    assert_eq!(view.web_font_id("monospace"), Some(4));
}

#[test]
fn late_whitespace_rule_preserves_indentation_and_lines_between_spans() {
    let mut view = WebView::new(480, 200);
    view.set_html_no_js(
        "<style>body{margin:0}div{font:12px monospace;line-height:20px}</style>\
         <body><div><span>  ██</span>\n<span>  ╚═</span>\n<span>  XY</span></div></body>",
    );
    let height = view.layout_root_ref().unwrap().children[0].height;
    view.add_stylesheet("div{white-space:pre}");
    view.relayout();
    let root = view.layout_root_ref().unwrap();
    let block = &root.children[0];
    assert!(block.height >= height * 3, "{} vs {}", block.height, height);
    let id = block.node_id.unwrap();
    assert_eq!(view.dom().unwrap().text_content(id), "  ██\n  ╚═\n  XY");
}

#[test]
fn captured_mouse_drag_keeps_target_and_separates_page_and_client_coordinates() {
    let mut view = WebView::new(480, 240);
    view.set_html_no_js(
        "<style>body{margin:0;height:600px} #handle{position:absolute;top:80px;left:8px;width:120px;height:40px}</style>
         <body><div id='handle'>Move</div></body>",
    );
    view.execute_js(&[String::from(r#"
        const h = document.getElementById('handle');
        h.addEventListener('pointerdown', e => {
            h.setPointerCapture(e.pointerId);
            document.body.releasePointerCapture(e.pointerId);
            console.log('down/' + h.hasPointerCapture(e.pointerId) + '/' + e.pointerType);
        });
        h.addEventListener('pointermove', e => {
            h.style.left = e.clientX + 'px';
            console.log('move/' + e.clientX + '/' + e.clientY + '/' + e.pageY + '/' + e.buttons);
        });
        h.addEventListener('pointerup', e => console.log('up/' + e.buttons));
        document.addEventListener('mouseup', e => console.log('released/' + h.hasPointerCapture(1)));
    "#)]);
    let handle = view.hit_test_node_viewport(64, 40, 60);
    assert!(view.dispatch_mouse_input(handle, 64, 40, 60, Some(true)));
    assert!(view.handle_mouse_move_at_viewport(242, 120, 60));
    view.dispatch_mouse_input(None, 242, 120, 60, Some(false));
    view.handle_mouse_move_at_viewport(274, 158, 60);
    let output = view.js_console().join("\n");
    for expected in ["down/true/mouse", "move/242/120/180/1", "up/0", "released/false"] {
        assert!(output.contains(expected), "{expected} in {output:?}");
    }
    assert_eq!(output.matches("move/").count(), 1);
    view.relayout();
    assert_eq!(view.node_bounds(handle.unwrap()).unwrap().0, 242);
}

#[test]
fn hit_testing_respects_visibility_and_paint_order() {
    let mut view = WebView::new(480, 240);
    view.set_html_no_js(r#"
        <style>
          body {margin:0}
          div {position:fixed;left:2px;top:2px;width:180px;height:80px}
          #first {z-index:5}
          #second {z-index:2}
          #hidden {z-index:10; visibility:hidden}
        </style>
        <body><div id="first"></div><div id="second"></div><div id="hidden"></div></body>
    "#);
    let id = view.hit_test_node_viewport(30, 30, 0).unwrap();
    assert_eq!(view.dom().unwrap().attr(id, "id"), Some("first"));
}

/// Native text fields are above the painted page and must give way to fixed
/// layers, also on pages that scroll.
#[test]
fn text_fields_hide_behind_fixed_layers() {
    let mut view = WebView::new(480, 240);
    view.set_html_no_js(r#"
        <style>
          body {margin:0; height:2000px; position:relative}
          input {position:absolute; left:20px; width:120px; height:20px}
          #header {position:fixed; left:0; top:0; width:480px; height:40px; background:white}
          #header label {position:absolute; left:20px; top:10px; width:120px; height:20px}
          #dialog {position:fixed; left:0; top:100px; width:200px; height:60px; background:white}
        </style>
        <body>
          <input id="low" style="top:300px"><input id="under" style="top:120px">
          <input id="right" style="left:300px; top:300px">
          <div id="header"><input id="search" style="top:10px"><label>Search</label></div>
          <div id="dialog"></div>
        </body>
    "#);
    let field = |view: &WebView, x, y, scroll| view.hit_test_form_control_viewport(x, y, scroll).is_some();
    view.render_viewport_at(0);
    assert!(field(&view, 60, 20, 0), "a label in the same layer hides nothing");
    assert!(!field(&view, 60, 130, 0), "the dialog covers the field");
    // The lower field passes the dialog, and the upper one comes free.
    view.render_viewport_at(90);
    assert!(field(&view, 60, 220, 90));
    view.render_viewport_at(60);
    assert!(field(&view, 60, 70, 60));
    view.render_viewport_at(180);
    assert!(!field(&view, 60, 130, 180));
    assert!(field(&view, 340, 130, 180));
    view.render_viewport_at(290);
    assert!(!field(&view, 340, 20, 290), "the header covers the field");
}

#[test]
#[ignore = "timing probe, run explicitly on a release build"]
fn measure_resource_geometry() {
    let mut view = WebView::new(900, 600);
    view.set_html_no_js(&stripes(1536));
    finish_layout(&mut view);
    let count = view.dom().unwrap().nodes.len();
    let worker = view.take_js_execution_state().unwrap();
    let start = Instant::now();
    let mut seen = 0;
    for _ in 0..4 {
        for id in 0..count {
            seen += std::hint::black_box(view.node_bounds(id)).is_some() as usize;
        }
    }
    eprintln!("{} bounds, {} boxes in {:?}", 4 * count, seen, start.elapsed());
    assert!(seen >= 4 * 1536);
    view.finish_js_execution_state(worker);
}

#[test]
fn image_bounds_survive_worker_handoff_and_follow_relayout() {
    let mut view = WebView::new(480, 240);
    view.set_html_no_js(
        "<style>body{margin:0}</style><body><div id='gap' style='height:16px'></div><img id='image' src='test' width='40' height='20'></body>"
    );
    let id = view.hit_test_node_viewport(5, 25, 0).unwrap();
    assert_eq!(view.dom().unwrap().attr(id, "id"), Some("image"));
    let bounds = view.node_bounds(id).unwrap();
    let mut worker = view.take_js_execution_state().unwrap();
    assert_eq!(view.node_bounds(id), Some(bounds));
    worker.execute_script_source("document.getElementById('gap').style.height='80px'".into());
    assert_eq!(view.node_bounds(id), Some(bounds));
    assert!(view.finish_js_execution_state(worker));
    assert_eq!(view.node_bounds(id).unwrap().1, bounds.1 + 64);
}

#[test]
fn lazy_image_finishing_during_script_invalidates_its_tiles() {
    let mut view = WebView::new(120, 80);
    view.set_html_no_js(
        "<style>body{margin:0}.Lazy{opacity:0}.loaded{opacity:1}</style>
         <body><img class='Lazy loading' width='40' height='40' src='test.png'></body>"
    );
    let worker = view.take_js_execution_state().unwrap();
    view.add_image_and_get_layout_effect("test.png", vec![0xff3355ff; 16], 4, 4);
    assert!(view.finish_js_execution_state(worker));
    let mut pixels = vec![0; 120 * 80];
    view.snapshot_viewport_pixels(&mut pixels, 120, 80, 0);
    assert_eq!(pixels[20 * 120 + 20], 0xff3355ff);
}

#[test]
fn column_flex_auto_minimum_preserves_content_unless_shrink_is_explicit() {
    for (style, expected) in [("", 360), ("min-height:0", 120), ("overflow:auto", 120)] {
        let mut view = WebView::new(480, 240);
        view.set_html_no_js(&format!(
            "<style>body{{margin:0}}section{{display:flex;flex-direction:column;height:120px}}
            main{{display:flex;flex-direction:column;{style}}}article{{height:180px;flex-shrink:0}}
            </style><body><section><main id='feed'><article></article><article></article></main></section></body>"
        ));
        let dom = view.dom().unwrap();
        let feed = (0..dom.nodes.len()).find(|&id| dom.attr(id,"id") == Some("feed")).unwrap();
        assert_eq!(view.node_bounds(feed).unwrap().3, expected, "{style}");
    }
}

#[test]
fn pre_wrap_has_soft_breaks_and_pre_preserves_unbroken_lines() {
    for (mode, wrapped) in [("pre-wrap", true), ("pre", false)] {
        let mut view = WebView::new(480, 240);
        view.set_html_no_js(&format!(
            "<style>body{{margin:0}}p{{margin:0;width:85px;white-space:{mode};line-height:20px}}</style>
            <body><p id='text'>aaa  bbb  ccc  ddd  eee  fff</p></body>"
        ));
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id,"id") == Some("text")).unwrap();
        let height = view.node_bounds(id).unwrap().3;
        assert_eq!(height >= 40, wrapped, "{mode} height={height}");
    }
}

#[test]
fn vertical_gutter_reflows_the_page_and_releases_on_navigation() {
    let mut view = WebView::new(900, 547);
    let bar = crate::scroll_metrics::BAR_EXTENT as i32;
    let long = "<style>body{margin:0}div{width:100%;height:900px}</style><div id='wide'></div>";
    view.set_html_no_js(long);
    let check = |v: &WebView, width| {
        let dom = v.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("wide")).unwrap();
        assert_eq!(v.node_bounds(id).unwrap().2, width);
        assert_eq!(v.page_width, width);
    };
    check(&view, 900 - bar);
    assert_eq!(view.viewport_width(), 900);
    view.resize(600, 547);
    check(&view, 600 - bar);
    view.resize(600, 901);
    check(&view, 600);
    view.resize(900, 547);
    check(&view, 900 - bar);
    view.set_html_no_js("<body style='margin:0'><div id='wide' style='height:20px'></div></body>");
    check(&view, 900);
    let mut offscreen = WebView::new_headless(900, 547);
    offscreen.set_html_no_js(long);
    check(&offscreen, 900);
}

#[test]
fn desktop_overflow_is_painted_without_reflowing_normal_content() {
    let mut view = WebView::new_headless(360, 240);
    view.set_html_no_js(
        "<style>body{margin:0}header{width:600px;height:60px;background:#1280aa}
         main{width:100%;height:40px;background:#ffaa33}</style><body><header></header><main></main></body>",
    );
    assert_eq!((view.page_width, view.paint_width), (360, 600));
    let mut pixels = vec![0; 600 * 240];
    view.snapshot_viewport_pixels(&mut pixels, 600, 240, 0);
    assert_eq!(pixels[599], 0xff1280aa);
    assert_eq!(pixels[80 * 600 + 359], 0xffffaa33);
    assert_ne!(pixels[80 * 600 + 360], 0xffffaa33);
    for rule in ["main{overflow:hidden}", "div{position:fixed}", "div{position:absolute}",
                 "div{visibility:hidden}", "body{overflow-x:hidden}"] {
        view.set_html_no_js(&format!(
            "<style>body{{margin:0}}div{{width:600px;height:60px}}{rule}</style>
             <body><main><div></div></main></body>"));
        assert_eq!(view.paint_width, 360, "{rule}");
    }
}

#[test]
fn fixed_panel_sizes_inline_and_block_frames_against_its_height() {
    for display in ["inline", "block"] {
        let mut view = WebView::new_headless(886, 547);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0}}div{{position:fixed;inset:0;width:100%;height:100%}}iframe{{display:{display};width:100%;height:100%;border:0}}</style><body><div><iframe id='choice'></iframe></div></body>"
        ));
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&i| dom.attr(i,"id") == Some("choice")).unwrap();
        assert_eq!(view.node_bounds(id).unwrap().3, 547, "{display}");
        view.resize(600, 375);
        assert_eq!(view.node_bounds(id).unwrap().3, 375, "{display}");
    }
}

#[test]
fn later_nested_dialog_paints_and_hits_above_equal_backdrop() {
    let mut view = WebView::new(480, 240);
    view.set_html_no_js(r#"
        <style>
          body {margin:0}
          .layer {position:absolute;left:0;top:0;width:180px;height:80px;z-index:5}
        </style>
        <body><div class="layer" id="shade"></div><div><div style="position:relative">
        <div class="layer" id="panel"></div></div></div></body>
    "#);
    let id = view.hit_test_node_viewport(30, 30, 0).unwrap();
    assert_eq!(view.dom().unwrap().attr(id, "id"), Some("panel"));
}

#[test]
fn only_visible_full_viewport_modal_owns_the_outer_scroll_area() {
    for (extra, locked) in [("", true), ("opacity:0", false), ("width:100px", false),
        ("visibility:hidden", false), ("position:absolute", false)] {
        let mut view = WebView::new(480, 240);
        view.set_html_no_js(&alloc::format!(r#"<body style="margin:0">
            <div style="height:1500px"></div>
            <div role="dialog" aria-modal="true" style="position:fixed;top:0;left:0;width:100%;height:100%;{extra}">
              <iframe></iframe></div></body>"#));
        assert_eq!(view.total_height() <= 240, locked, "{extra}");
    }
}

#[test]
fn narrow_fixed_modal_needs_a_viewport_backdrop_to_block_document_scrolling() {
    for (extra, locked) in [
        ("", true),
        ("opacity:0", false),
        ("height:40%", false),
        ("visibility:hidden", false),
        ("pointer-events:none", false),
        ("position:absolute", false),
    ] {
        let mut view = WebView::new(480, 240);
        view.set_html_no_js(&alloc::format!(r#"<body style="margin:0">
            <div style="height:1500px"></div>
            <div style="position:fixed;top:0;left:0;width:100%;height:100%;background:black;opacity:0.3;{extra}"></div>
            <div role="dialog" aria-modal="true" style="position:fixed;top:0;left:40px;width:400px;height:240px">
              <div style="height:240px;overflow:auto"><div style="height:600px"></div></div>
            </div></body>"#));
        assert_eq!(view.total_height() <= 240, locked, "{extra}");
        if locked {
            assert!(view.scroll_overflow_at(200, 190, 180));
        }
    }
}

#[test]
fn frame_background_composites_once_over_the_parent_page() {
    fn snapshot(page: &mut WebView) -> Vec<u32> {
        page.relayout();
        for _ in 0..8 {
            if !page.render_viewport_at(0) { break; }
        }
        let mut pixels = vec![0; 120 * 80];
        page.snapshot_viewport_pixels(&mut pixels, 120, 80, 0);
        pixels
    }

    let mut top = WebView::new_headless(120, 80);
    top.set_html_no_js("<body></body>");
    assert_eq!(snapshot(&mut top)[100], 0xffffffff);

    let mut child = WebView::new_child_frame(120, 80);
    child.set_html_no_js("<body style='background:#123456'></body>");
    assert_eq!(snapshot(&mut child)[100], 0xff123456);
    child.set_html_no_js("<body style='margin:0;background:rgba(255,0,0,.5)'></body>");
    let shade = snapshot(&mut child);
    assert!((127..=128).contains(&(shade[120 * 70] >> 24)));
    child.set_html_no_js(r#"<body style="margin:0">
        <div style="width:60px;height:80px;background:rgba(255,0,0,.5)"></div>
        <div style="position:fixed;left:40px;top:10px;width:40px;height:60px;background:white"></div>
    </body>"#);
    let frame = snapshot(&mut child);
    assert_eq!(frame[100] >> 24, 0);
    assert!((127..=128).contains(&(frame[10] >> 24)));
    assert_eq!(frame[10] & 0x00ffffff, 0xff0000);

    let mut parent = WebView::new_headless(120, 80);
    parent.set_html_no_js(r#"<body style="margin:0;background:#0000ff">
        <iframe style="display:block;border:0;width:120px;height:80px"></iframe>
    </body>"#);
    let dom = parent.dom().unwrap();
    let node = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(crate::dom::Tag::Iframe)).unwrap();
    parent.add_image(&crate::iframe_snapshot_key(node), frame, 120, 80);
    let screen = snapshot(&mut parent);
    assert_eq!(screen[100], 0xff0000ff);
    assert_eq!(screen[20 * 120 + 60], 0xffffffff);
    assert!(matches!(screen[10], 0xff80007f | 0xff7f0080));
}

#[test]
fn js_scroll_sizes_follow_retained_wrappers_and_clip_nested_scrollers() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body{margin:0}
        #pane{width:100px;height:50px;overflow:hidden;border:2px solid black}
        #strip{width:320px;height:90px;overflow:auto}
        #wide{width:600px;height:120px}
        aside{position:fixed;left:650px;top:800px;width:300px;height:100px}
        </style><body><main id=pane><div><div id=strip><div id=wide></div></div></div><aside></aside></main></body>"#);
    view.execute_js(&[String::from(r#"
        const pane=document.getElementById('pane'),strip=document.getElementById('strip');
        globalThis.initial=[pane.offsetWidth,pane.clientWidth,pane.clientHeight,pane.scrollWidth,
            pane.scrollHeight,strip.scrollWidth,strip.scrollHeight].join('/');
        strip.style.width='400px';
    "#)]);
    view.execute_js(&[String::from("globalThis.after=pane.scrollWidth;")]);
    let vm = view.js_runtime.engine().vm();
    assert_eq!(vm.get_global("initial").to_js_string(), "104/100/50/320/90/600/120");
    assert_eq!(vm.get_global("after").to_number(), 400.0);
}

#[test]
fn smooth_element_scroll_reports_position_once_across_worker_handoff() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<body><div id=pane style="width:100px;height:40px;overflow:hidden">
        <div style="width:480px;height:40px"></div></div></body>"#);
    view.execute_js(&[String::from(r#"
        const pane=document.getElementById('pane');
        globalThis.seen=[];
        pane.addEventListener('scroll',function(e) {seen.push([e.target===pane,pane.scrollLeft].join('/'));});
        pane.scrollBy({left:140,behavior:'smooth'});
    "#)]);
    let worker = view.take_js_execution_state().unwrap();
    view.advance_smooth_scrolls(100);
    view.advance_smooth_scrolls(1000);
    view.finish_js_execution_state(worker);
    let mut worker = view.take_js_execution_state().unwrap();
    worker.run_timers_with_budget(1, 10);
    view.finish_js_execution_state(worker);
    view.execute_js(&[String::from("globalThis.result=seen.join(',');")]);
    assert_eq!(view.js_runtime.engine().vm().get_global("result").to_js_string(), "true/140");
}

#[test]
fn scripts_scroll_the_page_and_hear_about_it() {
    let mut page = WebView::new_headless(400, 300);
    page.set_url("https://site.test/");
    page.set_html_no_js("<!DOCTYPE html><body style='margin:0'><div style='position:fixed;top:5px;height:9px' id=pin>x</div>\
        <div style='height:500px'></div><p id='a b' style='margin:0;height:100px'>x</p><a name=old>y</a><div style='height:900px'></div>");
    page.relayout();
    page.execute_js(&["const p=document.getElementById('a b'), top=e=>e.getBoundingClientRect().top;\
        window.addEventListener('scroll',e=>console.log('W',scrollY,e.target===document));\
        document.addEventListener('scroll',()=>console.log('D',pageYOffset,document.documentElement.scrollTop));\
        window.report=n=>console.log(n,scrollY,top(p),top(pin));\
        report('0'); scrollTo(0,200); report('1'); scrollBy({top:50}); report('2'); scrollTo(0,1e6)".into()]);
    let limit = page.total_height() - 300;
    assert_eq!(page.take_page_scroll_request(), Some(limit));
    assert_eq!(page.take_page_scroll_request(), None);
    page.render_viewport_at(120);
    page.tick(16);
    page.execute_js(&["report('3'); p.scrollIntoView({block:'nearest'})".into()]);
    assert_eq!(page.take_page_scroll_request(), Some(300));
    page.execute_js(&["p.scrollIntoView({block:'nearest'})".into()]);
    assert_eq!(page.take_page_scroll_request(), None);
    for (script, expected) in [
        ("p.scrollIntoView()", 500), ("p.scrollIntoView(false)", 300), ("p.scrollIntoView({block:'center'})", 400),
        ("location.hash='#a%20b'", 500), ("location.hash='old'", 600), ("location.hash='top'", 0),
        ("document.documentElement.scrollTop=70", 70),
    ] {
        page.execute_js(&[script.into()]);
        assert_eq!(page.take_page_scroll_request(), Some(expected), "{script}");
    }
    assert!(page.follow_fragment("#a%20b") && !page.follow_fragment("#none"));
    assert_eq!(page.take_page_scroll_request(), Some(500));
    assert_eq!(page.js_console().join("|"), "0 0 500 5|1 200 300 5|2 250 250 5|D 120 120|W 120 true|3 120 380 5");
}

/// Fixed and sticky boxes keep their place on the screen, not in the document.
#[test]
fn fixed_and_sticky_boxes_follow_the_view() {
    let mut view = WebView::new_headless(300, 200);
    view.set_html(
        "<style>*{margin:0;padding:0}div{height:20px}#wrap{height:600px}#wide{position:fixed;inset:0;height:auto;pointer-events:none}</style>\
         <div id=head style='position:fixed;top:0;left:0;width:300px;background:#f00'></div>\
         <div id=wide></div><div style='height:300px'></div>\
         <div id=wrap><div id=stick style='position:sticky;top:30px;background:#0f0'><b id=inner>x</b></div></div>\
         <div id=loose style='position:sticky;background:#00f'></div>\
         <div style='height:2000px'></div><div id=foot style='position:sticky;bottom:0;background:#ff0'></div>\
         <script>var ready=1</script>",
    );
    let node = |view: &WebView, name: &str| {
        let dom = view.dom().unwrap();
        (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap()
    };
    let color = |view: &mut WebView, scroll: i32, y: usize| {
        while view.render_viewport_at(scroll) {}
        let mut pixels = vec![0u32; 300 * 200];
        view.snapshot_viewport_pixels(&mut pixels, 300, 200, scroll);
        pixels[y * 300 + 250] & 0xff_ffff
    };
    let line = view.node_bounds(node(&view, "inner")).unwrap().1 - 300;
    // On top of the page nothing has moved, only the foot is held up.
    assert_eq!([5, 100, 190].map(|y| color(&mut view, 0, y)), [0xff0000, 0xffffff, 0xffff00]);
    // The head stays, the sticky box waits below it.
    assert_eq!([5, 40, 60, 190].map(|y| color(&mut view, 500, y)), [0xff0000, 0x00ff00, 0xffffff, 0xffff00]);
    let (head, stick, inner) = (node(&view, "head"), node(&view, "stick"), node(&view, "inner"));
    assert_eq!(view.node_bounds(head).unwrap().1, 500);
    assert_eq!(view.node_bounds(stick).unwrap().1, 530);
    assert_eq!(view.hit_test_node_viewport(250, 5, 500), Some(head));
    assert_eq!(view.hit_test_node_viewport(250, 40, 500), Some(stick));
    assert_eq!(view.node_bounds(inner).unwrap().1, 530 + line);
    // It ends with its containing block, and one without an edge never sticks.
    assert_eq!([5, 15].map(|y| color(&mut view, 890, y)), [0x00ff00, 0x0000ff]);
    assert_eq!(view.node_bounds(stick).unwrap().1, 880);
    assert_eq!(view.node_bounds(node(&view, "loose")).unwrap().1, 900);
    // Back at the top nothing of it is left behind.
    assert_eq!([5, 40, 190].map(|y| color(&mut view, 0, y)), [0xff0000, 0xffffff, 0xffff00]);
    assert_eq!(view.node_bounds(stick).unwrap().1, 300);
}

#[test]
fn table_headers_and_nested_scrollers_hold_sticky_boxes() {
    let mut view = WebView::new_headless(300, 200);
    let rows = "<tr><td>x</td></tr>".repeat(60);
    view.set_html(&format!(
        "<style>*{{margin:0;padding:0;border-spacing:0}}td,th{{height:20px}}</style>\
         <table><thead><tr><th id=th style='position:sticky;top:0'>h</th></tr></thead>{rows}</table>\
         <table><thead id=group style='position:sticky;top:0'><tr><th>h</th></tr></thead>{rows}</table>\
         <div id=box style='height:100px;overflow:auto'><p id=in style='position:sticky;top:0;height:10px'></p>\
         <div style='height:900px'></div></div><script>var ready=1</script>",
    ));
    let node = |view: &WebView, name: &str| {
        let dom = view.dom().unwrap();
        (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap()
    };
    let (th, group, inside) = (node(&view, "th"), node(&view, "group"), node(&view, "in"));
    let start = view.node_bounds(inside).unwrap().1;
    view.render_viewport_at(400);
    assert_eq!(view.node_bounds(th).unwrap().1, 400);
    let second = start - 1220 + 300;
    view.render_viewport_at(second);
    assert_eq!(view.node_bounds(group).unwrap().1, second);
    view.render_viewport_at(start);
    assert!(view.scroll_overflow_at(10, start + 50, 300));
    assert_eq!(view.node_bounds(inside).unwrap().1, start);
}

/// Run with --release --ignored --nocapture.
#[test]
#[ignore]
fn scrolling_below_a_fixed_header() {
    let part = "<div class=c><h3>Title</h3><p>Some words <a href=/x>link</a> and more words here</p><span>x</span></div>".repeat(4000);
    for head in ["", "<div style='position:fixed;top:0;left:0;right:0;height:60px;background:#fff;box-shadow:0 1px 4px #888'>menu</div>"] {
        let mut view = WebView::new_headless(1200, 800);
        view.skip_progressive_layout = true;
        view.set_html(&format!("<style>.c{{border:1px solid #ccc;padding:4px}}</style>{head}{part}"));
        finish_layout(&mut view);
        let mut worst = 0;
        let start = Instant::now();
        for step in 0..200 {
            let one = Instant::now();
            view.render_scroll_frame_at(step * 40);
            worst = worst.max(one.elapsed().as_micros());
        }
        std::eprintln!("head {}: {} us per step, worst {worst}", !head.is_empty(), start.elapsed().as_micros() / 200);
    }
}

#[test]
fn scripts_see_the_page_without_its_scrollbar() {
    let bar = crate::scroll_metrics::BAR_EXTENT as i32;
    for (height, page) in [(3000, 900 - bar), (30, 900)] {
        let mut view = WebView::new(900, 547);
        view.set_html(&alloc::format!("<!DOCTYPE html><body style='margin:0'><div style='height:{height}px'></div>\
            <script>var root=document.documentElement;onload=function(){{document.title=[innerWidth,root.clientWidth,\
            root.offsetWidth,root.scrollWidth,document.body.clientWidth].join()}}</script>"));
        view.execute_js(&["onload()".into()]);
        assert_eq!(view.get_title().as_deref(), Some(&*alloc::format!("900,{page},{page},{page},{page}")));
    }
}

#[test]
fn an_image_that_arrives_late_reaches_tiles_that_are_already_drawn() {
    for (kind, style) in [
        ("background", "background:url(late.png)"),
        ("border", "border:10px solid #000;border-image:url(late.png) 1 fill"),
        ("mask", "background:#0f0;mask-image:url(late.png)"),
    ] {
        let mut view = WebView::new_headless(300, 200);
        view.set_html_no_js(&format!(
            "<style>body{{margin:0}}div{{box-sizing:border-box;margin-top:900px;height:60px;{style}}}</style><body><div></div><p style=height:900px></p>"
        ));
        finish_layout(&mut view);
        let pixel = |view: &WebView| {
            let mut pixels = vec![0; view.page_width as usize * 200];
            view.snapshot_viewport_pixels(&mut pixels, view.page_width as usize, 200, 850);
            pixels[view.page_width as usize * 80 + 150]
        };
        view.render_viewport_at(850);
        assert_ne!(pixel(&view), 0xff00ff00, "{kind} before");
        // The reader is elsewhere when it arrives. The page keeps its layout.
        view.render_viewport_at(0);
        assert!(!view.add_image_and_get_layout_effect("late.png", vec![0xff00ff00; 9], 3, 3));
        view.render_viewport_at(850);
        assert_eq!(pixel(&view), 0xff00ff00, "{kind} after");
    }
}
