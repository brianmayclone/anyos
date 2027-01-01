# Surf regression checks

Compare static first frames against Chrome using the [50-site benchmark](top50.md).

See the [live site checklist](live-sites.md) for Google, Microsoft, YouTube and Bing.

## Testing Surf inside anyOS

Run the browser in an x86-64 anyOS guest. The following tests boot a
temporary image, interact with the actual application and check pixels from
the guest framebuffer on standard VGA and VirGL with Mesa llvmpipe.
Install QEMU, OVMF, Pillow and Xvfb and build the UEFI image first.
Use the KVM setup described in [the compatibility tests](../compat/README.md).

```bash
python3 tests/browser/guest_paint.py
xvfb-run -a python3 tests/browser/guest_paint.py --virgl
```

The local pages cover script and timer handoff, selector lists, pseudo-elements and a diagonal
gradient spanning three raster tiles. The VirGL check requires three matching
samples from GPU calibration. It accepts a subsequent choice of CPU rendering
if that path measured faster. The separate library checks below exercise
individual components without starting a browser.

## Native modal dialogs

This offline check opens a cookie-choice dialog over a Settings button.
A click behind the dialog must have no effect. After dismissal the same
button must respond and reopen the dialog. Escape must dismiss it again.
The form variant checks that `method="dialog"` returns the clicked button
value to the close listener without navigating to the form action.
The test writes a private overlay and screenshots to the output directory.

```bash
python3 tests/browser/guest_modal.py --output build/surf-modal
python3 tests/browser/guest_modal.py --form --output build/surf-dialog-form
```

## Scrolling locked dialogs

This offline check requires a matching Surf build and libanyui. The wheel
moves an oversized dialog over a stationary background, then a click on the
newly visible link must load and run the next page.

```bash
python3 tests/compat/common_base.py overlay build/surf-dialog.qcow2 \
  --put tests/browser/dialog.html /System/dialog.html \
  --put tests/browser/next.html /System/next.html \
  --put build/sysroot/Libraries/libanyui.so /Libraries/libanyui.so \
  --put build/sysroot/Applications/Surf.app/Surf /Applications/Surf.app/Surf
python3 tests/browser/guest_dialog.py --disk build/surf-dialog.qcow2 \
  --output build/surf-dialog
```

## Delayed search and HTTP error pages

Using the same private overlay as the dialog check, run this test in a
separate guest. It serves a page from a host loopback server and exercises
a keyboard handler that cancels Enter and schedules a search by timer.
The server must receive the query exactly once. A body load handler replaces
the intermediate page, then the destination HTTP 429 document
must replace the search form. Going Back and Forward must skip the redirect.

```bash
python3 tests/browser/guest_search.py --disk build/surf-dialog.qcow2 \
  --output build/surf-search
```

## History after redirects

This local HTTP fixture redirects the original page on Back, then redirects
the new destination on Reload. Both actions must preserve the later entry.
The test checks the displayed pages, toolbar buttons and HTTP request order in
a private snapshot of the current shared image.

```bash
python3 tests/browser/guest_history_redirect.py --output build/surf-history-redirect
```

Use `--surf path/to/Surf` to inject a newly built executable into the snapshot.

## Toolbar history and reload on sign-in pages (#2523, #2718, #2727)

Use the clean image or select a shared disk beside its manifest with
`--image`. Pass `--surf PATH` to install a replacement Surf executable
in a private overlay. Use a fresh output directory for each run.

```bash
rustc +stable --edition 2021 --test tests/browser/tab_history.rs -o build/tab-history
build/tab-history
python3 tests/browser/guest_callback_history.py --output build/surf-callback-history
```

A link on the first page redirects to a synthetic callback. Back must
return immediately to the first page. Follow the link again, continue
to the last page, then use Back and Forward. Only the two explicit link
clicks should reach the callback.

From the last page, follow a link to a synthetic sign-in page and click
Reload. The second response changes the background only when JavaScript
sees the original fragment. Both requests must include the same path
and query and omit the fragment.

Follow the next link to a different sign-in path on the same origin.
Its first response is a plain text HTTP 503. Check the screenshot for
literal `<b>` tags and the HTTP status. The automated test checks for
dark pixels on a white page, then clicks Reload and expects a successful
response from the second path. Back must return to the last ordinary
page. The test checks twelve background colors, fourteen HTTP requests
in order (excluding favicons) and the absence of the synthetic query
marker from the guest serial log.

Both this fixture and the HTTP retry fixture require one Surf startup
and the expected navigation completions in order on tab zero. The
redirects that Surf follows internally produce only one completion per
navigation. The marker check ignores ASCII case and decodes percent
escapes once. Missing or duplicate completions fail the run. This
checks the observed sequence, not the integrity of unrelated log lines.
Run `python3 -B tests/browser/test_return_log.py` for offline checks.

On the clean 0.6.8685 image (`5ba6077909d8`), the first Back click left
the callback visible. After the Back fix, Reload still requested the
origin root. With both fixes in the overlay, the original ten steps passed.
The address field showed only the origin before and after Reload.
On the extended test, the 503 initially left the previous link visible.
With text error rendering enabled, the screenshot showed the literal
tags and HTTP 503. Reload reached the second path again and Back returned
to the last ordinary page. All twelve steps passed.

This test covers local GET navigation in one tab. It does not check
persistent storage, POST submissions, provider sign-in or custom app schemes.

## HTTP errors without a usable document (#2731)

Use the same clean guest and optional executable overlay as the callback
test. Run the fixture with a fresh output directory.

```bash
python3 tests/browser/guest_http_retry.py --output build/surf-http-retry
```

The first link returns an empty 503. Dismiss it with Back, then follow
the link again and retry from the toolbar. On the next reload, a further
503 tests retrying a document with a fragment. Only a document that sees
the fragment turns purple. The next link returns a binary 502. Retry from
the error view. Finally, the first Back request returns an empty 404.
Dismiss it and use Back again to reach the original page.

The test checks the response sequence, the page colors, the heading and
button regions, and the absence of the synthetic marker in the serial
log. Inspect the screenshots for the status codes and address display.
On the clean 0.6.8685 base with the updated executable, all twelve
screens passed. The two sign-in paths showed only their origin. The
failed Back request showed the ordinary path `/first`. The two dismissals
restored the visible page without an extra GET. Rapid consecutive
Back clicks are a host test.

The extended fixture ends with a form on the original page. Click its
button once. The server must receive exactly one POST to `/submit` with
`sample=one`. It returns an empty 503. The test compares the status line
with the earlier GET error, checks the form background and observes
requests for one more second. In the guest, only the status text changed
between the two screenshots. No further request arrived during that interval.
This check does not exercise manual resubmission or connection loss.

## History after a completed form submission with an HTTP error (#2769)

Run with the same clean guest and optional Surf overlay as above.

```bash
python3 tests/browser/guest_post_history.py --output build/surf-post-history
```

The two local forms receive an empty 503 and a three-byte binary 502.
Each form stays visible with its HTTP status. The test checks the tab phase
and the native arrows after pushState and script Back. A popstate handler
checks that the original form is still present. The next link returns the
same HTTP error on its first GET. Only the explicit retry should reach
the next page. The server checks the method, path and form data throughout.

On the clean 0.6.8685 base, the original code with phase logging showed
fetching_document twice and neither Back produced a popstate. With the
updated executable both submissions ended in interactive, each Back
produced one popstate, and both GET error views reported failed. The
server received exactly one POST per form. No images were in flight.

## Deferred images across a form submission (#2773)

Use the same guest options as above. Run one case per fresh guest.
The default case is `empty`. The other choices are `binary` and `replace`.

```bash
python3 tests/browser/guest_retained_images.py --case binary --output build/surf-images-binary
```

The local server holds twenty lazy images until Surf processes the POST
response. Each image has its own color. The log shows how many jobs were
still queued and how many had been submitted before the response. The
test checks completions by URL and document generation, the final queue
counts, the color counts and the single POST body.

On the clean 0.6.8685 base with the updated Surf, eight jobs were queued
and twelve submitted before each response. The results were as follows.

| POST response | Image completions in generation 2 | Original image pixels | New image pixels |
| --- | --- | --- | --- |
| Empty 503 | 20 | 11,520 | 0 |
| Binary 502 | 20 | 11,520 | 0 |
| New HTML document, 200 | 1 | 0 | 576 |

Both counters reached zero in all three cases. Some HTTP image requests
repeated while the server held the responses. Each error run recorded
36 image requests and one completion per tile. The replacement page
completed only `/new.png`. No original tile was requested after release
in that case. These checks cover deferred images. See #2769 for the
separate form and script history checks.

### Images submitted before layout (#2777)

Add `--early` to any of the three cases to start two images before
layout and leave eighteen in the deferred queue. The test also checks
the separate count of immediate requests. With the empty 503 response,
the first two tiles previously stayed blank even after the deferred
queue drained. The corrected guest completed all twenty images in
generation 2, each with 576 pixels. All three counters reached zero
after a single form submission. Desktop scale stayed at 100%.

## Forward after a failed Back or link (#2737)

Use the same image and overlay options as the callback test.

```bash
python3 tests/browser/guest_failed_back.py --output build/surf-failed-back
```

The page at `/page` creates two history states at the same URL. Back
selects the first state (green). Another Back receives an empty 503
at `/first`. Forward must dismiss the error and restore green. Only the
next Forward selects the second state (purple).

Go back to green and follow a link to `/missing`, which also returns an
empty 503. This time one Forward must select purple because the failed
link did not move the history cursor. The page changes color on
`popstate` only when the original body survives and the event state
matches `history.state`. The test checks both toolbar arrows at each
step and requires exactly one request for `/page`.
It counts `popstate` messages after each step. Dismissing the failed Back
leaves the count at one. The next Forward raises it to two, Back to
three, and Forward after the failed link to four.

## Same-document history across a callback (#2725)

Run the local history test with a fresh output directory. Set `--base`
to a published base directory and `--surf` to a replacement executable
to test a local build. Use `--root-only` for a release image without
a standard user and `--nvme` for an NVMe disk.

```bash
python3 tests/browser/guest_history.py --output build/surf-document-history
```

