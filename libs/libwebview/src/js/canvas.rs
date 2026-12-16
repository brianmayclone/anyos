//! Canvas2D backing stores live with the JS worker. Only changed pixel
//! buffers are copied to the UI's image cache at a script/paint boundary.
mod raster;
use super::{element, get_bridge};
use crate::{
    dom::Tag,
    renderer::raster_utils::{cos_approx, sin_approx},
    WebView,
};
use alloc::{string::String, vec::Vec};
use libjs::{
    vm::{
        native_fn,
        native_typed_array::{self, TypedArrayKind},
    },
    JsValue, Vm,
};
use raster::{Raster, State, IDENTITY};

const MAX_PIXELS: usize = 16 * 1024 * 1024;
const MAX_SIDE: usize = 8192;

pub(super) struct Surface {
    raster: Raster,
    saved: Vec<(State, Vec<JsValue>)>,
}

const STYLE_FIELDS: &[&str] = &[
    "fillStyle",
    "strokeStyle",
    "lineWidth",
    "lineCap",
    "lineJoin",
    "font",
    "textAlign",
    "textBaseline",
    "globalAlpha",
    "globalCompositeOperation",
    "lineDashOffset",
    "__lineDash",
];

pub(super) fn install(ctx: &JsValue) {
    for name in [
        "beginPath",
        "closePath",
        "moveTo",
        "lineTo",
        "arc",
        "ellipse",
        "bezierCurveTo",
        "quadraticCurveTo",
        "rect",
        "roundRect",
        "clip",
        "stroke",
        "fill",
        "fillRect",
        "clearRect",
        "strokeRect",
        "save",
        "restore",
        "scale",
        "translate",
        "rotate",
        "transform",
        "setTransform",
        "getTransform",
        "resetTransform",
        "fillText",
        "strokeText",
        "getImageData",
        "createImageData",
        "putImageData",
        "drawImage",
    ] {
        let method = native_fn(name, draw);
        if let JsValue::Function(f) = &method {
            f.borrow_mut().bound_args.push(JsValue::String(name.into()));
        }
        ctx.set_property(name.into(), method);
    }
    ctx.set_property(
        "setLineDash".into(),
        native_fn("setLineDash", |vm, args| {
            if let Some(list @ JsValue::Array(_)) = args.first() {
                vm.current_this
                    .set_hidden_property("__lineDash".into(), list.clone());
            }
            JsValue::Undefined
        }),
    );
    ctx.set_property(
        "getLineDash".into(),
        native_fn("getLineDash", |vm, _| {
            match vm.current_this.get_property("__lineDash") {
                JsValue::Array(a) => JsValue::new_array(a.borrow().to_dense_vec()),
                _ => JsValue::new_array(Vec::new()),
            }
        }),
    );
}

fn arg(args: &[JsValue], i: usize) -> f32 {
    args.get(i).map_or(0., |v| v.to_number() as f32)
}
fn color(ctx: &JsValue, stroke: bool) -> u32 {
    let style = ctx.get_property(if stroke { "strokeStyle" } else { "fillStyle" });
    let base = crate::css::try_parse_color_pub(&style.to_js_string()).unwrap_or(0xff000000);
    let alpha = ctx.get_property("globalAlpha").to_number().clamp(0., 1.);
    let a = ((base >> 24) as f64 * alpha + 0.5) as u32;
    base & 0xffffff | (a << 24)
}

fn font(ctx: &JsValue) -> (u32, u16) {
    let value = ctx.get_property("font").to_js_string();
    let size = value
        .split_whitespace()
        .find_map(|s| s.strip_suffix("px").and_then(|s| s.parse::<f32>().ok()))
        .unwrap_or(10.)
        .clamp(1., 512.) as u16;
    (if value.contains("mono") { 4 } else { 0 }, size)
}

pub(super) fn measure_text(ctx: &JsValue, text: &str) -> (f64, f64) {
    let (font, size) = font(ctx);
    let (w, h) = libfont_client::measure(font, size, text);
    (w as f64, h as f64)
}

