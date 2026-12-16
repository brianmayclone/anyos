//! Reproducible CPU workload for the VM, CSS layout and rasterizer. No network.
//! Use release mode and a single test thread for measurements.
use crate::WebView;
use libjs::JsEngine;
use std::time::Instant;

fn median(name: &str, mut work: impl FnMut()) {
    work();
    let mut samples = [0u128; 7];
    for sample in &mut samples {
        let start = Instant::now();
        work();
        *sample = start.elapsed().as_micros();
    }
    samples.sort_unstable();
    println!("{name}: {} us (median, n={})", samples[3], samples.len());
}

#[test]
#[ignore = "timing probe"]
fn frame_time() {
    let mut js = JsEngine::new();
    js.set_step_limit(10_000_000);
    js.eval("function numeric(n) { let total=0; for(let i=0;i<n;++i) total += i*2; return total; }
             function points(n,p) { let total=0; for(let i=0;i<n;++i) total += p.x + p.y; return total; }");
    median("JS numeric 100k", || {
        assert_eq!(js.eval("numeric(100000)").to_number(), 9999900000.)
    });
    median("JS coordinates 100k", || {
        assert_eq!(js.eval("points(100000,{x:4,y:3})").to_number(), 700000.)
    });
    let mut view = WebView::new(800, 600);
    let doc=format!("<style>@keyframes fade {{ from {{ opacity: 0.1; }} to {{ opacity: 0.9; }} }}
        #box {{ width:100px;height:60px;background-color:red;animation: fade 1s linear infinite; }}</style>
        <div id='box'></div>{}","<div style='height:20px'>line</div>".repeat(600));
    view.set_html_no_js(&doc);
    assert!(view.total_height() >= 12000);
    median("JS worker detach/attach 120 times", || {
        for _ in 0..120 {
            let state = view.take_js_execution_state().unwrap();
            assert!(!view.finish_js_execution_state(state));
        }
    });
    median("CSS fade 30 ticks 600 rows", || {
        for _ in 0..30 {
            assert!(view.tick_visual_only(16));
        }
    });
}
