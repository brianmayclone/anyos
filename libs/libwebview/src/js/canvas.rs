//! Canvas2D backing stores live with the JS worker. Only changed pixel
//! buffers are copied to the UI's image cache at a script/paint boundary.
mod raster;
use super::{element, get_bridge, images};
use crate::{
    dom::Tag,
    renderer::raster_utils::{cos_approx, sin_approx},
    WebView,
};
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use libjs::{
    vm::{
        native_fn,
        native_typed_array::{self, TypedArrayKind},
    },
    JsValue, Vm,
};
use raster::{fade, Blend, Paint, Path, Pen, Raster, Shape, State, IDENTITY};

const MAX_PIXELS: usize = 16 * 1024 * 1024;
const MAX_SIDE: usize = 8192;
const TAINTED: &str = "The canvas has been tainted by cross-origin data.";

pub(super) struct Surface {
    raster: Raster,
    /// Something of another origin was painted here. The pixels may be shown
    /// but not read by scripts. It stays that way when the size changes.
    foreign: bool,
    saved: Vec<(State, Vec<JsValue>)>,
}

const STYLE_FIELDS: &[&str] = &[
    "fillStyle",
    "strokeStyle",
    "lineWidth",
    "lineCap",
    "lineJoin",
    "miterLimit",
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
        "arcTo",
        "isPointInPath",
        "isPointInStroke",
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
/// Pixels that a canvas takes from another element.
struct Source {
    pixels: Arc<Vec<u32>>,
    width: usize,
    height: usize,
    /// The size in the units of `drawImage`.
    natural: (f32, f32),
    foreign: bool,
}

/// The picture of an element. None if there is nothing to paint. `action` is
/// the method that raises an exception for an unusable element, if any.
fn source_of(vm: &mut Vm, element: &JsValue, action: Option<&str>) -> Option<Source> {
    let kind = match element.get_property("localName") {
        JsValue::String(name) => String::from(name.as_str()),
        _ => String::new(),
    };
    let broken = |vm: &mut Vm, message: &str| {
        if let Some(action) = action {
            dom_error(vm, "InvalidStateError", &alloc::format!("Failed to execute '{action}' on 'CanvasRenderingContext2D': {message}"));
        }
        None
    };
    match kind.as_str() {
        "canvas" => {
            let side = |name| element.get_property(name).to_number() as usize;
            if side("width") == 0 || side("height") == 0 {
                return broken(vm, "The image argument is a canvas element with a width or height of 0.");
            }
            let store = get_bridge(vm)?.canvases.clone();
            let store = store.borrow();
            let surface = store.get(&element::extract_node_id_pub(element))?;
            let (width, height) = (surface.raster.width, surface.raster.height);
            Some(Source {
                pixels: Arc::new(surface.raster.pixels.clone()),
                width,
                height,
                natural: (width as f32, height as f32),
                foreign: surface.foreign,
            })
        }
        "img" => match images::drawable(vm, element) {
            images::Drawable::Pending => None,
            images::Drawable::Broken => broken(vm, "The HTMLImageElement provided is in the 'broken' state."),
            images::Drawable::Ready { pixels, size, natural, foreign } => Some(Source {
                pixels,
                width: size.0 as usize,
                height: size.1 as usize,
                natural: (natural.0.max(1) as f32, natural.1.max(1) as f32),
                foreign,
            }),
        },
        // Their frames stay with the player.
        "video" => None,
        _ => {
            if let Some(action) = action {
                let error = vm.make_type_error(&alloc::format!(
                    "Failed to execute '{action}' on 'CanvasRenderingContext2D': The provided value is not an image source."));
                vm.throw_native(error);
            }
            None
        }
    }
}

fn paint_of(ctx: &JsValue, stroke: bool, pattern: Option<&Source>) -> Paint {
    let style = ctx.get_property(if stroke { "strokeStyle" } else { "fillStyle" });
    let alpha = ctx.get_property("globalAlpha").to_number().clamp(0., 1.) as f32;
    let source = style.get_property("\0gradient");
    let number = |i: usize| source.get_property(&alloc::format!("{i}")).to_number() as f32;
    if let JsValue::Array(stops) = style.get_property("\0stops") {
        let shape = match source.get_property("length").to_number() as usize {
            4 => Shape::Linear(core::array::from_fn(number)),
            6 => Shape::Radial(core::array::from_fn(number)),
            _ => Shape::Conic(core::array::from_fn(number)),
        };
        let mut stops: Vec<(f32, u32)> = stops.borrow().to_dense_vec().chunks_exact(2)
            .map(|stop| (stop[0].to_number() as f32, stop[1].to_number() as u32)).collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        return Paint::Gradient { shape, colors: ramp(&stops, alpha) };
    }
    if style.get_property("\0pattern").is_object() {
        let repeat = style.get_property("\0repeat").to_js_string();
        if let Some(source) = pattern {
            return Paint::Pattern {
                pixels: source.pixels.clone(),
                width: source.width,
                height: source.height,
                repeat: (matches!(repeat.as_str(), "repeat" | "repeat-x"), matches!(repeat.as_str(), "repeat" | "repeat-y")),
                alpha,
            };
        }
        return Paint::Solid(0);
    }
    Paint::Solid(fade(crate::css::try_parse_color_pub(&style.to_js_string()).unwrap_or(0xff000000), alpha))
}

/// The colours of a gradient at 256 positions.
fn ramp(stops: &[(f32, u32)], alpha: f32) -> Vec<u32> {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return alloc::vec![0] };
    (0..256).map(|i| {
        let t = i as f32 / 255.;
        let next = stops.iter().position(|stop| stop.0 > t);
        let color = match next {
            None => last.1,
            Some(0) => first.1,
            Some(n) => {
                let (from, to) = (stops[n - 1], stops[n]);
                let share = (t - from.0) / (to.0 - from.0);
                let channel = |shift: u32| {
                    let part = |color: u32| ((color >> shift) & 255) as f32;
                    ((part(from.1) + (part(to.1) - part(from.1)) * share + 0.5) as u32) << shift
                };
                channel(24) | channel(16) | channel(8) | channel(0)
            }
        };
        fade(color, alpha)
    }).collect()
}

