# Offline WebView experiment (#2483)

## Missing WebView on the regular build (#2901)

With the experimental provider off, install the test APK from this directory and open its
main activity. Its first WebView construction should fail. Check the user
message about web pages in Android apps, the Android exception from
`WebViewFactory.getProvider`, `AXE_WINDOW_CLOSED 70` and
`AXE_FAILURE no web view`. This checks the explanation for the failure.

## Experimental provider

Use only a disposable guest with synthetic data. The service does not yet
enforce the Android app's file and network permissions. Keep this experiment
out of release builds.

1. Configure the test build with `-DANYOS_WEB_VIEW=ON` and export
   `ANYOS_AXE_TEST_WEBVIEW=1` when compiling AXE. Use the resulting
   `/System/bin/axe`, `/System/bin/webview` and the matching Android
   runtime with the new `/system/framework/axe.jar`. The two-view test
   requires the service with `LoadStatic` from `bab0b3e947ef`.
2. Build the APK here and stage it in the guest. It needs no permissions.
   Boot without a network adapter as a standard user. Use the stock
   1024×768 desktop at 100% scale.
3. Run `axe install-local` with the APK path and confirm installation.
   After `AXE_WINDOW_READY`, call `axe_webview.exercise(guest, qmp)` from
   [the guest test](../../compat/axe_webview.py). Close the window and
   check for `AXE_WINDOW_CLOSED 0`.

The page comes from a string passed to Android's `loadDataWithBaseURL`.
The base URL is for checking `location.href` only. A click on the red
button must turn it green and change the label to Pressed. The test
checks both the pixels and the JSON returned by `evaluateJavascript`.
The next click below both pages grows the WebView from 400×300 to 417×317
and changes the document background to blue. The test checks the newly
visible 17×17 corner, the black parent just beyond both edges and the
green button at its original position. A second script must return the
same label, base address and number.

Initially only the upper WebView enables JavaScript. The lower one
uses Android's default setting. Its inline script and click handler
would each turn the yellow button red. Check that the button is yellow
before and after tapping it and that evaluating `6*7` returns the string
`null`. AXE answers this last call locally. A service that rejects
`LoadStatic` must never be sent the same HTML as `LoadText`.

## Earlier single-view guest results

On 0.6.8685 (`5ba6077909`) with the service from `9f66167dda` and
the test binaries in a private overlay, UID 1000 installed the APK
without a network adapter. In the 420×629 window the button changed
from Press to Pressed after a click at desktop position (401, 94).
The app received `["Pressed","https://example.test/app/",42]`.
The service exited with status 0 and AXE reported `AXE_WINDOW_CLOSED 0`.

This checks the local page only. Network loads, a JavaScript bridge,
request interception, opening another page after service exit and the
isolation of individual apps still need separate tests.

A second offline run checked the native account with `ps ax` while the
green button was visible. Match the user column to the guest login UID
and follow the parent IDs. The launcher, service, Android entry point,
app and both web threads all ran under the same guest account (UID 1000).
The service and `enter` were direct children of `axe`. The app ran under
`enter`, with the picture reader under its worker thread. This checks the
native process tree independently of Android's user namespace. The second
run recorded a successful window close but no separate service exit line.

The resize run on the same guest version returned
`["Pressed","https://example.test/app/",42]` both times and closed with
status 0. A Terminal notification covered the upper right of the two
initial screenshots. Below it, the page ended at column 399 and row 299
relative to the view origin, then at column 416 and row 316. All 289
pixels in the new corner were blue. This verifies the displayed result
and the queried values. The test does not inspect the buffer descriptor.

## Two views with LoadStatic

On 0.6.8685 with the service from `bab0b3e947ef`, the upper view passed
the click and resize checks. The lower 200×60 button had 11,594 yellow
pixels. Its RGB bytes were identical before and one second after the
click at (401, 434). The provider returned `null` for the lower view,
and AXE reported `AXE_WINDOW_CLOSED 0`.

## Comparison with a service that predates LoadStatic

Use the same AXE binaries and APK with a fresh guest log and the service
from `9f66167dda`. Invoke `axe_webview.exercise(guest, qmp, expect_unsupported=True)`.
AXE reserves task 1 for request 10. Its matching `Unsupported` response
rejects only that load and leaves the connection open. The test requires
one rejection in the log and a blank lower view after the upper view
has handled a click and a resize. A yellow or red lower button fails
this test. The provider records the requested URL before the service
responds, so `getUrl()` alone does not establish that a page loaded.

On 0.6.8685 with a local build of the older service, AXE logged
`AXE_WEB_UNSUPPORTED LoadStatic` once. The upper page then returned
`["Pressed","https://example.test/app/",42]` before and after the
resize. All 48,000 pixels of the lower view were black. The app closed
with status 0. The original AXE error path closed the connection without sending
`LoadText`. This was a source check and a guest observation, without a
wire capture.