The document at `/home` replaces its initial entry with `/results`,
pushes `/callback` and verifies that JavaScript sees its state. It then
pushes two distinct states for `/video`. Back should reach the first
video state and then the results state. Forward should recover both
video states in order. The page changes color on each valid `popstate`
only if the original DOM node survives and the event carries the restored
state. The test checks the toolbar, keyboard shortcuts and script calls.
The server must see only one request excluding favicons.

## Worker lifetime and repeated navigation

Use a private overlay of the current shared baseline. Replace the Surf
executable with the build under test. Omit the second `--put` pair to test
the bundled version. Both guests boot in snapshot mode.

```bash
python3 tests/compat/common_base.py overlay build/surf-workers.qcow2 \
  --put tests/browser/worker_stacks.html /System/wakes.html \
  --put build/sysroot/Applications/Surf.app/Surf /Applications/Surf.app/Surf
python3 tests/browser/guest_worker_stacks.py --disk build/surf-workers.qcow2 \
  --output build/surf-workers
```

The offline page wakes the JS worker 40 times with 620 ms delays. Each
delay exceeds the 500 ms idle retirement interval. The test checks the
last painted frame, lets the UI reap finished workers and checks the Surf
main thread's page count using `ps vax`. A 128 MiB threshold allows headroom
for the small document while detecting repeated losses of 8 MiB stacks.

To exercise stale JavaScript, stage two local files on a fresh overlay.
The first script deliberately loops until its document is retired. Run it
only in this disposable guest. The test navigates away, then repeats the
check by closing the busy tab while another tab waits for the JS worker.
It verifies the replacement script and its green final frame.

```bash
python3 tests/compat/common_base.py overlay build/surf-cancel.qcow2 \
  --put tests/browser/spin.html /System/spin.html \
  --put tests/browser/next.html /System/next.html \
  --put build/sysroot/Applications/Surf.app/Surf /Applications/Surf.app/Surf
python3 tests/browser/guest_js_cancel.py --disk build/surf-cancel.qcow2 \
  --output build/surf-cancel
```

The following optional test connects to four public websites. It types
20 URLs in the same tab, checks HTTP status and compares the visible page
area between navigations. Changes to live pages and network errors can
affect the result. Build Surf with `SURF_TRACE_WORKERS=1` to also report
stack bytes released and the most recent count of tracked workers. Trace
builds must produce JavaScript results during every page visit.

```bash
python3 tests/browser/guest_navigation.py --disk build/surf-workers.qcow2 \
  --output build/surf-navigation
python3 tests/browser/guest_navigation.py --verify-only --output build/surf-navigation
```

## Running the offline page

Copy [frames.html](frames.html) to `/System/frames.html` on a disposable anyOS disk.
Launch `surf file:///System/frames.html` or enter the URL in Surf. The turquoise
bar uses CSS keyframes. The blue bar uses `requestAnimationFrame`. Both should
change opacity continuously at different rates. The counter should read 1, 30,
60 and continue increasing.

The automated host test loads that same file, passes the DOM and VM through
the worker interface 60 times, checks that both bars change rendered pixels,
and verifies that JS updates keep a single opacity declaration. Host tests use
the software rasterizer and mock font functions. A guest run additionally
exercises the native event loop and compositor.

## Reproducing the tests

Run from the repository root with the project's nightly Rust toolchain.
The existing host wrapper runs Cargo outside the guest configuration.

```bash
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libjs/Cargo.toml" --features host --release --locked
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libwebview/Cargo.toml" --features host --release --locked -- --test-threads=16
mkdir -p build
rustc --edition 2021 --test apps/surf/src/timer.rs -o build/surf-timer-test
build/surf-timer-test
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libwebview/Cargo.toml" --features host --release --locked --lib frame_time -- --ignored --nocapture
```

The timing probe warms up once and reports the median of seven runs. For a
baseline on `36f395bde`, copy `libs/libwebview/src/frame_time.rs` to the same
location in a separate checkout and register it with
`#[cfg(all(test, feature = "host"))] mod frame_time;` in the crate root.
The handoff baseline below includes the VM instruction changes and precedes
lazy initialization. All measurements are from the same x86-64 Linux host.

| Workload | Before | After |
|---|---:|---:|
| Numeric JS loop, 100,000 iterations | 34.302 ms | 12.524 ms |
| JS loop reading two properties, 100,000 iterations | 35.288 ms | 16.510 ms |
| 120 VM state detach/attach pairs | 10.310 ms | 0.006 ms |
| 30 CSS fade ticks above 600 rows | 42.503 ms | 2.505 ms |

JS figures include caching the host-only stack tracing switch. The handoff
probe measures moving state in a single thread and excludes scheduling.
The CSS timings exercise an 800 × 600 viewport with a small animated element.
They cannot predict native frame rates or arbitrary website performance.

## What the regression suite covers

- Numeric locals, cached property reads, prototype shadowing, generators and
  Promise checkpoints. The Promise tests assert both the synchronous value
  and the value observed after queued reactions run.
- Per-tab timer deadlines, quiet callback throttling, clock wrap, cancellation
  from other callbacks and self-cancelling intervals.
- Concurrent DOM mutations and layout at different viewport widths.
- Delayed, alternating and reversed keyframes, finite endpoints, forward and
  backward fill, inline style replacement, CSS strings and embedded data URLs.
- Reusing layout for opacity and background-color frames and invalidating
  intersecting rows. Geometry, transforms, shadows and viewport-positioned
  subtrees can still require layout work.

The fixture has no external dependencies. It does not cover live sites,
network conditions, hardware acceleration or the full web platform.

## Isolated tile rasterization

Run only the raster tests from the project root. They draw directly into
pixel buffers and do not start Surf, a WebView, JavaScript or a compositor.

```bash
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
export CARGO_TARGET_DIR="$PWD/build/raster-tests"
mkdir -p "$CARGO_TARGET_DIR"
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libwebview/Cargo.toml" \
    --features host --release --locked --lib renderer::raster:: \
    -- --include-ignored --nocapture --test-threads=1 >"$CARGO_TARGET_DIR/raster.log" 2>&1
grep -E 'raster pass=|test result:' "$CARGO_TARGET_DIR/raster.log"
```

The timing probe draws a 1280 × 256 tile at document Y = 92,160. Three
columns of cards cross the tile edges. A batch draws 16 frames with changing
opacity. Each process warms up for one batch, then reports the median time per
tile over seven batches. Measurements below are medians of five alternating
runs of each release binary on the same logical CPU of a Ryzen 9 9950X.
The baseline is the working tree immediately before the scanline changes,
including the existing scaled-image column cache. All five final-frame
fingerprints matched across the two binaries.

| Raster workload | Before (µs/tile) | After (µs/tile) |
|---|---:|---:|
| Rounded backgrounds | 178 | 19 |
| Narrow rounded borders | 384 | 17 |
| Scaled images with rounded corners | 732 | 152 |
| Clipped opacity animation | 2,003 | 106 |
| Combined tile | 3,274 | 270 |

The drawing loop computes the edges of each row and skips the interior of
a hollow border. A solid color under uniform opacity can be composited
directly with the original premultiplication and rounding. Rounded images
keep the four subpixel samples at their corners. Tests compare every pixel
and a guard row against scalar reference calculations for 2,048 panel and
border cases and 512 image crops. A separate test checks that a parent
clip creates no new corner when an animation reaches full opacity.

These CPU timings include clearing and painting a tile. They exclude
layout, display-list construction, image decoding, GPU work, uploads,
window composition and input latency. Measure scrolling in the guest
separately before drawing conclusions about frame rates.

## Long-page scroll coverage

Run the offline pixel checks and the optional 180-frame timing probe with

```bash
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libwebview/Cargo.toml" --features host --release --locked --lib scroll_tests -- --include-ignored --nocapture --test-threads=1
```

The generated document is 196,608 CSS pixels high. It contains animated
opacity regions and two alternating background colors. The tests compare
every unobscured pixel after one scroll render and once again after advancing
the animation. Cases include reversing direction, crossing 32K and 64K,
a small viewport straddling a tile boundary, and extending the progressive
layout when the JavaScript worker returns the DOM. These tests are independent
of a live site's ads, whitespace, and loading order.

For live pages, record a fresh guest session. Scroll down and back up with
the wheel. Inspect the video for missing tiles, images that finish loading
late and whitespace reserved by the document. Record the viewport and
time from navigation to the first visible photograph. A tile coverage
counter alone cannot distinguish these cases.

## Same-origin frame and JavaScript checks

The host suite tests independent child VMs, event dispatch, repaints,
rejection of stale, sandboxed and foreign documents, and transfer through
the JS worker. It also checks inert DOMParser documents, template cloning
and open shadow-root queries. Run these checks with the libwebview command
above. The libjs suite includes the corresponding closure, iteration and
destructuring cases.

### What changed in the hot paths

- Method calls move their arguments and receiver off the VM stack. Direct
  `charCodeAt` and `slice` calls on a captured string of at least 1 KiB can
  share an immutable receiver. The snapshot records whether the entire input
  is ASCII. Writes from the outer function or another closure invalidate it.
  Arguments may replace the captured string while the current call keeps its
  original receiver. Accessors, bound functions and user overrides keep
  ordinary method dispatch. See the `captured_string_scan_` tests in libjs.
- Regular expression splitting advances through one source buffer. Captures,
  empty matches and the requested limit are covered by
  `splitting_long_multiline_text_honors_captures_empty_matches_and_limit`.
- Element wrappers inherit DOM methods and reflected properties. Traversing
  a collection no longer serializes each subtree's HTML. The first read
  creates each node's `style`, `classList` and `dataset` views. Further reads
  reuse them through mutations and DOM commits.
- Same-origin frames apply mutations before selector queries. Synchronous
  geometry reads flush layout, and pending paint runs before presentation.
  Attribute changes reuse parsed stylesheet rules. Disposing an isolated
  child realm breaks cycles between closures, objects and arrays.

### Running Speedometer in anyOS

