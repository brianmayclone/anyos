# Surf live site checks

Use a private overlay of the [shared UEFI guest](../../docs/compat-vms.md)
with the Surf and libanyui builds under test. Record the manifest commit,
build revision, locale, viewport and whether the profile is fresh. Use one
ordinary signed-out guest with working DNS and TLS. For comparable small
window checks leave the display at 1024 × 768 and open Surf from Terminal.

```sh
/Applications/Surf.app https://www.google.com
```

Open each remaining address through the address bar. Wait for the page to
settle and record evidence after 5, 20 and 60 seconds when it stalls. Type
`rust` in the page search field and press Enter once. Record the resulting
hostname, query and selected result. Keep screenshots and detailed guest
logs private. Decline optional cookies when prompted. Avoid authentication
and paid content.

| Site | First page | Search | Navigation | Images |
| --- | --- | --- | --- | --- |
| www.google.com | Scroll the privacy dialog, decline, check that the search field is accessible | Verify the query appears once and results come from Google | Open an organic result, go Back, then follow a home page link | Check the logo and actual thumbnails under Images |
| www.microsoft.com | Check that the home hero, product navigation and search button load | Expand search, submit and verify Microsoft results | Open a product, go Back, then open Windows | Check the logo, hero and a product image after scrolling |
| www.youtube.com | Wait for the real header and editable search field | Check the results URL, visible titles and durations | Open a public thumbnail and return to results | Confirm at least two distinct thumbnails replace the placeholders |
| www.bing.com | Check the homepage photograph and editable search field | Verify Bing results for the single query | Open a result and use Back to restore the results | Follow Images and check that actual previews appear |

When a Google challenge or rate limit appears, verify that the displayed
hostname and the Network panel still show a Google navigation. Check that
no request to a second search engine carries the query before the user
explicitly selects a different destination.

For YouTube, use a public clip with motion and sound. Record its title.
Start playback, check that the time advances and compare two moving frames
at least five seconds apart. Verify audible, synchronized output through
the guest audio device. Pause, resume, seek and return to the results.
A black player, poster or time label alone cannot establish playback.

Mark each step passed, failed, blocked or untested. Keep server refusals,
challenge pages and alternate search providers separate from first-party
results. A successful HTTP status alone cannot establish usability.
Repeat each failing action in a fresh session and compare it with a local
fixture where possible. Retain the four site results separately because
the network, page variant and prior consent state can all vary.

## Sign-in windows and embedded graphics

The first checks on 2026-12-28 used a fresh x86-64 QEMU snapshot of anyOS
0.5.7397 (`8843abd6e97d`, LXE image), a 1024 × 768 display and the default
English Surf interface. No accounts or credentials were used.