fn text(r: &mut Raster, ctx: &JsValue, args: &[JsValue], stroke: bool) {
    let Some(value) = args.first() else { return };
    let label = value.to_js_string();
    let (family, size) = font(ctx);
    let (w, h) = libfont_client::measure(family, size, &label);
    if w == 0 || h == 0 {
        return;
    }
    let max_width = args
        .get(3)
        .filter(|v| !matches!(v, JsValue::Undefined))
        .map_or(w as f32, |v| v.to_number() as f32);
    if max_width <= 0. || max_width.is_nan() {
        return;
    }
    let width = max_width.min(w as f32);
    let x = arg(args, 1)
        - match ctx.get_property("textAlign").to_js_string().as_str() {
            "right" | "end" => width,
            "center" => width / 2.,
            _ => 0.,
        };
    let y = arg(args, 2)
        - match ctx.get_property("textBaseline").to_js_string().as_str() {
            "top" | "hanging" => 0.,
            "middle" => h as f32 / 2.,
            _ => h as f32,
        };
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let ink = color(ctx, stroke);
    let (left, top) = r.state.map(x, y);
    let [x0, y0, x1, y1] = r.state.clip;
    if r.state.transform[..4] == IDENTITY[..4]
        && width == w as f32
        && left >= x0 as f32
        && top >= y0 as f32
        && left + width <= x1 as f32
        && top + h as f32 <= y1 as f32
    {
        libfont_client::draw_string_buf(
            r.pixels.as_mut_ptr(),
            r.width as u32,
            r.height as u32,
            left as i32,
            top as i32,
            ink,
            family,
            size,
            &label,
        );
        r.dirty = true;
        return;
    }
    // Rotate, scale and clip the glyphs themselves, not just the text origin.
    let count = (w as usize).saturating_mul(h as usize);
    if count > MAX_PIXELS {
        return;
    }
    let mut buffer = alloc::vec![0u32;count];
    libfont_client::draw_string_buf(buffer.as_mut_ptr(), w, h, 0, 0, ink, family, size, &label);
    r.blit(
        &buffer,
        w as usize,
        [0., 0., w as f32, h as f32],
        [x, y, width, h as f32],
        1.,
    );
}

fn readback(vm: &mut Vm, raster: &Raster, args: &[JsValue], copy: bool) -> JsValue {
    let start = if copy { 2 } else { 0 };
    let (w, h) = (arg(args, start) as usize, arg(args, start + 1) as usize);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
        vm.throw_native(vm.make_range_error("Invalid ImageData dimensions"));
        return JsValue::Undefined;
    }
    let data = native_typed_array::create_typed_array(
        vm,
        TypedArrayKind::Uint8Clamped,
        &[JsValue::Number((w * h * 4) as f64)],
    );
    if copy {
        let (x, y) = (arg(args, 0) as i32, arg(args, 1) as i32);
        if let Some(storage) = native_typed_array::get_buffer(&data.get_property("buffer")) {
            let mut out = storage.borrow_mut();
            for row in 0..h {
                let sy = y.saturating_add(row as i32) as usize;
                if sy >= raster.height {
                    continue;
                }
                for col in 0..w {
                    let sx = x.saturating_add(col as i32) as usize;
                    if sx >= raster.width {
                        continue;
                    }
                    let pixel = raster.pixels[sy * raster.width + sx];
                    let [a, r, g, b] = pixel.to_be_bytes();
                    let i = 4 * (row * w + col);
                    out[i..i + 4].copy_from_slice(&[r, g, b, a]);
                }
            }
        }
    }
    let result = JsValue::new_object();
    result.set_property("width".into(), JsValue::Number(w as f64));
    result.set_property("height".into(), JsValue::Number(h as f64));
    result.set_property("data".into(), data);
    result
}

fn writeback(r: &mut Raster, args: &[JsValue]) {
    let Some(img) = args.first() else { return };
    let w = img.get_property("width").to_number() as usize;
    let h = img.get_property("height").to_number() as usize;
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
        return;
    }
    let Some(buf) =
        native_typed_array::get_buffer(&img.get_property("data").get_property("buffer"))
    else {
        return;
    };
    let bytes = buf.borrow();
    if bytes.len() < w * h * 4 {
        return;
    }
    let (x, y) = (arg(args, 1) as i32, arg(args, 2) as i32);
    for row in 0..h {
        let dy = y.saturating_add(row as i32) as usize;
        if dy >= r.height {
            continue;
        }
        for col in 0..w {
            let dx = x.saturating_add(col as i32) as usize;
            if dx >= r.width {
                continue;
            }
            let i = 4 * (row * w + col);
            r.pixels[dy * r.width + dx] =
                u32::from_be_bytes([bytes[i + 3], bytes[i], bytes[i + 1], bytes[i + 2]]);
            r.dirty = true;
        }
    }
}

