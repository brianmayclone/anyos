# Surf layout and script verification

## Repeating a layout measurement

Save the page's HTML and linked CSS locally. Keep each stylesheet in its
original position in the list, including any repeated reference. Run from
the repository root with absolute paths so the host test wrapper can change
directories. The first path is HTML. Subsequent paths are CSS in load order.

```bash
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
export RUST_MIN_STACK=16777216
export SURF_LAYOUT_FIXTURE="$PWD/build/capture/index.html:$PWD/build/capture/site.css"
bash scripts/test-anyrc-host.sh --manifest-path "$PWD/libs/libwebview/Cargo.toml" \
  --features host --release --locked -j1 --lib captured_document_relayout \
  -- --ignored --nocapture --test-threads=1
```

For peak memory and wall time, use the compiled test executable printed by
Cargo. Set `test_binary` to that path and retain the same environment.

```bash
/usr/bin/time -v "$test_binary" captured_document_relayout \
  --ignored --nocapture --test-threads=1
```

This host probe runs nine fresh 1088 × 670 views on one test thread. Each
iteration parses HTML, adds the stylesheets, performs the first layout,
expands all progressive layout budgets, runs a cached relayout and checks
the viewport pixels. It reports medians of the four timed phases. Total
wall time includes progressive expansion and the pixel check. Peak RSS is
the whole test process. Compilation, live network traffic, JS execution,
image downloads and the guest compositor are outside the measurement.

## x86-64 Linux host observations

Two alternating pairs used the same saved documents on the same host.
Each cell contains the first and second run in that order. The baseline
already included the grid, spacing, text and responsive-image fixes.
The optimized build added shared computed styles and sparse pseudo-element
storage, separate CSS selector indexes, selective stylesheet invalidation
and reuse of complete styles during progressive scrolling. The values
measure these changes together.

| Capture | Measurement | Baseline | Optimized |
|---|---|---:|---:|
| BILD | First layout, ms | 46.647 / 46.973 | 34.634 / 33.741 |
| BILD | Cached relayout, ms | 19.249 / 19.560 | 16.721 / 15.383 |
| BILD | Nine iterations, s | 5.09 / 5.17 | 2.56 / 2.48 |
| BILD | Peak RSS, KiB | 201444 / 202356 | 82860 / 82488 |
| STRATI | First layout, ms | 4.549 / 4.259 | 3.771 / 3.645 |
| STRATI | Cached relayout, ms | 2.864 / 2.702 | 2.574 / 2.421 |
| STRATI | Peak RSS, KiB | 25196 / 25032 | 17172 / 17056 |

The BILD snapshot had 10,461 DOM nodes and five linked stylesheets. Both
builds produced 33,533 px of document height and the same viewport checksum
`6540282039411056784`. The STRATI snapshot had 1,379 nodes and one linked
stylesheet, with 670 px of height and checksum `4548081265339033472`.
The HTML SHA-256 prefixes were `e8c5c56bc8937a22` and `474323ca7ad6d807`.
The captures are local test data. Subsequent live responses can differ.

In two guest visits to BILD the first three logged layout flushes measured
294, 277 and 131 ms before the cache and index changes, then 232, 142 and
72 ms afterward. Guest observations include asynchronous work and changed
network timing. They are unsuitable for attributing an isolated speedup.

## Regression scope

- A short page with many nodes must retain its pending style work even if
  the first layout fits the height budget. A tall page with all styles resolved
  shares its cascade while the layout height grows. Mixed selector lists
  cover normal rules and generated content. Updating a class or inline style
  reuses parsed rules. Editing a style element rebuilds them.
- Script tests cover block-local functions, dynamic classic inline scripts,
  the shared CSSStyleDeclaration and DOMTokenList methods, and ordered
  MessagePort delivery. A port starts on assignment to `onmessage` or an
  explicit `start()`. A closed sender stops posting. Transferable objects and
  cross-realm port transfer remain unsupported.
- Surf and surf-host provide a credential-free GET and POST transport.
  Fetch and XHR share origin validation. Simple CORS responses require an
  allowed origin, with opaque cross-origin responses in no-cors mode.
  Preflight and credentialed cross-origin requests currently fail closed.
  The one-hop transport rejects redirects. Plain same-origin GETs retain
  their separate same-origin redirect and cache policy. The loopback test
  covers binary POST data, HTTP 404 responses, redirect refusal and cache
  invalidation after a successful POST or explicit same-origin GET.
- The live STRATI comparison at 886 × 592 found exact header and dock
  rectangles. Across 13 elements the maximum absolute differences from
  Chromium were 2 px in x, 1 px in y, 6 px in width and 3 px in height.
  Other page elements and interactions require independent checks.
- A host integration run of Speedometer 3.1 reached the summary after
  71.288 s at 1365 × 900. All 20 suites ran once with `iterationCount=1`.
  This checks execution and result rendering. It does not characterize
  default ten-iteration performance or guest performance.
- Live BILD still navigated to its blocker notice. The last host run
  reported an element lookup failure and two HTTP 400 responses from a
  third-party service. The offline layout figures do not establish that the
  full live page or its ads load successfully.
