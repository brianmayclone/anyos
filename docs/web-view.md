# Web pages inside programs of other systems

The `webview` service draws pages with the same browser core as Surf.
`-DANYOS_WEB_VIEW=OFF` leaves it out. Android apps use it for text that they
bring themselves, see below. Work on #2483 covers pages with scripts.

| Part | Task |
|---|---|
| [libwebwire](../libs/libwebwire/src/messages.rs) | Message fields and [numbers for C](../libs/libwebwire/include/webwire.h) |
| [libwebpage](../libs/libwebpage/src/connection.rs) | Views and documents for one connection |
| [webview](../system/webview/src/main.rs) | Local socket, shared memory and clock |

## Text of Android apps

An Android app that puts its own text into a WebView gets it drawn with
`LoadStatic`. [Text.java](../bin/axe/runtime/java/org/anyos/axe/web/Text.java)
decides what counts as such a text. The notice stays for addresses to load,
for pages with a `<script>` in an app that allows scripts, and for pages that
only hold pictures or films from elsewhere.

The app asks the desktop for the service when it first has a text.
[texts.rs](../bin/axe/src/session/texts.rs) then starts one for this app, under
the account of the user and not for root. With `--text` it answers `LoadText`
and `RunScript` with `Unsupported`, so an app cannot ask for scripts itself. It ends with the last view.
Links go to `shouldOverrideUrlLoading` of the app. If the app leaves a web
address to the view, the browser opens it.

Pictures inside the text as `data:` are decoded with libimage (PNG, JPEG and the
other formats it knows, no SVG), at most 32 million pixels a page. A
broken picture counts too. Pictures from the network stay empty, and so do those
that a page only uses after its size has changed (`srcset`, media queries). The fonts of the service have no Chinese or Japanese
letters.

## What the service can reach

Before it accepts the first connection, the service loads the fonts of the
system, draws a page nobody sees and calls
[`SYS_DRAW_ONLY`](syscalls.md). From then on the kernel refuses files, new
connections, other programs and shared memory by number, for good and for all
its threads. What is open already stays usable. A refused call returns an
error and does not end the service. Without this call the service ends before
anybody can connect. Only the test option `--broker` works without it.

## Start a view

1. The native launcher starts both the program and `webview SOCKET`. A name
   beginning with `@` selects an abstract socket without a file. The kernel
   checks the launcher and the user along the start chain. This includes the
   reserved Linux identity for programs started by root with `lxe run --user`.
   These checks do not enforce individual app permissions for files or network
   access. The service exits when its last client disconnects.
2. Send `Hello` with version 1 and read `Welcome`. Send `Open` with a view
   number, width, height, scale 1000 and background color.
3. Choose a load request. Both take three UTF-8 strings in order, the HTML,
   the base address for relative links and the MIME type. An empty address
   means `about:blank`. Use `text/html`. An empty type also defaults to HTML.
   Other types, including `text/plain`, receive `Unsupported` and leave the
   current page in place.

| Request | Document behavior |
|---|---|
| `LoadText` (4) | Runs inline scripts and handles pointer input and `RunScript` |
| `LoadStatic` (10) | Allows scrolling, resizing and following links, runs nothing and returns a script error for `RunScript` |

Loading a new document resets the script runtime. Older version 1 services
can reply `Unsupported` to `LoadStatic`. **Never retry this request as
`LoadText`**, which would enable scripts. Give the request a distinct task
number so the client can identify the rejected load.

## Observe navigation without loading a page

After `Open`, send `WatchNavigation` (11) with a 32-bit 1 to receive
`Navigation` (7) for this view. A 0 stops reports. The request has no
success reply. An older service can answer `Unsupported`.

The report contains a UTF-8 address followed by a 32-bit replace flag.
Task and flags are zero. The service reports the last HTTP(S) proposal
per step from a link click or script, including `location.replace`.
A cancelled click has no default action. Downloads are excluded.
A page from `LoadStatic` also reports links with a scheme of the app and
`mailto:`, but never `javascript:`, `data:`, `blob:`, `about:` or `file:`.
The address is untrusted input. The report grants no permission, makes
no request and leaves the document in place. The app can ignore it or
explicitly supply the next document. A new load discards pending proposals.

