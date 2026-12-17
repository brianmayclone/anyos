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