fn composite(r: &mut Raster, args: &[JsValue], src: &[u32], w: usize, h: usize, alpha: f32) {
    let n = |i| arg(args, i);
    let (sx, sy, sw, sh, dx, dy, dw, dh) = match args.len() {
        3 => (0., 0., w as f32, h as f32, n(1), n(2), w as f32, h as f32),
        5 => (0., 0., w as f32, h as f32, n(1), n(2), n(3), n(4)),
        9 => (n(1), n(2), n(3), n(4), n(5), n(6), n(7), n(8)),
        _ => return,
    };
    r.blit(src, w, [sx, sy, sw, sh], [dx, dy, dw, dh], alpha);
}

fn draw(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((JsValue::String(op), args)) = args.split_first() else {
        return JsValue::Undefined;
    };
    let ctx = vm.current_this.clone();
    let canvas = ctx.get_property("canvas");
    let id = element::extract_node_id_pub(&canvas);
    let w = canvas.get_property("width").to_number() as usize;
    let h = canvas.get_property("height").to_number() as usize;
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
        return JsValue::Undefined;
    }
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let store = bridge.canvases.clone();
    let mut store = store.borrow_mut();
    let source = if op == "drawImage" {
        args.first()
            .and_then(|el| store.get(&element::extract_node_id_pub(el)))
            .map(|s| (s.raster.pixels.clone(), s.raster.width, s.raster.height))
    } else {
        None
    };
    if !store
        .get(&id)
        .is_some_and(|s| s.raster.width == w && s.raster.height == h)
    {
        let used: usize = store
            .iter()
            .filter(|(key, _)| **key != id)
            .map(|(_, s)| s.raster.pixels.len())
            .sum();
        if used + w * h > MAX_PIXELS || store.len() >= 1024 {
            return JsValue::Undefined;
        }
        store.insert(
            id,
            Surface {
                raster: Raster::new(w, h),
                saved: Vec::new(),
            },
        );
    }
    let s = store.get_mut(&id).unwrap();
    let r = &mut s.raster;
    let n = |i| arg(args, i);
    let stroke = || ctx.get_property("lineWidth").to_number() as f32;
    match op.as_str() {
        "beginPath" => r.begin(),
        "closePath" => r.close(),
        "moveTo" | "lineTo" => r.point(r.state.map(n(0), n(1)), op == "moveTo"),
        "bezierCurveTo" => r.curve(
            r.state.map(n(0), n(1)),
            Some(r.state.map(n(2), n(3))),
            r.state.map(n(4), n(5)),
        ),
        "quadraticCurveTo" => r.curve(r.state.map(n(0), n(1)), None, r.state.map(n(2), n(3))),
        "arc" => r.arc(
            (n(0), n(1)),
            n(2),
            n(2),
            0.,
            n(3),
            n(4),
            args.get(5).is_some_and(JsValue::to_boolean),
        ),
        "ellipse" => r.arc(
            (n(0), n(1)),
            n(2),
            n(3),
            n(4),
            n(5),
            n(6),
            args.get(7).is_some_and(JsValue::to_boolean),
        ),
        "rect" | "roundRect" => {
            for (i, p) in r.rectangle(n(0), n(1), n(2), n(3)).into_iter().enumerate() {
                r.point(p, i == 0);
            }
        }
        "clip" => r.clip(),
        "fill" => r.paint(color(&ctx, false), None),
        "stroke" => r.paint(color(&ctx, true), Some(stroke())),
        "clearRect" | "fillRect" | "strokeRect" => {
            let rect = r.rectangle(n(0), n(1), n(2), n(3));
            if op == "strokeRect" {
                r.stroke(&rect, color(&ctx, true), stroke());
            } else {
                r.fill(&rect, color(&ctx, false), op == "clearRect");
            }
        }
        "save" => {
            if s.saved.len() < 256 {
                s.saved.push((
                    r.state,
                    STYLE_FIELDS
                        .iter()
                        .map(|name| ctx.get_property(name))
                        .collect(),
                ));
            }
        }
        "restore" => {
            if let Some((state, styles)) = s.saved.pop() {
                r.state = state;
                for (name, value) in STYLE_FIELDS.iter().zip(styles) {
                    ctx.set_property((*name).into(), value);
                }
            }
        }
        "scale" => r.state.compose([n(0), 0., 0., n(1), 0., 0.]),
        "translate" => r.state.compose([1., 0., 0., 1., n(0), n(1)]),
        "rotate" => {
            let (c, s) = (cos_approx(n(0)), sin_approx(n(0)));
            r.state.compose([c, s, -s, c, 0., 0.]);
        }
        "setTransform" | "transform" => {
            if op == "setTransform" {
                r.state.transform = IDENTITY;
            }
            if args.len() == 6 {
                r.state.compose([n(0), n(1), n(2), n(3), n(4), n(5)]);
            }
        }
        "getTransform" => {
            let result = JsValue::new_object();
            for (key, value) in ["a", "b", "c", "d", "e", "f"].iter().zip(r.state.transform) {
                result.set_property((*key).into(), JsValue::Number(value as f64));
            }
            return result;
        }
        "resetTransform" => r.state.transform = IDENTITY,
        "fillText" | "strokeText" => text(r, &ctx, args, op == "strokeText"),
        "getImageData" | "createImageData" => return readback(vm, r, args, op == "getImageData"),
        "putImageData" => writeback(r, args),
        "drawImage" => {
            if let Some((pixels, width, height)) = source {
                composite(
                    r,
                    args,
                    &pixels,
                    width,
                    height,
                    ctx.get_property("globalAlpha").to_number() as f32,
                );
            }
        }
        _ => {}
    }
    JsValue::Undefined
}