For the positive control, a separate overlay used the same AXE launcher,
runtime JAR and APK with the service built from `bab0b3e947ef`. The upper
view passed the same checks. No rejection appeared. The two screenshots
around the lower click were byte-identical with 11,594 yellow button
pixels, the callback returned `null`, and AXE closed with status 0.

## MIME types

With the service from `af0c33a6dff3`, the upper view loaded
` Text/HTML ; charset=UTF-8` and the lower view loaded an empty type.
AXE passed both to the service as HTML. During the resize test AXE
rejected a `text/plain` load locally on each view. Both `getUrl()`
values stayed unchanged, the upper view still returned Pressed with
the original URL and 42, and the lower button stayed yellow.

## Explicit load after rejection

After checking the blank lower view with the older service, tap below
both views again. The app enables JavaScript on the same lower WebView
and loads a new document with base URL `https://example.test/app/next/`.
The test clicks its red button and requires a green button at the same
position, the Pressed label, the new URL and 42. The rejected document
is never retried. A later explicit load also recreates a closed page
at the current view size if the service is still available. This test
keeps the upper view open and does not force a disconnect.

On 0.6.8685 with the older service from `9f66167dda` and UID 1000,
one rejection left all 48,000 lower pixels white. After the explicit
load the button had 11,640 red pixels. Clicking it at (401, 434)
produced 11,459 green pixels and the result
`["Pressed","https://example.test/app/next/",42]`. The window closed
with status 0. The screenshots establish reuse of the Android view.
They do not identify the underlying socket.

## Single view with the older service

For this variant, compile the Java sources and change the launcher
activity in a build copy of the manifest from
`org.anyos.test.webview.Main` to `org.anyos.test.webview.Single`.
Use the older service from `9f66167dda`. Build AXE with
`ANYOS_AXE_TEST_WEBVIEW=1` and **unset** `ANYOS_AXE_TEST_WEB_PORT`.
Remove the VM network adapter for the test. The older service treats
the entire argument string as the socket address. With `--broker` the
client saw `Connection refused` before it could send a static load.
After the window opens, call
`axe_webview.exercise_single(guest, qmp)` with a fresh guest log.

Only one WebView is created. After the rejection the test leaves it
alone for two seconds and checks the empty 400×300 area. Tapping the
parent enables scripts and requests a different page. A click on that
page must change the button from red to green and return Pressed, the
new base address and 42. Check for one rejection and a clean window
close. This case does not simulate a service crash.

On 0.6.8685 in an offline overlay under UID 1000, the guest logged one
service launch and one rejection. All 120,000 pixels were white before
the explicit load. The button had 11,640 red pixels before the click
at (401, 94) and 11,459 green pixels afterwards. The app returned
`["Pressed","https://example.test/app/",42]` and AXE reported
`AXE_WINDOW_CLOSED 0`. The test does not track socket identity.

The offline repeat with AXE `d03fb84782` reproduced those pixel counts
and the script result. The single service process also exited with
status 0. This guest starts with an empty view. Only the host reader
tests exercise a previous picture queued before rejection.

## Disconnect one of two clients

Use `Main` with a disposable test build of the service from
`af0c33a6dff3`. In `system/webview/src/client.rs`, give each `Client`
a boolean initially set to false. In `try_serve`, set it on receipt of
`LoadStatic` (10). For that client alone, return `None` on the first
`Pointer` (6) before passing it to the page. Keep this change out of
the installed service. Each Android WebView here has its own client.

Call `axe_webview.exercise_disconnect(guest, qmp)` after the window opens.
The upper view keeps the service alive. The lower view should retain
its last picture on disconnect. The test requires a disconnect log
before the explicit load, a new red button that turns green, the new
URL and 42, one service launch and one window opening. Check the window
close separately. This covers loss of one client while the service
remains available.

On 0.6.8685 under UID 1000, the instrumented service logged the forced
disconnect. AXE reported EOF and the lower button stayed yellow. For
the explicit load the service logged Hello (1), Resize (5) and
LoadText (4) in that order. The probe logged only request kinds 1, 4,
5 and 10. The lower button changed from red to green and returned
`["Pressed","https://example.test/app/next/",42]`. The log showed a
single service launch and the window closed with status 0.

## Vertical mouse wheel

Use the regular two-view app and call `axe_webview.exercise_wheel(guest,
qmp)` after the window opens. This includes the normal click and resize
test. The adapter converts Android's vertical scroll axis to pixels
using the system scroll factor. It sends a relative Scroll request (7)
to the service, which handles the page position and repaint.

Three wheel steps down over the upper view should leave no green button
pixels in its 417×317 area. Three steps up should return the pressed
button to (401, 94). The lower yellow button must stay at (401, 434)
in both screenshots. These checks cover direction and return to the
top. They do not measure the distance per step.

The first run with the Java adapter alone produced identical screenshots
before and after scrolling. AXE had saved the wheel delta for a subsequent
mouse-down. Since the Canvas change in #2568, a registered wheel handler
gets the wheel sample directly and the legacy mouse-down is omitted.
AXE now sends the sample from the wheel callback with its own position.
The test also taps below the views after scrolling and checks the new
document in the lower view. This catches a pending wheel event consuming
the first real click.