| Surf build | Check | Result and limits |
| --- | --- | --- |
| 0.5.5414 (bundle) | [Google Accounts](https://accounts.google.com/) [#2523](https://github.com/brianmayclone/anyos/issues/2523) | Reached the empty address field. A local page received null from a clicked request for a new window. The actual provider decision and desktop sign-in are untested. |
| 0.5.5414 (bundle) with the window changes in #2523 | Local pages on two ports | One click opened one tab. Surf blocked automatic opening on page load and a second request in the same click. Switching tabs preserved replies, sender identity and the closed flag. A wrong target port received nothing. Opening and navigating the parent together loaded both pages. After a reload, the new parent listener received the child's message. |
| Same build | Local application callback, #2523 | A guest test program launched Surf. A 302 redirect returned to its IPv4 loopback listener with the exact encoded query and no fragment. Registered application schemes remain untested. |
| 0.5.5414 (bundle) | [Turnstile test widget](https://developers.cloudflare.com/turnstile/troubleshooting/testing/) [#2524](https://github.com/brianmayclone/anyos/issues/2524) | The public test widget called its ready and success callbacks but displayed black dots. In a separate local test, four blue circles in the main page appeared as one blue and six black circles in both same-origin and cross-origin frames. A live challenge was not tested. |

On the same day, a fresh anyOS 0.6.7900 guest (`22acbee0c433`, LXE image,
4 GiB, 1024 × 768, English interface) ran Surf 0.6.7874 with the #2524
changes. These were signed-out checks in QEMU.

| Check | Result and limits |
| --- | --- |
| #2523 window checks | Passed again on two local ports, including opening the child and navigating the parent in one click, reloading the parent and receiving the child's reply. |
| #2523 local application callbacks | A synthetic guest app launched Surf in two fresh snapshots. One HTTP 302 redirected to `127.0.0.1`, the other to `localhost`. Both reached the same IPv4 loopback listener on port 18942. The receiver checked the exact request target `/return?sample=a%2Bb&n=2`. The fragment stayed in the browser. No provider sign-in or custom URI scheme was exercised. |
| #2524 SVG rendering | The main page, a same-origin frame and a frame on a second port each showed four blue circles and hid three. After a class change each showed one blue circle in the second row. Pixel samples matched in all three documents. |
| #2524 public test widget | The black dots disappeared and the wordmark was legible. The ready and success callbacks fired. The image after 24 seconds still showed a green ring, with no clear success label. This test used the public test key and does not establish that a real challenge works. |

For the #2524 comparison, each Surf build ran in both light and dark mode
on a fresh overlay of the same anyOS 0.6.7900 image. The local pages
matched byte for byte. The public test widget loaded its script live.
Both builds drew the main page correctly in both themes.

| Surf bundle | Same-origin frame and frame on a different port | Public test widget after 24 seconds |
| --- | --- | --- |
| 0.5.5414 with #2523 | One blue and six black circles. Two black circles remained in the second row after the class change. | Black dots covered part of the widget in both themes. Both callbacks fired. |
| 0.6.7874 with #2524 | Four blue circles. Only the second circle in the second row remained visible and was blue. | No black dots in either theme. Both callbacks fired, but a green ring remained. |

## Signed-out Google pages, 2026-12-28

Surf 0.6.7874 ran in one fresh anyOS 0.6.7900 QEMU guest
(`22acbee0c433`, 4 GiB, 1024 × 768, dark desktop, English browser,
German web pages). Each address was opened directly. These checks cover
the initial page before any account input or cookie choice. They do
not establish that an application can complete sign-in
([#2523](https://github.com/brianmayclone/anyos/issues/2523)).

| Service | Visible in the guest | Limit |
| --- | --- | --- |
| Google Search | Logo, empty search field and both search buttons | No query in this run |
| Maps | Google cookie notice | No map or route tested |
| YouTube | Navigation icons and a cookie dialog over the page | No video played |
| Gmail | Empty email or phone field and a prompt to continue to Gmail | No inbox opened |
| Drive | Empty email or phone field and a prompt to continue to Drive | No files opened |
| Docs | Generic Google sign-in form with an empty email or phone field | No editor opened |
| Google Accounts | Empty email or phone field and a Next button | No credentials submitted |

A second fresh guest with the same versions showed Google's cookie
notice after submitting a search for `rust`. No results were visible.
Scrolling the Maps and YouTube notices revealed the buttons to reject
all, accept all or see more options. No option was selected.

## CSS effect completion in local frames, 2026-12-28

For [#2524](https://github.com/brianmayclone/anyos/issues/2524), a local
page used a 700 ms timer to start a 350 ms CSS animation and a 350 ms
opacity transition. Each completion handler filled its own circle and
added “end” to its label. We opened the same page directly, in a frame
on the same origin and in a frame on another port. Each run used a fresh
overlay of anyOS 0.6.7900 (`22acbee0c433`, QEMU, 4 GiB, 1024 × 768).

| Surf bundle | Direct page after 6 seconds | Both frames after 6 seconds |
| --- | --- | --- |
| 0.6.7874 | All three circles filled | Only the timer finished. Both CSS circles remained empty. |
| 0.6.7938 | All three circles filled | All three circles filled. Both CSS end labels appeared. |

Light and dark desktops gave the same results. The host regression also
checked that the parent stopped scheduling work after the effects ended.
This comparison used only local pages. Whether the public widget's ring
had the same cause remains open.

## Local printing (#2282)

Use [print.html](print.html) in a fresh overlay. Leave the checkbox selected
to request another print from each of the first two event handlers. Cancel
with Escape, then open the dialog again. Each attempt should append one
matching pair of before and after lines. No nested dialog should appear.
Save to a local PDF only. Compare the visible heading and the screen-only
line before and after. The event log itself grows on purpose.

On anyOS 0.6.7900 (UEFI guest `22acbee0c433`, 1024 × 768, English),
Surf 0.6.7994 was tested in successive builds with the updated libanyui.

- The page button opened the dialog. After cancellation the next attempt
  wrote two A4 portrait pages (22,134 bytes). Page one showed “Local print A”
  and “Paper only”. Page two began at “Second page” and ended with “End of
  printed document”. Both pages used font outlines.
- With the menu and shortcut added, File → Print… followed by Escape and
  Ctrl+P with range 2 and landscape produced one A4 landscape page (16,619
  bytes). It contained only the second section, with 22 outline objects and
  no bitmap. Both files were read back from the guest and rendered.
- With menu availability tied to the document, a delayed local HTTP response
  left Print disabled until the page arrived. An EventSource message sent
  while the dialog was open appeared once after the first afterprint.
  Ctrl+P and Escape then produced a second event pair.

Host tests check that print layout preserves screen bounds and scroll offset.
The print view uses already loaded styles. Complex painting, shaped text or
unavailable outlines can require rasterizing a selected page. These checks
cover local PDF output and cancellation only. No physical printer was used.

## Signed-out page timings, 2026-12-28 (#2523)

Each of the 18 launches used a fresh QEMU guest profile on anyOS
0.6.7900 (`22acbee0c433`, 4 CPUs, 4 GiB, 1024 × 768). Only the Surf
bundle changed. The table gives the first one-second screenshot sample
showing each item, measured from pressing Return to launch Surf with
the URL. Each cell lists three runs in order. Sampling ended at 25 s.

| Page and visible item | Surf 0.6.7867 (s) | Surf 0.6.7938 (s) |
| --- | --- | --- |
| Google Search home page, search form | 4, 3, 2 | 2, 4, 2 |
| Google Maps, consent notice | 5, 6, 3 | 6, 5, 3 |
| YouTube, grey placeholders | 4, 3, 3 | 3, 6, 7 |
| YouTube, consent notice | 19, 13, 9 | 7, 12, 18 |

No query was submitted and no consent button was pressed. The Maps
and YouTube runs did not establish a time to a usable map or playable
video. The order reversed between runs on YouTube. These samples do
not establish a consistent speed improvement.

## Public test widget after the frame timer change (#2524)

On 2026-12-28 Surf 0.6.7938 ran in a fresh QEMU overlay of anyOS
0.6.7900 (`22acbee0c433`, 4 GiB, 1024 × 768, dark desktop). The same
local page loaded the official Turnstile script with the public test key.
The first sample at about 3 seconds showed the ready and success callbacks.
The German success label “Erfolg!” was visible at the 6, 9, 15, 24 and
40 second samples. A green disk remained without a distinct check mark.
The public testing documentation loaded behind a cookie notice whose
top and bottom controls were partially clipped after 15 seconds.
No cookie choice was made. This check covers the test key and display
only. No real challenge or account was used.

## Animated SVG checks (#2524)

On 2026-12-28 a local test displayed five separate drawings directly,
in a same-origin frame and in a frame on another port. A timer changed a
class after 700 ms. Two 400 ms CSS animations revealed a stroke by
changing its dash offset and another by changing its opacity. The final
drawing stayed hidden as a control.

On the light desktop of anyOS 0.6.7900 (QEMU, `22acbee0c433`, 4 GiB,
1024 × 768), the six-second samples with Surf 0.6.7938 showed only the
static and class-controlled checks. Surf 0.6.8100 showed all four
expected checks in each location. The host tests also covered cancellation,
important declarations and reuse of the final image after an animation
without forward fill. These local drawings do not test a real challenge.

## Public test widget after SVG animation support (#2524)

On 2026-12-28 the same local test page with the official public test
key ran in fresh overlays of anyOS 0.6.7900 (QEMU, `22acbee0c433`,
4 GiB, 1024 × 768). On the dark desktop Surf 0.6.8100 showed the
ready and success callbacks at the three-second sample. The light desktop
still showed “Verifiziere…” at three seconds and the success callback at six
seconds. In both themes at 6, 9, 15,
24 and 40 seconds a white check mark was visible in the green circle
beside “Erfolg!”. Surf 0.6.7938 showed the label alone in those samples.
The public testing documentation still clipped the first and last
cookie buttons at a 900 px viewport. No choice was made. This test
does not establish that a real challenge or a sign-in works.

### Turnstile test widget at larger scales (#2524)

With Surf 0.6.8100 on anyOS 0.6.7900 (22acbee0c433, 1024 × 768 VM),
the same public test key produced a callback, “Erfolg!” and a white
check in a green circle in both themes at 150% and 200%. All four
showed them at 15 and 40 seconds. At six seconds the dark 150% run
was still verifying. The test-only notice overlaps the bottom of the
circle and reaches the viewport edge at 200%. No account or real
challenge was involved.

## Public page and cookie notice, 2026-12-28 (#2524)

Surf 0.6.8100 in two fresh anyOS 0.6.7900 guests (QEMU, `22acbee0c433`,
4 GiB, 1024 × 768, dark desktop) showed the following results.

- The public [Turnstile product page](https://www.cloudflare.com/products/turnstile/)
  loaded after a redirect. At 30 seconds the product heading and all three
  English cookie buttons were visible. No challenge appeared in this view.
- On the [testing documentation](https://developers.cloudflare.com/turnstile/troubleshooting/testing/)
  the German cookie notice clipped the upper and lower buttons at 900 px.
  Dragging the right window edge 66 px to the left without reloading put all
  three buttons in one fully visible row. No cookie choice was made.

At widths from 897 through 1023 px the documentation positioned the button
group absolutely at 80% of its container width and centered it vertically.
The host measured a 156 px stack in a 121 px notice at 900 px. A separate
local example with a 120 px bar, 840 px inner width and three single-line
40 px buttons with 8 px gaps reproduced clipping in both Surf and Firefox
162.0.1 at 900 × 544. This comparison covers only the reduced example.

## Maps document fetch timings, 2026-12-28 (#2523)

The three earlier Surf 0.6.7938 runs reached the first layout flush
5,416, 4,258 and 2,385 ms after Surf started. The interval from the
start of network polling to the first mailbox result accounted for
5,006, 3,321 and 2,009 ms respectively.

Six further launches used fresh anyOS 0.6.7900 overlays (QEMU,
`22acbee0c433`, 4 CPUs, 4 GiB, 1024 × 768). Each opened Google Maps,
followed one HTTP 302 redirect and received HTTP 200. All six showed
the consent notice at 15 seconds. No option was selected. These are
document timings in guest milliseconds, excluding layout and rendering.
Each row covers both requests. Total runs from submission to fetch
completion, including work outside the listed phases.

| Diagnostic Surf build | Run | Total | DNS | TCP connect | TLS connect | Response headers | Body and decode |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0.6.8103 | 1 | 2622 | 72 | 175 | 2090 | 260 | 20 |
| 0.6.8103 | 2 | 3907 | 2 | 182 | 3279 | 260 | 1 |
| 0.6.8103 | 3 | 1015 | 27 | 54 | 735 | 180 | 11 |
| 0.6.8104 | 1 | 1472 | 82 | 78 | 1145 | 151 | 10 |
| 0.6.8104 | 2 | 2011 | 3 | 76 | 1597 | 253 | 10 |
| 0.6.8104 | 3 | 1142 | 25 | 71 | 898 | 140 | 1 |

The second build also timed Surf's callbacks during the two TLS
connections. The first and second calls below were timed inside the
Surf wrapper. The remainder subtracts callbacks from their sum.

| Run | First call | Second call | Receive | Send | Sleep and random | Remainder |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 885 | 258 | 90 | 0 | 0 | 1053 |
| 2 | 1033 | 562 | 120 | 1 | 0 | 1474 |
| 3 | 626 | 272 | 90 | 0 | 0 | 808 |

The outer TLS timer includes another 2, 2 and 0 ms respectively.
Receive includes time spent waiting for bytes. The remainder includes
any scheduling delays and cannot be assigned to a specific operation
inside the TLS library. The diagnostic probes recorded durations and
counts only. They were removed after building. These runs establish
neither time to an interactive map nor a speedup between builds.

### Waiting for HTTPS data (#2523)

On anyOS 0.6.7900 (22acbee0c433, x86-64 VM), a guest probe ran
the old and new Surf receive callbacks in sequence against the same
local TCP server. It delayed each of 32 bytes by 3 ms and waited
for an acknowledgement after each byte. Both callbacks received all
bytes in order and returned EOF. Elapsed time fell from 330 to 131 ms
in this single comparison. A separate FIN after 125 ms returned EOF
at 131 and 126 ms. A reset returned an error at 130 and 127 ms.
A silent peer triggered the five-second timeout at 5004 and 5000 ms.

Three fresh Maps runs with diagnostic Surf 0.6.8105 on the same guest
base took 1042, 1156 and 991 ms for the initial document including the
redirect. The TLS intervals were 799, 896 and 735 ms, including 110,
103 and 75 ms in receive callbacks. The callback times overlap the
range seen with 0.6.8104. The live runs do not establish a Maps speedup.

### Signed-out Google start pages (#2523)

Surf 0.6.8253 (9a953092e3), anyOS 0.6.7900 (22acbee0c433), German
page content, 1024 × 768 display and a 900 × 544 content area. Each
address opened in its own fresh guest. Samples are seconds after
launch from Terminal. No form entry, consent choice or sign-in.

| Address | 3 s | 5 s | 20 and 60 s |
| --- | --- | --- | --- |
| accounts.google.com | Blank content | Google sign-in form | Same form |
| mail.google.com | Gmail sign-in form without logo | Logo visible | Same form with logo |
| drive.google.com | Blank content | Drive sign-in form | Same form |
| www.youtube.com | Grey placeholders | Search bar, empty content area | Consent notice over navigation |

All three forms showed the empty email or phone field and the
Weiter button by 5 s. The transient blank areas cleared. The YouTube
consent actions were below the initial viewport. These samples do
not establish whether scrolling reaches them or whether videos load.

### Local callback chain, 2026-12-29 (#2523)

A test program in a clean anyOS 0.6.8685 guest (`5ba6077909d8`) launched
the bundled Surf at `http://127.0.0.1:18942/start`. Two HTTP 302 responses
sent it to these addresses in sequence on the same IPv4 listener.

| Host | Exact request target | Fragment supplied by the redirect |
| --- | --- | --- |
| `127.0.0.1:18942` | `/callback?sample=DemoFirst%2B1&n=2` | `#DemoHashOne` |
| `localhost:18942` | `/callback?sample=DemoSecond%2B2&n=3` | `#DemoHashTwo` |

The listener accepted each expected step once. Both targets retained
the encoded plus and omitted the fragment. The final page displayed
“Both addresses passed” after checking `location.hash` against the second
fragment. The address bar showed only `http://localhost:18942/`.
The guest serial log contained none of the three marker strings
`DemoFirst`, `DemoSecond` or `DemoHash`.

This checks synthetic loopback redirects only. Provider sign-in, history
storage and delivery to a verified app via a custom scheme remain untested
in this run.

### Turnstile test notice and scrolling, 2026-12-29 (#2524)

Two clean anyOS 0.6.8685 guests (`5ba6077909d8`, 1024 × 768, dark
desktop at 200%) ran the bundled Surf with the public test widget on
a local page. Both showed the ready and success callbacks, “Erfolg!”
and a white check mark. The German test notice reached the bottom of
the content area. End and Home left the widget in place, including in
the second run after a click in the white space beside the heading.

In the second run, one wheel step down moved the widget up 30 screen
pixels. At x=17 its visible rows changed from 449–572 to 419–548.
The original 600 × 124 visible pixels matched at the new position.
Six additional rows including the bottom border came into view, with
24 white rows below. Scrolling up restored the initial position.
The test notice still covered the bottom of the green circle.

Headless Chrome 159.0.8154.112 loaded the same local HTML in German,
dark mode, at device scale factor 2. At 512 × 161 CSS pixels, End
changed scrollY from 0 to 12. At 512 × 260 it returned to 0.
The callback succeeded. Chrome showed a narrower notice covering much
of the widget at both heights. The two renders differ, so this comparison
does not attribute the overlap to a particular layout rule. Only the
public test key was used.

### Comparing the test notice across scales (#2524)

Recheck the archived Surf 0.6.8100 desktop captures from the larger
scales test with `python3 tests/browser/widget_geometry.py DIRECTORY`.
The directory contains `verify-{theme}{scale}-{seconds}.png` at 1024 × 768.
Use d/l for dark/light, 2/3 for 150%/200% and 6, 15 and 40 seconds.

At 15 and 40 seconds the two themes gave the same measurements in
screen pixels. Coordinates start at zero. The end of the green span
is exclusive.

| Scale | Green x start | Green width | Green y span | First red border row | White pixels inside green rows |
| --- | ---: | ---: | --- | ---: | ---: |
| 150% | 26 | 45 | 364–403 | 403 | 98 |
| 200% | 34 | 60 | 483–535 | 535 | 168 |

The visible green span ends at the notice in all eight samples. If the
uncovered circle is as tall as it is wide, the difference is 6 screen
pixels at 150% and 8 at 200%, or 4 CSS pixels in both cases. This is
an estimate from color boundaries. It does not identify a CSS rule.
At six seconds the dark 150% capture still showed verification in
progress and had zero white pixels inside green rows. The other three
matched their later samples. White pixel counts alone cannot identify
a check mark or establish a callback.

In the separate 200% dark desktop run with the Home and End fix
(#2714), End moved the green span to [453, 505) and the red border
to row 505. Home restored [483, 535) and row 535. The white count
stayed at 168. Scrolling exposed the lower border of the widget while
preserving the relative position of the notice and circle.

### Comparing the visible widget area at 200% (#2524)

The archived Chrome 159.0.8154.112 reference used a 512 × 161 CSS
viewport at device scale factor 2. Compare its 1024 × 322 capture with
the content area of the Surf guest with #2714 (desktop rows 251 through
572). Within the first 800 screen columns, take the bottom group of
consecutive rows containing nonwhite pixels. Bound those pixels
horizontally. This separates the test area from the text above it.

| Sample | Left | Top in content | Width | Visible height |
| --- | ---: | ---: | ---: | ---: |
| Chrome initial | 16 | 190 | 300 | 65 |
| Chrome End | 16 | 166 | 300 | 65 |
| Chrome tall viewport | 16 | 190 | 300 | 65 |
| Surf initial | 16 | 198 | 600 | 124 |
| Surf End | 16 | 168 | 600 | 130 |

All three Chrome regions have identical RGB pixels. In Surf the first
124 rows after End match the initial region exactly. After scrolling,
Surf's visible region has twice the width and height of Chrome's.
Both begin at x=16. Neither browser's scroll changes the notice within
the common rows.

These bounds describe painted pixels, not the iframe's CSS dimensions.
Chrome's notice fills the visible region, so the same green-circle
measurement cannot be made there. The Surf source initializes
`window.devicePixelRatio` to 1 in `libs/libwebview/src/js/window.rs`.
Desktop scale and the value reported to script need separate measurements
before attributing the difference to scaling.

### Signed-out playback on 29 December 2026 (#771)

In fresh profiles we chose “Alle ablehnen” and observed playback
of the public Stanford commencement address (UF8uR6Z6KLc) in both
browsers. Chrome had already received its first media response before
that choice. Both players later displayed the same German playback
error. Neither run demonstrated 40 seconds of continuous playback.

* In the clean anyOS 0.6.8685 guest (5ba6077909), Surf showed 0:02 on
  the player. The first timed screenshot followed 6.329 seconds later.
  Relative to that screenshot, two different camera views showed the
  speaker at +11 and +21 seconds. The error panel appeared in the
  +31 second sample and was unchanged at +40 and +45 seconds. The AC97 capture held
  1,607,816 stereo frames at 48 kHz (33.50 seconds of samples). The
  recording length alone cannot establish uninterrupted sound or sync.
  The Surf status bar still read “Playing video” on the error screen.
  Surf sets this text when it creates the embedded player. The status
  bar alone cannot establish that frames are advancing.
* On the host, headless Chrome 159.0.8154.112 reported 5.478 seconds
  of media time at the first sample. After 30 seconds it reported
  35.481 seconds, 1,068 video frames and increasing decoded audio
  bytes. Five seconds later the video element reported zero time,
  paused and no data. At 60 seconds the error panel remained visible.
  Chrome reported HTTP 200 on all 14 observed media responses. The
  last ten transfers each measured 145 encoded bytes.

The guest logged 17 media request starts without response status.
Its last nine starts were 3.049 to 3.104 seconds apart. No comparison
of response bodies was made. This failure also occurred outside Surf.
These two signed-out runs do not establish a fixed viewing limit, a
requirement to sign in or the cause of the interruption.
