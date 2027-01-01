# Surf on anyOS

Surf is the native browser in [apps/surf](../apps/surf/src/main.rs).
Each tab has a [WebView](libwebview-api.md), a navigation generation and
its own loading state. [libjs](libjs-api.md) interprets JavaScript bytecode.
The [execution notes](../libs/libjs/EXECUTION.md) describe the optimizations
and their isolated tests.

## Address bar

`apps/surf/src/address.rs` decides what an entry means. Something with a
scheme, a domain with an ending, an IPv4 address, `localhost`, a name with a
port (`nas:5000`) or with a slash behind it (`nas/`) is an address. A path such
as `/System/page.html` opens that file. Everything else is searched for. If the
host of a guessed address such as `node.js` does not exist, Surf searches too.

Settings offers several engines, an address of your own (`%s` stands for the
words) and no search. The registry of `apps/surf` keeps them as
`config/search_engine` and `config/search_url`.

## First start

Without an address on the command line Surf opens the homepage from the settings,
otherwise the start page with its tiles. A new installation has neither tiles nor
bookmarks, so Surf opens `https://get-anyos.com/` there. This ends with the first
site that Surf remembers, or with the first bookmark. Without a network the
address is tried again at the next start.

## Downloads

- `http/download.rs` tells files from pages by `Content-Disposition`, the media
  type and, if that is missing or `text/plain`, the first bytes. It also picks a
  safe file name and removes the framing of the body.
- For a file, `http::fetch` returns the open connection in
  `Response::transfer`. The tab keeps its page.
- `downloads/receive.rs` writes on a thread of its own into a hidden
  `.surf-*.part` file in the Downloads folder while the save dialog is open. The
  file gets its name when it is complete. Cancelling and errors delete it.
- `downloads.rs` and `downloads/panel.rs` hold the button in the toolbar and its
  list. The button appears with the first download.
- Links with a `download` attribute also save `blob:` and `data:` addresses, and
  other addresses of the same origin.
- Pictures and plain text get a small page around them (`plain_document.rs`).

`tests/browser/script_http.rs` checks the hand-over against a loopback server.

## Debug a page

Press **F12** and choose **Quellen**. The source list includes inline scripts,
downloaded script bodies and inline styles. Select a script to read its full
decoded source with line numbers. The panel can stay docked while you resize
the page, or open in its own window.

1. Select an executable line in a classic script and press **F9** to toggle
   a breakpoint. Breakpoints appear in red.
2. Reload the page. Surf keeps the breakpoints when the page URL, script
   position and source name match. The current statement appears in blue.
3. Use **F10** to step over a call, **F11** to step into it, or the up arrow
   in the debugger toolbar to step out. **F8** continues to the next stop.
   Closing the tools releases the paused worker.

Breakpoints apply to the initial execution of classic scripts on the JavaScript
worker. Choose statements at the top level or inside braces. Module execution,
later event callbacks and generated code are outside this debugger's scope.
The [guest test](../tests/browser/guest_devtools.py) exercises a separate
HTTP script and checks both the execution trace and the highlighted lines.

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

Compare runs at the same viewport size with the same vCPU count, memory
and graphics backend. Record competing guest or build activity. Confirm that
the result panel is fully visible and keep partial runs separate from
completed ones.