On 0.6.8685 as UID 1000 with the service from `af0c33a6dff3`, the upper
view contained 11,459 green pixels before scrolling, zero after scrolling
down and 11,459 on return. The lower button retained 11,594 yellow pixels
throughout. The first and last screenshots matched byte for byte. The
subsequent clicks loaded the lower document and produced Pressed with
`https://example.test/app/next/` and 42. The window closed with status 0.

## Page steps and edge jumps

Run the Paging activity with `exercise_paging` and `finish_offline(guest, PAGING)`.
The probe waits for each new picture before tapping again. The expected
button colors are red, green, yellow, blue and red. Each section is one
300-pixel viewport tall. The extended probe repeats the color sequence
from red. Taps five and seven jump to the opposite edge and immediately
move back two steps in the same UI callback. The final section differs
from both intermediate sections. The probe checks the return values of
all three calls and the final picture for each tap.

Taps nine through fourteen move down three single steps and back up
three. For a partial last section launch `ShortPage` and pass `short=True`
to `exercise_paging`. The final section is 217 pixels tall. With a
300-pixel viewport, the maximum offset is 817. The return steps should
land at 517, 217 and 0. The button center moves 83 pixels below its
usual position at the bottom and stays there for the first two steps up.

The scroll metrics probe subclasses WebView to read the vertical range,
extent and offset before and immediately after each tap sequence. It also
calls Android's `canScrollVertically` in both directions. The offset
immediately after a page call is an estimate until Surf reports the
position. These checks cover the scroll delegate at scale 1000. They
do not inspect the Android View's internal scroll coordinates.

The offline 0.6.8685 run with AXE paging code from `291c3986c9` showed
all five pictures in order. Each 200×60 button contained 11,813 pixels of
its expected color. The four moves passed in order and the service and
window exited with status 0. This run predates the immediate reversal fix.

The extended offline run on 0.6.8685 with the fix from `9d3d205ee3`
and probe `31456ee147` passed all eight taps in order. The nine pictures
each showed 11,813 pixels of the expected button color. Tap five ended
on green and tap seven on blue. Both the service and window exited with
status 0. Only the final picture of each tap was sampled.

The offline 0.6.8685 ShortPage run with probe `01589df29c` passed all
14 taps in order. Rechecking the 15 pictures with `e76322557e` placed
the button on screen rows 148–207 after taps 2, 3, 5, 6, 11, 12 and 13.
All other pictures showed rows 65–124. Each button had 11,813 pixels
of its expected color. The window and service both exited with status 0.
The 83-pixel shift was measured from the pictures at scale 1000.

A separate offline 0.6.8685 run with the scroll delegate and ShortPage
passed all 14 checks before and after the tap sequences. The 15 pictures
matched the same row ranges and color counts. Both exits were zero.
This run used a fixed 300-pixel viewport. The step after a viewport
change from 317 to 400 pixels was checked separately on the host.

Launch `PageResize` with `exercise_page_resize` and
`finish_offline(guest, RESIZE)` to check a 1200-pixel document. At the
bottom, growing the viewport from 317 to 400 should reduce the offset
from 883 to 800. The activity checks it in the layout callback and again
on the next tap. The last two taps should step back to 400 and then 0.
The image check uses the viewport boundary and the section buttons.

The offline 0.6.8685 guest with probe `d108e877d2` reported offsets
883, 800, 400 and 0 in order. The layout callback and the check before
the first step back both saw 800. The button centers in the five pictures
were at screen y coordinates 94, 111, 194, 294 and 94. Each button had
11,813 pixels of the expected color. Both exits were zero.

The extended PageResize probe also checks Android scroll listener calls
and `getScrollY()` against each old and new position. The Android offset
tracks Surf's asynchronous STATE reports. A page step can therefore
change the scroll delegate's estimate before the listener fires. Android
translates the canvas by the negative offset, so AXE draws the already
scrolled viewport at the corresponding positive offset. Direct Android
`scrollTo` calls are outside this test.

On 0.6.8685 the extended probe received four listener calls in order.
The old and new positions formed the sequence 0 → 883 → 800 → 400 → 0.
Each callback saw its new value in `getScrollY()`. The five button
centers and pixel counts matched the earlier PageResize run. Window
and service both exited with status 0.

Launch `PageClear` with `exercise_page_clear` and
`finish_offline(guest, CLEAR)`. The first tap jumps to the last section.
After its yellow button appears, the second tap checks the Android offset
of 900 and calls `clearView()`. Expect zero offset and content height,
no scrolling in either direction and a blank 400×300 viewport.

The extended probe also submits 24 script requests just before clearing
the view. Enabling script requests after loading a static document leaves
the document static. Both a rejected script and a cancelled request must
return `"null"`. Expect one callback per request in submission order on
the UI thread, followed by `WEBVIEW_CLEAR_OK callbacks 24`. The guest
cannot tell which requests reached the service before the close.