impl WebView {
    pub(crate) fn update_canvas_pixels(&mut self) -> bool {
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        let mut changed = false;
        for (&key, surface) in self.js_runtime.canvases.borrow_mut().iter_mut() {
            let Some(id) = self.js_runtime.resolve_style_node(key) else {
                continue;
            };
            let r = &mut surface.raster;
            if !r.dirty || dom.tag(id) != Some(Tag::Canvas) {
                continue;
            }
            self.images.add(
                crate::canvas_snapshot_key(id),
                r.pixels.clone(),
                r.width as u32,
                r.height as u32,
            );
            r.dirty = false;
            changed = true;
        }
        changed
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::js::selector;

    fn render(page: &mut WebView) -> Vec<u32> {
        page.render_viewport_at(0);
        let mut pixels = alloc::vec![0;128*96];
        page.snapshot_viewport_pixels(&mut pixels, 128, 96, 0);
        pixels
    }

    #[test]
    fn canvas_pixels_reach_tiles_and_update_after_worker_handoff() {
        let mut page = WebView::new(128, 96);
        page.set_html_no_js("<style>html,body{margin:0;padding:0}canvas{display:block}</style><body><canvas width=40 height=24></canvas>");
        assert!(page.execute_js(&[String::from(
            r#"
            const c=document.querySelector('canvas'), ctx=c.getContext('2d');
            ctx.fillStyle='#be123c';
            ctx.fillRect(0,0,c.width,c.height);
            setTimeout(()=>{ctx.fillStyle='#125abe';ctx.fillRect(0,0,40,24)},10);
        "#
        )]));
        page.relayout();
        let id = selector::find_first(page.dom().unwrap(), "canvas").unwrap();
        let entry = page
            .images
            .get_ref(&crate::canvas_snapshot_key(id))
            .unwrap();
        assert_eq!((entry.width, entry.height), (40, 24));
        assert_eq!(entry.pixels[10], 0xffbe123c);
        let first = render(&mut page);
        assert!(first.iter().filter(|&&c| c == 0xffbe123c).count() >= 800);
        let mut state = page.take_js_execution_state().unwrap();
        assert_eq!(state.run_timers_with_budget(20, 8), 1);
        assert!(page.finish_js_execution_state(state));
        let next = render(&mut page);
        assert!(next.iter().filter(|&&c| c == 0xff125abe).count() >= 800);
        assert!(!next.contains(&0xffbe123c));
    }

    #[test]
    fn image_blits_rotate_pixels_respect_alpha_and_skip_singular_matrices() {
        let mut raster = Raster::new(8, 8);
        let source = [0xffff0000, 0xff0000ff];
        raster.state.transform = [0., 1., -1., 0., 6., 1.];
        raster.blit(&source, 2, [0., 0., 2., 1.], [0., 0., 2., 1.], 0.5);
        assert_eq!(raster.pixels[8 + 5], 0x80ff0000);
        assert_eq!(raster.pixels[16 + 5], 0x800000ff);
        assert_eq!(raster.pixels.iter().filter(|&&px| px != 0).count(), 2);
        raster.state.transform = [0.; 6];
        raster.blit(&source, 2, [0., 0., 2., 1.], [0., 0., 6., 6.], 1.);
        assert_eq!(raster.pixels.iter().filter(|&&px| px != 0).count(), 2);
    }

    #[test]
    fn canvas_boundaries_paths_clipping_readback_and_blitting() {
        let mut page = WebView::new(128, 96);
        page.set_html_no_js("<body><canvas width=20 height=20></canvas>");
        page.execute_js(&[String::from(r#"
            const c=document.querySelector('canvas'), ctx=c.getContext('2d');
            ctx.fillStyle='#ff0000';
            ctx.save();ctx.translate(3,3);
            ctx.beginPath();ctx.rect(2,2,6,6);ctx.clip();
            ctx.fillRect(-6,-6,20,20);
            ctx.restore();
            const p=ctx.getImageData(5,5,1,1);
            window.valid=p.data[0]===255 && p.data[3]===255 && ctx===c.getContext('2d');
            ctx.putImageData(p,1,1);
            ctx.beginPath();ctx.arc(15,15,3,0,Math.PI*2);ctx.fillStyle='#00ff00';ctx.fill();
            ctx.strokeStyle='#0000ff';ctx.beginPath();ctx.moveTo(1,18);ctx.lineTo(9,18);ctx.stroke();
            ctx.drawImage(c,5,5,3,3,10,0,3,3);
        "#)]);
        let id = selector::find_first(page.dom().unwrap(), "canvas").unwrap();
        let pixels = &page
            .images
            .get_ref(&crate::canvas_snapshot_key(id))
            .unwrap()
            .pixels;
        assert!(page
            .js_runtime
            .engine
            .vm()
            .get_global("window")
            .get_property("valid")
            .to_boolean());
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[4 * 20 + 5], 0);
        assert_eq!(pixels[5 * 20 + 5], 0xffff0000);
        assert_eq!(pixels[21], 0xffff0000);
        assert_eq!(pixels[15 * 20 + 15], 0xff00ff00);
        assert_eq!(pixels[18 * 20 + 5], 0xff0000ff);
        assert_eq!(pixels[11], 0xffff0000);
    }

    #[test]
    fn script_created_canvas_survives_id_remap_and_transparent_compositing() {
        let mut page = WebView::new(128, 96);
        page.set_html_no_js("<body></body>");
        page.execute_js(&[String::from(
            r#"
            const canvas=document.createElement("canvas");
            canvas.width=16;canvas.height=10;
            const ctx=canvas.getContext("2d");
            ctx.fillStyle="red";ctx.fillRect(0,0,16,10);
            document.body.appendChild(canvas);
            setTimeout(()=>{
                ctx.globalAlpha=0.5;ctx.fillStyle="blue";
                ctx.fillRect(0,0,10,5);ctx.clearRect(0,0,1,1);
            },10);
        "#,
        )]);
        let id = selector::find_first(page.dom().unwrap(), "canvas").unwrap();
        page.run_timers_with_budget(20, 8);
        let pixels = &page
            .images
            .get_ref(&crate::canvas_snapshot_key(id))
            .unwrap()
            .pixels;
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[2], 0xff7f0080);
        assert_eq!(pixels[12], 0xffff0000);
    }
}