## Read and release pictures

1. After a `Memory` report, receive one zero byte with the descriptor for the
   fixed-size shared memory. Map `stride × height × count` bytes. The stride
   is in bytes and can include padding. For example, a 417-pixel row in the
   guest test occupies 1728 bytes.
2. A `Picture` report identifies the memory, picture number and changed
   rectangles. Row `y` starts at byte offset
   `(picture_number × height + y) × stride`. Read or copy the pixels before
   sending `PictureRead` with the memory and picture numbers. The service
   may overwrite the picture as soon as it receives that acknowledgment.
3. A supported `Resize` supplies new memory. Use the dimensions and stride
   from the new report. Acknowledge intervening pictures even when waiting
   for another reply. `State` reports the address, title, scroll position and
   page dimensions without a request.

After `Close`, a script request for that view receives `Unsupported`.
The client can reuse the view number with a new `Open` on the same connection.

## Protocol limits

The 16-byte little-endian header contains content length (4 bytes), kind (2),
flags (2), view (4) and task (4). Content can occupy up to 1 MiB per message.
Replies carry the request's view and task and the `ANSWER` flag. After the
greeting, unknown request kinds receive `Unsupported`. Malformed messages
can end the connection.

A connection can have up to 64 views. Each dimension must be between 1 and
16384 pixels and the two pictures together must fit in 64 MiB per view.
Remote documents, text fields, dialogs and scales other than
one pixel per CSS pixel remain open.

## Test coverage

- `cargo test -p libwebwire` checks message encoding and the C header.
  [Host tests](../tests/browser/web_page.rs) exercise page behavior, including
  CSS changes across a resize and the switch between static and scripted HTML.
- `tests/compat/web_view.py DISK OUTPUT` needs an LXE image with the service.
  The first client runs as UID 59999. A second service rejects a client that
  changes to UID 1000 and then accepts root. The saved BMP shows the original
  clicked button. The client checks resized pixels, reopening a view and
  script results separately.
- The offline AXE comparison used the same app with two service builds.
  The older service rejected the static load and the lower view stayed blank.
  With `LoadStatic`, the lower button stayed yellow after a click. The upper
  scripted view responded to clicks and resizing in both runs. These results
  cover the test app only.

## Local test of script requests

For synthetic tests only, start `webview SOCKET --broker` with
`spawn_streams` and two distinct, empty pipes. A page command cannot turn
this mode on. Plain startup rejects HTTP fetches and XHR. Static documents
do not run scripts.

For `LoadText`, the engine requests classic HTTP(S) scripts at their
execution slots. A script runs before its load handler and the next
script. A denied request, MIME rejection or failed integrity check fires
an error event and parsing continues. The service refuses parser scripts
with `crossorigin="use-credentials"`. Transport is synchronous. The
service processes async classic scripts serially after deferred scripts.

Inline and external module scripts use the engine's existing module loader.
Each HTTP(S) import goes through the same broker when fetching new source.
After a redirect the embedded loader uses the final response URL as the
base for static and dynamic relative imports. The original request URL
remains the module key, even when two modules have identical source.
Repeated entries share the document's module registry. External module
entries with an integrity attribute fail until the loader can check it.
For synchronous replies the engine drains microtasks between parser modules.
There is no general wait for timers or top-level await before page load.

The embedded loader and Surf's resource loader read inline import maps
from the parsed document once. Relative targets and scope names use the
HTML base address. A directory scope such as `./js/` applies to modules
under that directory. Earlier mappings take precedence. Templates and
maps with a `src` attribute are ignored. Replacing the document starts
a new map. This snapshot does not model incremental parsing or later
changes to the maps.