The original offline 0.6.8685 run with PageClear confirmed the change from 900
to 0 and both scroll limits. The red and yellow buttons each contained
11,813 pixels of the expected color. After clearing, all 120,000 pixels
of the viewport were black. The service and window exited with status 0.

For direct vertical scroll requests run `PagePosition` with
`exercise_position` and `finish_offline(guest, POSITION)`. Android
reports the resulting offset for both `scrollTo` and `scrollBy`. AXE
sends an absolute position to Surf. The probe checks 217, 517, 900,
600 and 0 after the calls, including requests beyond both ends. An
Android listener can see the original out-of-range value before the
provider clamps it. This probe checks the value after return and the
next visible picture. It does not exercise horizontal scrolling.

The offline 0.6.8685 PagePosition run reported 217, 517, 900, 600 and 0
in order. The requests for 1300 and −50 stopped at 900 and 0. The button
centers in the six pictures were at y coordinates 94, 177, 177, 94, 94
and 94, each with 11,813 pixels of the expected color. The window and
service exited with status 0. Each tap made one request.

The extended PagePosition probe adds horizontal requests of 45, −37
and 80 pixels. Surf reports a document width equal to the viewport
width and only scrolls vertically. Check that the Android X offset stays
at zero after each call, both horizontal directions are unavailable and
the horizontal-only request preserves Y at 517. The image check requires
the entire 200-pixel button width. The horizontal-only request is checked
in the activity before the next vertical request, without a separate image.

The extended offline 0.6.8685 run passed all five steps with X at zero.
Across all six pictures the button occupied columns 302 through 501
and contained 11,813 pixels of the expected color. The vertical offsets
matched the earlier run. The window and service exited with status 0.

Run `PageListener` with `exercise_nested` and `finish_offline(guest, NESTED)`
to exercise a one-shot listener at offset 217. It scrolls to 517 and back
to 217 before returning. The next tap checks that position and pages up.
The host probe also checks the two absolute frames and a following
relative step before the outer Android notification returns.

The offline 0.6.8685 PageListener run confirmed 217 → 517 → 217 in
the callback. The next tap verified 217 again before paging up. The
three pictures showed red, green and red at y centers 94, 177 and 94,
each with 11,813 pixels of the expected color. The intermediate offset
517 was checked in the callback only. Window and service exited with
status 0.

The separate PageScroll host probe reverses direction before another
STATE report at both edges. AXE estimates the requested position between
page calls and replaces it on each report. A report for an intermediate
step can still arrive during a longer sequence. The protocol does not
identify which scroll request a report reflects.

## Page titles, load progress and content height

Use the launcher activity `org.anyos.test.webview.Titles` and
`axe_webview.exercise_titles(guest, qmp)` offline. Expect
`Page of a program` before the click and `Changed` after the page sets
`document.title`. Each callback checks the main thread, the WebView
instance, its URL and the value returned by `getTitle()`.
The current offline service always sends 1000 thousandths. Expect one
`onProgressChanged` callback with 100 before the first title. Both title
callbacks check `getProgress()`. Expect one `onPageFinished` after the
initial title on the UI thread, with the explicit base URL. A later
title or height change must not repeat it. AXE skips `about:blank`
because the service also reports that address on opening the view.
The host test replaces the document inside the title callback and
checks that the old completion is suppressed.

The host reader test supplies intermediate values. AXE rounds down to
whole percentages, suppresses duplicate percentages and resets progress
on a new load. A rejected static load restores the previous value.
Network transfer and paint completion are outside this check.

At scale 1000, `getContentHeight()` exposes Surf's reported layout
height. Surf uses at least the viewport height for short pages.
The Titles activity expects 1200 pixels of content in a 300-pixel view
at pointer down and again during the second title callback. The host
reader test also changes only the reported height from 1200 to 1560
and checks that neither callback repeats.

The extended Titles test then sets the body height to 1560 CSS pixels
through `evaluateJavascript`. After checking the style value it allows
up to 100 delayed UI checks for the next layout report. Expect
`WEBVIEW_HEIGHT_OK grown 1560 300` with the title still `Changed` and
progress still 100. The complete callback sequence must contain no
additional title or progress reports.

AXE reads the existing State report from Surf. It ignores repeated titles,
reports for a different URL and queued work from an earlier document.
The host test also covers restoring the title after a rejected static load.
A late report first read after a reload of the same URL is ambiguous
because the protocol carries no document ID.

In the offline 0.6.8685 guest with AXE `81243b89e0`, the first title
arrived before `AXE_WINDOW_READY`. The click at (401, 94) turned the
button from red to green and produced one `Changed` callback. Both UI
callbacks passed the getter and URL checks. The service exited with
status 0 before the window closed with status 0. Replaying the complete
log with `7add6280ad` confirmed both titles and the two exit statuses.