pub(super) fn dom_error(vm: &mut Vm, name: &str, message: &str) -> JsValue {
    super::window::exception::throw(vm, name, message)
}

/// Gradients keep their geometry and stops for the moment of painting.
pub(super) fn create_gradient(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.iter().any(|value| !value.to_number().is_finite()) {
        let error = vm.make_type_error("The provided double value is non-finite.");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let gradient = JsValue::new_object();
    let numbers = args.iter().map(|value| JsValue::Number(value.to_number())).collect();
    gradient.set_hidden_property("\0gradient".into(), JsValue::new_array(numbers));
    gradient.set_hidden_property("\0stops".into(), JsValue::new_array(Vec::new()));
    gradient.set_hidden_property("addColorStop".into(), native_fn("addColorStop", |vm, args| {
        let offset = args.first().map_or(f64::NAN, JsValue::to_number);
        if !(0. ..=1.).contains(&offset) {
            return dom_error(vm, "IndexSizeError", "The offset is not between 0 and 1.");
        }
        let name = args.get(1).map(JsValue::to_js_string).unwrap_or_default();
        let Some(color) = crate::css::try_parse_color_pub(&name) else {
            return dom_error(vm, "SyntaxError", "The colour could not be parsed.");
        };
        if let JsValue::Array(stops) = vm.current_this.get_property("\0stops") {
            let mut all = stops.borrow().to_dense_vec();
            all.extend([JsValue::Number(offset), JsValue::Number(color as f64)]);
            vm.current_this.set_hidden_property("\0stops".into(), JsValue::new_array(all));
        }
        JsValue::Undefined
    }));
    gradient
}

pub(super) fn create_pattern(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let repeat = match args.get(1) {
        None | Some(JsValue::Null) => String::from("repeat"),
        Some(value) => value.to_js_string(),
    };
    let repeat = if repeat.is_empty() { String::from("repeat") } else { repeat };
    let image = args.first().cloned().unwrap_or(JsValue::Null);
    let source = source_of(vm, &image, Some("createPattern"));
    if vm.last_exception.is_some() {
        return JsValue::Undefined;
    }
    if !matches!(repeat.as_str(), "repeat" | "repeat-x" | "repeat-y" | "no-repeat") {
        return dom_error(vm, "SyntaxError", "The repetition type is unknown.");
    }
    if source.is_none() && image.get_property("localName").to_js_string() == "img" {
        return JsValue::Null;
    }
    let pattern = JsValue::new_object();
    pattern.set_hidden_property("\0pattern".into(), image);
    pattern.set_hidden_property("\0repeat".into(), JsValue::String(repeat.into()));
    pattern
}

/// Add one path command. Returns false for any other operation.
fn trace(r: &mut Raster, op: &str, args: &[JsValue]) -> bool {
    let n = |i| arg(args, i);
    let needed = match op {
        "closePath" => 0,
        "moveTo" | "lineTo" => 2,
        "quadraticCurveTo" | "rect" | "roundRect" => 4,
        "arc" | "arcTo" => 5,
        "bezierCurveTo" => 6,
        "ellipse" => 7,
        "addPath" => 1,
        _ => return false,
    };
    if op == "addPath" {
        let state = r.state.clone();
        if args.len() > 6 {
            r.state.compose([n(1), n(2), n(3), n(4), n(5), n(6)]);
        }
        replay(r, &args[0]);
        r.state = state;
        return true;
    }
    if args.len() < needed || (0..needed).any(|i| !n(i).is_finite()) {
        return true;
    }
    match op {
        "closePath" => r.close(),
        "moveTo" | "lineTo" => r.point(r.state.map(n(0), n(1)), op == "moveTo"),
        "bezierCurveTo" => {
            r.curve(r.state.map(n(0), n(1)), Some(r.state.map(n(2), n(3))), r.state.map(n(4), n(5)));
        }
        "quadraticCurveTo" => r.curve(r.state.map(n(0), n(1)), None, r.state.map(n(2), n(3))),
        "arcTo" => r.arc_to((n(0), n(1)), (n(2), n(3)), n(4)),
        "arc" => r.arc((n(0), n(1)), n(2), n(2), 0., n(3), n(4), args.get(5).is_some_and(JsValue::to_boolean)),
        "ellipse" => {
            r.arc((n(0), n(1)), n(2), n(3), n(4), n(5), n(6), args.get(7).is_some_and(JsValue::to_boolean));
        }
        "rect" => r.add_rectangle(n(0), n(1), n(2), n(3)),
        _ => {
            let radius = |value: &JsValue| {
                let value = if value.is_object() { value.get_property("x") } else { value.clone() };
                (value.to_number() as f32).max(0.)
            };
            let list: Vec<f32> = match args.get(4) {
                Some(JsValue::Array(list)) => list.borrow().to_dense_vec().iter().map(radius).collect(),
                Some(JsValue::Undefined) | None => Vec::new(),
                Some(value) => alloc::vec![radius(value)],
            };
            let radii = match list[..] {
                [] => [0.; 4],
                [a] => [a; 4],
                [a, b] => [a, b, a, b],
                [a, b, c] => [a, b, c, b],
                [a, b, c, d, ..] => [a, b, c, d],
            };
            if radii.iter().all(|r| r.is_finite()) {
                r.round_rectangle(n(0), n(1), n(2), n(3), radii);
            }
        }
    }
    true
}

/// Run the commands a Path2D recorded.
fn replay(r: &mut Raster, commands: &JsValue) {
    let JsValue::Array(commands) = commands else { return };
    let commands = commands.borrow().to_dense_vec();
    for command in &commands {
        if let JsValue::Array(command) = command {
            let command = command.borrow().to_dense_vec();
            if let Some((op, args)) = command.split_first() {
                trace(r, &op.to_js_string(), args);
            }
        }
    }
}

fn font(ctx: &JsValue) -> (u32, u16) {
    let value = ctx.get_property("font").to_js_string();
    let size = value
        .split_whitespace()
        .find_map(|s| s.split('/').next()?.strip_suffix("px").and_then(|s| s.parse::<f32>().ok()))
        .unwrap_or(10.)
        .clamp(1., 512.) as u16;
    let bold = value.split_whitespace().any(|s| s == "bold" || s.parse::<u16>().is_ok_and(|weight| weight >= 600));
    let family = if value.contains("mono") { 4 } else { 0 };
    (crate::layout::resolve_font_id(family, bold, value.contains("italic")), size)
}

pub(super) fn measure_text(ctx: &JsValue, text: &str) -> (f64, f64) {
    let (font, size) = font(ctx);
    let (w, h) = libfont_client::measure(font, size, text);
    (w as f64, h as f64)
}

fn text(r: &mut Raster, ctx: &JsValue, args: &[JsValue], paint: &Paint) {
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
            "bottom" | "ideographic" => h as f32,
            _ => libfont_client::ascent(family, size).map_or(h as f32 * 0.8, |ascent| ascent as f32),
        };
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    // Glyphs take a single colour; gradients contribute their middle.
    let ink = match paint {
        Paint::Solid(color) => *color,
        Paint::Gradient { colors, .. } => colors[colors.len() / 2],
        Paint::Pattern { .. } => return,
    };
    let (left, top) = r.state.map(x, y);
    let [x0, y0, x1, y1] = r.state.clip;
    if r.state.transform[..4] == IDENTITY[..4]
        && width == w as f32
        && r.plain()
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

fn composite(r: &mut Raster, args: &[JsValue], source: &Source, alpha: f32) {
    let n = |i| arg(args, i);
    let (w, h) = (source.width as f32, source.height as f32);
    // Scripts give parts of a picture in its natural size.
    let (x, y) = (w / source.natural.0, h / source.natural.1);
    let (from, to) = match args.len() {
        3 => ([0., 0., w, h], [n(1), n(2), source.natural.0, source.natural.1]),
        5 => ([0., 0., w, h], [n(1), n(2), n(3), n(4)]),
        9 => ([n(1) * x, n(2) * y, n(3) * x, n(4) * y], [n(5), n(6), n(7), n(8)]),
        _ => return,
    };
    r.blit(&source.pixels, source.width, from, to, alpha);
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
    let stroking = matches!(op.as_str(), "stroke" | "strokeRect" | "strokeText");
    let painting = matches!(op.as_str(), "fill" | "fillRect" | "fillText") || stroking;
    // What is painted: an image, or the image of a pattern.
    let source = if op == "drawImage" {
        source_of(vm, args.first().unwrap_or(&JsValue::Undefined), Some(&op))
    } else if painting {
        let style = ctx.get_property(if stroking { "strokeStyle" } else { "fillStyle" });
        let image = style.get_property("\0pattern");
        if image.is_object() { source_of(vm, &image, None) } else { None }
    } else {
        None
    };
    if vm.last_exception.is_some() {
        return JsValue::Undefined;
    }
    let Some(bridge) = get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let store = bridge.canvases.clone();
    let mut store = store.borrow_mut();
    let foreign = store.get(&id).is_some_and(|s| s.foreign) || source.as_ref().is_some_and(|s| s.foreign);
    if foreign && op == "getImageData" {
        drop(store);
        return dom_error(vm, "SecurityError", TAINTED);
    }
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
                foreign,
                saved: Vec::new(),
            },
        );
    }
    let paint = if painting { paint_of(&ctx, stroking, source.as_ref()) } else { Paint::Solid(0) };
    let s = store.get_mut(&id).unwrap();
    s.foreign = foreign;
    let r = &mut s.raster;
    let n = |i| arg(args, i);
    r.blend = Blend::parse(&ctx.get_property("globalCompositeOperation").to_js_string());
    if trace(r, &op, args) {
        return JsValue::Undefined;
    }
    let (cap, join) = (ctx.get_property("lineCap").to_js_string(), ctx.get_property("lineJoin").to_js_string());
    let pen = || Pen {
        width: ctx.get_property("lineWidth").to_number() as f32,
        cap: &cap,
        join: &join,
        miter: ctx.get_property("miterLimit").to_number() as f32,
        dashes: match ctx.get_property("__lineDash") {
            JsValue::Array(list) => list.borrow().to_dense_vec().iter().map(|d| d.to_number() as f32).collect(),
            _ => Vec::new(),
        },
        offset: ctx.get_property("lineDashOffset").to_number() as f32,
    };
    // A leading Path2D replaces the current path.
    let commands = args.first().map_or(JsValue::Undefined, |path| path.get_property("\0path"));
    let (path, args): (Path, &[JsValue]) = if !matches!(op.as_str(), "fill" | "stroke" | "clip" | "isPointInPath" | "isPointInStroke") {
        (Path::default(), args)
    } else if matches!(commands, JsValue::Array(_)) {
        let current = core::mem::take(&mut r.path);
        replay(r, &commands);
        (core::mem::replace(&mut r.path, current), &args[1..])
    } else {
        (r.path.clone(), args)
    };
    let even_odd = |i: usize| matches!(args.get(i), Some(JsValue::String(rule)) if *rule == "evenodd");
    match op.as_str() {
        "beginPath" => r.begin(),
        "clip" => r.clip(&path, even_odd(0)),
        "fill" => r.fill(&path, &paint, even_odd(0)),
        "stroke" => r.stroke(&path, &paint, &pen()),
        "isPointInPath" => return JsValue::Bool(path.contains(arg(args, 0), arg(args, 1), even_odd(2))),
        "isPointInStroke" => {
            return JsValue::Bool(r.outline(&path, &pen()).contains(arg(args, 0), arg(args, 1), false));
        }
        "clearRect" | "fillRect" | "strokeRect" => {
            if [n(0), n(1), n(2), n(3)].iter().all(|v| v.is_finite()) {
                let area = r.rectangle(n(0), n(1), n(2), n(3));
                match op.as_str() {
                    "clearRect" => r.clear(&area),
                    "fillRect" => r.fill(&area, &paint, false),
                    _ => r.stroke(&area, &paint, &pen()),
                }
            }
        }
        "save" => {
            if s.saved.len() < 256 {
                s.saved.push((
                    r.state.clone(),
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
            if args.len() >= 6 {
                r.state.compose([n(0), n(1), n(2), n(3), n(4), n(5)]);
            } else if let Some(matrix) = args.first().filter(|m| m.is_object()) {
                r.state.compose(["a", "b", "c", "d", "e", "f"].map(|key| matrix.get_property(key).to_number() as f32));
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
        "fillText" | "strokeText" => text(r, &ctx, args, &paint),
        "getImageData" | "createImageData" => return readback(vm, r, args, op == "getImageData"),
        "putImageData" => writeback(r, args),
        "drawImage" => {
            if let Some(source) = &source {
                composite(r, args, source, ctx.get_property("globalAlpha").to_number() as f32);
            }
        }
        _ => {}
    }
    JsValue::Undefined
}

/// `canvas.toDataURL()`, always as PNG, which the standard allows for any
/// type a browser does not write.
pub(super) fn to_data_url(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let canvas = vm.current_this.clone();
    let size = |name| canvas.get_property(name).to_number().clamp(0., MAX_SIDE as f64) as usize;
    let (w, h) = (size("width"), size("height"));
    if w == 0 || h == 0 || w * h > MAX_PIXELS {
        return JsValue::String("data:,".into());
    }
    let id = element::extract_node_id_pub(&canvas);
    let store = get_bridge(vm).map(|bridge| bridge.canvases.clone());
    let store = store.as_ref().map(|store| store.borrow());
    let surface = store.as_ref().and_then(|store| store.get(&id));
    if surface.is_some_and(|surface| surface.foreign) {
        return dom_error(vm, "SecurityError", TAINTED);
    }
    let raster = surface.map(|s| &s.raster);
    let raster = raster.filter(|r| r.width == w && r.height == h);
    let mut rows = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        rows.push(0);
        for x in 0..w {
            let [a, r, g, b] = raster.map_or(0, |r| r.pixels[y * w + x]).to_be_bytes();
            rows.extend([r, g, b, a]);
        }
    }
    let url = alloc::format!("data:image/png;base64,{}", super::websocket::base64_encode(&png(w as u32, h as u32, &rows)));
    JsValue::String(url.into())
}

/// A PNG file with uncompressed image data.
fn png(w: u32, h: u32, rows: &[u8]) -> Vec<u8> {
    let table: [u32; 256] = core::array::from_fn(|i| {
        (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 })
    });
    let mut out = alloc::vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(name);
        out.extend(data);
        let sum = out[start..].iter().fold(!0u32, |c, b| table[((c ^ *b as u32) & 255) as usize] ^ (c >> 8));
        out.extend((!sum).to_be_bytes());
    };
    let mut header = [0u8; 13];
    header[..4].copy_from_slice(&w.to_be_bytes());
    header[4..8].copy_from_slice(&h.to_be_bytes());
    header[8..10].copy_from_slice(&[8, 6]);
    chunk(b"IHDR", &header);
    let mut data = alloc::vec![0x78, 1];
    let mut blocks = rows.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        data.push(blocks.peek().is_none() as u8);
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in rows {
        a = (a + *byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    data.extend((b << 16 | a).to_be_bytes());
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    out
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
            ctx.strokeStyle='#0000ff';ctx.beginPath();ctx.moveTo(1,18.5);ctx.lineTo(9,18.5);ctx.stroke();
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
    fn paths_gradients_strokes_and_operators_paint_what_they_describe() {
        let mut page = WebView::new(128, 96);
        page.set_html_no_js("<body></body>");
        page.execute_js(&[String::from(r#"
            const c=document.createElement('canvas');c.width=40;c.height=40;document.body.appendChild(c);
            const x=c.getContext('2d'), at=(a,b)=>[...x.getImageData(a,b,1,1).data].join();
            const out=[];
            const ring=new Path2D('M0 0h12v12h-12zM3 3v6h6v-6z');
            x.fill(ring);out.push(at(1,1),at(5,5));x.clearRect(0,0,40,40);
            x.fill(new Path2D('M0 0h12v12h-12zM3 3h6v6h-6z'),'evenodd');out.push(at(5,5));x.clearRect(0,0,40,40);
            const g=x.createLinearGradient(0,0,40,0);g.addColorStop(0,'#000');g.addColorStop(1,'#fff');
            x.fillStyle=g;x.fillRect(0,0,40,4);out.push(x.getImageData(20,1,1,1).data[0]>120);
            try{g.addColorStop(2,'red')}catch(e){out.push(e.name)}
            x.fillStyle='#f00';x.fillRect(0,10.5,4,2);out.push(at(1,10),at(1,11));
            x.globalCompositeOperation='destination-out';x.fillRect(1,11,1,1);out.push(at(1,11),at(2,11));
            x.globalCompositeOperation='source-over';x.lineWidth=4;x.strokeStyle='#00f';x.strokeRect(20,20,10,10);
            out.push(at(18,18),at(25,25),at(21,25));
            x.save();x.beginPath();x.arc(10,30,5,0,7);x.clip();x.fillRect(0,20,20,20);x.restore();
            out.push(at(10,30),at(5,25));
            const p=new Path2D;p.addPath(ring,{e:20,f:5});
            out.push(x.isPointInPath(p,21,6),x.isPointInPath(p,25,10),c.toDataURL().startsWith('data:image/png;base64,iVBOR'));
            window.result=out.join(' ');
        "#)]);
        let result = page.js_runtime.engine.vm().get_global("window").get_property("result").to_js_string();
        assert_eq!(result, "0,0,0,255 0,0,0,0 0,0,0,0 true IndexSizeError 255,0,0,128 255,0,0,255 0,0,0,0 255,0,0,255 \
            0,0,255,255 0,0,0,0 0,0,255,255 255,0,0,255 0,0,0,0 true false true");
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

    /// A page with a red and blue picture of its own and one of another site.
    fn with_pictures(script: &str) -> WebView {
        let mut page = WebView::new(128, 96);
        page.set_url("https://site.test/dir/");
        page.set_html_no_js("<body><img id=own src=own.png><img id=wide srcset='own.png 2x'><img id=other src=https://other.test/a.png>\
            <img id=moved src=moved.png><img id=same src=same.png><img id=bad src=bad.png><img id=late src=late.png>");
        let pixels = || alloc::vec![0xffff0000, 0xff0000ff, 0xffff0000, 0xff0000ff];
        for src in ["own.png", "https://other.test/a.png", "moved.png"] {
            page.add_image(src, pixels(), 2, 2);
            page.image_finished_from(src, src == "own.png");
        }
        page.image_finished("bad.png");
        page.share_image("moved.png", "same.png");
        page.execute_js(&[alloc::format!(r#"
            const el=id=>document.getElementById(id), fresh=()=>{{const c=document.createElement('canvas');c.width=c.height=8;return c.getContext('2d')}};
            const at=(x,a,b)=>[...x.getImageData(a,b,1,1).data].join(), out=[];
            const name=f=>{{try{{f();return 'ok'}}catch(e){{return e.name}}}};
            {script}
            console.log(out.join(' '));"#)]);
        page
    }

    #[test]
    fn pictures_are_painted_in_their_natural_size() {
        let page = with_pictures(r#"
            let x=fresh();x.drawImage(el('own'),1,1);out.push(at(x,1,1),at(x,2,2),at(x,3,3));
            x=fresh();x.drawImage(el('own'),0,0,8,8);out.push(at(x,3,7),at(x,4,0));
            x=fresh();x.drawImage(el('own'),1,0,1,2,0,0,8,8);out.push(at(x,0,0));
            x=fresh();x.drawImage(el('wide'),0,0);out.push(at(x,1,0),el('wide').naturalWidth);
            x=fresh();x.drawImage(el('wide'),.5,0,.5,1,0,0,8,8);out.push(at(x,0,0));
            x=fresh();x.fillStyle=x.createPattern(el('own'),'repeat');x.fillRect(0,0,8,8);out.push(at(x,4,0),at(x,5,0));
        "#);
        assert_eq!(page.js_console().join("\n"), "255,0,0,255 0,0,255,255 0,0,0,0 255,0,0,255 0,0,255,255 0,0,255,255 \
            0,0,0,0 1 0,0,255,255 255,0,0,255 0,0,255,255");
    }

    #[test]
    fn pictures_that_are_not_there_paint_nothing_or_fail() {
        let page = with_pictures(r#"
            const x=fresh(), draw=e=>name(()=>x.drawImage(e,0,0));
            out.push(draw(el('late')),draw(new Image()),x.createPattern(el('late'),''),draw(el('bad')),
                name(()=>x.createPattern(el('bad'),'')),draw(document.body),draw(null),at(x,0,0));
            const empty=document.createElement('canvas');out.push(draw(empty));x.fillStyle=x.createPattern(empty,'');
            empty.width=0;out.push(draw(empty),name(()=>x.fillRect(0,0,8,8)),at(x,0,0));
        "#);
        assert_eq!(page.js_console().join("\n"),
            "ok ok  InvalidStateError InvalidStateError TypeError TypeError 0,0,0,0 ok InvalidStateError ok 0,0,0,0");
    }

    /// The address of a picture says nothing about where it came from once
    /// the base of the document has changed.
    #[test]
    fn a_picture_stays_unreadable_when_the_base_changes() {
        let mut page = WebView::new(64, 64);
        page.set_url("https://site.test/");
        page.set_html_no_js("<base href='https://other.test/'><body><img id=i src=a.png>");
        page.add_image("a.png", alloc::vec![0xffff0000; 4], 2, 2);
        page.image_finished("a.png");
        page.execute_js(&[r#"document.querySelector('base').remove();
            const x=document.createElement('canvas').getContext('2d');x.drawImage(document.getElementById('i'),0,0);
            try{x.getImageData(0,0,1,1);console.log('read')}catch(e){console.log(e.name)}"#.into()]);
        assert_eq!(page.js_console(), ["SecurityError"]);
    }

    #[test]
    fn scripts_cannot_read_pictures_of_other_origins() {
        let page = with_pictures(r#"
            const read=x=>[name(()=>x.getImageData(0,0,1,1)),name(()=>x.canvas.toDataURL()),name(()=>x.canvas.toBlob(()=>{}))].join();
            let x=fresh();x.drawImage(el('own'),0,0);out.push(read(x));
            for (const id of ['other','moved','same']) {x=fresh();x.drawImage(el(id),0,0);out.push(read(x))}
            const shown=x.canvas;shown.width=4;x.fillRect(0,0,1,1);out.push(read(x));
            x=fresh();x.drawImage(shown,0,0);out.push(read(x));
            x=fresh();x.fillStyle=x.createPattern(el('other'),'repeat');out.push(read(x));x.fillRect(0,0,1,1);out.push(read(x));
        "#);
        let all = "SecurityError,SecurityError,SecurityError";
        assert_eq!(page.js_console().join("\n"), alloc::format!("ok,ok,ok {all} {all} {all} {all} {all} ok,ok,ok {all}"));
    }
}
