# Surf on anyOS

Surf is the native browser in [apps/surf](../apps/surf/src/main.rs).
Each tab has a [WebView](libwebview-api.md), a navigation generation and
its own loading state. [libjs](libjs-api.md) interprets JavaScript bytecode.
The [execution notes](../libs/libjs/EXECUTION.md) describe the optimizations
and their isolated tests.

## From navigation to pixels

1. The [network workers](../apps/surf/src/net_worker.rs) load resources.
   The [tab](../apps/surf/src/tab.rs) tracks navigation. The UI checks
   the generation before applying a result so an old load cannot replace
   a newer page.
2. The browser calls `set_html_dom_only` to discover scripts and styles
   before laying out the page. [Resource handling](../apps/surf/src/resources.rs)
   schedules images and fonts. Image data can invalidate a painted area
   without requiring new geometry.
3. The [JavaScript worker](../apps/surf/src/js_worker.rs) takes ownership
   of a tab's DOM and runtime for script and timer jobs. The UI can keep
   presenting cached tiles. Returning the state applies pending DOM changes.
   [Fetch and XHR](libwebview-api.md#fetch-api) still invoke a synchronous
   transport on the calling thread. A slow response can hold up script work.
4. The UI advances visual changes independently, prioritizes visible tiles
   during scrolling and can prepare nearby tiles while idle. The
   [optional GPU painter](libwebview-api.md#optional-gpu-painting)
   compares selected operations against CPU results and timings. Other
   work, including layout, still uses the CPU.

## Checking a guest run

Run Surf inside anyOS. The [browser tests](../tests/browser/README.md)
cover separate aspects of the pipeline. The [paint test](../tests/browser/guest_paint.py)
checks specific selectors and tile colors. The [scroll test](../tests/browser/guest_scroll.py)
samples a strip of a long synthetic document. Its results cannot guarantee
continuous frame delivery or complete images on external sites.

For Speedometer 3.1, preserve the serial log and the result screen. Run the
[verifier](../tests/browser/guest_speedometer.py) from the repository root
against the guest log. The output filenames below are examples.

```sh
python3 tests/browser/guest_speedometer.py guest.serial \
    --csv suites.csv --actions-csv actions.csv
```

The verifier checks ten rounds, 200 suite frames and 58 synchronous and
asynchronous measurement pairs per round. Read the score and uncertainty
from the benchmark result page. The measured iteration total excludes
time outside those rounds.

[Runs 128–130](revision-x86_64.md#speedometer-31) scored **1.57 ± 0.082**,
**1.45 ± 0.098** and **1.26 ± 0.087** on four virtual CPUs, 4 GiB of RAM
and standard VGA at 1024 × 768. Each completed all 580 pairs. Run 131 in a
maximized window completed all 580 pairs in 430.635 seconds of measured
iterations and displayed **1.24 ± 0.061**. The wider window displayed the
gauge and the vertical logo. The fixed-size panel still needs more height
than the content area offers at 1024 × 768. WebView now composes nested
rotations for images, SVGs, clips and tiled painting. Other guests and builds overlapped the tests.
The isolated selector and JavaScript timings improved, while the latest
end-to-end scores declined. The target score of 10 remains open.