In the offline 0.6.8685 repeat with AXE `69e3af9b00`, the UI received
100 percent once, followed by `Page of a program` before window readiness.
The click changed the title to `Changed` without another progress callback.
Both title callbacks read 100 from `getProgress()`. The service and window
exited with status 0.

In the offline 0.6.8685 guest with AXE `cda677b822`, both height checks
returned 1200 for the document and 300 for the view. Both screenshots
showed the page color at the bottom right of the 400×300 view and black
one pixel below and to the right. That guest kept the document height
fixed. The service and window exited with status 0.

The offline 0.6.8685 repeat with test `2d2bfd3924` reported 1200 pixels
before the click and during the title change, then 1560 after the script
changed the body height. All three readings gave a viewport height of 300.
Both images retained the 400×300 boundary. The log contained one progress
callback and two title callbacks through shutdown. The service and window
exited with status 0.

With AXE `1af8533ff0` on offline 0.6.8685, the UI reported 100 percent,
the initial title and one `onPageFinished` before `AXE_WINDOW_READY`.
The button turned green, the title changed and the document grew from
1200 to 1560 pixels without a second completion. The window and service
both exited with status 0. The callback alone cannot establish that the
first frame is visible.

For both Titles and Encoded, use a fresh log with one app launch.
Close with `Store(guest, mouse).close(marker=rb"AXE_WINDOW_CLOSED 0\s")`
so the status has a delimiter even if the service exits first.
Then call `axe_webview.finish_offline(guest,
axe_webview.TITLES)` or pass `axe_webview.ENCODED` for the Base64 test.
The helper checks the callback sequence again through teardown and
returns the service thread ID. A title can arrive before window readiness.
The service may exit before or after the window closes.

## Base64 HTML

Use the launcher activity `org.anyos.test.webview.Encoded` with
`axe_webview.exercise_encoded(guest, qmp)` in the offline setup.
The activity calls `loadData` with line-wrapped Base64 HTML. A click
turns the button green. Malformed Base64, invalid UTF-8 and a plain-text
MIME type should leave the page intact. The activity checks the button
label, the character codes of é and € and both WebView URLs after
the click and after each call. Each callback must complete before
the next input. Expect one result each in order, labeled `clicked`,
`base64`, `utf8` and `mime`. The two screenshots only cover the start
and end of the sequence.

The adapter uses the existing local `about:blank` base. This experiment
covers standard Base64 and UTF-8 only. It accepts spaces, tabs, CR and LF
and limits input to 2 Mi characters and decoded data to 1 MiB. The wire
also needs 32 bytes for lengths, base and MIME type. The separate
`loadDataWithBaseURL` path still rejects a Base64 encoding argument.

On the offline 0.6.8685 overlay with AXE `3f7a921f4c`, clicking (401, 94)
changed the button from 11,640 red pixels to 11,459 green pixels.
After the three rejected calls the app reported `["Pressed",233,8364]`
and checked that the URL was still `about:blank`. The service and window
exited with status 0. That earlier run checked the final state after all three calls.

The offline 0.6.8685 repeat with test `5635cdea80` recorded exactly one
result for each of `clicked`, `base64`, `utf8` and `mime`, in that order.
All four callbacks returned `["Pressed",233,8364]` and checked that both
URLs were `about:blank`. The service and window exited with status 0.

## Link proposals

Use the launcher activity `org.anyos.test.webview.Navigation` in a build
copy of the manifest and the service from `d18fb8d1bf`. Run
`axe_webview.exercise_navigation(guest, qmp)` after the window opens.
Clicking the relative link should call the current WebViewClient once
on the UI thread. The client returns false. The app checks the original
document, location and WebView URL in a later callback.

After that check, the activity tries a second URL with 524,288 copies of
U+00E9. The UTF-8 text fills the entire 1 MiB content budget before the
length fields, base address and MIME type. Expect one
`WEBVIEW_OVERSIZE_PRESERVED` after the navigation result. The app checks
the original link, document location, current URL and original URL again.
The host reader test checks the exact content limit and one byte over it,
including delivery of a queued link after a rejected load.

AXE requests WatchNavigation after Open. An older service can decline
the subscription without closing the page. A proposed HTTP(S) address
is conveyed as a main-frame GET with empty headers. The protocol does
not attest to a user gesture. History replacement is not a redirect.
Neither callback result grants network access or launches another app.

On 0.6.8685 without a network adapter as UID 1000, clicking (401, 94)
reported `https://example.test/app/next` once. The link still read Next,
the document location stayed at `https://example.test/app/`, and the two
screenshots matched byte for byte. The window closed with status 0.
The test did not race a click with another document load.

The offline 0.6.8685 repeat with test `df3a4f5ed9` logged one navigation
result followed by one `WEBVIEW_OVERSIZE_PRESERVED`. The screenshots
before the click and after the oversized load were byte-identical.
The window and service exited with status 0. Only the host test checks
the exact byte boundary and outgoing frame sequence.

