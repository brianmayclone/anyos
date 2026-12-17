# Surf first viewport comparison

[The fixed 50-site list](surf_top50.tsv) uses the [Similarweb global ranking for
November 2026](https://www.similarweb.com/blog/research/market-research/most-visited-websites/).
It keeps the exclusion of explicit adult content used by the earlier March
matrix. Ranks 51–56 fill the six gaps at 26, 29, 34, 37, 40 and 50. The older
40-site list stays available for historical runs.

## Reproduction on a Linux host

Use Python 3.11+, Pillow, Playwright for Python, a sandbox-capable Chrome
installation and stable Rust. Run the capture once. It makes anonymous
HTTPS GETs. Choose a new output directory outside the repository. The files
include third-party content and can contain transient server identifiers.
Keep all snapshots, logs, images and metadata private.

```bash
cargo +stable build --release --manifest-path tests/browser/Cargo.toml
run_dir="$(mktemp -d)"
test_path=tests/browser/top50.py
python3 "$test_path" "$run_dir/sites" --capture > "$run_dir/fetch.log" 2>&1
python3 "$test_path" "$run_dir/sites" --reference "$(command -v google-chrome)" > "$run_dir/reference.log" 2>&1
python3 "$test_path" "$run_dir/sites" --repeat 5 > "$run_dir/results.jsonl" 2> "$run_dir/replay.log"
```

For faster diagnosis, pass the same repeated `--rank` arguments to each
command. The default runs every row serially. To compare two engine builds,
repeat only the final command on the same captured directory with
`--binary /path/to/surf-frame` and save a separate JSONL. Compare rows with
matching HTML hashes. The latest replay overwrites the local Surf image.
Build both variants with the same host font support and timing hooks.

## Interpretation

* Each page uses a 1365 × 900 viewport. The capture inserts up to 16 linked
  stylesheets at their original positions and removes meta refresh elements.
  The capture skips rejected, oversized or unavailable sheets. Inspect the
  `css` and `links` counts. Downloads allow 4 MiB per resource and the
  stylesheet budget is 22 seconds between requests. Sites may serve consent
  notices, login prompts or challenges. `possible_block` is a title heuristic.
* Chrome gets a new offline context with scripts disabled for each reference.
  Surf uses a fresh process with `WebView::new_headless`, the shared DOM,
  stylesheet, layout, font and CPU paint code. Both read the same document.
  There is no script execution, external image or font loading, iframe
  navigation, or recursive CSS import. Font fallback, inline data images and
  native form controls may differ. The measurements do not cover the
  compositor, guest network stack, user interactions or the live application.
* Each timing is the median across independent processes. `parse_us` covers
  DOM and inline CSS parsing. `style_us` includes indexing and style resolution.
  `layout_us` measures box generation. `paint_us` measures initial display
  list generation and tile rendering. `total_us` runs from parsing through
  completion of the initial render, including bookkeeping between phases.
  Browser initialization, loading the document from disk, screenshot
  encoding, comparison and any further progressive layout are excluded.
* `uniform` and `reference_uniform` identify solid frames. A blank script
  shell can match perfectly. `rgb_mae` measures mean absolute per-channel
  difference on a scale of 0–255. `visible_ids` counts distinct nonempty
  element IDs up to 256 characters with a positive-sized rectangle intersecting
  Chrome's viewport, including elements covered by other elements. `found`
  counts those with a Surf rectangle. `within_4px` requires all four values
  of x, y, width and height to differ from Chrome by at most four pixels.
  No metric proves that an entire page is correct. Keep error rows and
  missing reference rows in the report.

## Host observations on 2026-12-17

The 50 requests returned 40 usable HTML captures with 88 of 99 linked CSS
entries. Seven sites returned HTTP 403, one HTTP 417, one transfer was
incomplete and one failed capture validation. One HTTP success appeared to
be a block page. The 40 captures include script shells. Seven Chrome frames
were solid colors. Twelve Surf frames were solid before fixing host font
lookup and nine afterward. Three Surf frames were uniform with a nonuniform
Chrome reference. Chrome 155.0.8059.79 exposed 213 distinct visible IDs
summed across the snapshots. Surf returned rectangles for 194, with 44
within four pixels on all four measurements. The low agreement warrants
additional layout work.

Both measured builds used the font fix. The comparison preceded the
subsequent fix for `!important` custom property precedence. On one pinned x86-64 Linux CPU,
each build ran five times per snapshot. The table gives the median and
nearest-rank 95th percentile of the 40 per-page medians for the initial
frame. The second pair reversed the order of the builds.

| Pair | Initial median | Updated median | Initial p95 | Updated p95 |
|---|---:|---:|---:|---:|
| A | 18.157 ms | 16.037 ms | 142.294 ms | 109.969 ms |
| B | 19.908 ms | 16.006 ms | 122.417 ms | 98.716 ms |

Grouping CSS token spans, lowering declarations directly and sharing the
immutable selector and declaration lists preserved all 40 frame hashes in
an intermediate replay. The full update changed the frame for rank 21.
Previously, attribute tests inside functional selectors were ignored, so
a dark theme applied without its enabling attribute. Mean channel error
on that page fell from 230.703 to 0.567. The set-wide median channel
error fell from 5.203 to 4.982. The geometry counts did not change.

## Layout follow-up on 2026-12-17

A fresh capture of the same list yielded 41 HTML documents and 99 of
136 linked stylesheets. Six requests returned HTTP 403, one HTTP 417,
one response was incomplete and one failed validation. One of the 41
captures was flagged as a possible block page. Compare this run against
its own baseline at `0830b1aa3`. Both versions used the same saved bytes,
viewport and offline references.

Chrome exposed 216 visible IDs across the 41 documents. Both builds
returned rectangles for 193 of them. The number within four pixels in
x, y, width and height rose from 45 to 75. Five pages account for the change.

| Site | Visible IDs | Baseline within 4 px | Updated within 4 px |
|---|---:|---:|---:|
| Bing | 21 | 4 | 6 |
| Wikipedia | 16 | 0 | 12 |
| LinkedIn | 2 | 0 | 1 |
| ESPN | 10 | 0 | 3 |
| Walmart | 17 | 1 | 13 |

On Wikipedia the root font size is 10 px, so a 15.6rem navigation box
is 156 px wide. Surf previously used 249 px. On Bing the 975 px search
form moved from x = 0 to x = 195 after size constraints were applied
before distributing auto margins. On ESPN an absolutely positioned
pseudo-element had added 19 px to normal flow. Walmart's first three
cards now follow the grid's column flow with 434 px tracks at x = 24,
474 and 924. The regression tests in
[`layout_metrics_tests.rs`](../../libs/libwebview/src/layout_metrics_tests.rs)
use small synthetic documents and run without a network connection.

Median RGB channel error against Chrome 155.0.8059.79 dropped from 5.015
to 3.980 on the 0–255 scale. At the reported precision, 15 pages improved,
seven got worse and 19 stayed level. The biggest regression was Zoom
(68.616 to 78.802), where the hero section still starts 77 px above the
reference position. The changed text flow moved the slider farther from
its reference position. Seven Chrome frames were solid. Surf produced ten
solid frames before and nine after, including three for which Chrome
rendered a nonuniform image (WhatsApp, Gemini and Pinterest).

The first two timing pairs used `--repeat 3` on one pinned Linux CPU and
reversed the build order for pair B. Each figure summarizes the 41
per-document medians. Even the unchanged parser varied between runs.
The extra paired run therefore interleaved the builds **per document**.
For each available rank in list order, run `--rank N --repeat 1` for
baseline, update, update, baseline and repeat that sequence three times.
Take the median of the six samples per build for that rank. Each build's
pixel hashes matched its original replay throughout.

| Initial frame | Baseline median | Updated median | Baseline p95 | Updated p95 |
|---|---:|---:|---:|---:|
| Pair A | 20.956 ms | 13.602 ms | 111.487 ms | 92.727 ms |
| Pair B | 21.362 ms | 14.861 ms | 123.283 ms | 112.129 ms |
| Interleaved | 14.866 ms | 13.740 ms | 80.079 ms | 80.271 ms |

In the interleaved comparison 19 of 41 documents rendered faster. The
layout median changed from 1.654 to 1.661 ms and paint from 1.343 to
1.365 ms. The set-wide initial frame median improved, while the p95
remained similar. This sample gives no evidence of a consistent speedup
across pages. Remaining gaps include margin collapse at the body,
intrinsic flex heights, grid items spanning content-sized rows and the
geometry of native form controls.