Build Surf and libwebview with `SURF_TRACE_FRAMES=1` in the Cargo environment
for diagnostic runs. Start a guest with a fresh serial log, open the original
[Speedometer 3.1 page](https://browserbench.org/Speedometer3.1/) in Surf
and click Start Test. Do not select individual suites or shorten the run.
For a full desktop video start recording before clicking the button. Stop
with Ctrl+C after the score is visible. The recorder needs a free QEMU
monitor socket and FFmpeg.

```bash
python3 tests/browser/record_desktop.py /path/to/monitor.sock build/speedometer.mp4
python3 tests/browser/guest_speedometer.py build/guest.serial --csv build/timings.csv --actions-csv build/actions.csv
```

The checker reads the existing serial log. It requires the same 20 frame
sources in order, preparation and completion for each suite, ten consecutive
rounds, and no crash marker. The optional action export additionally requires
58 unique actions per round with matching synchronous and asynchronous
measurements in the same order. Interleaved serial output can make a trace
incomplete. The checker reports missing pairs instead of inferring timings.
It prints per-suite median timings. Read the
score and uncertainty from the actual result page. Tracing, virtualized
display, concurrent workloads and video capture affect results. See the
[guest testing guide](../../docs/surf.md#checking-a-guest-run) for context.

### Comparing live page geometry

`compare_strati.mjs` works offline with two saved JSON objects. Print the
measurement expression and evaluate it in the Surf DevTools console in
anyOS and in the reference console with the same CSS viewport on
`https://strati.de/`. Save the returned JSON text in each file.

```bash
node tests/browser/compare_strati.mjs --expression
node tests/browser/compare_strati.mjs build/guest.json build/reference.json
```

The output is the difference in x, y, width and height in CSS pixels for
13 header and dock elements. Missing elements and mismatched viewport
dimensions fail the check. Time, language and page content can vary.

In a guest, open `https://strati.de/` in Surf, click inside the web terminal,
type `echo 42` and press Enter. Verify that 42 appears on its own line, then
test `help`. Click the browser address bar and confirm that typing there
does not also reach the page. The terminal must retain its monospace font
through a reload.

## Captured pages and script APIs

See [Surf layout and script verification](layout-captures.md) for the
offline layout probe, two alternating performance comparisons, guest
observations and the current Fetch, XHR and MessagePort coverage.

## Same-origin script GETs

Surf checks the document origin before XHR or fetch reaches the transport.
The optional memory cache stores credential-free default GETs only. Keys
include the scheme, host, port, path and query. A URL fragment stays in the
browser. A fresh entry can be reused across navigations and tabs for the same
resource. Navigating another tab leaves these entries intact. This is a
process-local cache with no disk storage, separate from the page asset cache.

Only complete HTTP 200 responses with an exact Content-Length are eligible.
Redirects, compressed or chunked transfers, ranges, Set-Cookie, unsupported
Vary fields and restrictive or ambiguous cache directives bypass storage.
Custom XHR headers, explicit fetch headers and non-default fetch cache modes
use the ordinary transport and invalidate the entry. A successful POST
invalidates its target. These checks cover cache selection. The underlying
transport still has limited support for forwarding custom headers.

Freshness follows [RFC 9111 §4.2](https://www.rfc-editor.org/rfc/rfc9111.html#section-4.2).
Surf accounts for Age, Date and request duration. Explicit max-age and
Expires take precedence. For otherwise eligible responses without explicit
expiration, Surf uses ten percent of the interval from Last-Modified to Date.
Without a usable freshness estimate, Surf fetches again. Reuse lasts at most
five minutes. Entries expire on lookup or are evicted in insertion order at
64 entries or 4 MiB of keys and text. Each response is limited to 1 MiB.

Run these from the repository root. The loopback server adds five milliseconds
per request. The test compares response data and exact request counts. Wall
time is diagnostic only. It also checks a 600,000-byte body, redirects,
cookies, truncated responses and invalidation after POST.

```bash
rustc --edition 2021 --test tests/browser/script_cache.rs -o /tmp/script-cache
/tmp/script-cache
(cd tools/surf-host && cargo +stable test --manifest-path ../../tests/browser/Cargo.toml --target x86_64-unknown-linux-gnu --test script_http)
cargo test -p libwebview --features host --lib -- default_get_cache_respects_fetch_and_xhr_bypasses xhr_and_fetch_share_the_navigation_origin
```

## Slow response headers (#3106)

Run the `script_http` suite above for loopback checks. It holds a GET open
for 5.6 seconds and rejects a second connection. A separate server closes
immediately and must see a second GET. A truncated header must fail without
a second connection. The cache and streaming tests still check recovery
of broken response bodies before a prefix is delivered.

The following test uses a simulated clock and sockets. It calls Surf’s TLS
transport callback directly, without a handshake or encryption.

```bash
rustc +stable --edition 2021 --test tests/browser/header_wait.rs --target x86_64-unknown-linux-gnu -o build/header_wait
build/header_wait
```

Check the 25-second reply, the 60-second deadline even after a partial read,
and cancellation during a second transport read. The next body read on the
same socket has the usual five-second timeout.

For a guest run, use `guest_slow_headers.py` with the same clean image,
Surf and UI arguments as `guest_callback_history.py`. The local HTTP server
delays a page, a form response and a script response by 25 seconds each.
Check that a fast script request finishes while the slow one is pending.
Stop must close the unanswered navigation within three seconds. Only the
immediately disconnected GET should appear twice in the request list.

## Progressive Fetch delivery

The `script_http.rs` loopback test above checks incremental delivery for
uncompressed HTTP 200 responses using chunked transfer or Content-Length.
The fixed-length fixture waits for the first callback before sending the
remaining bytes. Check that aborts and early EOF terminate the stream without
replaying the request. Invalid or conflicting framing must fail before any
bytes reach the reader.

Run the JS reader, clone, CORS and cancellation tests with
`cargo test -p libwebview --features host --lib -- progressive_fetch`.
The full Fetch transport retains up to 64 MiB per streamed body and allows
four active branches including the original. Simple cached same-origin GETs
still use the whole-response path.

For a guest media check, serve separate VP9 and Opus WebM tracks from a local
origin. Delay the second part of each response by 1.5 seconds and verify that
the first read completes during the delay. Compare presented frames, drops
and captured audio against the source. Track public YouTube playback
independently in [#771](https://github.com/brianmayclone/anyos/issues/771).

## Script handoff and image priorities

Copy [script_timer_handoff.html](script_timer_handoff.html) to
`/System/handoff.html` on a test disk and navigate to
`file:///System/handoff.html` in the guest. The page starts a repeating
timer before twelve ordered inline scripts. It should show
`HANDOFF_OK ABCDEFGHIJKL` and reach 60 callbacks. After
`touch /System/surf-console` the
serial log also contains `[surf-js] HANDOFF_OK`. This checks the case
where the one-shot script pump wakes while a timer owns the JS state.
After an 800 ms pause, a chain of quiet callbacks requests an animation
frame. The guest test requires `HANDOFF_WAKE_OK` exactly once and checks
that the cancelled interval has stayed at 60 ticks.
On a media-heavy page, verify that the load state can reach
`phase=interactive` and that the deferred queue continues to drain.

The image priority tests keep visible lazy images ahead of distant eager
images, including after a long scroll. Run them from the repository root.

```bash
rustc --edition 2021 --test tests/browser/image_priority.rs -o build/image-priority
build/image-priority
```

Record a full guest session in real time using a free QEMU HMP Unix socket.

```bash
python3 tests/browser/record_desktop.py /path/to/monitor.sock build/surf.mp4
```

Stop with Ctrl+C after the score is visible. The recorder reports the number
of missed samples where the previous frame was held to maintain elapsed time.

## Numeric callbacks and long scrolling in the guest

Run from the root with a built x86-64 UEFI system and Pillow installed.

```sh
python3 tests/browser/guest_paint.py --case numeric
python3 tests/browser/guest_scroll.py
cargo test -p libjs --features host --release --test native_numeric
```

The first two commands run Surf exclusively inside offline KVM snapshots.
The last command tests the JavaScript library by itself. See
[execution and profiling](../../libs/libjs/EXECUTION.md) for the distinction
between static native templates and a future dynamic compiler.

The numeric page schedules seven animation callbacks. Each evaluates
150,000 numeric calls, checks the sum, exercises string conversion and
updates a rounded progress bar. The test verifies its final 700-pixel width
in guest memory. Times describe arithmetic work inside each callback.

The scroll test builds 360 sections of 256 pixels with rounded cards,
gradients and text. Over five seconds the harness sends 120 wheel steps
and takes 150 framebuffer samples. Three columns of a colored band are
checked for white gaps. The start and end frames, sample trace and guest
log are in the output directory. Counts of changed samples cannot estimate
a frame rate higher than the sampling rate. Use `--surf` to install a
different anyOS Surf binary into the disposable guest for comparisons.

For synchronous geometry reads in a child frame, compare the ordinary layout
against the compact representation with 4,096 detached nodes. The first
test checks dimensions and all snapshot pixels after multiple changes.
The second is a timing probe for 40 changes with one final snapshot.

```sh
cargo test --release -p libwebview --features host --lib projected_reads_match_fully_painted_child_pixels
cargo test --release -p libwebview --features host --lib projected_geometry_timing -- --ignored --nocapture
```

## Radio groups in Surf (#2635)

Open [radio-keys.html](radio-keys.html) offline and click the instructions.
Press Tab twice, Right, Tab, Shift+Tab, Left and Space. Focus should visit
First → B → D → Last → D → B. The two arrow presses should each cause one
click, input and change. C is disabled. Space on the selected B should
leave the selection unchanged. Reload, click B directly and press Right,
Left and Tab. Focus should finish on Last.

On [radio-owners.html](radio-owners.html), click the instructions and follow
the key sequence shown. A, B and external E belong to the same group.
C and D have a different name. F and G have the same name as A but a
different form owner. The three selected controls should finish at A, D
and G. Each event counter should list B, E, A, D and G in that order.

Chrome 159 passed both keyboard sequences. On anyOS 0.6.8375
(6fe6ecbe7f40), Surf 0.6.8268 entered A instead of B on the first page.
On the second page the selected controls stayed at A, C and F.
Surf 0.6.8495 on the same guest followed both sequences and reported
exactly two and five selection changes respectively.

On [radio-between.html](radio-between.html), click the instructions.
Press Tab four times and Shift+Tab three times. The checkbox B sits
between two unselected options A and C. Chrome 159 visits First, A, B,
Last, B, A and First with no activations. On the same guest, Surf
0.6.8495 returned via C, B and First. A fresh document with no prior
radio focus should enter the group via C when moving back from Last.
A checked option takes precedence over a previously focused option.
Surf 0.6.8498 followed the Chrome sequence with zero activations.

## Direct radio clicks in Surf (#2640)

On [radio-owners.html](radio-owners.html), reload and click the radio
circles E, G, D and B directly. Check that the outline follows the clicks.
The expected selection is B, D and G. The page also checks focus and the active
element (egdb) and blur (egd) for this mouse sequence.

On anyOS 0.6.8375 (6fe6ecbe7f40), Surf 0.6.8268 changed selection but
kept focus on the previous element. In Surf 0.6.8495 all four clicks
moved focus before click. On the first page, starting on First and
clicking B then A gave the same active element at click and 150 ms
later. Right, Left and Tab after clicking B visited D, B and Last.
Labels and checkboxes are tracked separately in #2644.

## Labels and checkbox focus in Surf (#2644)

Open [choice-focus.html](choice-focus.html) offline. Click the instructions
and press Tab to focus First. Click the labels Radio and Checkbox, then
the circles or boxes beside Prevent mouse down and Prevent click.

On anyOS 0.6.8375 (6fe6ecbe7f40), Surf 0.6.8495 kept focus on First.
Surf 0.6.8496 matched Chrome 159. The labels focused A and B. Cancelling
mousedown on C kept focus on B while selecting C. Cancelling click on D
left D focused and unchecked. The page reported focus firstabd, blur
firstab, click abcd, change abc, checked bc and active d.

On a fresh page, click checkbox B twice directly, then D. B should get
focus only once, and both boxes should finish unchecked. The guest showed
click bbd and change bb. Host tests also cover cancelled pointerdown,
disabled fieldsets and activation of a hidden checkbox through its label.

## Mouse and keyboard focus on buttons (#2652)

Open [button-focus.html](button-focus.html) offline. Click A, B, C and
D in order. Wait two seconds and press Space. Check the focus outline
and the recorded active element after each step.

- A gains focus between mousedown and mouseup.
- B cancels mousedown. Its click sees A still focused.
- C cancels click and keeps focus.
- D moves focus to B during click. The outline should stay on B through
  the pause. Space should click B exactly once.

Reload and use four pairs of Tab and Enter, then Space. Expect A, B, C
and B, followed by one more click on B. In Surf 0.6.8496 on anyOS
0.6.8375 (6fe6ecbe7f40), keyboard focus followed this order. With the
mouse, all four clicks saw BODY and the outline was missing even after
the handler focused B.
In Surf 0.6.8499 on the same guest, the mouse sequence showed A, A, C
and B. The outline stayed on B through the pause and the single extra
click from Space. A separate local page redirected button clicks to two
radio buttons in turn. Both outlines followed the script focus.

## Home and End in Surf (#2714)

These checks used separate clean anyOS 0.6.8685 overlays (`5ba6077909d8`,
1024 × 768) with the same patched Surf executable (SHA-256 prefix
`75b4abcad633`). The local pages used three stacked 400 px blocks with
no body margin and a 544 px content viewport.

1. Click the page background. Cancel the second End keydown with
   `preventDefault()`. Press End, Home, End. The first End moved
   `scrollY` from 0 to 656, Home restored 0 and the cancelled End left
   it at 0. The bundled Surf had stayed at 0 on the first End.
2. Scroll down one wheel step, click the background again and press
   Home, then End. The trace showed 178 → 0 → 656. The last screenshot
   showed the bottom block. The trace ended before the last keyup.
3. On a fresh page put a single-line input containing `middle` at the
   top of the first block. Click inside the word, press Home, type
   `a`, press End and type `b`. The two input reports showed `amiddle`
   and `amiddleb`, each with the field focused and `scrollY` at 0.

For the public Turnstile test widget (#2524), set the dark desktop to
200% and click the blank area beside the heading. Compare the 800 × 322
screen pixels starting at (0, 251) after End, Home, wheel down and wheel
up. End matched wheel down and Home matched both the initial view and
wheel up. The top of the widget moved from row 449 to 419, exposing the
bottom border at row 548. The test notice still overlapped the green
circle. The ready and success callbacks fired with the public test key.
This check covers rendering and scrolling only.

## Keyboard focus in Surf (#2575)

Open [tab-focus.html](tab-focus.html) offline and click the introductory
text. Press Tab to reach First and type x. The next five Tab presses
should reach Second, stay there once, then reach Third, Last and the
address bar. Click the introductory text again and use Shift+Tab to
visit Last, Third, Second, First and the address bar. Expect one
cancellation and zero clicks on the page controls.

For [tab-busy.html](tab-busy.html), start each numbered run with End.
Send the listed keys about 160 ms later, during the 650 ms script.
Let the script finish before checking each result.

1. Click the introductory text before starting. Two Tabs reach Second.
2. Tab reaches Last.
3. Tab followed by x leaves the page. The page must not receive x.
4. Click the introductory text and Tab to First before starting. Tab
   followed by Space must leave the field value at x.
5. Return to First with Shift+Tab before starting. Two Tabs reach Last.
6. Return to First with two Shift+Tabs and replace the text with a.
   During the run, Tab followed by x must leave ax in First.
7. During the run, press Ctrl+A, Shift+Tab and b. Expect b in First.
   Both cancelled moves must preserve focus without blur or change.
   A subsequent ordinary Tab should commit the edit once.

Use [tab-choice.html](tab-choice.html) to check keyboard and mouse order.
Click the text and Tab to the first field. Use the same End timing as
above for each of the following sequences.

1. Press Tab twice while the script runs. Type x once it finishes.
   Only the second field should contain x. Tab to checkbox A.
   Press Space twice as a control. Expect two clicks and A unchecked.
2. Press and release Space on A, then click B before the script returns.
   Expect one click on each checkbox in order. Click the first field.
3. Press Tab and hold Space. Click A before the script returns and
   release Space after focus changes. Only the pointer click should
   change A. Check both the click history and the checkbox states.
4. Click the first field again and record the Tab and edit counts.
   During this longer task (1800 ms), send Tab and x, open a new tab
   with the mouse and immediately return to the original tab. Compare
   the counters before and after run 4. Neither the old Tab nor x
   should reach the page after switching away.

The native Tab reservation applies to plain single-line fields.
Multiline editors and autocomplete widgets retain their own Tab behavior.

Offline check on guest 22acbee0c433 with Surf 0.6.8261 and libanyui
ad78617fa20d. Traversal in both directions caused no clicks. In the
busy field, the two cancelled moves produced ax and then b. The b was
visible before any further input and stayed after Left. Only the next
Tab committed the edit (change 0 to 1, blur 3 to 4). The choice sequence
produced aa, aaab and aaaba. The first tab was visible again at run 3.
After run 4 the Tab count was still 4 and the edit count still 6.

The decision must finish within one second. Up to 32 following events
can be held. A previous build sometimes lost input under load. A desktop
stall can also delay the tab switch beyond the task, so a first return
image already showing run 4 cannot establish the order. These checks
use local documents only.

## Timer selection in a focused input (#2621)

Open [timer-selection.html](timer-selection.html) offline, click the instructions
and press Tab once. Wait one second before each replacement. Capture the
field before typing and after each edit. The timer changes only the selection.

| Action | Selected text | DOM range in UTF-16 | Replacement | Result |
| --- | --- | --- | --- | --- |
| Focus A🙂öZ | ö | 3–4 | x | A🙂xZ |
| Press Left | 🙂 | 1–3 | y | AyxZ |

Check for one focus event, two input events and three key releases.
Repeat the synchronous prefilled and empty-field checks below.

On anyOS 0.6.8375 (6fe6ecbe7f40), Surf 0.6.8265 replaced the whole
field with x and ended at yx. With the same libanyui (14a76424cf9d),
Surf 0.6.8267 showed only ö and then only 🙂 selected before typing.
Both DOM ranges and replacement values matched the table. The focused
field received one focus, two inputs and three key releases. The seven
prefilled and eight empty-field controls passed.

A separate offline comparison with Chrome 159 checked each range immediately
and again after 200 ms. Replacing ö in AöZ, 🙂 in A🙂öZ and ö in A🙂öZ
with x yielded AxZ, AxöZ and A🙂xZ. The caret stayed at UTF-16 offsets
2, 2 and 4 respectively during input, keyup and change. All twelve focus
transfer controls passed. These single-line tests did not simulate
concurrent user edits. Surf 0.6.8268 repeated both timer replacements
with the same selection ranges and event counts.

## Scripted selection when focus moves to a prefilled input (#2614)

Open [redirected-selection.html](redirected-selection.html) offline.
Click the instructions and Tab to Move. Type a, then x, then Tab.
Press Shift+Tab twice to return to Move before each subsequent trial.
The first six trials use pairs with and without keydown cancellation.

| Initial selection in AöZ | Allowed | Cancelled |
| --- | --- | --- |
| End of the assigned value | AöZax | AöZx |
| Caret before ö | AaxöZ | AxöZ |
| Only ö selected | AaxZ | AxZ |

In the seventh trial the first input event selects ö after the a is
inserted. The x should replace ö, leaving AxZa. Check one release of a,
one change per trial and no button clicks. Repeat the empty input check
below with the same build.

Surf 0.6.8265 with libanyui 14a76424cf9d on anyOS 0.6.8375
(6fe6ecbe7f40) passed seven prefilled and eight empty-field trials.
A separate twelve-case comparison with Chrome 159 included A🙂öZ.
The UTF-16 range 1–3 selected only 🙂 and 3–4 selected only ö.
These trials cover synchronous keyboard focus changes in a local
single-line input.

## Typing during a focus change (#2604)

Open [redirected-key.html](redirected-key.html) offline. Click the
introductory text and press Tab to focus Move. Press Space, then x,
then Tab. Press Shift+Tab twice to return to Move before each new trial.
Run four trials with Space and four with a in place of Space.

The first trial of each group allows editing. Expect one character at
keyup, then `[ x]` or `[ax]` and two input events. The next three trials
cancel keydown, keypress and beforeinput respectively. Expect an empty
field at keyup, then `[x]` and one input event. Every trial should record
one release, one change on leaving the field and zero button clicks.

With Surf 0.6.8263 on anyOS 0.6.7900 (22acbee0c433), the older libanyui
build ad949efab677 left the field empty at keyup in both allowed trials.
The following x arrived once. This library lacks the optional character
insertion function. The browser does not synthesize a second keydown.

With the same browser and guest and libanyui 14a76424cf9d, all eight
trials matched the expected results. The allowed trials ended with
`[ x]` and `[ax]`. All six cancelled trials ended with `[x]`. These
checks cover a synchronous focus transfer to a single-line text field.

## Keyboard activation and focus changes (#2595, #2596)

Open [button-keys.html](button-keys.html) offline and click the introductory
text. Press Tab, Enter, Tab, Space, Tab, Enter, Space, Tab, Space, Enter.
Check the click history and the highlighted control separately.

- A clicks between Enter down and up. B clicks after Space up.
- Cancel prevents both key presses. The history stays at ab.
- Move focuses Target during Space down. Only Target should be highlighted
  and receive Space up. The history stays at ab until Enter produces abe.

Surf 0.6.8262 with libanyui ad78617fa20d on anyOS 0.6.7900
(22acbee0c433) produced abe. Replacing A, B and Cancel with local
fragment links and cancelling link navigation in the click listener
produced ae. Enter clicked A, Space on B produced no click. Both
runs highlighted A, A, B, B, Cancel, Cancel, Cancel, Move, Target,
Target in the ten successive screenshots. The event logs show Space
down at Move and Space up at Target. These tests cover synchronous
focus changes during keyboard dispatch. The host tests also check
disabled controls, orphan releases and cancelled form actions.

## Wheel and button events (#2568)

Open [wheel.html](wheel.html) locally in a fresh offline guest. Press
Ctrl+L to focus the address bar. With the pointer over the third line,
scroll down eight steps to line 16, then four more steps at the end.
Over the button, scroll down twice and up once. Check the selection
and address focus separately from the four counters. Click the button
once with the primary mouse button.

Both runs used Surf 0.6.8253 on anyOS 0.6.7900 (22acbee0c433) at
1024 × 768. Only the guest libanyui changed. Counts are cumulative.

| Guest library | Step | Down | Up | Document clicks | Button activations |
| --- | --- | ---: | ---: | ---: | ---: |
| Original | 12 wheel steps | 12 | 0 | 0 | 0 |
| Original | 3 more over button | 15 | 0 | 0 | 0 |
| Original | Primary click | 16 | 1 | 1 | 1 |
| f57958debef8 | 12 wheel steps | 0 | 0 | 0 | 0 |
| f57958debef8 | 3 more over button | 0 | 0 | 0 | 0 |
| f57958debef8 | Primary click | 1 | 1 | 1 | 1 |

The original library caused an unintended selection on line 13 after
12 steps. With the updated library the address bar retained focus and
no text on the page was selected. Neither run activated the button
through scrolling.

## Primary clicks and interrupted gestures (#2570)

Use the same offline page and libanyui f57958debef8 for both Surf builds.
That library preserves the button mask and coordinates of each queued
press. Keep the four counters visible throughout the test.

1. After the wheel test and one primary click, drag across some text.
   Right-click and middle-click the button separately. Check that the
   activation count stays at one.
2. Press left then right over the button. Release left first, then repeat
   with right released first. Repeat both sequences starting with right.
   Check for unwanted activation after **each** release.
3. Hold left over the button, move to the address bar, press and release
   right, then release left. Press Escape and click the page button once.
   Repeat the four combinations after this focus change.
4. Send three rapid primary clicks, then the four combinations without
   pauses. Finish with one primary click. Only the six deliberate primary
   clicks across steps 1–4 should have activated the button.
5. Hold left over text, open a tab with Ctrl+T, release left and close
   the new tab with Ctrl+W. Moving over text without a button held must
   avoid starting a new selection or activating the button.

The standalone tests in `apps/surf/src/pointer.rs` cover queue overflow,
focus loss after a tile leaves the viewport, and cancellation when leaving
a tab while the script worker owns the document. Rapid guest input alone
cannot establish that the queue reached its 128-event limit.

Both offline runs used anyOS 0.6.7900 (22acbee0c433) at 1024 × 768.
The deliberate text drag selected words on line 13 in both runs.

| Surf | After step 4 | Down | Up | Document clicks | Button activations |
| --- | --- | ---: | ---: | ---: | ---: |
| 0.6.8253 | Original | 34 | 21 | 20 | 20 |
| 0.6.8255 | Primary button only | 14 | 7 | 6 | 6 |

In 0.6.8255 the right and middle clicks left the activation count at one.
The four combinations kept it at one before the focus change and at two
after the next deliberate click. The three rapid clicks raised it to five.
The mixed sequence left it at five. The last click raised it to six.
After step 5 the counters read 15/7/6/6 and no text was selected.

In a separate offline check on 0.6.8255, capture the pointer on
`pointerdown` near the top of a 10,000 px page. Hold left through 240
wheel steps to the bottom. Move to the address bar, press and release
right, then release left. The page received one `mousedown`, one
`pointercancel`, no `mouseup` and no click. This checks cancellation
after scrolling. Tile reuse itself was not instrumented in the guest.

## Copied template text (#771)

Open [template-text.html](template-text.html) offline. The script replaces
the title, updates a comment and clears the tooltip before copying the
template. Check that each row shows **Search** without either placeholder.
The counter also checks the copied comment and the empty tooltip.

Surf 0.6.8255 (c91166f155) on anyOS 0.6.7900 (22acbee0c433) showed
**3 of 3 rows correct** at 5 and 9 seconds. Importing the fragment,
cloning it and cloning the entire template all preserved the changes.
This local regression test for 40c17612fd does not cover live YouTube
search results or playback.

## Media format confidence (#2166)

Open [media-confidence.html](media-confidence.html) offline. Each row
calls `canPlayType` on a video element. A dash shows an empty string.
On anyOS 0.6.7900 (22acbee0c433), Surf 0.6.8255 gave the same answers
at 5 and 9 seconds. Firefox 162.0.1 ran the same file on Linux.

| Input | Surf | Firefox |
| --- | --- | --- |
| WebM or MP4 without codecs | maybe | maybe |
| WebM with VP9 and Opus | probably | probably |
| MP4 with AVC and AAC-LC | probably | probably |
| MP4 with AV1 Main, 8 bit | empty | probably |
| Malformed VP9 or AVC tag | empty | empty |
| AVC with unknown AAC object type 99 | empty | empty |
| AVC in WebM | empty | empty |

Surf queries the installed video provider for AV1 availability. The
result can differ between images. These rows test reported support only.

## Playback time at the last frame (#2630)

Run the local `guest_media.py --stall` fixture and a separate `--seek`
control. Each `clip-time` line reports currentTime and duration in seconds.
When duration is finite, a timeupdate beyond it fails the test. The host
tests in `js/media/position_tests.rs` inject a late decoder update directly
so the check does not depend on guest scheduling.

On anyOS 0.6.8375 (6fe6ecbe7f40), Surf 0.6.8268 reported 6.569 s before
ending at 6 s. The playback position exposed to the page and the number
of frames the player presented are separate checks.

On the same baseline, Surf 0.6.8494 reported 22 updates before ending
in the buffering test. The last was at 5.973 s and the end was at 6 s.
The first seek reached 3 s from 1.352 s but failed the silence check.
A repeat sought from 1.074 s to 3 s, passed the 300 ms clock and
AC97 threshold checks and resumed to 6 s. Neither completed run exceeded
its duration.
Only the host test forced the late update. Playback quality remained
below the required thresholds, with seven dropped frames in the
buffering run and 21 in the completed seek run.

The ended handler also compares currentTime with the finite duration
before logging either number. This comparison has no tolerance for an
overshoot. The separate 5.9–6.1 s check allows for encoder delay in the
six-second fixture.

On the same guest, Surf 0.6.8499 with `--progressive` reported a last
timeupdate of 5.869 s and `clip-end true 6 6 true`. The two screenshots
showed frames 57 and 114. The player presented all 180 frames with a
maximum gap of 49 ms and submitted 288,000 PCM frames. The AC97 capture
measured 439.83 Hz over 6.000 s. This run used a local test pattern
without an induced stall. It did not measure audio/video alignment.

## Local playback with separate video and audio tracks (#771)

The `--progressive` case in [guest_media.py](guest_media.py) generates
a six-second VP9 test pattern and an Opus tone. A local HTTP server
delivers the two WebM tracks. The page appends a prefix of each track
to MediaSource before appending the remaining bytes.

Surf 0.6.8255 (c91166f155) with libanyui f57958debef8 on anyOS 0.6.7900
(22acbee0c433) reported a common buffered range ending at 4.266 s
before the last append. Two guest screenshots show frames 57 and 114
at 1.900 and 3.800 s. The player presented all 180 frames in 6,000 ms,
dropped none and reported a maximum gap of 56 ms. It submitted 288,000
PCM frames. The AC97 capture measured 439.83 Hz over 6.000 s.

The matching durations do not measure the offset between sound and
picture. The local test does not establish YouTube playback.

A separate `--seek` run on the same setup paused at 1.075 s and sought
to 3 s. The 300 ms clock and AC97 threshold checks passed. Playback resumed
and reached the six-second mark with 123 frames presented, none dropped and a maximum
gap of 71 ms. The capture contained 4.139 s of tone at 439.68 Hz.

### Reading the playback quality results

After playback ends and the guest closes, the test checks the player
counters, screenshot motion and AC97 capture independently. A failed
check still fails the run. Startup and event-order failures can stop
the test before a complete capture exists.

Rechecking the recorded progressive and seek controls above passed
both motion and tone checks. Two recorded buffering runs with 47 and
43 dropped frames showed motion but also had too few submitted PCM
frames and too little captured tone. The 177-frame retry below showed
motion and submitted all PCM frames, yet the capture had an audio gap.

A fresh two-CPU `--stall` run on anyOS 0.6.8375 (6fe6ecbe7f40) with
Surf 0.6.8268 and libanyui 14a76424cf9d held the clock at 3.666 s and
reached 6 s. The screenshots showed frames 29 and 114. The motion check
passed. The player presented 108 frames, dropped 72 and reported a
maximum gap of 1,090 ms. It submitted 202,858 of 288,000 PCM frames.
The captured active audio blocks covered 4.285 s. The test failed on
frame loss, PCM count and tone duration together. These measurements
do not establish the cause of the losses or audio/video synchronization.

## Retry after blocked audible autoplay (#2164, #771)

Run `guest_media.py --retry-play` with the same guest setup as
`--javascript`. The local page calls play() on an unmuted video before
the click. The test requires a NotAllowedError, a paused player at time
zero and no media error. A click retries play() on the same element.
The ordinary frame, timing and audio checks still apply.

Surf 0.6.8255 (c91166f155) with libanyui f57958debef8 on anyOS 0.6.7900
(22acbee0c433) passed the rejection and retry checks in all three trials.
Each retry reached the end of the six-second WebM clip. All five runs,
including the two direct-click controls, failed the frame-loss check.

| Guest CPUs | Start | Presented / dropped | Maximum gap (ms) | PCM frames submitted |
| --- | --- | --- | --- | --- |
| 2 | Retry, first trial | 150 / 30 | 365 | 271680 |
| 2 | Direct click | 168 / 12 | 325 | 281280 |
| 2 | Retry | 95 / 85 | 729 | 158327 |
| 4 | Direct click | 165 / 15 | 278 | 282953 |
| 4 | Retry | 169 / 11 | 239 | 286080 |

The four-CPU comparison changed the guest CPU count in the local runner.
In that retry, screenshots showed frames 52 and 111. A separate check
of the retained AC97 capture measured 439.97 Hz over 5.964 s.
The worst retry overlapped five desktop stalls of 445 to 723 ms.
The direct-click controls also lost frames, so these runs cannot isolate
the cause or establish audio/video synchronization.

A follow-up two-CPU run sampled the same element inside the click
handler immediately before play(). It was still paused at zero with
no earlier playing event. One playing event followed, then the play
promise resolved. The player submitted 288,000 PCM frames and presented
177 of 180 video frames with a maximum gap of 128 ms. The frame-loss
check failed. Running check_audio separately on the captured WAV also
found one 10 ms block below the activity threshold during playback.

## MediaSource startup order (#2161)

Open [media-opening.html](media-opening.html) offline and click Start.
The page attaches a new MediaSource and immediately calls play().
Read each row as the step, the video's paused flag and the source's
readyState. Expect these seven rows in order.

```text
attached true closed
called false closed
microtask false closed
play false closed
waiting false closed
loadstart false closed
sourceopen false open
```

Surf 0.6.8262 (d22bd170e7) with libanyui ad78617fa20d on anyOS
0.6.7900 (22acbee0c433) produced the same sequence on screen and in
the console. The page was unchanged four seconds after the first
post-click screenshot. No bytes were appended, so the test checks
event order only. The play promise remained pending.

### Playing with MediaSource still open

Run `guest_media.py --late-end` to append separate local audio and video
tracks. Once both appends finish, the page waits for a positive playback
position with MediaSource still open before calling endOfStream().

On anyOS 0.6.8375 (6fe6ecbe7f40, two virtual CPUs), Surf 0.6.8499 with
libanyui 14a76424cf9d resolved the play promise before the first
timeupdate. Immediately before endOfStream(), the position was 0.269 s
and the buffered range ended at 6 s. The next update reported 0.535 s.
The player reached 6 s with all 180 frames presented, a maximum gap of
60 ms and 288,000 PCM frames submitted. AC97 measured 439.83 Hz over
6.000 s. The full clip was already buffered at the first update, so
this run does not exercise a network stall.

With `--stall --late-end` on the same setup, the page read both local
responses in full but initially appended only 80% of each track by byte
count. At 0.272 s the individual buffered ranges ended at 4.266 s and
4.881 s. Both the shared buffered range and seekable range ended at
4.266 s. Both callbacks recorded 3.739 s at the start and end of their
300 ms hold checks.

After the page released the remaining bytes, the position advanced to
4.007 s with 6 s buffered before endOfStream(). The next update reported
4.271 s. Playback ended at 6 s with all 180 frames presented, 288,000
PCM frames submitted and a largest frame gap of 488 ms. AC97 measured
439.78 Hz over 6.005 s of active audio. The log does not locate the
largest gap or establish what was audible during the hold.

The stall check now requires one reading from each track callback.
Both callbacks sample the same video element clock. A repeat on the
same setup recorded 3.738 s at both ends of each check for
`/video.webm` and `/audio.webm`. The position reached 4.004 s before
endOfStream() and 6 s at the end. Surf presented all 180 frames with
a maximum gap of 443 ms. The host test also covers a missing or
duplicate track and a clock change in the second callback.

For indexed H.264 video in fragmented MP4 with a separate WebM Opus
track, run `guest_media.py --indexed-mp4 --stall --late-end`. Both
responses were read in full before the hold. The page delayed appending
the final bytes to the source buffers. The initial ranges ended at 4 s
and 4.881 s, with a shared end of 4 s.

On the same setup both callbacks measured 3.468 s twice. The page
entered releaseTail() for video first, then for audio. Before
endOfStream() the position was 3.740 s with 6 s buffered. Playback
reached 6 s with all 180 frames presented, 288,000 PCM frames submitted
and a maximum frame gap of 747 ms. The AC97 check measured 439.85 Hz
over 6.002 s of active audio. The gap has no individual timestamp.

## Local MediaSource buffering pause (#771)

Run [guest_media.py](guest_media.py) with `--stall`. The test appends
80% of each generated WebM track, samples the media clock twice at least
300 ms apart, then supplies the remaining bytes. The second run below
delayed the play click by 25 seconds after the ready screenshot. Both
used Surf 0.6.8263 (8561306427), libanyui 14a76424cf9d and two virtual
CPUs on anyOS 0.6.7900 (22acbee0c433).

| Click | Clock samples (s) | Shown / dropped | Largest frame gap | PCM frames submitted | Active AC97 audio |
| --- | --- | --- | --- | --- | --- |
| At ready | 3.990 / 3.990 | 133 / 47 | 1,056 ms | 209,983 | 4.444 s |
| 25 s later | 3.716 / 3.716 | 137 / 43 | 1,025 ms | 223,680 | 4.730 s |

Both runs resumed and reached 6.000 s. Both failed the limit of two
dropped frames and fell short of 288,000 PCM frames. The test stopped
at frame loss. A separate count of active 10 ms blocks in the WAV files
used the same amplitude threshold as `check_audio`, counting the final
partial block by its actual sample count. Screenshots show frames 45
and 89 in the first run and 19 and 100 in the second.

Both guests reported desktop stalls before the intentional pause. In the
delayed run an 833 ms desktop stall fell between media time reports of
0.539 and 1.725 s. The two runs cannot isolate the cause of the losses
or establish audio/video synchronization. A useful next comparison is
to measure frame drops and late audio packets per playback tick alongside
guest timer gaps, with and without withholding the tail of each track.

### Repeat with the same Surf build and two delivery modes

On anyOS 0.6.8375 (6fe6ecbe7f40), Surf 0.6.8499 with libanyui
14a76424cf9d passed one local run in each mode. Both presented 180 of
180 frames, submitted 288,000 PCM frames and reported a final position
and duration of 6 s.

| Mode | Clock during hold | Last timeupdate | Largest frame gap | Active AC97 audio |
| --- | --- | --- | --- | --- |
| `--progressive` | No hold | 5.869 s | 49 ms | 6.000 s at 439.83 Hz |
| `--stall` | 3.739 s twice | 5.871 s | 456 ms | 6.005 s at 439.78 Hz |

The fixtures were generated separately. The video packet hashes and
timestamps matched. FFmpeg reported an Opus packet header error for both
inputs during a separate host check. Both decoded to the same 576,000
bytes of mono 16-bit PCM. The guest log gives no timestamp for the largest
gap. These two runs do not explain the earlier losses or establish
audio/video alignment.

For both audio files, FFprobe 8.0.1 with `-show_packets -read_intervals
'%+#300'` emitted no header error. Increasing the limit to 301 reproduced
the message. With `-fflags +noparse+nofillin` the message disappeared
and all 301 packet sizes and payload hashes matched the default probe.
A separate libopus decoder accepted every packet and returned 960 mono
samples per packet at 48 kHz. Removing 312 initial samples and 648 final
samples leaves 288,000 samples per file. This isolates the diagnostic to
the host analysis path in these runs. It does not identify its cause.

### Pause and seek on Surf 0.6.8499

On the same guest and library, one local `--seek` run paused at 1.077 s
and moved to 3 s while paused. The clock and AC97 threshold checks
passed over a 300 ms interval. These earlier checks did not record the
number of samples and could pass with an empty audio window.
After resume, the screenshots showed frames 142 and 179. The last
timeupdate before ended was 5.934 s.
At ended, position and duration were both 6 s.

The player presented 123 frames, dropped none and reported a maximum
gap of 45 ms and 199,392 PCM frames. AC97 measured 439.75 Hz over
4.159 s. This run passed. The earlier pause and frame loss failures
remain unexplained.

The revised test reads the AC97 capture between two pause markers
400 ms apart. It requires complete stereo frames and at least 14,400
frames (300 ms at 48 kHz) before checking the peak in both channels.
Host checks rejected empty, single-frame, 14,399-frame and incomplete
captures. At exactly 14,400 frames a peak of 100 passed and 101 failed.
A 19,200-frame window passed with zeros and failed with a sample of −101.

On a repeat with the same build, both pause markers reported 3 s.
The audio file supplied zero new frames between the markers. The test
failed before resume. This leaves the sound during the pause unknown.

The test now checks the complete seek and hold timestamps, so 3.1 s
cannot satisfy a 3 s marker. It saves the pause samples at the second
marker and evaluates them with the other quality checks after playback.

In the next run Surf paused at 1.081 s. Both markers read 3 s, 400 ms
apart. Playback resumed and ended at 6 s with a duration of 6 s.
Screenshots showed frames 141 and 179. Surf presented 123 frames,
dropped none, reported a maximum gap of 57 ms and submitted 199,392
PCM frames. The whole capture passed the tone check at 439.73 Hz over
4.159 s. The run failed because the pause window again had zero frames.

### Picture and tone timing on Surf 0.6.8499

One local `guest_av_sync.py --trace trace.json` run on anyOS 0.6.8375
(6fe6ecbe7f40, four virtual CPUs, libanyui 14a76424cf9d) used a 12 s
VP9/Opus clip with a white flash and a 1 kHz tone for the first 100 ms
of each second. The host sampled both screen pages and estimated tone
onsets from the growth of the AC97 WAV file.

The trace contained 4,900 screen samples and 12 tone onsets. One screen
page was already white at the first sample, so the first flash had no
measured rising edge. For pulses 2 through 12 the picture followed the
estimated tone by 6 to 11 ms, rounded to milliseconds. The median was
10 ms, within the 80 ms limit. Surf presented 360 frames, dropped none
and reported a largest frame gap of 41 ms.

This measures uninterrupted playback in the VM. It leaves the first
pulse, physical output latency and audio during a seek pause
unverified.

The revised clip starts each 100 ms pulse 300 ms into the second.
At 30 fps this lights frames 9 through 11 of each second. At 48 kHz
the tone occupies samples 14,400 through 19,199, counting from zero.

A repeat on the same setup captured all 12 transitions in 4,200 screen
samples. The median picture delay was 9 ms, within the unchanged
80 ms median limit. The first estimate was 94 ms and the other eleven
ranged from 3 to 13 ms. Surf presented 360 frames and dropped none.

The two screen samples bracketing the first rising edge were 2.62 ms
apart. The first two estimated tone onsets were 1.086 s apart on the
host clock. In the WAV file the first left-channel samples exceeding
1,000 in absolute value were at indices 14,401 and 62,401, exactly one
second apart in sample time. The trace cannot distinguish a startup
timing error in the estimate from a playback delay.

The trace now includes host timestamps and WAV file sizes. The tone
estimate only uses observations that contain the entire first detected
millisecond of sound. With the same setup, the next run recorded 4,800
screen samples and all 12 pulses. The median was 6.30 ms and the first
delay was 8.68 ms. Surf presented 360 frames and dropped none.

Replaying that trace with the previous estimator gave a 6.42 ms median
and the same first delay. In a separate host check, adding a synthetic
44-byte header observation 200 ms before the first recorded size raised
the old first estimate to 160.15 ms. The revised estimates stayed
unchanged for all 12 pulses. This demonstrates sensitivity to early
observations. The earlier 94 ms run did not record file sizes, so its
cause remains unknown.

### Muted autoplay without a click (#2164, #771)

Run `guest_media.py --silent-autoplay` with the local WebM fixture. The
page starts the video muted and sets `muted = false` when the play
promise resolves. The test sends no click. It checks at least 5.9 s
of complete stereo frames at 48 kHz and an absolute peak of at most
100 across both channels. The host regression places a single sample
of −101 at the end of the right channel. The old check missed it.

On anyOS 0.6.8375 (6fe6ecbe7f40, two virtual CPUs), Surf 0.6.8499 with
libanyui 14a76424cf9d presented all 180 frames. The largest gap was
49 ms. The final position and duration were both 6.008 s. The player
submitted 288,000 PCM frames. All 288,003 stereo frames captured by
AC97 contained zeros on both channels. This checks the captured output
for this local video. It does not measure sound during a seek pause.

For comparison, a separate `--retry-play` run on the same setup tried
to start with sound. The first play request returned NotAllowedError.
Immediately before retrying on the same video, the click handler saw
a paused player at 0 s and zero playing events. One playing event
followed, then the play promise resolved. The player reached 6.008 s,
presented all 180 frames and submitted 288,000 PCM frames. The largest
frame gap was 71 ms. The AC97 check measured 439.83 Hz over 6.000 s.
This single passing run leaves the earlier frame losses unexplained.

### Timing the largest presentation gap (#771)

A local diagnostic build of Surf 0.6.8500 based on 2641b02f48ef recorded
the guest uptime and player position at the two presentation ticks
bounding the largest gap. It printed them only at playback end. These
are player timestamps, not display scanout times. The probe was removed
from the working tree after building.

Both runs used anyOS 0.6.8375 (6fe6ecbe7f40), two virtual CPUs, libanyui
14a76424cf9d and `--indexed-mp4 --late-end`. The MP4 files matched byte
for byte. The WebM files differed, but FFprobe reported matching timestamps,
sizes and payload hashes for all 301 Opus packets.

| Additional option | Guest uptime (ms) | Player position (ms) | Largest gap (ms) | Presented / dropped | PCM frames submitted |
| --- | --- | --- | --- | --- | --- |
| `--stall` | 20276–21025 | 3538–3572 | 749 | 168 / 12 | 274560 |
| None | 18547–18880 | 1604–1937 | 333 | 173 / 7 | 280320 |

The page logs `clip-prefix` inside releaseTail() before it attempts to
append more bytes. With the hold, the audio and video markers appeared
at guest times 21012 and 21014 ms, inside the gap. Without the hold,
both markers appeared by 17237 ms and the page logged its call
to endOfStream() at 17490 ms, before the gap began. Both runs reached
6 s and passed motion detection, but failed frame loss, submitted audio
count and captured tone duration checks. The measurements do not locate
each dropped frame or explain the earlier uninstrumented runs.

### Comparing screen capture timing with presentation gaps (#771)

Two further local runs used the diagnostic build above, the same MP4
and WebM files and no forced hold. The host timed the two screenshot
commands during playback and noted the latest logged timeupdate before
and after each command. The first wait before requesting a screenshot
was 1.2 s in the first run and 0.6 s in the second. Both runs retained
the screenshot helper's additional 0.65 s delay and all quality checks.

| Initial wait | Host command durations | Largest gap in guest uptime (ms) | Presented / dropped |
| --- | --- | --- | --- |
| 1.2 s | 36 / 46 ms | 18057–18998 | 158 / 22 |
| 0.6 s | 38 / 496 ms | 20734–21373 | 163 / 17 |

In the first run the desktop reported a 922 ms standstill at guest
time 18983 ms. The host had already seen the 19010 ms update before
issuing the first screenshot command during playback. The largest
gap therefore preceded both commands.

In the second run the latest logged update before and after the second
command was at 20676 ms. The next update was at 21384 ms. These two
updates bracket the largest gap, but do not place the command precisely
on the guest clock. Both runs failed video and audio quality checks.
The results do not establish the cause of the losses.

### Locating dropped frames (#771)

A second local diagnostic build on 2641b02f48ef also saved the guest
uptime whenever the playback clock increased its dropped frame count.
It printed the records at the end. The same MP4 and WebM files were
used in both runs. The diagnostic changes are absent from the release.

With the forced hold, the two drops occurred at 18,121 and 18,186 ms
of guest uptime. Both preceded the largest gap, from 19,307 to 20,054 ms.
The `clip-prefix` markers appeared at 20,050 and 20,052 ms. The player
presented 178 frames and submitted 288,000 PCM frames. The run passed
at the limit of two drops.

Without the forced hold, one drop occurred at 17,107 ms, at the end of
the largest gap of 80 ms. The two `clip-prefix` markers followed at
17,329 and 17,331 ms.
The player presented 179 frames. The AC97 tone check passed at 439.88 Hz
over 5.988 s of active audio. The run failed the separate PCM count check.
The audio write calls accepted 287,296 frames, 704 short of 288,000.
The probe did not identify where that difference arose.

### Accounting for late audio in two MP4 runs (#771)

A local diagnostic build on 2641b02f48ef counted decoded PCM frames,
frames accepted by audio writes, frames trimmed or discarded when
replacing a track, pending frames and frames skipped by the late audio
check. Surf skips the remaining frames in a packet when the start of
its unwritten portion trails the player clock by more than 120 ms.
The probe printed the counters at playback end. No diagnostic code
was included in the release changes.

Both runs used the same files and guest setup as the drop probe. Each
decoded 288,000 PCM frames and reached audio EOF. Trimmed, discarded
on track replacement and pending counts were all zero. In each row
the accepted and late counts add up to the decoded count.

| Forced hold | Accepted | Skipped as late | Dropped pictures | Largest gap in guest uptime (ms) | Desktop standstill report |
| --- | --- | --- | --- | --- | --- |
| Yes | 256,008 | 31,992 | 26 | 26523–28300 | 1,772 ms at 28297 ms |
| No | 214,080 | 73,920 | 41 | 29281–30938 | 1,701 ms at 30920 ms |

The late counts correspond to 666.5 ms and 1,540 ms of PCM at 48 kHz.
The desktop reported timer silence of up to 1,761 ms with the forced
hold and 1,693 ms without it. In the first run both `clip-prefix` markers
had appeared by 24512 ms. The internal clock advanced from 5,570 to
7,347 ms across the largest gap.
The page reported 6 s for both the last timeupdate before ended and
the final position. Both runs failed video and audio quality checks.
The counters explain the PCM deficits in these two runs only. The
desktop reports overlap the gaps but do not identify their cause.

## Start page (#2170)

```bash
python3 tests/browser/guest_start_page.py --surf build/Surf --anyui build/libanyui.so --output build/surf-start
```

Five local sites of one colour each are visited. The new tab must show the
colours of three, but none of the page with a password field and the one with
`no-store`. The test then drags, removes and opens tiles and starts Surf anew.

## Suggestions of the address bar (#2170)

```bash
python3 tests/browser/guest_suggestions.py --surf build/Surf --anyui build/libanyui.so --output build/surf-suggestions
```

Opens visited sites from the list with the keyboard and the mouse, and takes a
picture of the searches that the engine suggests. `address_suggestions.rs`
checks on the host what may be asked for.

## Reloading a user-opened tab (#2523)

Run with the callback test's image and overlay options.

```bash
python3 tests/browser/guest_popup_reload.py --output build/surf-popup-reload
```

Two local HTTP servers use different ports. First a DOM handler opens
a child tab, then an HTML onclick attribute repeats the exercise (#2746).
The button must resolve the global variable `target` to the child origin.
Both pages check the message source and exact origin. The first reply
turns the child orange. Reload must give it the second reply (purple).
Closing it must reveal the original green parent.

Two more clicks check opener isolation. With `noopener`, the parent
expects `window.open` to return null. For the policy case the call
returns a handle before the child receives
`Cross-Origin-Opener-Policy: same-origin`. Only the first response
carries this header. Each isolated child must see a null opener both
on initial load (blue) and after reload (ochre). Closing it reveals
the parent's result for the original call.

The guest log must show the two message exchanges per connected tab
in order, followed by four null-opener observations. The servers must
see one parent request and eight child requests, excluding favicons.
All messages and pages are synthetic.

## Returning to an application (#2523)

The [loopback exercise](live-sites.md#local-callback-chain-2026-12-29-2523)
checks HTTP delivery to a listener. The popup test checks two browser
tabs. Neither identifies the installed application that should receive
a custom URI.

### Interface still needed

* [Surf's URL filter](../../libs/libwebview/src/url_privacy.rs) decides
  what to display and record. A match supplies no recipient identity.
* [File associations](../../libs/libopen/src/registry.rs) select programs
  by file extension or MIME type. [Opening a file](../../libs/libopen/src/start.rs)
  expects a filesystem path. A file association cannot establish who
  owns a callback scheme.
* [Session launch](../../system/compositor/sessionhost/src/launch.rs)
  receives an application path and arguments from its caller. The caller
  has already selected the path by then.

Before connecting Surf, agree with the session and application teams on
how the system verifies an installed recipient and remembers the user's
choice for this return. The page must never supply an executable path.
Keep the callback out of command arguments and file associations.

### Acceptance test for that interface

Use two local test applications and a synthetic return value. Record
only counts and equality checks. Keep the issue open until these cases
have run in a guest.

| Action | Expected result |
| --- | --- |
| Select the verified first app and complete one return | It receives the exact test value once. The second app receives nothing. |
| Cancel the choice or remove the selected app before returning | Neither app receives the value. No alternate app starts. |
| Repeat an already completed return | No second delivery. |
| Inspect an unrelated tab, serial output and saved history after restart | No synthetic return marker appears. |

Record browser navigation, recipient selection, application launch and
receipt separately so a launch failure can be distinguished from a
missing callback.

See the [application return proposal](app-return.md) for callers, ownership
and additional guest checks.

Run `python3 -B tests/browser/test_return_dialog.py -v` for the
[system dialog model](return_dialog.py) (#2760). The fixture supplies
verified installations and unique instance identities for one login
and browser. Each confirmation binds the displayed installation and
any running instance. A cold choice produces a start request only on
return. The launcher reports the new instance before it can signal
readiness. Taking the bytes consumes the operation even if the reply
is lost.

Run `python3 -B tests/browser/test_return_picker.py -v` for the
simulated recipient choice. Each row shows the verified display name,
package and app ID. The picker retains the installation generation and
destination internally. It resolves a selection against the original
rows and rechecks the installation before accepting it. Every decision
closes that picker, including rejection or an invalid row.

The fixture supplies a monotonic clock and lifetime. The deadline runs
from confirmation through receipt. Each delivery step checks expiry.
The caller must also call `expire()` during idle periods, cancel on tab
closure or launch failure and invalidate affected operations before
changing an installation. The model has no background timer, visual
dialog or live delivery channel. Surf must check the tab and navigation.

Run `python3 -B tests/browser/test_return_catalog.py -v` for changes
across simulated logins. Each browser has its own dialog and pending
operations. Logging out clears every dialog of the same UID and login
generation without releasing a blocked package. A new login must reuse
the shared installation catalog.
This models a login change within one running system. Recovery after
a reboot still requires durable installer state.

The model assumes single-instance apps and serial execution. Browsers
of one login share the running receiver and check all pending starts
before requesting a launch. A competing cold request fails. It cannot
inherit a process created after confirmation. A new confirmation can
activate that instance. Cancellation or expiry frees the start slot.
Each dialog still owns its operation references and result bytes.

The synthetic installer serializes changes to each package. Call
`block_package` before the first file replacement. A failed save leaves
the package blocked even if the old database entry remains. Only call
`publish_install` after saving and verifying the complete set of targets
under a fresh generation. A no-op installation needs neither call.

Run `python3 -B tests/browser/test_return_flow.py -v` to drive the system
model from the browser contract's actions. The test observes the saved
instance binding before readiness and checks for unfinished operations
at the end. Negative controls simulate a missed cancellation, altered
bytes and package replacement during readiness. Tabs and their navigation
generations are synthetic objects. The test does not exercise Surf's tab
storage, process lifetimes in a guest or an IPC channel.

## Desktop scale and responsive image measurements (#2763)

Run `python3 -B tests/browser/test_density.py -v` for the local fixture
and offline measurement checks. These tests use a loopback server and
generated solid-color images. They do not measure a running browser.

The [fixture](density_probe.py) serves `/first` with an 80 × 40 CSS
pixel blue reference and an image at its intrinsic CSS size. Every page
request gets fresh image paths, including reloads. A 48 × 32 orange PNG
is the 1x candidate and fallback. A 96 × 64 green PNG is the 2x candidate.
Report all image requests, including extra fetches.

For the desktop test hold browser zoom at its default. Record a fresh
load and a reload separately at 100%, 150% and 200%. Also change the
desktop scale with the tab open before reloading. Use the same load
number for that change. Compare the newly observed image requests to
the pre-change list separately since the page can reuse a loaded image.
The fresh-load checker assumes one request per new page. It expects
the least density meeting the desktop ratio, then the highest available.

| Desktop | Reference pixels | Image pixels | Expected source |
| --- | --- | --- | --- |
| 100% | 80 × 40 | 48 × 32 | 1x |
| 150% | 120 × 60 | 72 × 48 | 2x |
| 200% | 160 × 80 | 96 × 64 | 2x |

Record the JS ratio, inner viewport, both layout rectangles, natural
image size and `currentSrc` separately from the two painted rectangles,
image color and HTTP requests. A matching image color alone cannot
establish which other candidates were downloaded. Use an unobscured
capture. Non-contiguous sample colors invalidate the measurement.

Click the blue box after layout. Supply only the log segment from that
click to `readings`, with the page number and the click number on that
page. A timer emits a fresh measurement even when the values are unchanged.
For live changes pass the preceding request list as `previous` to
`compare`. The chosen image may already have been fetched on this load.

### Baseline on 0.6.8685 (5ba6077909d8)

One 1024 × 768 clean guest ran the bundled Surf. The overlay added a
desktop scale control. Start at 100%, reload, then change desktop scale
to 150%, 200% and back to 100% in the same open tab. Measure after each
change and again after Ctrl+R. No browser zoom command was used.

| Desktop | JS viewport | Reference pixels | Image pixels | JS ratio | currentSrc and paint |
| --- | --- | --- | --- | --- | --- |
| 100% | 900 × 544 | 80 × 40 | 48 × 32 | 1 | 1x orange |
| 150% | 683 × 288 | 120 × 60 | 72 × 48 | 1 | 1x orange |
| 200% | 512 × 161 | 160 × 80 | 96 × 64 | 1 | 1x orange |

All eight readings reported 80 × 40 CSS pixels for the reference and
48 × 32 for both the layout and natural size of the image. Each of the
five document loads fetched only its own 1x image. None of the three
live changes triggered another image request. Reload preserved the
measurements at each scale. The 150% and 200% cases fail the expected
ratio and image selection checks. The viewport values are observations,
not assertions of the correct window size. This fixture has no iframe
and establishes no cause for the widget geometry in #2524.

### Desktop scale in the top-level Surf tab (#2763)

With the updated Surf in the same clean guest, all eight measurements
passed. The CSS sizes, viewport and screen rectangles matched the table
above. At 150% and 200% the JS ratio became 1.5 and 2 respectively.
Both currentSrc and the green rectangle identified the 2x candidate.
Each reload requested just the selected image for the new document.

The open tab fetched its 2x image on the change from 100% to 150%.
At 200% it reused the 2x image from the 150% reload. Switching back to
100% fetched the orange 1x candidate and restored a ratio of 1. The
test covers HTML srcset. CSS image-set, resolution media queries,
child frames and independent page zoom remain outside this check.

## Signing in at another site (#2523)

```bash
python3 tests/browser/guest_sign_in.py --surf build/Surf --output build/surf-sign-in
```

Two local servers play a service and a sign-in site, the web server of
anyOS plays the program that waits at `http://localhost/`. Scripts make all
forms. The test compares every request with its form data and checks that
the service sees its cookie again.

## Arabic joining and bidirectional inline text (#2409)

Build the [host renderer](../../docs/surf-host.md) and use the Python
environment for the browser fixtures, including Pillow. From the repository
root, run the following command with a new output directory.

```bash
python3 tests/browser/host_writing_systems.py \
    tools/surf-host/target/x86_64-unknown-linux-gnu/release/surf-host \
    --output build/writing-systems
```

The check loads only two local files. It compares normal Arabic input with
explicit presentation forms, including lam-alef and a zero-width non-joiner.
Three Hebrew rows check styled fragments, number order and the visual
positions of links. A Latin row provides a control. The guest tests
[Arabic joining](guest_arabic.py) and [inline direction](guest_bidi_fragments.py)
use the same pixel checks. The latter also clicks the links and checks the
logical DOM order after each click without enabling console logging.

The Arabic check covers words within a single run at normal letter spacing.
It does not cover joining across markup, gradient text or caret positions
inside ligatures. The fragment check covers adjacent runs on one line that
can be reordered without splitting a run.