The host check `bash tests/axe/webview-host/run.sh` uses the real AXE reader
with a simulated socket and UI queue. It needs a JDK on PATH and
`build/axe-host/framework-stubs.jar` or `AXE_FRAMEWORK_STUBS` pointing to it.
A second load with the same base URL discards queued navigation and picture
callbacks from the first document. Both picture slots are acknowledged.
If the service rejects a static load, AXE restores the preceding URL and
the last queued picture without replaying links or loading executable HTML.
The test also sends a late rejection after a newer static or scripted load.
It exercises the reader directly. Disabling JavaScript in the Android settings
closes the old page, so that transition does not reuse this reader.
Reports first read after the switch carry no document ID and remain ambiguous.

## Local HTTP experiment

Use a separate test build with the service from `2c6300e2622b` and both
`ANYOS_AXE_TEST_WEBVIEW=1` and `ANYOS_AXE_TEST_WEB_PORT=39483` set when
compiling AXE. Run only on a disposable guest with synthetic data.
Named pipes do not provide isolation between applications. The port
switch confines the broker to one HTTP origin on the VM host. It does
not restrict other network clients in the guest.

1. In a copy of the manifest select `org.anyos.test.webview.Broker`
   and add a direct `uses-permission` child of `manifest` with
   `android:name="android.permission.INTERNET"`. Build a second APK
   with the same activity and no permission.
2. Use a fresh overlay and a standard account for each APK. Run
   [the endpoint](../../compat/axe_web_broker.py) on the host using
   `with endpoint() as (requests, port)`. The activity loads local HTML
   with base URL `http://10.0.2.2:39483/` and calls `fetch('item')`.
3. Install locally. The initial direct launch has no stored decision.
   Expect refusal and zero requests. Close the window and run
   `axe launch org.anyos.test.webview`. Allow the bundle in the guest
   permission dialog. Only the APK declaring INTERNET should now receive
   `sample` from exactly one GET. Close and check `AXE_WINDOW_CLOSED 0`.
4. Pass each launch's serial log slice and observed requests to
   `verify(log, requests, internet=..., granted=...)`. A rejected promise
   alone does not demonstrate a broker refusal.

The launcher reads the verified base APK at launch and checks the native
user, network capability and stored app decision for each exchange.
It rechecks while transferring data. Revocation cannot recall bytes
already sent. The broker does not follow redirects or manage cookies.

On 0.6.8685 (base `5ba6077909d8`) with the test binaries above, the two
APKs had identical DEX bytes. Both direct launches as UID 1000 returned
status 0 and Rejected. After approving the bundle on each overlay, the
APK with INTERNET issued one GET for `/item`, received 200 and displayed
sample. The other returned status 0 and Rejected again. The server saw
no requests in the three denied cases. All four windows closed with
status 0. This test did not revoke a decision during a transfer.

In an earlier run even the approved launch was refused. For a bundle
in a user's Applications folder the kernel keys the decision by location.
The launcher now passes the checked bundle path to the same permission
lookup used by Settings. Missing, stale or oversized paths fail closed.

## Script MIME checks and redirects

With the service from `7f7346baa83a`, build the INTERNET variant with
`org.anyos.test.webview.Headers` and use `endpoint(headers=True)`.
After the direct launch close the window and grant access via the bundle
as above. Use `verify_headers(log, requests)` for the approved launch.

On 0.6.8685 the direct launch produced Rejected and the activity reported
a failed fetch. No request reached the server. On the approved launch,
the server sent JavaScript as text/plain with nosniff. The script element
reported error and the title stayed Headers. Fetching `/start` returned
302 with Location `/item`. The browser requested that target separately.
The three launcher decisions each allowed one GET, with statuses 200,
302 and 200. The DOM contained sample and the base URL was unchanged.

## Revoking network access during a response

Use the same INTERNET build with `org.anyos.test.webview.Revocation`.
The first launch should report WEBVIEW_INITIAL_DENIAL. On the approved
launch the activity repeatedly fetches the same item from one document.
Wait for WEBVIEW_FIRST_SAMPLE and open Settings → Apps → WebView test →
Details. Leave the activity running.

Use `endpoint(pending=callback)`. The callback receives the output stream
after the first byte of sample. For normal replies write the second byte
(`b"a"`) and return. For one request, signal the guest driver after the
first byte, then wait for the driver to turn off Internet & Network
and observe PERM_STORE. Write and flush the second byte to wake the
blocking TCP read. Withhold the remaining four bytes until the launcher
logs AXE_WEB_REPLY 0. Measure from the first byte to that refusal. After
WEBVIEW_REVOKED, close the activity and call `verify_revocation` with
the approved launch log, requests, UID, full personal bundle path and
elapsed seconds. The retry must fail before contacting the server.

A silent peer can leave the launcher in a blocking TCP read for up to
three seconds. In the first run with the second byte withheld, the test
timed out after two seconds. A later status 0 could also have resulted
from the read timeout.

