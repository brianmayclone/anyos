# anyOS WebView Library (libwebview) API Reference

The **libwebview** crate parses HTML, resolves CSS, computes layout and rasterizes document content into reusable tiles. A `ScrollView` presents the tiles and interactive form controls. [Surf](surf.md) embeds one WebView per tab.

The anyOS application links this library statically. See [Cargo.toml](../libs/libwebview/Cargo.toml) for dependencies and [lib.rs](../libs/libwebview/src/lib.rs) for the public entry points. The `host` feature supports library tests. On anyOS the renderer can use `libgpu` for selected paint operations.

---

## Table of Contents

- [Getting Started](#getting-started)
- [WebView API](#webview-api)
- [Scheduling and rendering](#scheduling-and-rendering)
- [Web Font Management](#web-font-management)
- [Callbacks](#callbacks)
- [Image Cache](#image-cache)
- [Form Handling](#form-handling)
- [JavaScript Integration](#javascript-integration)
- [HTML Parser](#html-parser)
- [CSS Engine](#css-engine)
- [Layout Engine](#layout-engine)
- [DOM API](#dom-api)
- [Debug Logging](#debug-logging)
- [Usage in Surf Browser](#usage-in-surf-browser)

---

## Getting Started

### Dependencies

```toml
[dependencies]
anyos_std = { path = "../../libs/stdlib" }
libanyui_client = { path = "../../libs/libanyui_client" }
libwebview = { path = "../../libs/libwebview" }
```

### Minimal Example

```rust
use libwebview::WebView;
use libanyui_client as ui;

let mut wv = WebView::new(800, 600);
parent_view.add(wv.scroll_view());
wv.scroll_view().set_dock(ui::DOCK_FILL);
wv.set_html("<h1>Hello World</h1><p>An embedded document.</p>");
```

### Architecture

1. The [HTML parser](../libs/libwebview/src/html.rs) builds an arena-based DOM.
2. Stylesheet parsing and [style resolution](../libs/libwebview/src/style/engine.rs) determine computed styles per node.
3. [Layout](../libs/libwebview/src/layout/mod.rs) places boxes relative to their containing boxes. Fixed boxes use viewport coordinates.
4. The [renderer](../libs/libwebview/src/renderer/mod.rs) builds drawing commands and paints visible tiles. Some form fields use separate controls. Painted regions can be hit-tested via canvas or viewport coordinates.

[JsRuntime](../libs/libwebview/src/js/mod.rs) binds [libjs](libjs-api.md) to document state. Script execution and pixel changes can occur after the first paint. The embedding application decides when to fetch resources, process timers and schedule repainting.

---

## WebView API

### `WebView::new(w: u32, h: u32) -> WebView`

Create a new WebView with the given initial viewport dimensions. Internally creates a `ScrollView` containing a content `View` with a white background.

### `scroll_view(&self) -> &ScrollView`

Returns the ScrollView container. Add this to your window or parent view.

```rust
let wv = WebView::new(800, 600);
window.add(wv.scroll_view());
wv.scroll_view().set_dock(ui::DOCK_FILL);
```

### `content_view(&self) -> &View`

Returns the inner content View. All rendered controls are children of this view. The content view height grows to match the full document height.

### `set_html(html: &str)`

Parse, lay out and render the document. Run collected inline scripts, then apply their DOM mutations. Set the document URL first so scripts see the correct `window.location`. External script sources require an embedding loader.

### `set_html_no_js(html: &str)`

Parse HTML content and render it, but skip JavaScript execution. Use this when the host wants to control JS execution timing (e.g. load external resources first, then run JS). After calling this, use `script_entries()` to discover scripts and `execute_js()` to run them.

### `set_html_dom_only(html: &str)`

Parse and retain the DOM without initial layout or script execution. This lets a browser discover resources and add stylesheets before calling `relayout()`. Until layout completes, document height and visual geometry are unavailable.

### `set_url(url: &str)`

Set the current page URL. Must be called before `set_html()` so that the JS environment has the correct `window.location` / `document.location` values when scripts run.

### `add_stylesheet(css_text: &str)`

Add an external CSS stylesheet (as raw text). Applied on the next `set_html()` or `relayout()` call. Multiple stylesheets can be added and they stack in order.

### `clear_stylesheets()`

Remove all previously added external stylesheets.

### `navigate_clear()`

Full cleanup for page navigation. Clears DOM, layout tree, images, renderer controls, stylesheets, web fonts, and resets the JS runtime so the new page starts with a clean slate. Call this before loading a new page to ensure no state leaks from the previous page.

### `add_image(src: &str, pixels: Vec<u32>, w: u32, h: u32)`

Add a decoded image to the internal cache. The `src` string should match the `src` attribute of `<img>` elements in the HTML. The image will appear on the next render or `relayout()`. Pixels are ARGB8888 format.

### `get_title() -> Option<String>`

Return the page title from the current DOM (the text content of the first `<title>` element). Returns `None` if no DOM is loaded or no title element exists.

### `total_height() -> i32`

Return the total document height in pixels. Updated after each `set_html()` or `relayout()`. Fixed-position elements are excluded from this calculation.

### `viewport_width() -> u32`

Get the current viewport width in pixels.

### `viewport_height() -> u32`

Get the current viewport height in pixels.

### `resize(w: u32, h: u32)`

Update the viewport dimensions. Unchanged dimensions are skipped.

### `relayout()`

Re-run layout and rendering with the current DOM and stylesheets. Call this after adding images or stylesheets to update the display without re-parsing HTML.

### `render_viewport_at(scroll_y: i32) -> bool`

Paint tiles for the requested scroll position. A return value of `true` means more tile work is pending. See [Scheduling and rendering](#scheduling-and-rendering) for the fast scroll and idle paths.

### `tick(delta_ms: u64) -> bool`

Advance the built-in timer and visual update paths. This can process animations, transitions, scrolling and pending tiles. A true result can indicate visual work or pending tiles. Pass elapsed milliseconds from the embedding event loop. Applications driving timers on a worker should call `tick_visual_only` on the UI thread.

### `clear()`

Clear all content: removes all rendered controls, resets the DOM, and sets height to zero.

### `dom() -> Option<&Dom>`

Borrow the current DOM. Returns `None` before a document loads or while ownership is with a script worker.

### `link_url_for(control_id: u32) -> Option<&str>`

Look up the link URL for a control ID. Used in link click callbacks to determine which URL the user clicked.

### `js_runtime() -> &mut JsRuntime`

Access the JavaScript runtime. Used for evaluating additional scripts, reading pending WebSocket operations, or setting cookies.

### `js_console() -> &[String]`

Get console output from JavaScript execution (lines logged via `console.log`, `console.warn`, `console.error`).

### `script_entries() -> Vec<js::ScriptEntry>`

Collect script entries from the current DOM in document order. Returns `ScriptEntry::Inline` for inline scripts and `ScriptEntry::External` for `<script src="...">` tags. The host should fetch external URLs and pass the resolved texts to `execute_js()`.

```rust
pub enum ScriptEntry {
    Inline { text: String, mode: ScriptMode },
    External { src: String, mode: ScriptMode },
}
```

The [script modes](../libs/libwebview/src/js/mod.rs) are `Blocking`, `Defer`, `Async` and `Module`. The caller schedules external loads and preserves script slots. Simply reading the entries does not implement browser ordering or resolve an import graph.

### `execute_js(scripts: &[String]) -> bool`

Execute the supplied sources in order. The return value reports DOM mutations or a canvas update. A false result can also mean the DOM was unavailable. To control execution limits use `execute_js_with_limits`. Use `execute_indexed_js` to associate sources with document script slots.

### `run_timers(delta_ms: u64) -> bool`

Run JS timer callbacks (setTimeout, setInterval, requestAnimationFrame) for `delta_ms` milliseconds and apply any resulting DOM mutations. Returns `true` when callbacks fired or child pixels changed. `run_timers_with_budget(delta_ms, callback_budget)` accepts an explicit callback budget. These calls do not advance CSS animations.

### `take_pending_http_requests() -> Vec<js::PendingHttpRequest>`

Drain the legacy text request queue. With no HTTP handler, the bridge may record `id`, `method`, `url`, `headers` and an optional text `body` here. Queueing alone supplies no response to the script. Surf installs the [HTTP transport](#fetch-api) instead.

### `has_timers() -> bool`

Check if there are any active JS timers (setTimeout, setInterval, requestAnimationFrame). Returns `true` if at least one timer is pending.

### `timer_count() -> usize`

Return the number of currently active JS timers.

---

## Scheduling and rendering

### Moving script execution to a worker

Call `take_js_execution_state() -> Option<JsExecutionState>` to move the DOM, JavaScript runtime and URL out of the WebView. A worker can run `execute_script_at(slot, source)` or `run_timers_with_budget(delta_ms, callback_budget)` on the state. The latter returns a callback count, whereas the WebView method returns a boolean. Keep DOM-dependent input pending during this handoff. The UI can present cached layout and tiles.

Check the tab and navigation generation before returning the completed state to `finish_js_execution_state(state) -> bool`. The WebView applies pending mutations and image updates. See [Surf's worker](../apps/surf/src/js_worker.rs) and [UI coordinator](../apps/surf/src/main.rs) for the ownership protocol.

| Query or action | When to use it |
|---|---|
| `has_pending_js_work()` | Check timer callbacks and promise jobs while the runtime is attached. |
| `next_js_task_delay_ms()` | Request the next wake-up. Pending microtasks yield `Some(0)`. |
| `has_animation_frame_callbacks()` | Keep animation callbacks scheduled even after an unchanged frame. |
| `has_visual_work()`, `tick_visual_only(delta_ms)` | Advance CSS effects, smooth scrolling and tiles separately from JS. |
| `render_scroll_frame_at(scroll_y)` | Prioritize immediate viewport work during wheel input. A true result indicates pending tiles. |
| `has_pending_tiles()`, `prerender_idle_tiles()` | Finish pending tiles before opportunistic offscreen work. |
| `deferred_layout_upgrade_needed(scroll_y)`, `upgrade_deferred_layout()` | Check for and extend deferred layout on long documents. |
| `repaint_from_cached_layout()` | Refresh pixels when existing geometry is still valid. |
| `snapshot_viewport_pixels(fb, width, height, scroll_y)` | Copy already rasterized pixels into a caller-supplied `&mut [u32]`. Render the requested viewport first. |

### Web Workers

`new Worker(url, options)` starts a dedicated worker: a JavaScript engine of its own whose scripts see no document ([js/workers.rs](../libs/libwebview/src/js/workers.rs)). Same-origin, `blob:` and `data:` scripts, classic and module workers, `importScripts`, timers, Fetch, XHR and nested workers are available. Messages are copied between the engines; `ArrayBuffer`s in the transfer list are copied as well and stay usable for the sender. Message ports cannot be transferred yet and raise a `DataCloneError`.

Workers take their turn in the document's timer loop, on the same thread. A long calculation in a worker therefore still holds up the scripts of its page. Embedders need no additional calls.

### Optional GPU painting

On anyOS call `libwebview::prepare_gpu_paint()` once before opening tabs. Retain the returned thread handle when present. The setup worker checks isolated contexts and verifies shader output. The [GPU painter](../libs/libwebview/src/renderer/gpu.rs) handles eligible linear and radial gradients, transformed layers and images via `libgpu::Device2d`. Candidate regions must contain 65,536 to 524,288 pixels and pass further size and format checks. The CPU tile remains authoritative until drawing and readback succeed.

Each operation starts with up to three CPU comparisons. Pixel mismatches or a cumulative GPU cost at least as high as the CPU cost disable that operation. Two consecutive samples above 6 ms can also disable it. Contention falls back to CPU rendering. A verified GPU context alone says nothing about the path used for a particular page. See the [guest paint test](../tests/browser/guest_paint.py) and [measured limitations](revision-x86_64.md).

---

## Web Font Management

### `last_stylesheet_imports() -> &[String]`

Return `@import` URLs from the most recently added external stylesheet. The caller should fetch these URLs and add them as additional stylesheets via `add_stylesheet()`.

### `last_stylesheet_font_faces() -> &[css::FontFaceRule]`

Return `@font-face` rules from the most recently added external stylesheet. Each `FontFaceRule` contains `family` (font-family name), `src_url` (font file URL), `weight` (CSS font-weight, 400=normal, 700=bold), and `italic` (font-style).

### `register_web_font(family: &str, font_id: u32)`

Register a web font loaded from `@font-face`. `family` is the CSS font-family name (will be lowercased for matching). `font_id` is the ID returned by `libfont_client::load_data()`. If a font with the same family is already registered, it is replaced.

### `register_web_font_with_style(family: &str, weight: u32, italic: bool, font_id: u32)`

Register a specific weight and style. Use `web_font_id_for_style(family, weight, italic)` to look up a matching face and `has_web_font_style` to check availability.

### `web_font_id(family: &str) -> Option<u32>`

Look up a registered web font ID by family name. Returns `None` if the family has not been registered.

### `all_font_faces() -> Vec<&css::FontFaceRule>`

Return all `@font-face` rules across all stylesheets (inline + external). Useful for discovering all fonts a page references.

### `lookup_web_font(family: &str) -> Option<u32>` (free function)

Look up a family using the active font mapping on the current thread. `family` may be a single name or a comma-separated CSS font-family list like `"Georgia, 'Times New Roman', serif"`. Tries each name in order and returns the first registered match. Called internally by the renderer and layout engine.

---

## Callbacks

### `set_link_callback(cb: Callback, userdata: u64)`

Register a callback invoked when the user clicks a hyperlink. The callback receives the control ID of the clicked label. Use `link_url_for(control_id)` to resolve the URL.

```rust
extern "C" fn on_link_click(ctrl_id: u32, _evt: u32, userdata: u64) {
    let wv = get_webview();
    if let Some(url) = wv.link_url_for(ctrl_id) {
        navigate_to(url);
    }
}
wv.set_link_callback(on_link_click, 0);
```

### `set_submit_callback(cb: Callback, userdata: u64)`

Register a callback invoked when the user clicks a form submit button. The callback receives the control ID of the clicked button. Use `form_action_for()` and `collect_form_data()` to process the submission.

---

## Form Handling

### `form_controls() -> &[FormControl]`

Get all rendered form controls on the current page. Each `FormControl` contains:

| Field | Type | Description |
|-------|------|-------------|
| `control_id` | `u32` | The libanyui control ID |
| `node_id` | `usize` | The DOM node ID |
| `kind` | `FormFieldKind` | Field type |
| `name` | `String` | Input name attribute |
| `doc_x`, `doc_y`, `doc_w`, `doc_h` | `i32` | Document-space rectangle |

### FormFieldKind

| Variant | HTML Element |
|---------|-------------|
| `TextInput` | `<input type="text">` |
| `Password` | `<input type="password">` |
| `Submit` | `<input type="submit">` |
| `Checkbox` | `<input type="checkbox">` |
| `Radio` | `<input type="radio">` |
| `Hidden` | `<input type="hidden">` |
| `ButtonEl` | `<button>` |
| `Textarea` | `<textarea>` |
| `Range`, `Number`, `Color`, `File` | Matching input types |
| `Date`, `Time`, `DatetimeLocal`, `Month`, `Week` | Date and time input types |
| `Progress`, `Meter`, `Select` | Corresponding HTML elements |
| `Reset` | Reset input or button |

### `is_submit_button(control_id: u32) -> bool`

Check if a control ID belongs to a submit button (Submit or ButtonEl).

### `form_action_for(control_id: u32) -> Option<(String, String, String)>`

Find the form action URL and method for a submit button click. Walks up the DOM from the button to find the parent `<form>` and reads its `action` and `method` attributes. Returns `(action, method, enctype)` with an uppercase method and the form encoding.

### `collect_form_data(control_id: u32) -> Vec<(String, String)>`

Collect all name=value pairs from the form containing the given submit button. Reads current values from live libanyui TextFields and Checkboxes. Only controls with a `name` attribute are included. Checkboxes and radio buttons are included only when checked.

### `form_action_for_node(node_id: usize) -> Option<(String, String, String)>`

Return `(action, method, enctype)` using the associated form ID or the nearest ancestor form. Missing attributes default to an empty action, `GET` and `application/x-www-form-urlencoded`.

### `collect_form_data_for_node(node_id: usize) -> Vec<(String, String)>`

Collect form data (name=value pairs) for the form containing the given DOM node_id. Used for canvas-based submit hit regions where control IDs are not available.

### `canvas_submit_hit(control_id: u32) -> Option<usize>`

Check if a canvas click hit a submit button. If the control_id matches a tile canvas, performs a hit-test using the mouse position translated to document coordinates. Returns the DOM node_id of the submit element, or `None`.

### Hit Testing (Viewport Coordinates)

These functions perform hit-testing using viewport coordinates (relative to the visible area) plus a scroll offset.

### `hit_test_link_viewport(vx: i32, vy: i32, scroll_y: i32) -> Option<&str>`

Find the link URL at viewport position `(vx, vy)` given a scroll offset. Returns the URL string if a link was hit, else `None`.

### `hit_test_submit_viewport(vx: i32, vy: i32, scroll_y: i32) -> Option<usize>`

Find the submit-button DOM node_id at viewport position `(vx, vy)` given a scroll offset.

### `hit_test_form_control_viewport(vx: i32, vy: i32, scroll_y: i32) -> Option<u32>`

Find the form control (TextInput / Textarea) at viewport position `(vx, vy)` given a scroll offset. Returns the control_id of the matching form control, or `None`.

### Form Control Text Management

### `focus_form_control_at_canvas(canvas_ctrl_id: u32) -> bool`

Check if a canvas click hit a form control (TextInput/Textarea). If so, focus the control, update CSS selector focus state, and return `true`.

### `set_hovered_node(node_id: Option<usize>)`

Update selector state for CSS `:hover`.

### `set_active_node(node_id: Option<usize>)`

Update selector state for CSS `:active`.

### `set_focused_node(node_id: Option<usize>, focus_visible: bool)`

Update selector state for CSS `:focus`, `:focus-visible`, and `:focus-within`.

### `clear_selector_state()`

Reset all dynamic selector pseudo-class state.

### `get_form_control_text(control_id: u32) -> String`

Read the text content of a form control by its control_id.

### `set_form_control_text(control_id: u32, text: &str)`

Set the text content of a form control by its control_id.

---

## Image Cache

The `ImageCache` stores decoded ARGB8888 pixel data keyed by URL string. Images are added via `WebView::add_image()` and used during layout to determine `<img>` element dimensions and during rendering to display the image.

```rust
// With the DOM attached, reuse layout if dimensions are already known.
if wv.add_image_and_get_layout_effect("https://example.com/photo.jpg", pixels, 640, 480) {
    wv.relayout();
} else {
    wv.repaint_from_cached_layout();
}
```

---

## JavaScript Integration

libwebview integrates with **libjs** (a JavaScript engine) to execute `<script>` tags and provide a browser-like DOM API. All DOM objects are created as native JsObject instances in Rust with native function methods -- no JS injection.

### Script Execution

`set_html()` executes inline scripts after the initial render. The separate DOM-only and no-JS entry points leave script scheduling to the caller. Common bindings include the following.

- `console.log()`, `console.warn()`, `console.error()` -- output available via `js_console()`
- `setTimeout()`, `setInterval()`, `clearTimeout()`, `clearInterval()` -- advanced by `tick()`
- `requestAnimationFrame()` -- advanced by `tick()`

### Window API

The `window` global object provides:

| Property/Method | Description |
|----------------|-------------|
| `window.document` | Reference to the document object |
| `window.location` | URL location object (protocol, hostname, port, pathname, search, hash) |
| `window.navigator` | Navigator with userAgent, language, platform |
| `window.screen` | Screen dimensions and color depth |
| `window.innerWidth` / `innerHeight` | Viewport dimensions |
| `window.localStorage` | File-backed key-value storage under `/tmp` |
| `window.sessionStorage` | Session key-value storage (in-memory) |
| `setTimeout(fn, ms)` | Schedule a one-shot timer |
| `setInterval(fn, ms)` | Schedule a repeating timer |
| `requestAnimationFrame(fn)` | Schedule next-frame callback |
| `alert()`, `confirm()`, `prompt()` | Dialog stubs |
| `atob()`, `btoa()` | Base64 encode/decode |
| `encodeURIComponent()` / `decodeURIComponent()` | URI encoding |
| `JSON.parse()` / `JSON.stringify()` | JSON serialization |

### Document API

The `document` object provides:

| Method | Description |
|--------|-------------|
| `getElementById(id)` | Find element by ID attribute |
| `getElementsByClassName(name)` | Find elements by class name |
| `getElementsByTagName(tag)` | Find elements by tag name |
| `querySelector(sel)` | CSS selector query (first match) |
| `querySelectorAll(sel)` | CSS selector query (all matches) |
| `createElement(tag)` | Create a new DOM element |
| `createTextNode(text)` | Create a new text node |
| `createDocumentFragment()` | Create a document fragment |

Additional properties: `document.title`, `document.cookie`, `document.location`, `document.body`, `document.documentElement`, `document.readyState`, `document.head`.

### Element API

Each DOM element object provides:

| Property/Method | Description |
|----------------|-------------|
| `tagName` | Uppercase tag name (e.g. "DIV") |
| `id`, `className` | ID and class attributes |
| `textContent` | Get/set text content |
| `innerHTML` | Get/set inner HTML (parsed on set) |
| `style` | Inline style object |
| `getAttribute(name)` | Read attribute value |
| `setAttribute(name, value)` | Set attribute value |
| `removeAttribute(name)` | Remove attribute |
| `hasAttribute(name)` | Check attribute existence |
| `appendChild(child)` | Append child node |
| `removeChild(child)` | Remove child node |
| `insertBefore(new, ref)` | Insert before reference node |
| `parentNode` / `parentElement` | Parent references |
| `children` / `childNodes` | Child collections |
| `firstChild` / `lastChild` | First/last child |
| `firstElementChild` / `lastElementChild` | First/last element child |
| `nextSibling` / `previousSibling` | Adjacent siblings (all nodes) |
| `nextElementSibling` / `previousElementSibling` | Adjacent siblings (elements only) |
| `querySelector(sel)` / `querySelectorAll(sel)` | Scoped CSS queries |
| `classList` | ClassList object (add, remove, toggle, contains) |
| `nodeType` | Node type constant (1=element, 3=text) |
| `addEventListener(type, fn)` | Register event listener (click, input, change, submit) |

### XMLHttpRequest

The [XHR binding](../libs/libwebview/src/js/xhr.rs) uses the same request validation and response filtering as Fetch. Surf installs a bounded worker pool for top-level documents through `JsRuntime::set_xhr_worker`. The default asynchronous `send()` queues network work and returns. The document's JS loop dispatches completion events on a later tick. Calling `abort()`, reopening the request or resetting the runtime discards pending delivery. A request already in flight can finish on the worker.

Explicit synchronous requests (`open(method, url, false)`) and embedders without a worker callback retain synchronous transport. Surf queues up to 256 outstanding XHRs per document. A full document queue reports an error during `send()`.

```javascript
var xhr = new XMLHttpRequest();
xhr.open("GET", "/api/data");
xhr.onreadystatechange = function() {
    if (xhr.readyState === 4 && xhr.status === 200) {
        var data = JSON.parse(xhr.responseText);
    }
};
xhr.send();
```

### Fetch API

[Fetch](../libs/libwebview/src/js/fetch.rs) obtains a response synchronously on the calling thread, then returns an engine promise. Promise reactions run as microtasks. A valid HTTP error status such as 404 resolves to a response. Network failures and rejected origin checks reject the promise.

The [text bridge](../libs/libwebview/src/js/http.rs) handles GET and POST with a subset of Fetch options. For the full callback path install `JsRuntime::set_script_transport(document_url, request)`. The callback receives a [ScriptRequest](../libs/libwebview/src/js/transport.rs) and returns `Option<ScriptResponse>`. It must make one credential-free request without following redirects. Surf also registers `set_same_origin_get` and `set_cacheable_same_origin_get` for simple reads. This bridge does not provide streaming HTTP responses.

```javascript
fetch("/api/data")
    .then(function(response) { return response.json(); })
    .then(function(data) { console.log(data); });
```

### WebSocket

`new WebSocket(url[, protocols])` creates a WebSocket connection. The host application owns the connection and reports what happens on it; [websocket.rs](../libs/libwebview/src/js/websocket.rs) holds the RFC 6455 handshake and frame code for it. Handlers and listeners run in the document context. Text and binary messages work in both directions; `binaryType` selects `Blob` or `ArrayBuffer`. `bufferedAmount` always reads 0 and no extensions are offered.

```javascript
var ws = new WebSocket("wss://echo.example.com");
ws.onopen = function() { ws.send("Hello"); };
ws.onmessage = function(e) { console.log(e.data); };
```

### Errors for the log

`js::problems::on_problem(sink)` passes one line for each uncaught error of all pages, such as `site.test: TypeError: Cannot read properties of null (reading 'form')`. It names the server and the kind of error. The message is included only for `TypeError`, `ReferenceError` and `RangeError`, without words that could be addresses, numbers or tokens. `JsRuntime::get_console` keeps the full text for the developer tools.

### Pictures on a canvas

`drawImage` and `createPattern` take `img` and `canvas` elements. A picture is painted in its natural size, corrected for the density of the chosen candidate. One that is still loading, or that the image cache had to drop, paints nothing. After a picture of another origin was painted, `getImageData`, `toDataURL` and `toBlob` raise a `SecurityError`, also through patterns, other canvases and redirects. The browser tells with `image_finished_from` that a picture and all its redirects came from the origin of the document. Without that, as after `image_finished`, scripts may show it but not read it. Not supported yet: `crossorigin` pictures stay unreadable, and `video` elements paint nothing.

### Web Locks

`navigator.locks` implements [Web Locks](https://w3c.github.io/web-locks/) in secure contexts: exclusive and shared locks, `ifAvailable`, `steal`, `signal` and `query()`. The list of requests in [locks.rs](../libs/libwebview/src/js/webapi/locks.rs) belongs to the program, so all tabs, frames and workers of an origin inside one Surf process share it. Closing or leaving a page frees its locks. A page looks for a lock that another page has freed every 50 to 500 ms, and once a second whether one of its own was stolen.

### localStorage / sessionStorage

For a nonempty origin, [localStorage](../libs/libwebview/src/js/storage.rs) uses `/tmp/surf_ls_<sanitized-origin>.dat`. Its lifetime depends on the temporary filesystem. `sessionStorage` is in-memory only. Both implement the standard Storage interface: `getItem()`, `setItem()`, `removeItem()`, `clear()`, `key()`, `length`.

---

## HTML Parser

### `html::parse(html: &str) -> Dom`

Parse a complete HTML document into an arena-based DOM tree. Handles:

- Entity decoding (numeric `&#NNN;` / `&#xHH;` and 150+ named entities)
- Void elements (self-closing: `<br>`, `<hr>`, `<img>`, `<input>`, `<meta>`, `<link>`, etc.)
- Auto-closing (`<p>` closed by block elements, `<li>` by `<li>`, `<td>` by `<td>`, `<tr>` by `<tr>`)
- Implicit `<html>`, `<head>`, `<body>` structure
- Raw text elements (`<script>`, `<style>` content not parsed as HTML)
- Whitespace collapsing (except inside `<pre>`)
- Error recovery for malformed HTML
- Comments and doctypes (skipped)

### `html::parse_fragment(html: &str) -> Dom`

Parse an HTML fragment (for `innerHTML`). No implicit html/head/body wrapping. Returns a DOM whose root is a synthetic container.

### Supported HTML Elements

**Document structure:** html, head, title, body, style, link, meta, script, noscript, template

**Headings:** h1, h2, h3, h4, h5, h6

**Content sectioning:** div, section, header, footer, nav, main, article, aside, hgroup, address

**Text content:** p, br, hr, pre, blockquote, figure, figcaption, details, summary, dialog

**Inline text semantics:** a, span, em, strong, b, i, u, s, code, mark, small, sub, sup, kbd, samp, var, abbr, cite, dfn, q, time, del, ins, bdi, bdo, data, ruby, rt, rp, wbr

**Lists:** ul, ol, li, dl, dt, dd

**Tables:** table, thead, tbody, tfoot, tr, th, td, caption, colgroup, col

**Forms:** form, input, button, textarea, select, option, optgroup, label, fieldset, legend, datalist, output, progress, meter

**Media/embedded:** img, audio, video, source, track, canvas, svg, iframe, embed, object, param, picture, map, area

**Deprecated (still parsed):** center, font, nobr, tt

---

## CSS Engine

### `css::parse_stylesheet(css: &str) -> Stylesheet`

Parse a CSS stylesheet into rules, @media rules, and @keyframes blocks.

### Selectors

| Selector Type | Syntax | Example |
|--------------|--------|---------|
| Tag | `tag` | `div`, `p`, `a` |
| Class | `.class` | `.header`, `.active` |
| ID | `#id` | `#main`, `#nav` |
| Universal | `*` | `*` |
| Descendant | `A B` | `div p` |
| Child | `A > B` | `ul > li` |
| Adjacent sibling | `A + B` | `h1 + p` |
| General sibling | `A ~ B` | `h1 ~ p` |
| Attribute exists | `[attr]` | `[disabled]` |
| Attribute exact | `[attr=val]` | `[type="text"]` |
| Attribute contains | `[attr~=val]` | `[class~="item"]` |
| Attribute prefix | `[attr^=val]` | `[href^="https"]` |
| Attribute suffix | `[attr$=val]` | `[src$=".png"]` |
| Attribute substring | `[attr*=val]` | `[class*="col"]` |
| Attribute dash-match | `[attr\|=val]` | `[lang\|="en"]` |

### Pseudo-Classes

`:hover`, `:active`, `:focus`, `:visited`, `:first-child`, `:last-child`, `:nth-child(n)`, `:nth-last-child(n)`, `:first-of-type`, `:last-of-type`, `:not(selector)`, `:empty`, `:checked`, `:disabled`, `:enabled`, `:root`

### @media Queries

Responsive media queries with conditions:

```css
@media (min-width: 768px) { ... }
@media (max-width: 600px) { ... }
@media (min-height: 400px) { ... }
@media (max-height: 800px) { ... }
@media (prefers-color-scheme: dark) { ... }
```

Viewport dimensions are passed during style resolution for correct evaluation.

### @keyframes

CSS keyframe animations are fully supported:

```css
@keyframes fade-in {
    from { opacity: 0; }
    to { opacity: 1; }
}
.element {
    animation: fade-in 0.3s ease-in-out;
}
```

### CSS Properties

**Display:** display (block, inline, inline-block, list-item, flex, inline-flex, grid, inline-grid, none, table-row, table-cell)

**Box model:** width, height, min-width, max-width, min-height, max-height, margin (and individual sides), padding (and individual sides), border (and individual sides), border-radius, border-color, border-width, border-style, box-sizing

**Typography:** color, font-size, font-weight, font-style, text-align, text-decoration, text-indent, text-transform, line-height, vertical-align, white-space

**Background:** background-color, background

**Positioning:** position (static, relative, absolute, fixed), top, right, bottom, left, z-index

**Flexbox:** flex-direction, flex-wrap, justify-content, align-items, align-self, align-content, flex-grow, flex-shrink, flex-basis, flex (shorthand), gap, row-gap, column-gap, order

**Grid:** grid-template-columns, grid-template-rows, grid-auto-columns, grid-auto-rows, grid-auto-flow, grid-column, grid-column-start, grid-column-end, grid-row, grid-row-start, grid-row-end, grid-area, justify-items

**Float:** float, clear

**Lists:** list-style-type (disc, circle, square, decimal, none)

**Visual:** opacity, visibility, cursor, overflow, overflow-x, overflow-y

**Table:** border-collapse, border-spacing, table-layout

**Transitions:** transition (shorthand), transition-property, transition-duration, transition-timing-function, transition-delay

**Animations:** animation (shorthand), animation-name, animation-duration, animation-timing-function, animation-delay, animation-iteration-count, animation-direction, animation-fill-mode, animation-play-state

**Custom properties:** `--name` (CSS variables via `var(--name)`)

### CSS Values

| Type | Examples |
|------|---------|
| Keywords | `auto`, `none`, `bold`, `center`, `flex` |
| Colors | `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb()`, `rgba()`, named colors |
| Lengths | `px`, `em`, `rem`, `%`, `vw`, `vh` |
| Numbers | `0`, `1.5`, `100` |

### Style Resolution

Cascade order: initial values, browser defaults (DEFAULT_CSS), author rules (by specificity), inline styles. Inheritable properties that are not explicitly set are inherited from the parent node. `!important` declarations are supported.

---

## Layout Engine

The layout engine takes a DOM tree and per-node computed styles and produces a tree of `LayoutBox` values. Positions normally depend on parent offsets. Fixed boxes use viewport coordinates.

### Layout Modes

**Block layout** (`layout/block.rs`) -- Standard block formatting context. Elements stack vertically, margins collapse, percentage widths resolve against the containing block.

**Inline layout** (`layout/inline.rs`) -- Text and inline elements flow left to right, wrapping to new line boxes when the available width is exceeded. Handles word breaking, text measurement via libanyui, and inline-block elements.

**Flexbox layout** (`layout/flex.rs`) -- CSS Flexible Box Layout. Supports:
- `flex-direction`: row, row-reverse, column, column-reverse
- `flex-wrap`: nowrap, wrap, wrap-reverse
- `justify-content`: flex-start, flex-end, center, space-between, space-around, space-evenly
- `align-items` / `align-self`: flex-start, flex-end, center, stretch, baseline
- `flex-grow`, `flex-shrink`, `flex-basis`
- `order` for item reordering
- `gap` between items

**Grid layout** (`layout/grid.rs`) -- CSS Grid Layout. Supports:
- Explicit track sizing via `grid-template-columns` / `grid-template-rows`
- Track units: `px`, `fr`, `%`, `auto`, `minmax()`, `fit-content()`, `repeat()`
- Explicit item placement with `grid-column-start/end` and `grid-row-start/end`
- `span N` for items spanning multiple tracks
- Auto-placement (row-major scanning)
- `column-gap` / `row-gap`
- `justify-items` / `align-items` within cells
- `grid-template-areas` and `grid-template` shorthands
- Limitations: no named grid lines; `subgrid` inherits parent row/column tracks in nested grids but is still not fully CSS Grid Level 2 complete

**Table layout** (`layout/table.rs`) -- HTML table layout. Supports:
- Automatic column width distribution
- `colspan` attribute
- `cellpadding` / `cellspacing` attributes
- `width` attribute on table, td, th
- `align` and `valign` attributes
- `<thead>`, `<tbody>`, `<tfoot>` section grouping
- `<caption>` element
- `border` attribute

### Positioning

- **Static** -- Normal flow
- **Relative** -- Offset from normal position
- **Absolute** -- Positioned relative to nearest positioned ancestor
- **Fixed** -- Positioned relative to the viewport (excluded from document height)

### Float

CSS `float: left` / `float: right` is supported. Floated elements are removed from normal flow and positioned to the left or right of their container. Subsequent content wraps around floats. The `clear` property advances content past floated elements.

### LayoutBox

Each layout box contains:

| Field | Type | Description |
|-------|------|-------------|
| `node_id` | `Option<NodeId>` | DOM node this box represents |
| `box_type` | `BoxType` | Block, Inline, InlineBlock, Anonymous, LineBox |
| `x`, `y` | `i32` | Position relative to parent |
| `width`, `height` | `i32` | Dimensions in pixels |
| `margin`, `padding` | `Edges` | Box model edges (top, right, bottom, left) |
| `text` | `Option<String>` | Text content for text runs |
| `font_size` | `i32` | Font size in pixels |
| `bold`, `italic` | `bool` | Font style flags |
| `color`, `bg_color` | `u32` | ARGB8888 text and background colors |
| `border_width`, `border_color`, `border_radius` | `i32`/`u32` | Border properties |
| `link_url` | `Option<String>` | Hyperlink URL for `<a>` elements |
| `image_src` | `Option<String>` | Image URL for `<img>` elements |
| `form_field` | `Option<FormFieldKind>` | Form field type for input elements |
| `overflow_hidden` | `bool` | Clip children to box bounds |
| `visibility_hidden` | `bool` | Invisible but occupies space |
| `opacity` | `i32` | 0..255 opacity value |
| `is_fixed` | `bool` | Position:fixed (viewport-relative) |

---

## DOM API

The DOM tree uses an arena-based flat `Vec<DomNode>` structure. Nodes are referenced by `NodeId` (a `usize` index), avoiding recursive Box/Rc trees.

### Dom

| Method | Description |
|--------|-------------|
| `Dom::new()` | Create an empty DOM |
| `add_node(node_type, parent) -> NodeId` | Add a node, returns its ID |
| `get(id) -> &DomNode` | Get node by ID |
| `get_mut(id) -> &mut DomNode` | Get mutable node by ID |
| `attr(id, name) -> Option<&str>` | Read attribute (case-insensitive) |
| `tag(id) -> Option<Tag>` | Get tag of element node |
| `text_content(id) -> String` | Collect all descendant text |
| `find_body() -> Option<NodeId>` | Find the `<body>` element |
| `find_title() -> Option<String>` | Get `<title>` text content |
| `set_attr(id, name, value)` | Set or add an attribute |
| `remove_attr(id, name)` | Remove an attribute |
| `set_text(id, text)` | Replace children with a text node |
| `append_child(parent, child)` | Move a child under a new parent |
| `remove_child(parent, child)` | Remove a child from a parent |
| `insert_before(parent, new, ref)` | Insert before a reference node |
| `adopt_children_from(parent, fragment)` | Copy nodes from a parsed fragment |

### DomNode

```rust
pub struct DomNode {
    pub node_type: NodeType,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

pub enum NodeType {
    Element { tag: Tag, attrs: Vec<Attr> },
    Comment(String),
    Text(String),
}
```

---

## Debug Logging

Enable the `debug_surf` feature to get detailed pipeline tracing:

```toml
[features]
debug_surf = ["libwebview/debug_surf"]
```

When enabled, the `debug_surf!()` macro prints timing and memory information at each pipeline stage (HTML parse, CSS resolve, layout, render, JS execute), including stack pointer and heap positions.

---

## Browser Default Stylesheet

The following excerpt shows rules from `DEFAULT_CSS` in [lib.rs](../libs/libwebview/src/lib.rs).

```css
body { margin: 8px; font-size: 16px; color: #000; }
h1 { font-size: 32px; font-weight: bold; margin: 21px 0; }
h2 { font-size: 24px; font-weight: bold; margin: 19px 0; }
h3 { font-size: 19px; font-weight: bold; margin: 18px 0; }
h4 { font-size: 16px; font-weight: bold; margin: 21px 0; }
h5 { font-size: 13px; font-weight: bold; margin: 22px 0; }
h6 { font-size: 11px; font-weight: bold; margin: 24px 0; }
p { margin: 16px 0; }
ul, ol { margin: 16px 0; padding-left: 40px; }
li { margin: 4px 0; }
a { color: #0066cc; text-decoration: underline; }
pre, code { font-family: monospace; }
pre { margin: 16px 0; padding: 8px; background: #f5f5f5; }
blockquote { margin: 16px 0; padding-left: 16px; border-left: 4px solid #ddd; }
hr { margin: 16px 0; border: none; border-top: 1px solid #ccc; }
table { border-collapse: collapse; }
td, th { padding: 4px 8px; }
img { max-width: 100%; }
strong, b { font-weight: bold; }
em, i { font-style: italic; }
```

## Usage in Surf Browser

The [Surf integration](surf.md) separates parsing, resource loading, script execution and visual updates. The following excerpt shows the UI-side calls for a document while its DOM is attached. The browser also manages script jobs, navigation generations and pending resources.

```rust
// Create tab with WebView
let mut wv = WebView::new(800, 600);
parent.add(wv.scroll_view());
wv.scroll_view().set_dock(ui::DOCK_FILL);

// Register callbacks
wv.set_link_callback(on_link_click, 0);
wv.set_submit_callback(on_form_submit, 0);

// Begin a new navigation after retiring work for the previous document.
wv.navigate_clear();
wv.set_url("https://example.com");
wv.js_runtime().set_cookies(&cookie_header);
wv.set_html_dom_only(&html_body);

// Get page title
let title = wv.get_title().unwrap_or_else(|| String::from("Untitled"));

// External CSS (fetched separately)
wv.add_stylesheet(&css_text);
wv.relayout();

// Images (decoded separately)
wv.add_image("https://example.com/img.png", pixels, w, h);
wv.relayout();

// Surf drives JavaScript timers separately on its script worker.
wv.tick_visual_only(elapsed_ms);

// Viewport resize
wv.resize(new_width, new_height);

// WebSocket handling
// Connect and read away from the UI thread: a quiet server would block it.
let connects = wv.js_runtime().take_socket_connects();
let commands = wv.js_runtime().take_socket_commands();   // (id, Text | Binary | Close)
// Report Open, Text, Binary and Closed on the detached document:
let mut js = wv.take_js_execution_state().unwrap();
js.socket_event(id, libwebview::js::websocket::Event::Text(text));
wv.finish_js_execution_state(js);
```