The launcher reads one [request](../libs/libwebwire/src/broker.rs) from
the service output in full before writing a response to its input. Each
pipe must have exactly one writer. Use kind 0x8001,
view zero and a nonzero task. The reply copies the task and sets ANSWER.
The service reserves the output for frames before opening the socket.
A request including the frame header must fit in the empty 256 KiB pipe.
Response content including fields and headers is limited to 1 MiB.
The service waits synchronously for up to 15 seconds after writing.
A framing error or timeout disables the channel for the service lifetime.

The launcher must check the app and its current INTERNET permission on
each request, including every redirect. Return status zero for denial.
Never follow redirects automatically. The engine handles redirects and
cross-origin checks. Use only a fixed local test origin and no cookies,
credentials or real app data. A base URL supplied by an app conveys no
authority. The named pipes lack endpoint isolation, and the service still
inherits launcher capabilities. Production needs a channel bound to both
processes, verified app identity and restricted service rights.

### Guest check for #2483

On the LXE baseline `5ba6077909`, a native test launcher started the
service from `2c6300e262` and a Linux client as root. The launcher
synthesized all three replies in memory. An inline script threw an error
before the next script called `fetch`. The launcher decoded the first
frame and the two following requests in order.

| Task | GET path | Launcher reply |
|---|---|---|
| 1 | `/start` | 302 with `Location: /deny` |
| 2 | `/deny` | 0, rejecting the redirected fetch |
| 3 | `/item` | 200 with 9,000 ASCII bytes |

The rejection handler issued the third request on the same streams.
The launcher wrote each reply in chunks of at most 777 bytes. JavaScript
read the final body as text and set the title to `OK9000`. Both processes
exited with status zero. This checks framing and recovery after denial.
The run did not exercise AXE permissions or an HTTP server for these replies.

A second run repeated the three requests with the same service binary.
For task 4 (`GET /mismatch`), the launcher sent a 200 response marked
as task 5. The rejection handler set the title to `Mismatch`. The client
then loaded a new document in the same view. Its `fetch('after')` also
rejected and set the title to `Offline`. After both processes exited
with status zero, the launcher read zero additional bytes from the
request pipe. A document change did not reactivate the channel.

The classic script test on the same baseline used three synthetic replies.
The first returned JavaScript that recorded `document.currentScript.id`.
The launcher denied the second request. The third returned status 200
with `text/plain` and `X-Content-Type-Options: nosniff`. The client read
`before-main-load-deny-plain-after` from the title, including the first
script's load event, both error handlers and the final inline script.
The host tests also cover an integrity mismatch and `use-credentials`.

For the anonymous CORS check, the document used port 8000 and three
classic scripts used port 8001 on the same host. The synthetic launcher
received exactly one Origin header with the document origin per request.
It returned the same script and status 200 three times. Omitting
`Access-Control-Allow-Origin` or naming the script origin triggered
`error`. Naming the document origin ran the script and triggered `load`.
The title was `before-missing-wrong-exact-load-after`. The host test
also rejects duplicate allow-origin headers and accepts a single wildcard
for an anonymous request.

The module guest check used two synthetic GET replies. The document loaded
`js/main.js`, which imported `./part.js`. The launcher received the second
request for `js/part.js`. The title `module42-true-load` records the imported
value, a null `document.currentScript` during evaluation and the load event.
Separate host tests check repeated module entries, inline imports, denial
of a dependency and execution order before a deferred classic script.

In a separate guest run, `js/main.js` imported the bare name `part`.
The launcher received a request for `bindings/part.js` from the `./js/`
scope. The document's default mapping pointed to `default.js`. The client
again read `module42-true-load`. Host tests cover the HTML base address,
inert templates, multiple maps, scope boundaries and document replacement.

In the redirect test the synthetic launcher returned 302 for `js/main.js`
and served `vendor/main.js` with a relative import of `./part.js`. The
third request reached `vendor/part.js` and the title was
`module42-true-load`. Host tests also cover dynamic imports and identical
sources redirected to different directories.

A second synthetic guest page loaded the redirecting URL and then the
target URL directly, repeating both entries. The launcher served
`vendor/main.js` twice and `vendor/part.js` once. Each entry appended
the imported value 42 to the title, producing `M4242`. The host test
checks both orders of the two entry URLs.