On 0.6.8685 as UID 1000, the second run returned 46 complete samples.
During GET 47 the network switch changed the grant from 0x62f to 0x62d.
After the second byte the launcher refused the response with four bytes
still withheld, 0.797 seconds after the first byte. The next decision
was false, the host saw no GET 48 and the activity reported two rejected
promises. The window closed with status 0. The elapsed time includes
the UI action and is not a measurement of the permission lookup alone.

### Silent peer

The native broker now opts into interruptible reads in libhttps. The
socket waits for readability in intervals of up to 100 ms and checks
the callback again before reading. Other callers keep their previous
behavior. Connection setup and writes are outside this check.

Repeat the withdrawal test with the callback withholding even the second
byte until AXE_WEB_REPLY 0. On 0.6.8685 the first run reported refusal
after 0.395 seconds but a SPIN TIMEOUT diagnostic interrupted an earlier
serial response marker. The full log check failed. The unchanged repeat
passed with 48 complete samples. GET 49 stopped with five bytes still
withheld. The measured interval from the first byte through the UI action
to refusal was 0.395 seconds. No GET 50 arrived. The window closed with
status 0. This test covers local HTTP only.

### Relative imports after a module redirect

Use the local HTTP setup above with the INTERNET declaration and
`org.anyos.test.webview.Modules` as the activity. Build the service and
its matching libraries, including libjs, from Surf commit `68bb782a5963`.
Start `endpoint(modules=True)` before launching the app. Keep separate
log slices for the two launches, each through window close.

1. For the direct launch after installation, call
   `verify_modules(log, requests, granted=False)`. Expect one refusal,
   a script error and no HTTP request.
2. Launch the installed bundle and grant network access. Call
   `verify_modules(log, requests)`. The host redirects `/js/main.js` to
   `/vendor/main.js`. Its relative import must request `/vendor/part.js`.
   Each of the three requests needs its own permission decision. The
   activity checks the title and paragraph for `module42`, the script
   event for `load` and the document address for the original base URL.

On the 0.6.8685 overlay (base `5ba6077909d8`) the first launch returned
status 0 and sent no GET. The second returned 302, 200 and 200 with three
separate approvals. The DOM checks passed and both windows closed with
status 0. This covers one synthetic same-origin redirect on local HTTP.

### Module redirect to another port

Repeat the module test on a fresh overlay with the same APK and binaries.
Start a second loopback listener with `endpoint(0) as (other, target)`
and use `endpoint(modules=True, redirect_port=target)` for the first.
For the granted launch call `verify_modules(log, requests, other_requests=other)`.
The second listener records a GET even if its Host check rejects it.

On 0.6.8685 the granted launch sent only GET `/js/main.js`. Both app
permission checks passed. The broker returned 302 and then 0 for the
different port. The second listener recorded no request. The script
reported error, the paragraph stayed Pending and the window closed
with status 0. This checks the test broker's fixed origin only.

### Repeated module launches

Keep the disk from the successful same-origin module test. Boot a new
overlay on that disk, sign in with the same standard account and focus
a terminal. The app is installed and the network decision is saved.
Use a fresh `endpoint(modules=True)` and pass its request list to
`repeat_modules(guest, qmp, requests)`.

Each of ten launches must produce its own three GETs, the module result
and a clean window close without another permission prompt. The test
pairs the service start with its native thread ID and requires its exit
with status 0 before continuing. This checks repeated launches within
one desktop session. It does not measure memory or descriptor usage.

On 0.6.8685 the initial run reached module42 and closed three windows,
but the third service had no recorded exit. The launcher could kill it
immediately after the worker joined. The log does not establish whether
that happened. The launcher now gives the service 250 ms after the join
to notice the disconnect before forcing a stop. This interval excludes
the worker join itself.

With the same service, runtime JAR and APK, ten launches after a cold
boot produced 30 GETs and ten module42 results. All ten service IDs
had matching exits with status 0. All ten windows closed with status 0
and no forced stop was logged.

### Guest memory samples

On the English desktop, pass `memory=True` to `repeat_modules` to run
`free` before the series, after each service exit and again after ten
seconds idle. Record the used column of Mem, Heap and Swap in KiB.
These are guest-wide counters. Heap is part of physical memory and
must not be added to Mem. File caches and unrelated desktop activity
also affect the samples. They cannot establish a leak in one process.

On the 4 GiB 0.6.8685 guest with launcher `73106fcad2`, all ten launches
and service exits passed. Swap usage stayed at zero.

| Sample | Used RAM (KiB) | Used heap (KiB) |
| --- | ---: | ---: |
| Before launch | 544164 | 48139 |
| After 1 | 732604 | 49710 |
| After 4 | 737468 | 49742 |
| After 10 | 737600 | 49762 |
| After idle | 735556 | 49761 |

The first launch coincided with a 188440 KiB increase in used RAM.
Between samples 4 and 10 the increase was 132 KiB. During the idle
interval used RAM fell by 2044 KiB.

### Network decision after a cold boot

Start from the installed Modules app with its saved network grant.
Keep the setup log including the permission prompt and saved decision. Use a fresh loopback
endpoint and a separate serial log for each boot.

1. Boot an overlay, sign in and launch the installed bundle. After
   module42, disable only its network switch in Settings. Close the
   window, sync the disk and stop the guest.
2. Boot a child overlay on that disk. Sign in with the same account,
   launch the same bundle without reinstalling it and close the window.
3. Save both (boot log, request list) pairs for the full check below.

On 0.6.8685 the standard account (UID 1000) made three requests before
withdrawal. The stored mask changed from 0x62f to 0x62d. After reboot
the APK still declared INTERNET, the broker refused the request and
the host saw no GET. No new dialog appeared. Both services and windows
exited with status 0. This covers the test broker and the installed
bundle on local HTTP.

For the reverse check, use the last disk with access disabled. Launch
the installed bundle, wait for the module error, enable only the network
switch and close the window. Sync and repeat the cold boot.
Pass the setup log and all four pairs in order to
`verify_network_roundtrip(setup, withdrawal, denied, restoration, approved, uid=..., bundle=...)`.
Use the full bundle path. The verifier obtains the app ID from the
setup prompt and the initial mask from its saved decision. It checks
the active account, durable writes to the same permission file and
the network bit change in each direction. This is a log comparison.
It does not read the file contents from disk.

On the same guest the denied launch made no GET. Settings restored
0x62d to 0x62f. After reboot, the same bundle loaded module42 through
the three expected GETs without a new prompt. Both services and windows
exited with status 0.

### Temporary module failure

Use the installed Modules app with its saved grant. Pass a
`threading.Event` as `outage` to `endpoint(modules=True, outage=event)`.
Run the activity three times in one guest, setting the event only for
the middle launch. Close each window and verify its log and request
slice with `verify_module_cycle`, using `unavailable=True` only for
the middle launch. Check that the permission decision never changes.

On 0.6.8685 all nine permission checks passed. The final import
`/vendor/part.js` returned the same JavaScript and MIME type with
statuses 200, 503 and 200. The first and last launches produced
module42. The middle launch reported a script error with the original
title and Pending paragraph. The activity's MODULES_DENIED marker
describes the DOM result only. The broker recorded 503 for this case.
All three windows and services closed with status 0. The recovery check used
a new launch. In-page retry remains untested.

### Explicit fetch retry in the same page

Select `org.anyos.test.webview.Retry` with INTERNET declared. Use a
fresh `endpoint(retry=True)` with the local HTTP setup. Pass separate
log slices and observed request lists to `verify_retry` with
`granted=False` for direct installation and `granted=True` after
approving the bundle. Start each slice at AXE_WEB_INTERNET after
any permission prompt. Include both AXE_WINDOW_CLOSED and the native
service exit for the thread started in that slice, in either order.
The saved 0.6.8685 logs contain both orders. The direct launch closed
the window first and the approved launch recorded the service exit first.

The activity loads the HTML once. Only a 503 response triggers the
second fetch of the same URL. A rejected promise ends the attempt.
The script keeps the first response in its callback and displays both
statuses and the second body together. This tests explicit fetch retry.
Module import caching and automatic retry are outside its scope.

On 0.6.8685 the direct launch reported Rejected without a GET. After
approval, the server saw exactly two GETs for `/retry`. Each had a
positive permission check. One WebView service handled both responses
and the DOM returned `503/200/sample` with the original base URL.
Both launches ended with window and service status 0.

### Duplicate module elements

Select `org.anyos.test.webview.ModuleCache` with INTERNET declared and
use `endpoint(modules=True)`. Two script elements in one document name
the same entry URL. Each element records its own load or error event.
The entry and its relative dependency increment separate counters.

For each launch, collect the log from AXE_WEB_INTERNET through both
window close and service exit, excluding the preceding approval dialog.
Pass the log and the request list for that launch to
`verify_module_cache(log, requests, granted=...)`. The five fields in
`1/1/1/1/42` are the two load results, the entry and dependency execution
counts, and the computed value. The host checks both GET paths separately.
This test covers one document and makes no claim about caching across
sessions or retrying failed imports.

On 0.6.8685 the initial assertion expecting one refusal failed. The
broker reported two refusals and the server received no GET. A second
run with separate element indices confirmed both errors. With permission,
the host received one GET per module and the DOM reported 1/1/1/1/42.
Both windows and services closed with status 0. The final guard that
keeps a duplicate event from being overwritten by a later event was
tested separately on the host after this VM run.

Run `node tests/axe/webview/module_events.mjs` with Node.js, `java`
and `javac` on PATH to check the event handlers on the host. This
compiles ModuleCache.java against a temporary stand-in for the activity
base class and uses the HTML it generates. The test supplies the
paragraph and module counters, then invokes the generated handlers in
different orders. It checks missing events, mixed results and duplicates
before and after completion. It does not run Android or load modules.
