# Changelog

Downloads and checksums are on the [releases page](https://github.com/brianmayclone/anyos/releases).

## Next version

- Rechecked [Visual Studio Community 2026](docs/wxe/README.md#visual-studio-community-2026) installation and a C# console project. The saved program ran again after reopening the solution. Setup sometimes failed before workload selection, and the IDE still reports an error on exit (#570, #2671).

- WXE can now resume a 32-bit Windows thread when a handler for `RaiseException` restores a saved stack pointer and floating-point registers (#570).

- anyMail keeps older .eml files readable when the local database is unavailable and removes them only after a successful import (#2670).

- anyMail keeps the original folder list available if it cannot import every entry from an older mail index (#2669).

- If the local index rejects a new draft, sent copy or filter copy, anyMail leaves its message number free for another save (#2668).

- Rechecked [Battlefield 2 demo single-player controls](docs/wxe/everyday-apps.md#battlefield-2-demo-single-player-check) and exit through the menu with 32-bit WXE and software VirGL (#2285).

- anyMail updates one saved draft at a time and keeps the editor open if it cannot save the draft in the local index (#2666).

- anyMail keeps a newer draft when another window saves or sends an older version. Saving the older edit creates a separate draft (#2665).

- Mouse Test shows the primary monitor and off-screen positions in the selected language (#2183).

- Windows programs can [copy a local RPC binding](docs/wxe/office.md#local-rpc-checks) and change or free either handle independently (#2662).

- anyMail protects existing local mail when saving a new draft or a sent copy. If the first draft save fails, the message stays open (#2664).

- Rechecked [OpenTTD 16.0 for Windows](docs/wxe/everyday-apps.md#openttd-release-check-on-anyos-068375) with WXE 0.6.8610. The game reopened the saved track after a process restart and after a clean guest shutdown and cold boot. The running simulation showed a local image change near a tree (#1991).

- Terminal keeps enough room for 40 columns and eight rows at the default font size when you shrink the window or reopen a small saved profile (#2261).

- anyMail checks that a local rule copy was saved before removing the original. Existing message data without an index entry is preserved (#2661).

- The Win64 [Open dialog test](docs/wxe/everyday-apps.md#win64-multiple-selection-and-file-contents) checks the path and contents of both selected files and [independent streams after dialog reuse](docs/wxe/everyday-apps.md#win64-streams-after-dialog-reuse) (#1219, #1243).

- In Forger, lava cut off from its source flows downhill without creating extra blocks (#2653).

- anyMail checks all selected messages before a manual move within one account. If a message number is already taken in the destination, the whole selection stays in place (#2657).

- A [Windows keyboard test](docs/wxe/ui.md#caps-lock-and-num-lock-snapshots) found incorrect Caps Lock and Num Lock toggle bits in 32-bit programs even when typing produced the expected input (#1090, #2658). Neither 32-bit nor 64-bit programs reported Scroll Lock messages or toggle changes in a separate test. The native window received the key, but WXE missed its translation (#2659).

- Verified [program folder registry values](docs/wxe/office.md#program-folder-registry-values) in both Windows registry views after importing legacy names with parentheses (#2484).

- Within the same account, anyMail stops a rule move or undo if the destination already contains a message with the same UID (#2654).

- anyMail skips server moves between two names for the same IMAP folder. Rules can still move messages from local Sent and Drafts folders (#2651).

- In Surf, clicking a button gives it focus before the click handler runs. The focus outline follows a new target chosen by the handler (#2652).

- Windows [input queue tests](docs/wxe/ui.md#input-queues-across-process-boundaries) confirmed that WXE permits attachment within one process and rejects it between processes in all four combinations of 32-bit and 64-bit programs (#1110).

- A [Windows clipboard test](tests/compat/windows_clipboard_data.md#opening-the-clipboard-from-a-second-process) showed that a child process could open the clipboard and replace its text while its parent held it in all four combinations of 32-bit and 64-bit programs (#2656). Replacing text after the parent closed the clipboard passed all four cases.

- Surf remembers which radio button had focus when tabbing back into a group with no selection (#2635).

- `anyrc` preserves Unicode in ordinary and raw string literals. Programs can iterate over a borrowed string with `for c in text.chars()` or call `next()` directly (#2564).
- Checked AVX, AVX2 and AVX-512F arithmetic, [registers across thread switches](docs/wxe/kernel-extensions.md#vector-registers-across-thread-switches) and [feature reporting](docs/wxe/kernel-extensions.md#avx-feature-reporting) in 32-bit and 64-bit Windows programs (#1948).

- A [Windows clipboard test](tests/compat/windows_clipboard_data.md#clipboard-ownership-after-a-thread-returns) found that a PE32 worker can leave the clipboard locked in its process after returning (#1115).

- anyMail checks and creates the assigned IMAP folder when a rule copies or moves mail within an account (#2649).

- Added a [Win64 WGL screen check](docs/wxe/ui.md#first-wgl-swap-after-entering-fullscreen) that shows the first fullscreen swap at the old window size with softpipe (#1330).

- A [Windows input test](docs/wxe/ui.md#keyboard-focus-on-attached-threads) found that a second thread on both PE32 and PE32+ can see the active window but read null keyboard focus after attaching its input queue (#1110). A separate test found that typing K into an edit control updated its text while the program saw only key up for the parent window, with or without TranslateMessage (#2650).

- anyMail applies read and star changes together for IMAP rules and stops undoing a rule if the server rejects those changes (#2648).

- anyMail rules retry an IMAP copy only when the server reports a missing folder and the rule allows creating it (#2647).

- In Surf, clicking a checkbox or the label of a checkbox or radio button moves keyboard focus to that control (#2644).

- anyMail waits for IMAP confirmation before treating a message as saved on the server (#2643).

- Clicking a radio button in Surf focuses it before the click handler runs. Arrow keys then move within its group (#2640).

- In Surf, Tab enters a radio group at the selected option. Arrow keys move the selection within that group and skip disabled options (#2635).

- Documented [missing 32-bit OpenGL and GDI pixel format entry points](docs/wxe/ui.md#wgl-symbol-lookup) alongside the successful Win64 lookup (#1175).

- Checked [Media Foundation imports and error returns](docs/wxe/dlls.md#media-foundation-imports) in 32-bit and 64-bit Windows programs (#7).

- anyMail requires confirmation from the IMAP server before reporting a folder change as successful (#2642).

- `anyrc` now points to each invalid fixed array length inside `vec!` separately and highlights the full expression in calculations such as `cap * max` (#2618).

- anyMail stops an IMAP move if copying or marking the messages fails and skips deletion when no messages are selected (#2639).

- Forger leaves an older world untouched if it cannot create or verify the [original backup](tests/graphics/forger.md#legacy-world-backups) before conversion (#2638).

- anyMail no longer treats an interrupted IMAP response as confirmation that a folder opened (#2636).

- Forger leaves [world files with an invalid format or a non-object JSON root](tests/graphics/forger.md#world-format-checks) untouched when opening a save (#2634).

- A [Windows test](docs/wxe/ui.md#independent-windows-after-a-thread-returns) confirmed that a second thread can still repaint its window after the first window owner returns. Both windows closed after an unhandled application exception or division by zero. Tray icons followed their owners in the return and division tests. The surviving icon still responded to clicks (#900).

- Fixed [missing GDI+ text on 32-bit bitmap targets](docs/wxe/dlls.md#gdi-image-text) with both row directions (#2632).

- anyMail now reads every match in long IMAP search results, including message numbers split across buffers (#2633).

- Surf keeps the playback position reported to a page within the known video duration when the last frame arrives late (#2630).

- Compared [GDI+ text in a bitmap and a visible window](docs/wxe/dlls.md#gdi-window-text) in both Windows program widths (#2392).

- anyMail uses complete IMAP folder names when identifying special folders, so Presentations is no longer mistaken for Sent (#2626).

- [Windows file search tests](docs/wxe/dlls.md#crt-write-times-for-exact-names-and-wildcards) found that the 64-bit CRT lost all three time fields for exact names and the write time for wildcard matches (#2629).

- anyMail discards incomplete IMAP messages and closes the connection after an interrupted download (#2625).

- Reproduced [zero creation and access times in Windows directory searches](docs/wxe/steam.md#file-times-in-directory-searches) in both program widths (#2392).

- On x86-64, `anyrc` now accepts run-time lengths in `vec![value; count]` for integers, booleans, characters and fixed arrays of these values up to one machine word. The value is evaluated once even when the count is zero (#2617).

- In Surf, a timer can select text in an already focused single-line input. Typing replaces the selected characters (#2621).

- Checked [WebBrowser text placement and explicit hiding](docs/wxe/dlls.md#clipping-a-local-notice) with and without an explicit host redraw (#2620).

- anyMail now lists folders whose names an IMAP server sends as a separate block of bytes (#2624).

- anyMail reads quoted and unquoted IMAP folder names correctly and discards partial lists when the server reports an error (#2623).

- anyMail distinguishes an empty IMAP search from a failed search and ignores server comments when opening folders (#2622).

- anyMail keeps IMAP headers with the right message when a server sends flags separately or lists the message number after the headers. It discards results from failed header downloads (#2619).

- Fixed [WebBrowser drawing and hit testing outside the clip rectangle](docs/wxe/dlls.md#webbrowser-clipping) in both Windows program widths (#2620).

- In Surf, typing into a prefilled text field after a scripted focus change respects the cursor or range set by the page (#2614).

- Checked [32-bit Direct3D 11 and WMVCore](docs/wxe/directx.md#pe32-system-graphics-and-wmvcore) separately. Graphics passed and the media library failed to load (#2377).

- anyMail keeps IMAP response lines out of downloaded messages and rejects failed or missing downloads (#2615).

- anyMail corrects attachment indicators when opening a message or running filters downloads its full content over IMAP (#2613).

- MXE supplies UTC time zone data when the system file is missing. calibre 9.21.0 reached its setup wizard in an offline ARM64 test.

- MXE now stores the image visibility preference of macOS menu items. Thunderbird 162.0 reached account setup in an offline ARM64 test.

- A [Windows scatter read test](docs/wxe/steam.md#scatter-reads-into-a-large-section) verified writes to previously untouched pages at the end of a 1,663 MiB shared section on PE32 and PE32+ (#2454).

- Fixed a [software rendering crash](tests/graphics/shader-pages.md) when Forger started a scene with a large shader (#2611).

- On x86-64, `core::ptr::read_volatile` now reads small integers at their declared width. Rust programs can use `to_le_bytes` on integers up to 64 bits wide.

- anyMail updates the attachment indicator when it downloads a complete message during mailbox synchronization (#2612).

- Surf keeps the first typed character when a keydown handler moves focus into a text field. Cancelling keydown, keypress or beforeinput prevents insertion (#2604).

- HTML mail previews count characters and skip page titles, style sheets, scripts and comments (#2610).

- anyMail now shows a preview in the message list for newly downloaded HTML-only emails (#2610).

- LXE supports X11 SetDashes and draws dashed zero-width lines, segments and rectangles (#2608).

- Compared two retry strategies in the [executable path truncation checks](docs/wxe/dlls.md#truncated-executable-paths) for both Windows program widths (#2605).

- Windows programs that keep a display DC open can now [show their drawing during message retrieval](docs/wxe/dlls.md#retained-window-dc-and-bitblt) without calling GdiFlush after each copy (#2609).

- anyMail shows an attachment indicator for mixed messages and explicit attachments when downloading only IMAP headers (#2606).

- anyMail keeps reply links in the local draft list when you save a message (#2602).

- anyMail generates fresh message IDs after a restart so unrelated emails are less likely to share a conversation (#2601).

- In Surf, Enter activates focused links and buttons. Space activates a button on release. The focus indicator follows keyboard handlers that move focus (#2595, #2596).

- A [Windows file information test](docs/wxe/steam.md#file-information-lookups) verified the documented function names and file resizing on PE32 and PE32+ (#2454).

- anyMail keeps separate conversations with matching subjects apart when replies link back through References. Case changes such as ẞ to ß no longer count as reply prefixes (#2600).

- [ClassiCube and The Powder Toy](docs/wxe/everyday-apps.md#offline-win64-games-on-anyos-068213) reloaded saved games after restarting under WXE. ClassiCube used `--singleplayer` in that test. With WXE 0.6.8378 its [launcher](docs/wxe/everyday-apps.md#classicube-launcher-on-anyos-068375) started single-player after we declined the download (#1406, #2584, #2609).

- When saving several attachments, anyMail numbers the remaining files if their names are already taken (#2598).

- anyMail keeps empty attachments and files with a Content-ID when you forward a message, reopen a draft or choose Edit as New (#2597).

- 32-bit and 64-bit Windows programs can retrieve [WinMM audio output error descriptions](docs/wxe/dlls.md#winmm-output-error-messages) in ANSI and Unicode buffers (#2594).

- Reopened anyMail replies keep their conversation and sender alias if the alias is still configured for that account (#2593).

- anyMail updates the original local draft when you reopen it. Switching accounts keeps drafts with the same number separate (#2592).

- Win64 programs can register and remove [private font files](docs/wxe/dlls.md#private-font-files-by-architecture) and read the selected family with `GetFontData` (#2588).

- anyMail avoids repeating Re: and Fwd: when the original subject uses different capitalization (#2590).

- anyMail keeps names such as “Müller, Anna” together as one recipient when reopening a message (#2589).

- In Surf, Tab and Shift+Tab move between page links, buttons and text fields. At either end, focus returns to the address bar (#2575).

- [OpenTTD 16.0 for Windows](docs/wxe/everyday-apps.md#openttd-save-and-reload) reopened saved maps with sprite fonts on anyOS 0.6.7900 after both a game restart and a guest shutdown and cold boot (#1991). With [private font file support](docs/wxe/everyday-apps.md#openttd-startup-with-private-font-files), we also built track and reloaded it after restarting the game with default font settings (#2588).

- anyMail lists each address once when you choose Reply All (#2587).

- A [window creation test](docs/wxe/dlls.md#child-windows-across-threads) isolates two PE32 failures when the parent belongs to another thread. All four PE32+ cases passed (#2452).
- anyMail keeps message text and attachments intact when parts use different encodings or a separator ends with spaces or tabs (#2586).

- anyMail now offers the file for saving when a message consists of a single attachment (#2585).

- anyMail keeps accented letters and semicolons in attachment names when reopening a message (#2583).

- Device Manager offers a one-boot Wi-Fi test for two Intel 7F70 boards with a matching SO-GF radio. The test has only run in a model (#1898).

- The [Win64 fullscreen and resize checks](docs/wxe/dlls.md#wxe-regression-checks-for-the-thread-local-error-change) passed with the published Direct3D 11 and Vulkan packages on VGA (#2437, #2446).

- [Endless Sky 0.11.4 for Windows](docs/wxe/everyday-apps.md#restart-comparison-on-anyos-068213) reached its menu on all 20 restarts under WXE on anyOS 0.6.8213. The earlier setup reported a directory error on 3 of 20 restarts (#2561).

- Intel Wi-Fi detection now excludes AX411 radios that share a controller ID with the AX211 (#2577).

- ARM64 macOS apps can now recognize the bundled shell and command-line tools as executable in new and synchronized system images.

- In Surf, right and middle clicks no longer activate page buttons. Pressing another mouse button during a left click cancels the gesture (#2570).

- Scrolling over a canvas with a wheel handler no longer sends an extra mouse press. Buffered mouse events keep their own coordinates, button state and wheel direction (#2568).

- The [print service](tests/services/spoold.md) checks less often after two idle seconds and keeps short intervals for uploads and printing (#2532).

- The [LXE service](tests/services/lxed.md) checks less often when idle and keeps its one-second maintenance schedule (#2532).

- The keyring service [checks less often](tests/services/keyringd.md) after two seconds without requests. It resumes checking every 2 ms after handling a request (#2532).

- If the configuration service starts late, the desktop checks the saved display scale once more before login (#2565).

- In [offline tests of Back to the Future](docs/wxe/steam.md#back-to-the-future-offline), episodes 3 and 4 responded to mouse and keyboard input in Hill Valley and the waiting room. In episode 5, clicking a reply advanced the dialogue. Episodes 1 and 2 showed menus in earlier runs. With updated graphics packages we traced the 694×411 windows to Steam and could not confirm a game menu (#1175, #2358).

- Android setup logs a failed archive check and reads that part once more. Setup continues only if the new copy has the expected length and checksum (#2558).

- Surf on x86-64 now wakes when HTTPS data arrives instead of polling every 10 ms (#2523).

- Paint opens the image passed at startup, including paths with spaces and umlauts (#2412).

- A new [Notepad++ test](docs/wxe/portable-apps.md#notepad-converter) verifies that the bundled Converter saves text as hexadecimal and converts it back after an application restart under WXE (#786).

- The [Windows fullscreen test](docs/wxe/directx.md#fullscreen-mode-changes) now requests a display mode change when creating and resizing the swap chain (#2437).

- 32-bit Windows programs can now use [GetDateFormatEx and GetTimeFormatEx](docs/wxe/dlls.md#date-and-time-formatting-by-architecture) to format dates and times by locale name (#2579).

- 32-bit Windows programs can now [search directories](docs/wxe/dlls.md#crt-search-exports-by-architecture) with the narrow and wide CRT `64` and `64i32` functions through direct imports or dynamic lookup (#2578).

- [Win64 file searches](docs/wxe/dlls.md#win64-search-handles-after-close) now preserve `EINVAL` when advancing a closed or invalid search handle. Normal search end still reports `ENOENT`. Tests cover the CRT API sets and direct UCRT and MSVCRT imports (#2574).

- [Win64 file searches](docs/wxe/dlls.md#two-threads-and-directory-search-errors) now set `ENOENT` when no file matches or a search ends. Each Win64 thread has its own `errno` (#2562). A [two-thread test](docs/wxe/dlls.md#math-errors-during-a-win64-file-search) checks that a math error in one thread leaves a file search in the other unaffected.

- Device Manager can schedule or cancel [one i915 test boot](tests/graphics/i915-trial.md) on x86-64 with a single Intel display function 8086:9B41 at function 0. Only the model has been tested (#2555).

- On AMD notebooks with an AMDI0019 touchpad bus, anyOS now waits for firmware permission before reading or restoring controller settings (#22, #1858).

- The [SumatraPDF test](docs/wxe/portable-apps.md#repeat-the-sumatrapdf-test) now checks toolbar zoom on a generated PDF in WXE (#736).

- Finder can exchange files with other programs through local file URI lists. Only a cut in the same Finder window can move files, and replacing the clipboard cancels that cut (#2557).

- Surf updates inline SVG strokes and opacity during CSS animations on the main page and inside frames (#2524).

- The [Arma 2 report](docs/wxe/steam.md#arma-2-offline) now distinguishes a repeated offline launch failure from the earlier memory error. The game read address zero at the same instruction with both Direct3D 9 settings (#2454). The fault recurred after updating the Direct3D 11, Direct3D 12 and Vulkan packages.

- The [Age of Empires II HD test report](docs/wxe/steam.md#age-of-empires-ii-hd-offline) distinguishes the earlier Steam library match from offline launches without a confirmed menu. A corrected count recovered Direct3D 9 measurements without process IDs (#2392).

- The [Win64 Open dialog test](tests/compat/windows_apps.md) now checks the Text filter, selection of two files and stream access to the original single selection (#1219, #1243).

- In testing builds with Synaptics PS/2 support enabled, a palm no longer triggers a tap or moves the pointer as the hand lifts (#2034).

- In Surf, choose **File → Print…** or press **Ctrl+P** to print a web page or save selected pages as a PDF. Print styles and page breaks apply to the output while the browser keeps its screen layout.

- Apps using libprint can now tell when the print dialog and local file handling finish, including when you cancel or close the owner window.

- After you free disk space and try opening an Android app again, anyOS shows setup progress while it waits to retry instead of repeating the old space warning (#2554).

- The [32-bit Vulkan driver](tests/graphics/wxe-d3d12.md#pe32-adapter-lookup) no longer looks up a Windows adapter function available only to 64-bit programs (#2446, #2339).

- Windows programs can now exchange [file lists](tests/compat/windows_clipboard_data.md#file-lists-on-anyos-068108) with the anyOS clipboard in both directions. The transfer supports paths on drive C and respects clipboard restrictions. Bitmaps still stay in the original process (#2522).

- The anyMail toolbar now shows Get Mail, New Message, Reply and More. The Message menu also offers Reply All, Forward, Move to Archive and Delete.

- Device Manager can show the temperature of NVMe drives under Sensors. It checks once more in the background for drives that reply late (#2551).

- **Endless Sky 0.11.4 for Windows reaches the main menu.** The 64-bit C runtime now supplies the full command line requested at startup (#2538).

- `dmesg` retries short writes so that pipes and redirected files receive the full kernel log (#2545).

- 64-bit Windows programs using [Direct3D 12](docs/wxe/directx.md#direct3d-12-for-pe32) can use Venus in a VM and fall back to CPU rendering. Matching a specific DXGI adapter remains unverified (#2339, #2446).

- Windows programs can share large memory regions and use physical pages as needed. In a [4 GiB guest test](docs/wxe/section-pressure.md), the desktop stayed responsive when the program ran out of memory and terminated (#2542).

- Opening the menu with Ctrl and the left mouse button no longer closes xterm in LXE.

- The Linux clock xclock now runs in analog and digital mode. LXE answers X11 requests for font names and metrics together.

- Device Manager can now list notebook fans whose firmware supplies the standard ACPI fan ID as a compatible ID. Cooling remains under firmware control (#1135, #1030).

- **I²C touchpads** can now start on more than one controller. A device that fails to answer no longer prevents another touchpad from starting (#22, #1858).

- Windows programs can close their own console and open another without the old terminal ending the program (#2543).

- **64-bit Windows programs can change the screen resolution.** WXE also supports raw keyboard input in more 32-bit games. The [game test report](docs/wxe/everyday-apps.md#steam-game-checks-on-28-december-2026) describes earlier runs of Battlefield Bad Company 2 and Slaps And Beans on development builds.

- **You can install Android apps from the Store or a local APK.** AXE uses Android 14 built from source. Apps can play and record AAC audio. Opening an Android app from the Store now uses the same permissions as opening it from Finder. Camera and audio input require separate approval. Apps that need Android WebView still have [limitations](docs/axe/apps.md#known-limits).

- **Android updates resume after an interruption.** If the unpacked files have a version marker but lack the launcher, anyOS unpacks them again. If there is too little space for both versions, the old files stay in place and anyOS reports how much space to free.

- In anyMail, changing folders clears the previous selection and preview. Delete follows the marked messages. Mail menus group destructive actions at the bottom. At higher display scales, anyMail keeps message text visible and lets you select attachments from a menu in short previews.

- The [Windows compatibility list](docs/wxe/everyday-apps.md#slaps-and-beans-2) now covers **Slaps And Beans 2**. The offline test covered switching characters, fighting by the water and replaying the opening scene after a restart. Another launch showed only a corner of the menu.

- Linux users can start [Bubblewrap](https://github.com/brianmayclone/anyos/issues/2481) with an empty root (`--tmpfs /`). In a private user namespace, LXE can mount a temporary file system over an existing mount when there are no other mounts below it.

- [Mines for Windows](docs/wxe/everyday-apps.md#additional-applications-and-games) restored the uncovered cells and a flag after saving, restarting and loading under WXE (#2550).

- [Fifteen](docs/wxe/everyday-apps.md#additional-applications-and-games) for Windows ran under WXE in an offline VM. Reloading a saved puzzle after restarting the game preserved undo and redo (#2547).

- The kernel records the connecting process and user before sending the first TCP packet for a Linux IPv4 connection (#2258).

- On x86-64, `dmesg` shows how often each processor wakes from idle, which interrupt was observed first and how long the processor waited. Search for `idle cpu=`.

- In Forger, the map leaves room for campaign tasks and their completion messages. Close the map to read the conversation and choose an answer.

- **anyMail leaves more space for writing.** Click To or press Ctrl+Shift+C to show Cc and Bcc. Addresses already entered stay visible. Formatting appears on request, and the Message menu contains the signature, receipt and security options. The subject becomes the window title.

- Autocomplete fields now highlight text selected with the keyboard, including the visible part of a long address.

- Fixed a race in the [WXE message loop test](docs/wxe/waiting.md#tests) that could signal an extra event and report a false timeout failure (#2354).

- Long suggestions stay inside autocomplete fields. Widening the field or shortening the text brings the start back into view when it fits.

- `mxe uninstall` now reports when it removed an app but could not update its file associations.

- **Print and page setup dialogs** now report cancellation if they cannot open or the window that opened them closes. Other windows can keep their own dialogs open.

- **Word for Windows now lists nine font families.** In a scripted test, Word used JetBrains Mono NL for Courier New and kept the columns aligned in the PDF. PowerPoint still left text out of exported PDFs.

- Added Realtek RTL8852BE and RTL8852CE PCIe driver sources and offline firmware checks. Automatic driver selection stays unchanged (#1898, #1867).

- **Menu bars and context menus use the same symbols for frequent commands** such as Open, Save and Delete. Less common commands stay plain, with their labels lined up. Programs built with the updated menu bar keep their symbols when they use a different language from the desktop. Open menus now cover the text and selections underneath.
- The [app list](docs/app-compatibility.md) and the guides now show the 0.6 status of the compatibility layers. LXE is a release candidate. WXE, AXE and MXE are in beta.

- The macOS installer no longer adds a second period when you cancel administrator approval.

- The battery indicator reads the remaining charge when the firmware names a value in its reply.

- Surf can open a second tab when you click a web button. The two pages can exchange messages and the new tab can close itself. A local test app received a redirect through the browser. Signing in to an account is still unverified.
- Surf now applies page colors and visibility rules to SVG drawings inside embedded pages. This removes stray black dots in the public Turnstile test widget.
- Embedded pages in Surf now receive the end events for CSS animations and transitions even after their last timer has fired.

- **The App Store now offers Logseq 2.0.4 for macOS.** You can write journal entries and read them again after reopening the app.

- **Markdown Viewer** leaves room for headings, tables, quotes and code blocks when you narrow the window or return from the source view.

- **Rain fills new trenches in Forger.** A roof keeps a hole dry. Sand lets water through faster than clay. Dig an outlet to drain a trench. Existing excavations stay as they were when you load an older world.

- **Forger keeps pond reflections at the right height** when a nearby river rises. You can also see the river's reflection from below the rim of a higher basin. The railway tour now starts with the train in view.

- Device Manager can try a built-in Intel Wi-Fi driver or a Realtek RTL8852BE (B852) or RTL8852CE (C852) driver for one start. The previous driver selection stays in place for later starts.

- **anyMail replies from the account that received the message.** In the combined inbox, two accounts could use the same message number. The preview and replies now follow the selected message, including in tabs and separate windows. The search count also includes matches in the message body.

- A [host test](docs/mediatek-wlan.md) checks firmware files for MediaTek MT7921, MT7922 and MT7925 Wi-Fi adapters. It does not enable these adapters in anyOS.

- **Rust programs built with `acargo` can print signed 32-bit integers with `itoa` 1.0.19.** The compiler now reserves space for private fields across library boundaries. Previously the program could crash or print empty lines.
- When the target type is known, `acargo` supports `.into()` from booleans or smaller unsigned integers to `u8`, `u16`, `u32` and `u64`.
- Rust programs built with `acargo` can use `bool::then` to call a function or closure only when the condition is true.
- Rust programs built with `acargo` can use `checked_shl` and `checked_shr` on integers up to 64 bits, and `then_some` on booleans. Signed integers up to 64 bits also support `saturating_add_unsigned`, which caps the sum at the signed maximum.
- Rust programs built with `acargo` can use `isqrt` on integers up to 64 bits. It rounds down. On x86-64, negative inputs terminate the program with SIGILL without calling a Rust panic handler.
- Rust programs built with `acargo` can use `char::encode_utf8` to write a character into a caller-provided buffer. On x86-64 a short buffer terminates the program with SIGILL before writing.
- Rust programs built with `acargo` can call `char::to_lowercase` directly or pass it as a function argument. Calling `next()` yields Unicode 17.0.0 lowercase characters. Iteration with `chars().flat_map(...)` remains unreliable.
- On x86-64, Rust programs built with `acargo` can query CPU features by leaf and subleaf through `core::arch::x86_64::__cpuid_count`.
- Rust programs built with `acargo` can construct and match unit and tuple enum variants through aliases such as `use State::Count as Total`. The compiler rejects patterns from a different known enum even when the variant names match.
- Rust programs can use `if` to choose between two safe, non-generic free functions with identical signatures and the default Rust calling convention.

- The Rust compiler resolves qualified return types such as `core::fmt::Result` even when a local alias has the same name and the defining module appears later.

- **The Rust compiler reports unknown methods on integers, characters and booleans** even when the program ignores the result. It recognises both `rest @ ..` and `ref rest @ ..` in slice patterns and checks known array lengths through nested references.

## 0.6.7867 (2026-12-28)

Focus: Optimize. More Windows programs, drivers, and corrections for security ([how releases follow each other](docs/releases.md)).

- **The menus of translated Windows programs are complete.** In Notepad++ in German, for example, each menu had only its own title in it, and the commands stayed English. Ticks and greyed-out commands in submenus are shown too.
- **The start menu offers the test of the AMD driver again** (*AMD 3D driver test*, computers with UEFI). The driver was in the last version, but its entry was missing. It counts for one start only. The driver has not run on a real AMD card yet, and programs of anyOS do not draw in 3D with it.
- **Drivers for Intel (i915) and NVIDIA (nouveau) graphics are in the system, switched off.** The start menu offers a test of the Intel driver for one start (*Intel 3D driver test*). Nothing loads the NVIDIA driver yet: it has not run on a real card, and its firmware is not included.
- **Notebooks save more energy on battery.** With the profile `Balanced`, newer Intel and AMD processors now raise their clock more carefully while the power adapter is disconnected. This is a first step: anyOS still uses clearly more energy than Windows or Linux when the computer has nothing to do.
- vi no longer loses what is typed right after Escape, such as `:wq`.
- **GIMP 3.2.8 for Windows can be installed and used.** It paints, and saves and opens its own XCF files. Export to PNG and JPEG does not work yet.
- **The setup of Git for Windows works.** The installed `git` creates repositories and commits files. Git Bash does not start yet.
- **32-bit Windows programs can place and turn off text input** with an input method, as 64-bit programs could before.
- **Mac programs with translations appear in the language of the desktop.** Many of them were always in English, and some in a language nobody had chosen.
- **FileZilla for Windows starts.** The portable version can filter files in a local folder.
- **Logseq for the Mac no longer ends while you type.** It asked for a check of the spelling that anyOS did not know.
- **Protected parts of a Mac program reach a helper of the same program on this computer.** Services of other programs stay out of reach for them.
- **Windows programs show their own icon in the Dock** also when their window names none, and 64-bit programs also when they set it later. They had a general picture until now. Their name is there too, also if another program started them.
- **Accounts on one computer cannot change each other's temporary files.** What a program leaves in `/tmp` can only be changed, renamed or deleted by the account that it belongs to. The history of notifications, reports of crashed programs and opened attachments of anyMail can only be read by their account. `sstore` keeps its values for each account.
- **anyOS Studio: your apps can still be built after an update of anyOS.** Each version of anyOS now says itself which libraries apps need. Studio adapts existing projects at the next build, unless you changed that part of the Makefile yourself.
- **A program ends when nobody reads its output any more**, as in `yes | head`. It went on unseen and used a whole processor.
- **Errors that go to a file have no colors or progress bars in them**, also when the program is part of a pipeline.
- **Device Manager shows the real name of NVIDIA graphics cards**, from the GeForce GTX 950 to the RTX 50 series, and the size of their memory where the driver can read it. The first sign-in shows the name, too. Almost all of them were just called "NVIDIA GeForce".
- **More 32-bit Windows games and programs start**, among them those with SDL 2. Copying pictures, icons and mouse pointers was missing for them.
- **anySonar keeps one list of favorites for all of its target fields**, up to 72. Each field offers those it can use, and earlier favorites are taken over. The subnet calculator, the certificate check, the LAN speed test and the search for network drives have favorites and a history as well. Closing the window no longer empties the saved inputs.
- **The installer works completely without a mouse or touchpad.** Alt and the underlined letter open a menu, such as Alt+T for `Tools`. The arrow keys and Enter choose an entry, and Escape closes the page or window it opened. F10 still opens the menu bar in every program.
- **Page Up, Page Down, Ctrl+Home and Ctrl+End work in all text areas**, for example in the startup log of the installer.
- **Touchpads get more time and a second try to wake up**, and empty messages, as those of ELAN send them, no longer stop the start. The touchpad of a Lenovo LOQ 16IRH8 works with it.
- **More touchpads of ELAN work.** Their setting for the mode has two bytes, and anyOS rejected the whole touchpad for that. If a touchpad describes itself in a way that anyOS does not know, the startup log now contains this description. Checked with the descriptions of three ELAN models, not yet with a touchpad itself.
- **Touchpads behave more as under Linux.** The right one of two separate buttons now makes a right click, the left one no longer does. A touchpad that does not confirm its reset or refuses a setting is used all the same, and one whose interrupt does not work is asked regularly instead. The pointer no longer jumps if the touchpad does not report that a finger was lifted. Checked with the descriptions of twelve touchpads from the tests of Linux, not yet on a notebook.
- **Sound may now work on more notebooks with Intel chipsets**, such as the Lenovo LOQ 16IRH8. Some firmware leaves the sound controller asleep, switched off or without an address, and anyOS gave up on it without a message. It now sets the controller up itself, and the system log names the step that fails. Checked with models and in a virtual machine, not yet on such a notebook.
- **Device Manager names the graphics, sound and Wi-Fi devices of the Lenovo LOQ 16IRH8**, also when no driver uses them.
- **Updates tidy up.** Programs and files that earlier versions had installed and that no longer belong to anyOS are removed once, after the first start of the new version. Files that somebody changed stay and are named in the system log.
- `tar` takes its options without a dash, too: `tar xzf archive.tar.gz`.
- **Programs start when their path contains `.` or `..`**, such as `../tool` or `/System/bin/../bin/ls`. The Terminal said that it could not start them.
- `npm install` returns an error to scripts when a package could not be installed.
- **Forger has a command line.** `/` opens it, in every world: `/time`, `/weather`, `/tp` and `/give` change the game, `/who`, `/kick`, `/ban` and others look after a game with several players. It suggests what fits while you type. In a game with others only the host may use it, and players the host trusts with `/trust`. All players of a game need this version.
- Surf: placeholders like "[[tooltip]]" no longer appear on pages that build
  their parts from templates, for example YouTube's result pages.
- Surf: large uploads over a plain HTTP connection arrive completely, even if
  the other side is slow.
- **Surf: websites keep their larger data when you close Surf.** What a page
  stores in its database (IndexedDB) used to be gone with the page. Deleting
  the website data in the settings deletes it as well.
- **File dialogs of Windows programs offer the file types of the program.** You choose under `File type` in which format a file is saved, and the name gets the right ending. Windows programs that open several files at once can do so.
- **More Windows programs find the functions they need**, among them those for links, embedded objects, web addresses and stored properties. 32-bit programs can use five more system libraries.
- **A Windows service that crashes starts again** if its settings ask for that, after the pause they name. After the first installation of such a service this works from the next restart of anyOS.
- **`wxe schtasks` in the Terminal understands Windows paths with a backslash.**
- **A deleted file with a long name does not come back damaged after a power failure.** Before, half of its name could remain. Parts of deleted names can now stay in the folder instead. They do no harm, but a check of the disk on Linux (`fsck.exfat`) can report them as `unknown entry type 0xc1`.
- **Connections do not end too early.** On computers with several processors, a rare coincidence made the network take a new connection for an expired one.
- **One user cannot take the 3D graphics away from the others.** Programs of one user could use up all places, so that nobody else could draw. A program that closes its 3D graphics while something is still running no longer waits up to five seconds.
- Programs with several threads: a thread that started while another one asked for memory could get memory that was in use already.
- **A USB device that does not answer no longer disturbs others.** anyOS switches its socket off until it is plugged in again. A USB controller that no longer reacts is switched off safely, so that it cannot write into memory of other programs.
- **USB 1 and USB 2 sockets ask new devices in the same order as Windows**, as the USB 3 sockets already do. Some devices only answer when they are asked this way. Tested with emulated devices.
- **A USB socket whose device needs longer to start is tried again.** Three failed attempts to reset the socket ended the search until the device was unplugged. Now anyOS tries again every five seconds.
- **Network cables on Intel adapters (I217, I218, I219) with remote management:** anyOS now waits when the management of the computer is using the adapter, instead of giving up the setting. Tested with a model of the adapter.
- **Network cables on Realtek adapters (RTL8168, RTL8111):** newer adapters announce received data with a message of their own and no longer depend on an interrupt line that the firmware has to describe correctly. The system log tells when an adapter takes too long to start. Tested with a model of the adapter, not yet with a real one.
- **Network cables on Intel adapters I210, I211, I225 and I226**, as on many boards for desktop computers: anyOS now waits until the adapter is ready, negotiates the speed with the other side and lets it announce received data with a message of its own. The older 82576 works as well. Tested in a virtual machine with the 82576, not yet with a real adapter.
- **The system log says how much power a notebook takes from its battery:** charge, capacity when new, use and voltage at the start and each minute without mains power, after five minutes also the average. This helps to find out why a battery empties too soon.
- **Device Manager says what every device is.** Devices without a model name are called by their maker and purpose, such as "Intel USB 3 controller (xHCI)", instead of "PCI" and a number, and graphics cards with a driver of their own no longer appear as "Driver module". Parts of the chipset that need no driver are no longer listed as a problem, and the search for drivers leaves them out, also the Management Engine of Intel computers.
- **Diff compares large files that have little in common.** The memory and time it needs now have a limit. Before, two files with some thousand different lines could need more memory than the computer has.
- **Escape no longer closes a Finder window.** It only ends renaming.
- **The overview of windows and their keys (Ctrl+Escape) fits on small and strongly enlarged screens.** Its title now appears in the language of the user.
- **Selecting several rows of a table with Shift starts at the right row.** After a program had cleared or changed the selection, the range still began at a row clicked before.
- **`awk` understands programs with text in quotes, such as `awk '{ print $1, "km" }'`.** It read everything after the first quote as text. Programs can also come from a file with `-f`. `strings` and `dd` accept file names with spaces.
- Surf: round corners look right in more places: quarter circles, tabs that are
  round only at the top, and pictures inside a frame with round corners.
- Surf: websites that change their look with a script work better: style sheets
  can be switched off, and single CSS rules can be changed.
- **Setups made with older versions of Inno Setup start again**, for example those of Double Commander and PeaZip. They had stopped with an "Application Error".
- **Two reasons why Windows programs made with Lazarus crashed are gone.** Double Commander and PeaZip still do not open their main window.
- **qBittorrent and Everything work.** The [list of programs](docs/app-compatibility.md) says what was tried.
- **The start menu has “Without added drivers”.** Choose it if anyOS no longer starts because of a driver that you installed yourself. On low screens all entries fit now.
- Surf: borders are right in more places. On Wikipedia a wrong frame stood
  around one of the search results, and disabled arrows were black.
- Surf: borders without a colour of their own have the colour of the text, for
  example on buttons. Lines and borders with depth have the right shades.
- **Linux programs of the administrator run as a user of their own.** The first start after the update prepares their folder once, which can take a moment. If several people have accounts on your computer, please look through this folder once, including the hidden files, and remove what you do not recognize: `/System/var/lxe/rootfs/home/lxe-0`.
- **Mac programs keep their settings apart from other accounts.** The folders with their settings, and what is being installed, are now closed to other accounts on the same computer. Restart the computer after the update. The first start of a Mac program may say that other accounts could open these folders. That only means that they were not closed before, not that somebody did it. If your computer has several accounts, administrators who used Mac programs should look through `/Users/root/Library` once and remove what they do not know. Files of other accounts are moved to `/Users/root/From other accounts` at the next start of a Mac program.
- **The translated code of Mac programs for Apple silicon is sealed.** anyOS keeps it on the disk, so that the next start is faster, and now seals it with a key from the keyring of your account. Code that somebody changed is not used. The first start of each program after the update takes longer.
- **Archives, packages and repositories are unpacked more strictly.** `tar`, `unzip`, `git`, `npm`, `acargo` and Backup & Restore refuse entries with invalid names, say which ones, and return an error. `npm install -g` no longer replaces commands of others.
- **Apps whose name contains spaces or other special characters keep their passwords.** They move to a safer place when the app is started for the first time. If two installed apps have almost the same name, such as "My App" and "My_App", nobody can tell whose password it is. Then the app asks for it once more.
- **anyOS Studio lets only you reach the debuggers for Java, Node.js and Python.** Servers in a program that you debug are now reachable only from your own computer.
- **anyOS Studio keeps its temporary files where other accounts cannot change them.**
- **`dbgserver` and virtual machines take GDB only from your own user on this computer.** `--port` and `debug=PORT` no longer work from another computer. GDB in the Linux environment can use `--sibling-socket` or `debug=/PATH`.
- **The settings for FTP and VNC and the Web Manager ask once whether they may use the network.** The servers that you switch on there work with the rights of these programs. Servers that already start with the computer go on without a question.
- **The settings for FTP and VNC and the Web Manager show whether their server can really be reached.** Until now they said "active" even if another program already used the port. FTP and VNC now name this as the likely reason.

## 0.5.7570 (2026-12-28)

Focus: Stabilize. Network, USB and the start on real computers ([how releases follow each other](docs/releases.md)).

- **Network cables on Realtek adapters (RTL8168, RTL8111):** anyOS now takes the adapter over from the firmware completely and sets its buffers and flow control. Without that an adapter could receive an address and then stay silent. Tested with a model of the adapter, not yet with a real one.
- **Windows drivers, such as those for Wi-Fi, start on more computers:** Some firmware leaves its memory protection for devices switched on. anyOS now switches it off in an orderly way instead of refusing the driver, and Device Manager names the exact reason if something is still in the way.
- **Network cables on Intel adapters (I217, I218, I219):** anyOS refused an adapter that the firmware had left running, for example after an attempt to start over the network, or that offers remote management (Intel AMT), as in many business computers. It now takes such an adapter over as Linux does. This was checked on a real computer with an I219.
- **The computer answers over the network at once, also while nothing is going on.** With some adapters, such as Intel I219, a frame that arrived waited until a program on the computer used the network. On a real computer a ping from outside took up to 15 seconds.
- **A failing SATA drive is noticed.** If the first drive reported a device fault, anyOS took what it was writing for saved. Now programs get an error.
- Computers without UEFI can start anyOS from a drive that is not the first one.
- **Networks that consist of one address work**, as many rented servers have them. Until now anyOS sent no questions to the name server there, so that no web page opened.
- The system log now also contains what the kernel printed before the log service started.

- **A second screen shows everything at once.** Typed text, the blinking text cursor and other changes in a window on the second screen appeared only when something changed on the first one. The second screen now also draws only what changed instead of the whole picture.
- **The mouse pointer changes its shape on the second screen, too**, for example at the edge of a window. The new shape went to the first screen.
- **Menus, lists and dialogs open on the screen of their window.** With two screens they opened on the first one.
- **The menu of text fields speaks your language.** Cut, Copy, Paste and Select All were always in English.
- **3D graphics stay available after many programs have used them.** A program that had closed its 3D graphics kept a place until it ended. After 64 such programs no other one could draw.
- **Programs that draw with Vulkan no longer stop now and then** in a virtual machine with a graphics card. The program and the graphics card could wait for each other.
- **64-bit Windows games with Direct3D 11 use the graphics card** in a virtual machine whose card offers Vulkan. Until now the processor drew them. Without such a card, or if the card cannot do what a game needs, everything works as before on the processor. Direct3D 12 still uses the processor.
- **Windows programs can list the registry key with the program folders again.** Two entries in it had wrong names, so that setup and update programs could stop there. Existing systems are corrected.
- **Windows programs learn when the drive is full.** Writing and copying report a full drive instead of an unclear error, so that setup programs can say what is missing.
- **USB devices are addressed in the same order as on Windows.** Some devices only answer when they are asked this way. The installer keeps looking for its USB stick, and if it still does not find it, its message names the step that failed. Whether this helps on the computers where the stick was not found is not confirmed yet.
- **Remote Driver Assistance shows at the end which devices work.** The list stays until you confirm it, also after a restart. If the connection is lost, you can choose a wireless network in the same window. Its name and password stay on your computer.
- **Microsoft Excel can open workbooks through its Browse button.** Before, it stopped responding. Creating a blank workbook still does nothing without a signed-in account.
- **File dialogs understand a typed folder or path.** A folder opens, a full path is used as it is, and a folder that does not exist gives a message instead of a file in the wrong place.
- **32-bit and 64-bit Windows programs see the same system settings in the registry**, as on Windows. What 32-bit programs stored there earlier is taken over once. If you go back to an older version of anyOS, its 32-bit programs see their settings from before the update, but not what changed since.
- **Windows programs in the Terminal can react to Ctrl+C and to the closing window**, for example to finish and save. Without that they end, as on Windows.
- **App Store:** KDevelop, GNOME Builder and VLC for Linux are marked as tested. With the two development environments the App Store also installs the compiler and the tools they need to build a project.
- **Planned tasks (`crontab`) get all of their arguments and start at the next minute.** Before, the first argument was lost, and new tasks waited up to five minutes. `crontab -e` opens the list of tasks instead of an empty file. `crontab -r` and a new list really remove the earlier tasks.
- **`acargo` can load crates again.** It stopped with "LibZip not loaded" as soon as a program used a library from crates.io.
- **Updates say how much space is missing.** If a system update does not fit, Settings and `sysupdate` name the amount before anything is downloaded.
- **`tar` and `zip` keep the folders of the names you give them.** Until now, only the last part was stored, so two folders with the same name became one and files could get lost. Both also return an error if a file could not be added.
- **File manager `ac`:** editing opens the chosen file instead of an empty one.
- **Terminal:** Ctrl+click on a web address opens it in Surf again.
- **Some Linux programs that come as one single file can start other programs again.** This affects programs that were built with the C library musl, for example many written in Rust. Before, starting failed with "Function not implemented".
- **The administrator has `Documents` and `Downloads` right after signing in.** In 0.5.7339 they only appeared when the Finder or Surf was opened, and the Finder showed them in its sidebar the second time.
- **Long downloads in Windows programs no longer stop after 30 seconds.** The limit now counts only while no data arrives.
- **Windows programs that delete files through the modern C++ library work.** Before, the deletion failed with "The request is not supported".
- **For developers:** a change in a shared library now rebuilds every program that contains it, also in a build folder that already exists. Before a release, `scripts/check_built.py` stops if a program is older than its sources.
- **Mac programs that start helper processes no longer stop now and then.** If the program did other work at the same moment, the helper could wait forever, and the program with it.
- **Saved passwords no longer get lost after a disk error.** A password that could not be read for a moment counted as missing, and some programs then replaced or removed it. AnyZilla, Calendar and anyOS Studio keep it now, and one damaged Wi-Fi password no longer hides the others.
- **Krita for Windows starts**, and you can paint, save and open pictures.
- **The installer shows what is wrong if a notebook's keyboard or touchpad does not respond.** The page appears by itself after 20 seconds without any input and disappears as soon as something arrives. With a USB mouse you can open it under `Tools`, `Keyboard and touchpad`. A photo of it helps to find the cause.
- **The start of touchpad and keyboard follows the firmware of notebooks more closely.** This can help on notebooks where the keyboard or touchpad did not work. The touchpad controller could get an address that the computer does not forward, and the keyboard controller got commands for a mouse port that it does not have. Checked with models and in a virtual machine, not yet confirmed on the Lenovo LOQ or any other notebook.
- **On some notebooks the firmware can now finish setting up the controller for keys, battery and lid.** anyOS made the registers it needs available too late. Checked in a virtual machine so far.
- **New driver part for the wired network of many computers from 2011 to 2013** (Intel 82579, in business notebooks and desktops of Dell, HP and Lenovo, for example). Checked against a model of the chip only, not on a real computer yet.
- **Touchpads of small notebooks from 2016 to 2020** with Intel Celeron and Pentium (Apollo Lake, Gemini Lake) may now be found. Not yet checked on such a notebook.
- **USB works at every socket of older computers.** Computers from before about 2015 have several USB controllers of the same kind, and anyOS only used one of each. A device plugged in while the computer runs can also no longer block all of USB on the oldest kind of controller, and plugging in very often no longer uses up the addresses. Checked in a virtual machine with six controllers.
- **USB keyboards and mice may now work on computers with the first Intel Core i processors**, from about 2009 to 2012. Their USB sockets are behind a built-in hub that anyOS could only use for fast devices such as sticks. Also corrected how anyOS hands transfers to USB 2 controllers that can address more than 4 GB. Checked against a model of the controller and the hub, not yet on such a computer.
- **USB 3 sockets of computers with Intel chipsets from 2012 to 2015 may now reach USB 3 speed.** They belong to the older USB 2 controller until the system hands them over, which anyOS did not do. Checked against a model only.
- **The editor Geany for Windows works** from the setup to the icon on the desktop. Other Windows programs made with GTK should benefit too: letters no longer appear as boxes, shortcuts such as Ctrl+A work, and their windows for opening and saving files appear.
- **Windows programs written in Go start** instead of ending with an error at once. In 64 bit they can also work with files and folders and start other programs. Network connections do not work yet.
- **Pipelines in the Terminal show the errors of every program.** In `a | b`, errors of `a` went into the input of `b` and could get lost. `2>&1` and `>&2` work there too, and Ctrl+C ends all programs of the pipeline, not only the last one.
- **`$(command)` runs only once.** As an argument of a program it ran twice. Its errors are now shown and are no longer part of the value.
- **Windows programs know the keys of your keyboard.** Programs that ask for keys by their place mixed up Y and Z with German and Swiss keyboards, and signs with Swiss and French ones.
- **Windows programs learn why another program has crashed**, also when a 32-bit program asks.
- **Changes in the Web Manager take effect when they are saved.** Until now a disabled or deleted site stayed reachable until you chose "Reload".
- **The VNC server ends lost connections at once** instead of trying to use them for a long time.
- **Forger:** worlds and stories of the campaign can be deleted: with the bin beside them in the list, or with the delete key. The game asks before it does.
- **Forger:** lakes and rivers mirror the real trees, houses and shores around them, also those on the far side, instead of rough blocks. This needs a graphics card with 3D; with ray tracing the water stays as it was.
- **Safer keyring:** if a saved password cannot be removed, the program says so. A message after signing in tells you if the keyring cannot read its key; anyOS never makes a new key while saved passwords exist.
- **Installed Mac programs keep their passwords in the anyOS keyring.** Before, they were forgotten when the program ended. Each program only finds its own, and each user as well.
- **Surf runs WebAssembly**, the format for fast programs within pages. Code that runs often becomes machine code. Vector instructions (SIMD) and threads are still missing, so some programs do not start yet.
- **Surf:** the sign-in page of Discord appears, with the code for signing in with a phone. Before, it stayed blank.
- **Surf:** pages can encrypt and sign with RSA keys (`crypto.subtle`), as for sign-in and encrypted messages.
- **Surf:** pages can use the databases of IndexedDB and the Cache storage. Both are empty again after the page is closed.
- **Surf: buttons on very simple web pages work.** On pages without any script of their own, commands written directly into a button or into the page did nothing.
- **Java programs on the Linux side read files completely.** Some took a file for empty, because they were told that nothing is left to read in it.
- **Transfers to slow receivers are complete.** If the other side paused for more than a second, parts of a file could be missing. This affected the web server, the FTP server and other programs that send much.
- **The web server answers several visitors at the same time.** Until now a slow visitor kept all others waiting.
- **FTP reports a transfer that was broken off as broken off**, on the server, in AnyZilla and in `ftp`, instead of as complete. Uploads and downloads also survive pauses of the other side.
- **Connecting to a server that answers and closes at once works reliably.** Programs sometimes waited in vain, for example for the file list of an FTP server. Linux programs could stand still for good.

## 0.5.7339 (2026-12-28)

Focus: Extend. More Windows, Mac and Linux programs work, and more games ([how releases follow each other](docs/releases.md)).

- **Downloads of the administrator stay after a restart.** The account of a new installation had no folder for them, and Surf suggested `/tmp`, which is emptied at each start. It now has `Documents` and `Downloads`, too.
- **Menus of many Linux programs open with the mouse again**, such as in VLC, KDevelop and Mixxx. Every click arrived twice, so the menu closed at once.
- **Windows programs made with Qt 6**, such as the password manager KeePassXC: text no longer appears as empty boxes, the main window is no longer empty, and they can save.
- **Audacity 4 for Windows starts.** You can create sound, play it, save a project and export it.
- **Windows programs that still had files open when they ended could block the whole system.** Nothing could be read or written until a restart. This also was why the main window of Microsoft Teams stopped answering after its sign-in window was closed.
- **Windows programs that sleep without an end no longer keep a processor busy.**
- **Windows programs can record from the microphone.** anyOS asks first and names the program. Until you allow it, and after you refuse, the program only gets silence. OBS Studio for Windows recorded a test tone this way.
- **Windows and Linux programs can record what the computer plays**, such as the desktop audio in OBS Studio. anyOS asks for this separately.
- **Video Player plays the sound of videos.** The picture follows the sound, and the controls have a button and a slider for the volume. The up and down arrow keys change it, too.
- **Windows programs made with Qt**, such as OBS Studio: dialogs open in the middle of their window, and the white edge at the right and at the bottom is gone.
- **Questions about the microphone, the camera or the screen stay open** when the program that asks brings up its own window. Before, the question closed at once and only a small dot remained.
- **Question for rights:** an app that you installed only for yourself is no longer called “not installed”. The question names its folder.
- **Forger:** pasture gates can be opened. Until now they stayed shut, whatever you did. Your helper opens doors and gates on its way and shuts them again behind its back, so that no animal runs away. Doors sound from where they are, whoever moves them.
- **Forger:** animals on a rope no longer hop on the spot beside a fence, and turn around where the rope ends. Helpers, villagers and other players put their feet down when they stop, instead of standing with one leg in the air.
- **Forger:** sand, grass, rock and snow run into each other softly also where three of them meet. Before, there were hard zigzag edges on slopes.
- **Forger:** where a cave comes to the surface in the desert, the sand runs down into a hollow. Before, there were sharp triangular holes.
- **Forger:** nobody walks through trains any more, and animals, villagers and helpers go around them. A moving one pushes you aside, you can ride on its roof, and whoever gets off stands on the platform or beside the vehicle.
- **Forger:** things that were dropped tip over and lie flat on the ground, also on a slope. Before, they hovered above it on one edge.
- **Forger:** tufts of grass are made of slim bent blades in the colour of the meadow. Before, they were a few broad dark leaves.
- **Forger:** people, villagers and helpers leave footprints in snow, sand, earth and grass. In snow they stay until new snow falls, grass gets up again soon. Prints of animals are dents in the ground now, not reddish marks on top of it.
- **Forger:** froth on rivers is made of small round bubbles that drift apart and burst. Before, it was pale rectangles.
- **Forger:** trees have single leaves and twigs. The closer you come, the more of them stand out of the crowns, the light
  runs around a crown without hard edges, and a spruce ends in a point. Needs a graphics card with 3D.
- **Forger:** cacti beside steep slopes are no longer drawn as cubes with a hole below them, temples in a slope keep
  their edges, and twigs that lie on a slope have no gap any more.
- **Forger:** layers of sandstone run level around a slope instead of meeting at hard angles.
- **Forger:** snow, grass and earth creep over the edge of the old paths in the villages. Before, they ended there in straight lines. What you pave yourself keeps its edges.
- **App Store:** 112 more Linux programs that were tried in anyOS are marked as tested, with a description and what does not work. Among them are Krita, OBS Studio, FileZilla, Geany, Meld, Warzone 2100, Battle for Wesnoth, Ardour, LibreCAD and Shotcut. 142 Linux programs are marked now.
- **Dock and menu bar:** programs with a long name show their icon and their
  name again.
- **Linux programs:** Battle for Wesnoth and other programs that start through a
  shell now appear in the applications.
- **Forger:** very steep rock faces no longer show dark jagged stripes. In rain and snow they get wet and white like the land around them.
- **Forger:** the walkers of the night keep away from light and fall to dust in it. A torch in the hand drives them off as well. They no longer enter houses, not even through an open door, do not strike through walls, notice you from less far away and lose interest after a while. The first nights of a world bring only a few of them, and they strike less hard. Who was struck down is left alone for half a minute.
- **Forger:** food on the spit and the wood that is left in a campfire are saved with the world. In narrow tunnels the outside view changes to the seat instead of ending up inside the car. During the campaign, the line with the keys also names J for the diary.
- **Forger:** with a graphics card, shadows reach 76 blocks instead of 42, and 110 with the shadow quality "Sharp". "Soft" and pictures from the processor stay as they were.
- **Forger:** gravel and sand on steep slopes and walls, above all under water, are no longer drawn out into long streaks. The net of sunlight on the bed of a lake fades on upright walls instead of running down them in white lines.
- **Forger:** a hint that is given again replaces the same one still on the screen, so the keys no longer stand there twice after boarding a raft.
- **Forger:** the sandy shore of a pond you build runs up to the blocks around it. It no longer drops to the bed in sharp points where something built stands beside the water. Upright walls of sandstone and rock run into each other softly, and sandstone there no longer looks like grey rock.
- **Forger:** single dark triangles no longer stand out on steep mountains, and the ground at the foot of a tree gets as light, wet and white as the land around it. Both counted as lying under a roof.
- **OpenGL programs** can ask for a larger shadow map with `gl_shadow_set_map_size` (1024, 2048 or 4096). A processor stays at 1024.
- **More files open at once:** Linux programs that ask for it can have 8192 files open instead of 1024. Programs with very many files leave some to the others.
- **Installing Linux programs:** the question for an administrator names the packages.
- **Question for an administrator:** its window grows with the scale of the display. Before, it stayed tiny at 200 %.
- **A double click opens Linux downloads.** A `.deb` package is installed with everything it needs, an AppImage or another Linux program starts, after a window has asked you. For `.rpm` packages and programs for other processors the window says why they cannot be used. Documents from your own folders cannot be opened with Linux programs this way yet.
- **Linux programs on an installed anyOS have sound over PulseAudio and all their symbols in the menu bar.** Before, programs that play only this way, such as Ardour, had no sound, and programs that know only the newer kind of symbol had none in the menu bar. The reason: the installer copied the helpers of anyOS for this without the right to run them. An update repairs this on existing installations, too. From now on, updates also bring new versions of these helpers; before, only a new installation did.
- **Linux packages no longer replace files of others whose names differ only in capital letters.** With GnuCash, for example, a package came along whose command `HEAD` replaced the command `head`. The next installation of a Linux program brings a lost `head` back.
- **More Linux programs tried on an installed anyOS:** Ardour, Hedgewars, KStars, LibreCAD, MeshLab, Mixxx, PrusaSlicer, SolveSpace and SuperTux work. FlightGear needs a graphics card. LyX and Rosegarden start only in part; the compatibility list says why.
- **Linux programs offer your Linux home folder for saving.** Kate and other programs with options in their start command began in the folder `/`, where nothing can be saved.
- **More Linux programs appear in the launcher**, such as Stellarium. Before, they were installed but had no icon there.
- **Surf:** pages with many scripts work a little faster, about 3 % on average over the 20 parts of the Speedometer 3.1 benchmark. jQuery and two other parts gain 5 to 7 %, several gain nothing. This was measured with the engine of Surf on Linux, not within anyOS.
- **Surf:** scripts that ask a piece of text for the element beside it get the right answer after they have moved it.
- **Surf: pages where programs are downloaded.** We tried about 70 of them, such as those of Firefox, Steam, VLC and LibreOffice, and corrected what was broken: columns that were too narrow, headers that fell apart, pictures that did not change.
- **Surf:** downloads that a page starts through a hidden frame are saved, as on the page of HandBrake.
- **Surf:** scripts without semicolons work when a line ends with `return`, `break` or `continue`. Surf read the next line as part of it. Some scripts did not start because of this, others gave wrong results.
- **Surf:** questions about cookies made with Cookiebot stand in the right place and have the right height.
- **Surf:** rules that a page writes for one other browser only, such as the Internet Explorer, no longer apply. They made boxes too large.
- **Surf:** the small arrow behind a link stands at its end when the link goes on in the next line, as on the pages of MDN.
- **Surf:** the download page of Node.js works. Scripts with private fields in classes failed when a class called its parent in a certain way.
- **Surf:** parts of pages that load later find each other again. Scripts did not see elements that another script had added a moment before, so advertisements came twice or menus were cut off, for example at Notepad++.
- **Surf:** texts in tables of very old pages have their proper size, for example at 7-Zip, and progress bars cut with `clip-path: rect(…)` show how far they are.
- **Surf:** pages that send you on with `window.location = …` now do so. Until now you stayed on the empty page in between, for example at the download of Godot.
- **Surf:** questions about cookies made with TrustArc show their text and their buttons, as at Oracle and MySQL. They were empty.
- **Surf:** pages that wait until a script of theirs has been loaded go on now. Surf reported this only for scripts that other scripts had added.
- **Surf:** pages that use the icons of Font Awesome with React work, such as the one of the Heroic Games Launcher, and so do the pages of LMMS and Microsoft Learn.
- **Surf:** icons and logos have their proper size and place on more pages, among them those of LMMS, OBS Studio and PeaZip.
- **Surf:** the page of IrfanView has its wide layout. Surf skipped rules for wide windows when a comment stood inside their condition.
- **Surf:** background pictures that fill their area are sharp. They were kept too small when they were wider or higher than the area.
- **Surf:** pictures and texts that a page centres by half the height of a flexible column sit in their place, and pages that use the old name `-webkit-flex` show their menus. Seen on the download page of Opera.
- **Surf:** pages with very large scripts no longer close the tab or mix up names. The download page of Discord did.
- **Surf:** an error in an `async` function of a page no longer stops the code that called it. The download page of TeamViewer showed an error message because of this.
- **Surf:** text that a page has made transparent is no longer visible, and half-transparent text is paler. This removes stray marks beside headings.
- **Surf:** style rules for one language apply, and tables that a page has centred keep their text on the left.
- **Windows games with Direct3D 11 in 32 bits** get their own graphics path. It uses a virtual graphics card with Vulkan, or the processor when there is none. Before, only 64-bit programs had Direct3D 11 with shaders. The PSP emulator PPSSPP runs this way. We tested it with a virtual card and without one, not yet with a real graphics card.
- **Windows programs that prepare text in the background** show it. Before, labels stayed empty or had coarse letters when the part of the program that draws them had no window of its own. Text in recordings of OBS Studio for Windows is smooth now.
- **The system log is complete.** Messages of the kernel no longer stop shortly after the start.
- **Remote Driver Assistance:** the developer can ask for more details about a device during a visit, such as how the firmware describes a touchpad. **This version still only reads and does not try any drivers.** Trying drivers is built and comes with a Testing version: each driver is signed for one visit and one device, and if the computer crashes, it starts again without that driver. A visit now ends after five restarts in a row without a connection to the developer, no longer after five restarts altogether, or after ten crashes. If anyOS itself stops during a visit, the computer starts again by itself.
- **Connections after a crash or a loss of power** no longer wait ten seconds. The other computer still had the old ones open, and anyOS began with the same port numbers again. It now begins with a random one.
- **One clipboard for Linux programs and anyOS.** What you copy in a Linux program can be pasted in anyOS, in other Linux programs and the other way round, with its formatting where the program offers it. It stays after the Linux program was closed. Linux programs see what you copied elsewhere only when you turn to them, not in the background. Passwords that a password manager marks as such stay out of the clipboard history. Pictures go between windows of the same Linux program only, and texts over 64 KB stay in Linux.
- **Asking for the time no longer holds up the other processors.** anyOS read the slow hardware clock each time a program asked. It now uses its own clock, which it sets when it starts, when it wakes up and through the network.
- **USB sticks and other USB 2 devices are found on more computers.** The driver for USB 3
  controllers asked a device its first question without the pause it needs after it got its
  address. It now waits, asks again, and then asks in the way Windows does.
- **Computers with little memory stay usable after programs with many threads.** The memory of a
  thread's kernel stack is free again as soon as the thread has ended. Before, the kernel kept it
  until the next start, and new programs could fail although hardly anything was running
  ([#2390](https://github.com/brianmayclone/anyos/issues/2390)).
- **Windows services stay in the background.** A window of a service no longer appears on the desktop, where it could take what you type.
- **The setup of Microsoft Office shows its progress** and says when it is finished. Started by an administrator from the Terminal of another user, it stayed invisible before.
- **Word and PowerPoint open documents through "Browse".** The dialog to choose a file did not appear before, without any message.
- **Word no longer closes by itself** after a click on "OK" in the dialog about its new look, which every new user sees at the first start.
- **Files survive a power failure.** If the power goes while anyOS writes, a file has its old or its new content. Before, files could show parts of deleted ones or lose their end, and folders could be damaged. What a program wrote in the last seconds without saving it for good can still be missing. In rare cases a little space stays marked as used although no file needs it. Not covered yet: a power failure at the very moment a file is renamed, and files with several names (hard links) if a name is longer than 210 characters or another system wrote it.
- **Used USB sticks** no longer look full although there is room on them. When a program closes a file on a stick, anyOS begins within about a second to bring it there completely. Please still eject the stick before you pull it out.
- **WinMerge, Notepad3, HandBrake (command line) and DB Browser for SQLite work** as Windows programs. WinMerge compares and merges two texts, and DB Browser creates a database.
- **Saving under a new name works in Windows programs made with Qt.** They did not accept a file that did not exist yet.
- **Windows programs draw overlapping parts of their windows in the right order.** Text fields such as that of Notepad3 stayed empty before. Several programs also close without an error now.
- **7-Zip works as a file manager.** It shows its menus, folders and files with icons, sizes and dates, sorts by a click on a column, and closes without an error. Other Windows programs with such lists gain from this as well.
- **Windows programs with C++ errors inside of each other** no longer end at the first one.
- **Windows of Windows programs:** a window that moves while it opens no longer looks one title bar higher than it is. Clicks went wrong until then. Programs that restore the place of their window have their menu in the menu bar.
- **Windows installers from a download:** a `.msi` package asks before it installs and says when it is done, and that of PuTTY no longer counts as damaged. If a Windows program cannot start because the download is incomplete, the file is damaged or it is made for another processor, a message says so.
- **Files open with installed Windows programs.** The file types that a program registers appear in *Open With* and in the Finder, and go away when the program is removed. Your own choice for a file type stays.
- **Notepad++ and 7-Zip look complete.** Tool bars with their pictures, status bars and address fields of Windows programs are shown as on Windows, and the entries of tool bars explain themselves under the pointer.
- **More 64-bit Windows programs start.** Programs built with MinGW find about 230 more functions of the old C library (`msvcrt.dll`), and they can write files through it.
- **VLC for Windows plays videos.** The portable 64-bit player shows the picture in a window and in full screen, and plays the sound without gaps.
- **Full screen and keys in Windows programs.** A picture or web page that a program keeps in a window of its own stays visible in full screen. Ctrl, Shift and Alt no longer hang after a file dialog.
- **Windows programs in scripts:** `wxe run tool.exe < in > out` no longer writes the input into the output, and the output is exactly what the program writes. `wxe run` ends with the exit code of the program.
- **Windows console programs read lines** as on Windows. 32-bit programs could not ask for input before.
- **Windows programs ask for folders.** Buttons such as *Browse...* in installers and in 7-Zip open the dialog of anyOS for a folder. The dialogs for files begin where the program wants, show the file types it can read and take several files at once.
- **Windows programs let you choose fonts and colors.** The buttons for a font or a color, as in PuTTY and Notepad++, open a dialog with a sample. Texts that are too long for their place end with dots.
- **Double clicks reach Windows programs.** Many of them, such as 7-Zip, only selected an entry before instead of opening it.
- **Windows programs open documents and folders.** A text file opens in the program that is set for it, a folder in the Finder. Programs that registered their own file types are started for them.
- **Enter and Escape work in the text fields of Windows programs.** Enter presses the default button of a dialog, and in the address field of 7-Zip it opens the folder. Escape brings back the old text there or closes the dialog. After a click into a field, Tab goes on from this field.
- **Windows programs get Windows paths** from the dialogs for opening and saving, such as `C:\Notes\a.txt`.
- **Windows programs notice changes in folders** that they show.
- **Setup programs mark the path field.** 32-bit programs learn when their own `SetFocus` moves the keyboard focus.
- **Git for Windows works.** The original `git.exe` creates repositories, commits, compares and shows the history. Other programs from the Unix world gain from this too, because Windows programs now write text files, append to files and set permissions as they expect.
- **Older Windows programs talk to each other.** 32-bit programs reach the windows of other programs. The uninstallers of many programs reported an error at the end although everything was removed.
- **More Windows programs written in Delphi start.** Pictures that belong to their windows are loaded, as in the window of Inno Setup itself. Its installers also set the name for the taskbar in a shortcut without an error.
- **PuTTY works as a terminal.** The window stayed black before. Windows programs now also draw fonts such as Courier New and Consolas with characters of the same width, so columns line up.
- **Terminal:** a command that failed stops a chain with `&&`. Before, `cd folder && rm *` went on in the wrong folder when the folder was missing. `$?` holds the real result, also after `ls` for a missing file.
- **Terminal and scripts:** Ctrl+D ends the input of every program, for example of `cat > note.txt`. When `lxe apt` or `apkg` asks whether to go on, it means no. A program whose output goes to a file can still ask for input. A Windows program starts by its path alone, such as `./tool.exe`.
- **anyOS Studio, debugger:** if a program crashes while it is being debugged, Studio says why in words.
- **More Mac apps start:** Thunderbird, Krita and Prism Launcher. VLC no longer fails at its first start.
- **Mac apps and your files:** Mac apps are offered for the documents they can open, such as DaVinci projects. If the app already runs, the document opens there. An app that lies unpacked in a folder can be installed with a double click.
- **Mac apps for Apple processors:** apps that ask which parts of their memory are loaded no longer damage their own data. Apps made of several processes no longer wait forever after they sent very many messages at once.
- **Mac apps:** a request that the desktop cannot fulfil no longer closes the app, and a question beside an open file dialog can be answered.
- **Mac apps for Apple processors:** text and buttons that belong in the middle or at the right edge are there. The two were swapped before.
- **Mac apps:** apps built with Electron load pages from the internet. Before, their network part found no server and gave up each secure connection.
- **Mac apps from makers without an Apple certificate:** some of them, such as QOwnNotes, were refused as changed although they were complete.
- **Long paths:** files in deeply nested folders can be copied, renamed and deleted when their path has more than 256 characters. FreeCAD for Mac could not be installed because of this.
- **Mac apps:** lists to choose from open in apps built with Electron and in browsers. Before, a click on them did nothing.
- **Mac apps:** messages show their warning, stop, information or question sign. In many apps the place was black.
- **Mac apps:** a file that an app wants to show opens its folder in the Finder. If an app asks to open a program, the Finder asks you first.
- **Mac apps with a protected part, such as browsers:** that part can reach the internet if the app allows it, but neither this computer's own services nor its network settings.
- **More Mac apps:** Shotcut, LosslessCut, MarkText, Joplin, QOwnNotes, VSCodium and draw.io work in anyOS: videos were cut and exported, texts, notes and diagrams written and saved. The App Store has them. VSCodium needs 8 GB of memory.
- **OBS Studio for Mac records:** version 33.0.3 records video files with their sound and the microphone, after anyOS has asked you. Text stays invisible, and the screen, windows and cameras cannot be recorded yet. The App Store has it beside the Linux version.
- **Mac apps:** lists and menus of apps built with Qt react to the mouse, and their windows with 3D or video show a picture. Warnings have their text and buttons.
- **Mac apps:** apps built with Electron, such as draw.io, no longer end with an error when you quit them with the keyboard.
- **Games made with Unity:** Windows games that wait for the screen in the older way show their picture. Alex Kidd in Miracle World DX from Steam stayed grey before. Games with the overlay of Steam no longer end when they look for input devices. (#2437)
- **Microsoft Teams no longer crashes on its sign-in page.**
- **Windows games:** Age of Mythology: Extended Edition from Steam starts and plays, with saving and loading. In our test in a virtual machine with a fast graphics card it reached 16 to 31 pictures per second at 1920×1080, depending on the map.

## 0.5.6915 (2026-12-27)

Corrections for 0.5.6893. This version stands outside of the cycle of releases ([why](docs/releases.md)).

**If this computer was updated before,** the update to this version is still installed by the
old one and can stop near the end with "Check free space and write permissions" ("storage" in the Terminal). Your system then stays as it was. Open the
Terminal as administrator, enter `rm /boot/System/kernel.bak` and start the update again. Later
updates no longer need this.

**Android apps still cannot be installed**, except for the game Orbit. See 0.5.6893.

- **Windows games with Direct3D 9:** black spots no longer flicker on figures. They were visible in Back to the Future: The Game.
- **Surf:** pages built with Lit and similar libraries show their contents again. In 0.5.6893 parts of them stayed empty, because private members of a class were not found inside of template strings.
- **Surf:** in the list of downloads the whole line opens the file, not only its name. Saved web pages find their pictures and links when file names contain spaces or signs such as `#`.
- **Windows installer packages (`.msi`):** packages that look in several places for an earlier installation can be installed, such as the official one of 7-Zip. They go into the folder of that installation. If a package cannot be installed, only one message appears, and it says whether the file is damaged, a function is missing or another version is there.
- **App Store without the Android system files:** Android apps are no longer offered there. Before, a few could be installed in a limited mode that lost their data, among them the authenticator Aegis. What is installed already still opens.
- **Scripts:** `cd` accepts variables, also with blanks in the name (`cd "$folder"`).
- The first Linux program from the App Store asks for the administrator once. The answer covers setting up LXE and installing that program.
- **The second update in a row no longer fails for lack of room.** anyOS keeps the kernel from before an update on the small boot volume. There was no room for a third one, so the next update could stop after the whole download. anyOS now removes the older copy first, and checks the room before the download.
- **VirtualBox:** the position of the mouse can no longer get lost because the compiler moved memory accesses behind the command to the virtual device. We found this in the finished kernel and did not measure it in VirtualBox.
- **The screen after a crash is visible in every virtual machine.** With the graphics of QEMU and VirtualBox, it could be drawn into the hidden half of the memory of the card.

## 0.5.6893 (2026-12-27)

Focus: Stabilize ([what that means](docs/releases.md)).

**Known problem: Android apps cannot be installed in this version.** Only the game Orbit
is included. The Android system files stay out of the published versions until their
licenses are settled. Computers that get this version as an update keep older files, which
this version no longer maintains.

- **A double click opens downloads with the right part of anyOS.** Windows programs, macOS disk images and packages start with their layer, from the Finder, the desktop, the search and the downloads in Surf. If something cannot be opened, anyOS says why. Files that anyOS does not know ask for a program, and "Always use for this file type" is remembered for each user. Settings has a new page "File Types" where you see and change all of them.
- **Every user has the folders Documents and Downloads.** They are created when you sign in and come back if they were deleted. Only you can read them.
- **Remote Driver Assistance, first part:** if a device does not work with anyOS, a developer can give you a ticket number for this app. After you agree with your password, the computer signs out and sends its list of devices and its system messages, encrypted, over the internet. It goes on by itself after a restart, and *End* stops it at any time. Names, serial numbers and network addresses are removed, and nobody sees your screen or your files. **This version only reads, it does not try any drivers yet.** Without a ticket the app does nothing.
- Programs that start others while memory is short no longer give them empty pages.
- A file that is removed while a program still has it open never shows the content of another file.
- **Settings survive a power failure.** If the power goes while anyOS saves, the last change is there completely or not at all. Before, the file with all settings could be damaged, and services no longer started. If the file is damaged for another reason, anyOS starts with a copy of an earlier start and tells you.
- **A power failure during an update does no harm any more.** An interrupted download is cleaned up, and an update that had begun to replace files is finished at the next start. Before, every later update said "Another update is already running".
- **A full disk no longer costs you a file.** If a program cannot save, the old file stays as it was. Notepad, Paint and anyMail say that the disk is full, and commands such as `ls > file` and `dd` report the error instead of success.
- **Scripts and `sh -c`:** a command that failed is recognized as failed (`$?`), `sh -c` takes several lines and loops, quoted text can go over several lines, and long variables no longer end the shell.
- **Commands:** `grep` understands patterns such as `a|b`, `^start` and `[0-9]`, tells with its exit code whether it found something, and refuses options it does not know. In scripts, `"$?"` in quotes has its value and a command may come from a variable. `reboot --help` and `shutdown --help` show their help instead of switching the computer off.
- **anyOS Studio, running programs:** the last lines of a program's output are no longer lost, and long output does not slow down the window. If a program crashes, Studio says why in words instead of a number.
- **anyOS Studio, debugger:** *Step Over* goes to the next line with one key press, also in Rust programs. *Step Into* at the start stops in the first line of your own program in Rust, where it showed nothing before.
- **Surf remembers what you chose on a website**, also after you close it: sign-ins and answers to cookie notices stay until they expire. Before, some pages asked again on each visit. *Delete Website Data* in the settings removes all of it. The notices of Commerzbank, Vodafone, Aldi Nord, DKB and the Bundesagentur für Arbeit, which were missing, appear.
- **Surf, web pages:** pages that choose their look with *true* and *false* now get both. The switches of MediaMarkt and Saturn were bare circles before. Pages that load many small program parts, such as those of ING and Aldi Nord, are complete.
- **Surf, tabs:** closing a tab while it loads no longer stops the pages in the other tabs. They stayed visible, but menus, buttons and notices did nothing until another tab was opened. More than 16 tabs also work now. A new tab is dark in the dark design.
- **Surf, sending files:** web pages can now ask for files, for example to attach something or to upload a picture. A dialog opens, also for several files, and shows only the kinds the page takes. Before, the file never reached the page.
- **Surf, going back:** a new page starts at its top, and *Back* returns to the place where you left.
- **Surf, cookie notices:** notices that a page shows in a protected frame appear, and the one of Netflix has all its buttons. Menus with a line below the entries, such as the one of GMX, are complete. So do the notices of GMX and WEB.DE, which lie in a frame inside a frame. The notice of Dropbox appears too: pages inside a page may now start large programs, which were cut off in the middle before.
- **Surf, signing in:** the sign-in page of Microsoft opens; it stayed empty before. The sign-in window of Pinterest is in the middle of the page. Pages whose programs wait for something to appear on the page now hear of it, and footers are at the bottom of pages that ask for a fixed height.
- **Surf, downloads:** files go to your *Downloads* folder unless you choose another one. If the folder is missing, it comes back. A second file with the same name gets a number, such as *Report (2).pdf*. A click on a finished download opens it like a double-click in the Finder, and asks for a program if none fits. Saved web pages and SVG pictures open in Surf.
- **Surf, moving parts of pages:** waiting circles turn, and notices that fade in appear, such as the cookie notice of angular.dev. Before, many of these stood still or stayed invisible. Pages whose symbols come from a font, such as Material Symbols, show the symbols instead of their names.
- **Symbols and letters:** signs such as ☰, ☐ and ✔, phonetic writing in dictionaries and Armenian or Georgian letters no longer show as empty boxes, in Surf and in all other programs. In Surf, the play buttons of news videos appear at once and not only after scrolling.
- **Copying and moving files in the Terminal** can no longer destroy a file. `cp` and `mv` notice when both paths lead to the same file, also through a link. An existing file stays as it was until the new one is complete, for example when the disk is full. When a folder moves to another disk, only what has arrived there is removed. Programs stay programs after copying, and all four file commands work inside linked folders.
- **Quick search:** a file that was found now opens. Before, nothing happened. If nothing matches, the search says so.
- **Files without a program:** opening such a file from the quick search or a mail now shows it in the Finder and asks which program to use, instead of doing nothing. The list starts at the top and names programs in your language.
- **Finder:** a single program file that does not belong to an installed program asks before it starts.
- **Windows keep a usable size.** They can no longer be made so small that only their buttons are left, and each program says how much room it needs. Windows of a fixed size, such as the Calculator, are no longer stretched when they are dragged to the edge of the screen or when all windows are arranged.
- **Finder:** fits into half of a small screen. Name, kind and size stay visible, and commands without room are in a menu at the end of the bar.
- **Finder:** a file stays selected when it gets a new name or when a copy in the background ends. Before, the file in the same row was selected, and Delete took that one.
- **Icon Browser:** shows all symbols while scrolling, not only the first 60, and uses the whole width of the window. They appear at once.
- **Service Manager:** the helper for virtual machines (`vdagent`) is no longer listed as failed on computers that do not need it.
- **Disk Usage** no longer offers the device folder.
- **Finder:** asks only once before it deletes something on a USB stick or a memory card.
- **Power button of the computer:** while anyOS starts, pressing it no longer puts the computer to sleep. If the start takes longer than a minute, it shuts the computer down, even if the desktop does not come up at all. On the sign-in screen it opens a menu with *Sleep*, *Restart* and *Shut Down*. The button at the top right of that screen opens the same menu, it switched the computer off at once before.
- **Settings, Devices:** a display shows the resolution it is set to now, not the one from the start of the computer. A mouse has its own symbol, and devices are numbered only if there are several of the same kind.
- **Tables:** in Event Viewer, Notifications, Clipboard, AMI Console, Config Explorer and the FTP settings, the column with the text takes the free width of the window. **FTP settings** say *Read and write* instead of `rw`.
- Calculator, Minesweeper, Mouse Test and the windows that install a program can no longer be maximized. Their contents stayed small in a corner.
- **AMI Console:** the selected row is readable in the light design.
- **Numbers:** About anyOS, anyBench and anySonar write decimals the way the chosen language does.
- **App Store:** at half the width of a small screen the apps stand in one column instead of being cut off.
- **USB sticks and memory cards with FAT:** anyOS can now write on them: create, copy, rename and delete files and folders on FAT12, FAT16 and FAT32, with long names. Before, it could only read them.
- **Memory cards** can be inserted, changed and pulled out while anyOS runs. Before, a card reader found only the card that was in it at the start. The write lock on a card is respected. Tested in a virtual machine, not on a real reader yet.
- **Card reader Realtek RTS525A**, found in many notebooks from 2016 on: anyOS reads SDHC and SDXC cards in it. Checked against a model of the chip only, not on a real computer yet.
- **VirtualBox and VMware, disks:** anyOS starts from disks behind the SCSI, SAS and VirtIO controllers of a virtual machine, and shows all further disks there. In VirtualBox the start hung with SCSI and stopped with an error for SAS and VirtIO. We tested this in VirtualBox and QEMU, not yet in VMware itself.
- **VirtualBox:** the mouse works without being captured. Before, every click landed in the top left corner.
- **Installing from a USB stick:** if a USB 3 port gets stuck at the start, anyOS now resets it and finds the stick. If the stick is still missing, anyOS no longer stops with an error. It says what you can do, waits, and goes on by itself as soon as the stick is there.
- **Drives in the terminal:** `ls /Volumes` shows the connected drives instead of an error.
- **Hardware, VMware:** VMware's original drivers for its virtual disks (PVSCSI) and network card (vmxnet3) now work. We tested them in QEMU, not yet in VMware itself.
- **Hardware, two drivers on one device:** anyOS no longer installs a second driver for VirtIO random numbers, memory and serial ports, which it serves itself.
- **Hardware, shared interrupts:** up to eight devices can now share an interrupt line instead of two. Before, the third one started but never answered, and the driver for SATA disks could cut off another device, such as the network card or sound. Mostly older computers and virtual machines are affected.
- **Hardware, slots for changing devices while the computer runs:** a device in such a slot is no longer switched off right after the start when the slot does not report it.
- **Virtual machines, VirtIO keyboard and mouse:** they work even when no other device shares their interrupt. Before, input could stay away completely.
- **Only programs start as programs:** anyOS now refuses text, pictures and other files instead of running their content.
- **Programs of anyOS are better protected.** They can no longer change their own code while they run, and their data can no longer run as code.
- **Files behind links:** programs of anyOS that write to a link now change the file behind it, as on other systems. Before, some of them replaced the link by a new file. The rights of the real file and its folder count, and a link never leads out of the area of a Linux, Windows, Android or Mac program.
- **File details in the Terminal** name the real owner: `ls -l` and `stat` showed your own account for files of the system. `ls -l` also shows links whose file is missing.
- **Names with quotes or backslashes** reach the commands of the Terminal unchanged. `head -5` and `tail -5` work.
- **Shell scripts:** a function may stand on one line, as in `f() { echo done; }`. Before, it was not recognized. Patterns of `case` can have quotes in the middle, as in `'my file'*`, and a quoted `*` or `?` stands for itself. `case` works on one line too, and wildcards can stand in every part of a path, as in `*/src/*.rs`.
- **Output and errors in the Terminal** can go to files of their own in one command, as in `make > out 2> log`, also with `<` and in each part of `a | b`.
- **Test drivers for AMD and Intel graphics** (start menu, *AMD 3D driver test* and *Intel 3D driver test*, shown only if the image contains the driver): the resolution can be changed in the settings while the desktop runs. Before, only the one from the start was offered. Another monitor can be connected as well and gets its own resolution. Checked with modelled cards, not yet on real ones.
- **Full resolution with AMD and NVIDIA cards:** anyOS starts in the resolution of the screen, also without a driver for the card. Before, only Intel graphics did, all others always started with 1024x768. Notebook screens up to 3840x2400 are possible. In virtual machines the start stays at 1024x768.
- **Notebooks with two graphics chips:** the settings no longer offer resolutions that do not exist when the firmware does not say which chip shows the picture. Choosing one confused the desktop. Intel graphics keep the picture of the firmware at the usual start, and the test of their copy engine only runs from the start menu. A new entry there, *Second graphics chip asleep*, lets an unused NVIDIA or AMD chip sleep to save power. Checked with modelled chips, not yet on real ones.
- **Text and buttons have a readable size on screens with many pixels.** Until you choose a scale yourself, anyOS takes one that fits the screen, for example 175% on a notebook with 2880x1800.
- **Changing the resolution:** the settings wait up to 20 seconds for a slow screen instead of reporting an error after five.
- **Back to the Future: The Game, episode 5** starts. A Windows function was missing for 32-bit programs, and Steam showed "Application load error".
- **Installers made with Inno Setup work.** Many Windows programs use such an installer. Before, it ended right after the start and installed nothing. The start of the installed program from the last page, its shortcut and the removal work as well.
- **Windows programs, small windows and fields:** texts and check boxes stand in their place when a program changes the size of its window, 32-bit programs paint their background, and low input fields have a clean round border.
- **Visual Studio 2026:** *Attach to Process* shows the running programs instead of closing Visual Studio.
- **Windows programs, certificates:** revoked certificates are also recognized when a certificate has expired as well or when another revocation list is not available. This applies to signed files and to servers.
- **Forger, playing together:** the connection is encrypted and can be protected with a password. A name belongs to the player who used it first on a server. An invitation contains the key of the server, so you know that it is the right one. If the connection breaks, the game connects again by itself for about a minute.
- **Forger, own servers:** `Forger --server` runs a world without a window, in the local network or on the internet, for up to 32 players. The file `server.conf` holds password, limits, rules and greeting, and `Forger --tell=stop` saves and ends it. Other orders send players away or keep them out. For the internet, your router has to forward the port. All players need the new version.
- **Forger, French and Italian:** the side stories of the campaign, the diary and the letters of the post are translated. Before, about 300 texts appeared in English.
- **Forger, saving:** a crash or a power cut while a world is being saved no longer damages it. The last saved state stays. The game goes on while the disk writes, and it tells you if a world could not be saved.
- **Forger, sleeping together:** players can sleep through the night together. Whoever lies in bed is seen there, and the night passes when enough players sleep. A server may set how many that are. Guests come back to their own bed after an accident, not to the first place of the world.
- **Forger, the campaign together:** guests see the tasks, talk to the people of the story, bring them things and give answers. All work on the same story, wherever they are, and an answer counts for everybody. A server without a window plays it, too: `story = yes` in `server.conf` or `Forger --server --story` begins a new world with the campaign. Everybody needs the same version of the game.
- **Forger, own servers:** a server keeps research, animals that belong to somebody, flasks, reactors, boilers, lifts and young trees when it ends. Before, they were gone after a restart. `Forger --tell=stop` ends the program in anyOS; before, it stayed after saving, and a new server could not start.
- **Forger, your name:** new players appear to others as *Player* with a number instead of the name they sign in to the computer with. You can change it when you join a game. Whoever has been on a server keeps their name.
- **Forger, open your world to others:** *Play together* in the pause now asks how many players may join, whether they need a password, and whether the game may be reached over the internet, which always needs a password. It shows an invitation to copy and who is there, and you can send players away. For the internet, your router has to forward the port.
- **Forger, supplies:** the bag always fits into the window. In a small one it gets wider, and what has no room is reached with the mouse wheel. Before, a low window cut it off.
- **Forger, figures:** people, animals and helpers were drawn inside out and showed their far side. Now one sees the near one.
- **Windows programs, files:** creating a file no longer fails now and then with "used by another program" while another program is only looking for that file.
- **Windows programs, windows:** PowerPoint and some other programs opened behind the window in front and had no icon in the Dock. Now they appear like any other program.
- **Windows programs, windows:** a large area inside a smaller window is now drawn completely when the program draws it in the background. Before, it stayed empty. A picture is also no longer dropped when the window answers late.
- **Microsoft Office:** the setup no longer ends with an error right after the start when the computer is connected to the Internet. Windows functions were missing that it asks for, and signatures are now checked the way the setup asks for it.
- **Microsoft Office:** the update program no longer ends with an error a few minutes after the start because a Windows function for network addresses was missing.
- **Windows programs for 32 bit can show web pages** in their own windows, as 64-bit programs already could. The launcher of Age of Empires II HD, for example, now opens instead of ending at once.
- **Age of Empires II HD starts through Steam.** 32-bit programs that Steam or a launcher starts could stay away without a message.
- **Windows programs, windows without a frame:** a color that a program declares transparent is now see-through for a whole window, and a whole window can be partly transparent.
- **Windows programs for 32 bit can open several dialog windows** at the same time. Before, a second one stayed away without a message, unless it belonged to a dialog that blocks its owner.
- **Windows programs, buttons with their own look:** text that a 32-bit program writes on such a button stays visible. Before, anyOS painted over it.
- **Windows programs, threads:** libraries now hear about the end of every thread, and a new thread calls a library only after that library has finished its start.

## 0.5.6640 (2026-12-27)

- **The sign-in screen appears sooner**, because preparing the parts for Windows and Android programs no longer comes before it. The services of the system are ready earlier, too, and programs in other languages than English start with less reading. Settings no longer waits for a window that is not there.
- **Windows programs, registry:** the registry now lies in one file for the computer and one for each user instead of many thousand small files. Frequently used entries stay in memory, up to a fixed limit, and changes are written together. In a virtual machine, installing Microsoft Office took 202 and 229 instead of 314 and 364 seconds. An existing registry is taken over at the first start of a Windows program. If you go back to an older version of anyOS, it sees the entries from before this update.
- **Microsoft Office:** the setup no longer ends with an error after it has installed everything without an internet connection. A Windows function was missing that it asks for at the very end.
- **anyOS Studio, large files and projects:** typing in a file with many thousand lines is as quick as in a short one, and undo keeps only what changed instead of whole copies of the text. A large folder opens without waiting for the search for names, which now goes on beside your work.
- **anyOS Studio, Git:** a single change of a file can go into the next commit while the others wait (*Code > Stage or Unstage Change at Cursor*).
- **anyOS Studio, Python:** hints and errors stay in the right place behind an emoji, and only the wrong name is marked instead of the rest of the line.
- **Emoji in editors:** what follows an emoji no longer overlaps it, and the cursor stands in the right place. In the Terminal, emoji such as ✅ take two columns and signs such as 🖥 one, as Linux programs expect.
- **anyOS Studio, call stack:** calls in libraries without source code are one line, *External Code*, instead of a list of addresses.
- **Programs start a little faster:** a program no longer waits 32 ms each time it sets its menu or copies something.
- **The pointer keeps moving** while the disk is busy. After signing in, or when a program or another wallpaper was loading, the whole desktop could stand still for half a second and longer on a slow disk.
- **Quick search right after signing in:** what you type now reaches it. Before, the Dock could take the keyboard while it started, and the search closed.
- **Windows programs, file names:** a name with characters that Windows forbids, such as `<`, `|` or an invisible control character, is now refused like in Windows. Such a file could make other programs close, as Visual Studio did once while debugging.
- **Older Windows games:** games with Direct3D 9 can write text on their pictures. In Age of Empires II HD, all texts were missing, and it did not start at first. For now, only the game itself runs, its launcher from Steam does not.
- **Windows programs for 32 bit** keep the texts that they drew last. A game that writes the same words in each picture no longer has to wait for them.
- **Windows programs, Visual C++:** a 32-bit program uses the runtime that its setup installed, as 64-bit programs already do.
- **Windows programs on .NET 5 and later are faster** when they create many objects, because they now learn how large the caches of the processor are. A small test program needed about 80 instead of 810 ms.
- **Windows programs start with less reading.** Before each start, anyOS read about 30 MB of its own system files to check them. It now does so when the system starts, and afterwards only looks for changes. Its settings now come with one request instead of about thirty, and two graphics libraries that wanted the same place in memory no longer have to be read twice.
- **Visual Studio 2026** opens again faster after it was closed: its start window took about 4.6 instead of 5.6 seconds in a virtual machine, with less than half as much reading from the disk. The first start after switching on is not measurably faster.
- **Frosted glass** behind menus, the menu bar and the Dock takes about a fifth of the processor time.
- **Moving a large window** takes less processor time, because its shadow is drawn faster: about 1.1 instead of 2 ms for each picture in our test without a graphics card.
- **3D programs of anyOS** such as Forger bring finished pictures into the window faster. Without a graphics card, this step took about 0.4 instead of 0.8 ms in a window of 1600x860.
- **3D programs of anyOS** draw through Vulkan if a graphics card does the work. This was tested in a virtual machine that shares an RTX 5090.
- **3D programs with many threads:** native, Linux and Mac programs no longer hang when very many threads prepare 3D graphics at the same time.
- **Android apps start with less work:** anyOS prepares the program code of an app once after you install it, in the background. In a virtual machine on a busy computer, the first start of 2FAS Auth then took 1.3 instead of 2.2 seconds (median of seven starts each). Smaller apps gain less.
- **Android apps for ARM64:** a part of an app could crash while the app was being closed. This no longer happens.
- **Android and Mac programs for ARM64:** translated code runs faster. In our measurements on a Linux host it needs 1.75 times as long as native code on average, before 2.9 times. The longer pieces of code it now translates at once take no longer to translate than the short ones before.
- **Mac apps:** some pictures that programs calculate with Metal had stripes and wrong colors, such as the previews of clips in DaVinci Resolve. They are right now.
- **Mac apps:** programs with Metal keep their working pictures in the memory of the graphics card.
- **Mac apps:** sorting, comparing texts and locks between threads are much faster, above all in apps for Apple processors.
- **Mac apps draw faster:** text appears many times faster because each letter is worked out only once, and areas, round shapes and pictures of another size take a half to a tenth of the time.
- **Mac apps:** an app for Apple processors no longer ends when it uses an address with a mark in its upper byte and has no handler for faults.
- **Windows games with 32 bits run faster and more reliably:** asking for a small piece of memory took about 800 nanoseconds and now takes 25, because it no longer calls into the system. Sound that is read slightly past its end no longer closes a game.
- **Setups with batch files:** Windows programs can run `.cmd` and `.bat` files and the commands of `cmd.exe`. Steam uses such a file to install a part of Visual C++ that games need.
- **Closing Windows games:** the close button ends games that before went on without a window.
- **Full screen:** a window that is larger than the desktop and then fills the screen no longer shows scroll bars.
- **Menu bar:** an open menu for network, sound, Bluetooth, keyboard or battery follows a change of the display scale. All have the same edge and shadow.
- **3D without a graphics card:** the processor works out each point of a picture faster. In Forger, water with reflections took 7 to 13 instead of 15 to 26 ms per picture in a virtual machine.
- **Forger, building on bridges:** the deck of an old bridge no longer breaks when you put something on it, such as a mast of the overhead line. An electric train keeps its power where the track goes down a step.
- **Forger:** land loads faster while you travel, because each piece takes about half as long to prepare. Drivers sit firmly in the cab of the high-speed train at any speed, with a desk before them. Two new side tasks of the campaign lead a wire over the main line and send you to the next stop in under four minutes.
- **More pages show completely in Surf.** Cookie notices appear on pages where they were missing, such as CHECK24, ADAC and welt.de. Pages that stayed empty open, such as bahnhof.de. Pictures, logos, columns and head bars are in their place on the pages of NDR, WDR, SWR, HR, BR, Penny and Lidl.
- **Pictures open faster**, in Surf and in every other program: JPEG pictures take about a quarter of the time, PNG and WebP pictures about half. PNG pictures with 16 bits per colour can be opened, and some black-and-white JPEG pictures are no longer garbled.
- **Terminal, security:** hidden input such as a passphrase or PIN stays hidden in a Linux shell. Before, it could be read in the window unless the line said "password". Other typing in a Linux shell no longer shows every letter twice.
- **Terminal, security:** the text of the window that the Terminal keeps for the next start can only be read by its user. It no longer contains what a program such as an editor shows on its own screen. The new version does not take over text saved by an older one, which could contain such input. Tabs, splits and folders are restored as before.
- **Linux programs:** links in folders that several programs change at the same time are followed more strictly. This makes the separation of the Linux base from the rest of the system safer.
- **Surf, pages closer to what their authors wanted:** long words and addresses break at the edge of their box if the page asks for it. Tables, buttons with icons and running banners have the right size, and pages such as BBC, stern.de, react.dev and GitLab can no longer be pushed sideways. On Wikipedia, some scripts that stopped with an error work again.
- **Surf:** the next page of the same website arrives sooner. Surf keeps the connection open for a minute, so the second page starts in about 95 instead of 230 milliseconds in our test.
- **Surf:** pages that change while they load, such as news sites, need less work for each change. The time for styles after small changes fell by about a third on faz.net and stern.de and by half on tagesschau.de, measured as processor time on a Linux host. Scripts also get their first answer about sizes two to six times faster there. Pages with nested style rules gain the most: github.com needs about a quarter less processor time per visit. Pages with pictures or carousels that move all the time, such as the Steam shop, copy far fewer styles for each frame.
- **Text in other scripts:** a page with Arabic or Chinese names no longer waits for the 10 MB of the emoji font. This applies to every program.
- **Programs are better separated:** a program can no longer reach window contents and messages of other programs, or press keys and buttons in their place. Remote control over VNC and RDP works as before.
- **Long sessions:** windows still open after a very long time without a restart. Before, a counter could run over.
- **Linux programs can record the screen:** a program such as OBS Studio gets the picture of the screen after you have allowed it. An indicator stays visible while it records, and you can stop it there.
- **Reading the screen needs your consent:** every program that wants a picture of the whole screen has to ask, as for camera and microphone. Only Screenshot and the servers for VNC and RDP do without.
- **VNC:** the server keeps the connection after the first picture, and the client follows when the resolution of the screen changes.
- **Settings:** the switch for the detailed kernel log shows whether it is on.
- **anyOS in a virtual machine:** the processors notify each other with less work for the computer below. In our measurement, a short message to a program on another processor and its answer take about 21 instead of 43 microseconds.
- **Linux programs with long commands:** a program gets all of its arguments, also if one is longer than 4096 characters. Before, the rest was cut off, which could break large builds.
- **Programs start with less work:** a program that brings no new settings no longer makes the settings service write to the disk at each start, and the log of that service no longer grows with it.
- **OBS Studio for Windows records:** version 33.0.3 starts and records a scene as MP4. Tested in a virtual machine after an administrator had installed it. On a busy computer without a graphics card, up to 9 percent of the pictures came late. Sound and camera do not work there yet, and other users cannot start it yet.
- **MKV and WebM videos** open in the Video Player with a double-click, for example recordings of OBS Studio for Linux. The Video Player still plays the picture without sound.
- **Windows programs that build their own shaders** find the compiler they expect (D3DCompiler_47). A copy that a program brings itself is still preferred.
- **Windows programs and languages:** programs can ask for the German, British or American way to write numbers. Before, some of them ended with an error.

## 0.5.6435 (2026-12-26)

- **VNC:** Return, Backspace, the arrows and the function keys work, and letters such as Y and L no longer act as other keys.
- **Microsoft Office:** the setup no longer fails near its end when an administrator installs from the account of another user.
- **Sound for more Linux programs:** programs that need PulseAudio, such as OBS Studio, can play sound and record from the microphone. anyOS asks before each recording and shows the name of the program.
- **Changed files show the right time:** a file that a program overwrites without changing its size gets a new modification time. Before, it kept the old one, and build tools could take it for unchanged.
- **AVM, USB devices:** a running machine can have a USB device of the computer for itself, such as a drive or a serial adapter. anyOS asks first, and the device comes back when the machine ends. This was tested with Debian and made-up devices. Keyboards, sound devices, cameras and network adapters stay with anyOS.
- **AVM, 3D:** programs in a Linux machine can draw with Vulkan if *3D acceleration* is on. This was tested with Fedora 45.
- **Forger:** a bucket takes water from lakes and puts out fires, and water splashes in drops instead of cubes.
- **Forger:** a new world begins in the morning, saved worlds keep their time of day, and nothing attacks while the first letter of the campaign is open.
- **Forger:** the campaign "The last rail" can be played in eight chapters, with four different ends, forty-five new side tasks and a diary (key J). In the last chapter a Tokamak you build gives two growing towns their power. On the way to the north old charts lead into the wild, ten stakes mark two ways on a wide map, and the rails follow the one you choose. Two stations have to be built, and behind the last one the ruin of a plant lies in thick fog: its molten core makes ill, a protective suit helps, and diaries tell why the rails are gone. Then you decide about nuclear power: build a reactor, shut the old core in with concrete until the fog lifts, or do without. Slag that leaks from the plant has to be found with a radiation counter. After long rain the rivers rise: sandbags or stone have to shut off the houses at the bank, in one night the flood takes what nobody holds, and afterwards two villages grow into towns. Tap W twice and hold it to run, and the crosshair can be seen on bright ground too. A right click opens the workbench, the name of the chosen thing appears above the bar, and whoever lies down in a bed at night slowly falls asleep and wakes in the morning. Nobody gets stuck at the invisible edge of a slope any more.
- **Forger:** water ends in a round line on the beach, gets shallow and clear there, and no longer follows the edges of the blocks.
- **Forger:** it gets dark below ground. A pit or a tunnel loses the light of day with every block, and only lamps and fire light a mine.
- **Forger:** wolves have a trail and a den, a second engine waits to be dug out, a helper builds a branch line, and mail trains keep a timetable. Friends keep something for you, and a good name makes trading cheaper.
- **Forger:** wheat ripens in winter in a house of glass. Neither snow nor rain gets on things below a roof.
- **Forger:** electric high-speed trains. They need a wire over the track and a substation with power, reach 160 km/h and brake by themselves before curves.
- **Forger:** the key Q throws things away.
- **Visual Studio starts faster:** anyOS now has the libraries of .NET Framework programs compiled in the background after an installation, with the lowest priority. Before, Visual Studio compiled them anew at every start. In a test its second start took 10 seconds instead of 16. This also works for programs that are installed already.
- **anyOS Studio** keeps the beginning of the class and the function in view while you scroll. The expected and the actual value of a failed test open side by side. Tabs can be pinned, and a menu closes the others. Hints within the code name parameters and types. Behind a function stands how often it is used, a click lists the places. Your own code snippets are inserted by a short word, and Tab leads through the places to fill in. It marks the lines changed since the last commit and can take them back one by one, brings unsaved text back after a crash, formats on saving and puts imports in order. Programs can stop at a function by its name and go on at another line. The debugger for Node.js follows worker threads, and its tests show their coverage. The keys of every command can be changed. Any two commits can be compared. Branches can be opened in folders of their own (worktrees), and submodules are supported. Git signs in to servers and keeps the password in the keyring if you want that. A repository can be cloned right from the start page. Conflicts of a merge can be solved with both versions side by side. Branches can be merged, and single commits applied or reverted.
- **anySonar** fits the screen at 200 %. Pages that are taller than the window scroll, so no list is out of reach.
- **anyMail:** the settings keep their side bar while a page scrolls, and the dialogs for a new account stay in front of the main window.
- **Settings** opens one window. A second start shows its page there.
- **French and Italian:** the campaign of Forger, the descriptions in the App Store and the installation are translated.
- **Packages:** Escape closes the windows that install packages, also those of Windows, macOS and Android. A damaged file is called damaged, and more reasons are translated.
- **Sharp symbols:** the symbols on buttons, in lists and in setup windows are drawn for the size and scale of the display. Before, all came from pictures of 32 pixels, and larger ones were blurred.
- Forger: coal power stations. A boiler burns coal below a chimney you wall up yourself: the higher it is, the better it draws. With water and turbines one boiler gives up to 340 kW. Belts feed it, and goods wagons beside a belt tip their coal onto it.
- Forger: a lamp on a tower beside wide water is a lighthouse. Its beams go around at night and show the way home from far out.
- Forger: new side tasks about a coal power station, a deep seam, a lighthouse, fishing through the ice and a road over frozen lakes.
- Forger: railway tunnels have walled entrances with an arch of cut stones, and a brick vault inside. The hill ends cleanly at the wall, and the ballast climbs with the rails. Old worlds get this too.
- Forger: folds in the land and corners of rooms no longer have hard dark lines, the shadow there is soft and as deep as light really allows.
- Forger: in winter ice grows on rivers and lakes from the shore outwards. Thin ice cracks and breaks under you, icy water takes your health, and holes freeze over again. Cut a hole to fish through it. Ships break thin ice and are held fast by thick ice.
- Forger: new land appears without stutter, it is built in half the time.
- **Linux system folders:** only root creates new names in folders such as `/var` and `/run` of the Linux environment. Before, every account could prepare the folder of a service that is installed later.
- **Windows services** that an installation sets up no longer run as `root`. They have an account of their own that can change the folders and settings of Windows programs, but not anyOS itself. Files of older installations move to it at the next start; Windows programs wait for this and say so. Such a service can still reach signals and pipes of Windows programs that `root` runs, if these let administrators in.

## 0.5.6143 (2026-12-26)

**Please update if your computer uses an original Windows driver, for example for Wi-Fi.** anyOS could stop with "CPU exception" while it starts.

If anyOS stops while it starts, switch the computer off and on again. After two failed starts it leaves the Windows drivers out once, so that you can sign in and install this update. The drivers are back at the next start. If Wi-Fi is missing then, use a network cable or restart once.

- **Start with Windows drivers:** the turning ring below the logo no longer stops the computer when it moves on just while a Windows driver works. This happened by chance, on some starts only.
- **Restarting quickly:** two restarts within half a minute after the start no longer count as failed starts. Before, the next start could leave out the Windows drivers, and Wi-Fi was missing.
- **Forger:** at a research desk sixteen topics lead step by step to a nuclear reactor, which can also melt, and to a Tokamak that burns heavy water and gives light to many villages. Power lines now have real limits, so a line goes dark when its parts need more than its sources give, and villages can be supplied with electric light. All players of a network game need the same version. A campaign, "The last rail", has begun: its first four chapters can be played, with people to talk to and decisions that stay: villages are supplied by train, a ram lifts river water through pipes to their fountains, families move into houses you build, a storm announces itself, and five villages get electric light until somebody saws off a mast at night and has to be caught. A track wagon with a crane lays rails in front of the train while it drives. Storms now come up as a dark front from one side, hide the sun and raise waves that rock boats; distant mountains lie in shadow where the sun does not reach them; people in villages walk around each other instead of hopping and pushing. Ships that nobody is aboard of keep rocking on the waves with a dry deck. Rain and waves put out torches that have no roof; fire steel lights them again, and villagers look after their own.
- **Programs that use the same files at once** wait less for each other: when one is done, the next goes on immediately instead of up to a millisecond later.
- **Large Windows libraries load only what is needed:** the code of a large 64-bit library is read from the disk when the program gets to it, not all at once. That saves memory and time at the start of large programs.
- **Windows programs with many threads give memory back faster:** one notice to the other processors serves many small releases. One of them takes about a tenth of the time.
- **Windows programs wait without delay:** a program that waits for another thread, a lock or the end of a program goes on at once. Before, it looked every millisecond. In a test, signals between two threads became more than 30 times faster.
- **Linux and Android programs that wait** for data from another program or thread now sleep until it arrives. Before, they looked every millisecond. In a test, 16 waiting threads used about 85 times less processor time. Waiting for the network works as before.
- **Android system files** load page by page when an app reads them, no longer as a whole at the start of each app.
- **Windows programs that map a file** get an error when they read past its end, as in Windows. Before, they read zeros there.
- **Linux programs with several threads** that share the work of one event list no longer get an event a second time that another thread has already dealt with.
- **Linux and Android programs** can read the name of a thread also if it is shorter than 15 characters. Apps that show maps with MapLibre crashed because of this.
- **App Store:** the lists of Android apps are read again only when something changed, and not in the first ten minutes after signing in. Before, anyOS read about 256 MB after every sign-in, just when the first programs start.
- **Android apps** also start for a user who has not installed any app yet. Before, the services for Android apps could end with an error.
- **Android apps with Google Maps** show a map from OpenStreetMap with streets, names and pins. This needs no Google account. Satellite pictures and traffic are missing.
- **Installing and removing Android apps** needs less reading: only the catalog of the app's source is checked, and none to remove an app. Before, all catalogs were read each time.
- **Dock:** three different Android apps keep their own icons. Before, they could share one icon as if they were one app.
- **Names that do not exist** are answered at once instead of reading the whole folder again. Programs ask for many of them when they start.
- **Security:** reading and writing a whole drive past its files, and changing its partitions, now needs root. Setting the clock and the name of the computer needs an administrator.
- **Windows programs that talk through pipes** no longer wait for fixed pauses, and a new thread takes its stack only when it needs it.
- **Large Windows libraries** that are already in memory load about three times faster. A library of 60 MB takes 6 instead of 17 milliseconds in each program that uses it.
- **Starting programs while others write:** a program no longer waits for seconds until another one has finished writing a large file. In a test with two writers the usual wait fell from 7.6 seconds to 11 milliseconds.
- **Starting the same program again** no longer reads its file from the disk, and its running copies share memory.
- **Linux services:** a database server such as PostgreSQL goes on after the command that started it. LXE creates the users and folders that a package needs. Before anyOS switches off, it asks Linux programs to end and waits up to 10 seconds for them, for services up to 30.
- **Faster Linux windows:** programs with GTK 3 draw blended pictures several times faster. DBeaver no longer hangs while it connects.
- **Menus of Linux programs** open right below their titles and mark the row under the mouse, also in programs such as Eclipse where they did not. A window that is larger than the desktop gets a smaller size instead of a smaller, blurred picture. Eclipse creates, runs and debugs a Java project. The green button also makes a program smaller that starts in full size, such as Firefox.
- **Linux packages:** LXE checks the signature of Debian before it uses a package list, and the SHA-256 digest of every package. The first installation after the update loads the list once more, so it needs the internet.
- **Linux programs for several users:** after an administrator has installed Linux programs, other users can install some too, with the approval of an administrator. Before, this stopped with "failed to extract". What is installed belongs to the system, whoever installs it.
- **Linux programs in Terminal:** every user now has their own Linux home folder there too, `/home/lxe-` with the number of the user. Settings that users had in `/root` move there at the first start. Older files of root move to `/root/older-files`; root can copy its own settings back from there.
- **Writing in small pieces:** a program that overwrites a file in small pieces, such as a database, is several times faster. In a test with pieces of 16 and 32 KB the speed rose from about 120 to 550 MB/s.
- **Visual Studio:** Community 2026 builds a C# console program and runs it with Ctrl+F5. The program appears in a console window of its own. This was tested with a small project and without a signed-in account. .NET Framework 4.8 has to be installed first. Breakpoints, Windows Forms and C++ are not tested yet.
- **anyOS Studio** shows parameters while typing, who calls a function and which types are derived from another. While a program is stopped, values stand behind the lines. A program can stop as soon as a variable changes, or at every exception. The editor wraps long lines, keeps bookmarks, lists open tasks, follows `.editorconfig`, colours names by their meaning and shows a definition inside the text.
- **Font Viewer** opens font files again.
- **Security of Windows programs:** only an administrator changes the folder where WXE checks its downloads. `wxe install-powershell` therefore asks for one.

### Known issues

- PowerPoint's window sometimes stays dark at the start.
- Visual Studio takes long to start. Making Windows programs start faster is the main work for the next version.
- The issues listed for [0.5.5768](https://github.com/brianmayclone/anyos/releases/tag/v0.5.5768) still apply, except for sound and Secure Boot in AVM, PDF files in Word, hidden dialogs in Office, the slide in PowerPoint and the size of large files.

### How this was tested

All of this ran in virtual machines, with this version (commit 76abe328d):

- Kernel self-tests and the full regression passed without a failure, including the checks after a restart.
- A new installation from this ISO on an NVMe drive, followed by installing and opening Claude Code from the App Store.
- An update from 0.5.5874 with an original Windows network driver, then five hard resets and three quick restarts from the desktop. It started every time, with the driver running.
- An update from 0.5.5768 with Claude Code installed.
- Linux programs: four packages and GIMP as an ordinary user, several users one after the other, refused packages with a wrong signature, and an update with programs that an administrator had installed.

Not tested: this version on real hardware, and a power failure exactly while the Linux home folders are moved at the first start.

## 0.5.5874 (2026-12-26)

**Please update if you copy or move files above 4 GB in Finder.** In 0.5.5768, Finder could discard a finished copy of such a file.

- **Large files:** files above 4 GB show their real size everywhere, and Finder no longer discards a finished copy of them. Finder copies and moves in the background, shows the progress and can be stopped.
- **Large downloads:** the desktop no longer freezes while something downloads for a long time or many programs are busy. `wget` counts correctly beyond 4 GB and notices if such a download was cut off.
- **Security:** anyOS now checks the user before a program ends another one or changes its priority. Before, every user could end programs and services of others. Administrators still can. What a program started itself, also with `sudo`, it can still stop.
- **Signing out:** after a standard user has signed out, any other user can sign in, also an administrator. Before, this needed a restart. Every sign-in now starts its own desktop, and programs left behind lose access to the screen.
- **Linux apps:** a right click on the icon of a Linux app in the menu bar shows its menu. An app that keeps running after its window was closed, such as Claude, can be ended there.
- **Java:** `jstack` and `jcmd` can read the state of a running Java program.
- **Windows apps:** dialogs stay above the window they belong to. PowerPoint shows the slide, its text, notes and preview, but its window sometimes stays dark at the start. Word can write PDF files. All of this was tested with scripts and without a signed-in account.
- **AVM:** sound without gaps, drives that work in the background, and Secure Boot with a security chip (TPM 2.0) for guests. This was tested on AMD processors only.
- **Android apps:** an app no longer freezes when a surface closes while a picture arrives. Compressed textures load faster without a graphics card.
- **Quick search** opens at once, keeps what you type meanwhile and finds files and their content again. Every user has a private index.
- **anyOS Studio:** Git branches, who changed a line, back and forward, several text cursors, the same file side by side, and breakpoints that count or write a message.
- **Surf** draws more vector graphics correctly, and the first click into the address field selects the address.
- **Settings and language:** a new language applies to the menu bar, Dock and desktop at once. The light design is easier to read, and the first setup fits on low screens.
- **Terminal:** `program > file &` now writes the output to the file.
- **Forger:** storms break badly supported parts of buildings, rivers rise after heavy rain, and snow lies on roofs until it melts and slides off. Distant trees no longer fall through the picture: with a 3D graphics card the land up to 600 m away now consists of the same blocks and materials as nearby, also what players have built, and only gets coarser with the distance. Blocks can be drawn up to 500 m away there. All players of a network game need the same version.

### Known issues

- Font Viewer crashes when it opens a file, and some Windows programs made with WPF show empty windows. Both are already fixed for the next version.
- PowerPoint's window sometimes stays dark at the start.
- Starting a program can take several seconds while others write large files.
- The issues listed for 0.5.5768 below still apply, except for sound and Secure Boot in AVM, PDF files in Word, hidden dialogs in Office, the slide in PowerPoint and the size of large files.

### How this was tested

All tests ran in virtual machines on an AMD processor.

- This ISO was installed on an empty NVMe drive and on an empty SATA drive. Claude Code was installed from the App Store and started on the NVMe system.
- An installation of 0.5.5768 was updated with the signed files of this release. It restarted, and Claude Code still worked.
- Finder copied a file of 5 GB, and the copy was identical.
- The other changes were tested by their own runs during development. The full run with Linux and Windows programs was not repeated for this version.
- Not tested with this version: real computers.

## 0.5.5768 (2026-12-25)

LXE (Linux) and WXE (Windows) are beta. AXE (Android) and MXE (macOS) are alpha.

anyOS no longer supports CoreFS. A system that is installed on CoreFS has to be installed again; save your files with the old version first. Do not repair or write to a drive of an older anyOS installation under Windows or Linux before you have used it once with this version.

### New

- **Windows apps:** Word, Excel and PowerPoint from Microsoft 365 start on anyOS. A script created, saved and reopened documents, also with ordinary accounts. Outlook opens the setup of a mail account and Teams the sign-in page. Everything was tested without a signed-in account.
- **Windows setups and games:** the demo of Battlefield 2 can be installed from Finder and played against bots. In a virtual machine with a GeForce RTX 5090 it ran at 42 to 54 frames per second in Full HD. Steam can sign in, open the library and install games, but so far only with an extra OpenGL library that is not part of anyOS. No game from Steam was playable yet.
- **Mac apps:** the App Store installs, updates and removes 15 macOS programs. We completed a task with 20 programs, among them LibreOffice, GIMP, Firefox, VLC, Audacity and Cyberduck, many of them made for Apple silicon. Firefox needs at least 4 GB of memory, 8 GB is better.
- **Android apps** come from several free stores and stay up to date. They can draw through the graphics driver, and microG is included in a first version without accounts and push messages.
- **3D for Linux apps:** programs with Vulkan 1.3 draw through anyOS without any setting. Without a supported graphics card the processor does the work, which is slow for games.
- **Linux apps:** windows can be resized and maximized. A note tells you if a program keeps running after its window was closed.
- **anyOS Studio:** C#, Java with Gradle, Go and Python with templates, suggestions, tests and a debugger. It can also develop drivers and the kernel of anyOS, and build and test Android apps in Java. Google's tools for that are only downloaded after you accept their license.
- **Forger**, a building game with physics: rivers drive water wheels, conveyor belts and lifts carry things and people, villagers trade, and helpers learn by watching. Ships sail with a wind that turns and gusts. A short introduction shows new players how to play. It can be played in a network if all players have the same version. Without 3D graphics it is slower.
- **AVM**, the virtual machines of anyOS, can start with UEFI and use up to 32 GB of memory. Windows Server 2022 can be installed and used with network, sound and mouse. Debian, Alpine and FreeDOS were tested too.
- **Discs and ISO files:** discs appear when you put them in, Eject opens the tray, and a double click opens an ISO file. DVDs and Windows media with UDF can be read too.
- **Surf:** downloads ask where to save and show their progress, words without an address start a search, background tabs give memory back.
- **Image Viewer and Video Player** have a new toolbar and clear messages. The App Store shows the original icons of the programs.
- **USB drives and memory cards with FAT** appear in Finder, read-only for now.
- **AMD graphics, for testing:** a driver for Radeon cards and Ryzen graphics since 2016. It has only been checked on a simulated card and runs only if you choose **AMD 3D driver test** in the start menu. If the screen stays black for more than a minute, hold the power button and start normally.

### Faster

anyOS uses these features where the processor or adapter has them, and works as before where it does not:

- **Encrypted connections** use the AES, SHA and AVX2 instructions.
- **NVMe drives** use several queues.
- **Memory** comes in 2 MB pages where that fits.
- **Processors** share work between whole cores first and rest longer when idle. Programs can use AVX-512.
- **Network:** selective acknowledgements, and large segments on supported adapters. The web and FTP servers send files in larger pieces.

### Fixed

- **Data loss:** when several threads or programs changed the same file at once, writes could get lost or end up in the wrong place. This also affects 0.4.4850, so please update. A file that is deleted while a program still writes to it no longer damages others.
- **Data loss:** a folder disappeared when only the case of its name was changed. This also affects 0.4.4850.
- **Data loss:** files on network folders (SMB) could be written into the wrong file. This also affects 0.4.4850: do not write to network folders with older versions, and compare files you copied there with the originals. Overwriting, renaming and creating folders work now, and a full or unreachable server is reported.
- Large Linux programs no longer freeze when they start another program.
- What a Linux program changed in a mapped file is kept, even if the program is ended by force.
- Switching off from the sign-in screen works after a change of the resolution.
- Pictures and icons are sharp at 125, 150 and 175 percent.
- Bluetooth drivers from an update are kept, and prepared drivers can be updated and removed.
- App starts are no longer lost while another app asks for permissions.
- A program that crashes while it writes no longer blocks the file system or the restart, also on a busy disk.
- USB drives with FAT that are plugged in at startup appear in Finder.
- `fsck.exfat` checks large drives within seconds. It does not repair them.
- Setups in MSI packages start much faster when large programs are installed.
- Word centers lines with a euro sign correctly.
- Many short programs in quick succession no longer use up the memory.
- Python programs for Linux can use encrypted connections, so pip installs packages.
- The installer lists every destination once and in plain words.
- Search finds apps by their English and German names, and desktop shortcuts of Windows programs work.
- Status messages use symbols and plain text instead of colored text.

### Security

- **Certificates of servers are now checked.** Earlier versions, including 0.4.4850, encrypted connections but accepted any certificate, so somebody in the same network could have pretended to be a server. This affected Surf, anyMail, the App Store and other anyOS programs. Updates of anyOS itself were protected by their own signature. Please update.
- If something is wrong with a certificate, a dialog explains it and you decide. **Settings → Certificates** lists the servers you trust. Trusted authorities come from Mozilla's list, which is part of the system and updates itself.
- Certificates that their authority has revoked are refused. If a server leaves out part of its chain, anyOS gets the missing part itself. You can add the authority of your company in Settings.
- Only the program that asked can read an answer of the keyring.
- Protection against Spectre attacks between users and sandboxes, and UMIP.
- Intel processors before 2019 are not yet protected against Meltdown and MDS.

### Known issues

- PowerPoint does not show the slide and its preview yet. Word cannot create PDF files, and Excel is slow when a program fills many single cells.
- In Office, a dialog can slip behind the main window when you click that window, and the program then seems frozen.
- Automatic saving in Word and Excel is untested. Save your documents yourself.
- AVM has no 3D graphics for guests, no Secure Boot and no TPM, so Windows 11 cannot be installed. Sound has short gaps. It has only been tested on AMD processors.
- Visual Studio 2026 is not usable yet. Its installer copies all packages, but we have not seen it finish.
- Surf cannot continue an interrupted download or print. Google Search, Deutsche Bahn and Stack Overflow turn it away.
- Linux support downloads its base from the internet before the first Linux app is installed.
- Finder shows files larger than 4 GB with a size of 4 GB. Their content is complete.
- The first start of an Android app after booting can take a minute on a slow or busy drive. Android 3D graphics have only been tested on a virtual graphics card.
- The Android emulator in Android Studio needs 16 GB of memory.
- Mac apps do not show Chinese, Japanese and Korean characters yet, windows with web content stay empty, and programs made with Swift do not start. DaVinci Resolve does not run.
- YouTube plays with picture and sound, but without signing in playback stopped after a little less than a minute in our tests.
- On some notebooks the graphics processor is not accelerated yet.
- Windows drivers, such as those for Intel Wi-Fi, are not part of this download. With a wired connection, Settings → Update finds them, or use Install-Preparation.

### How this was tested

All tests ran in virtual machines on an AMD processor.

- The kernel tests passed. A full run with Linux and Windows programs, repeated after a restart, passed on version 0.5.5767. The only change since then is the introduction in Forger.
- This ISO was installed on an empty NVMe drive and on an empty SATA drive. Claude Code was then installed from the App Store and started, and Surf opened GitHub.
- An installation of 0.4.4850 was updated with the signed files of this release. It restarted, and Claude Code still worked.
- Version 0.5.5767 also builds from a fresh copy of the source on an empty Ubuntu 26.04.
- Not tested with this version: real computers. The areas above were tested by their own runs during development, some of them on slightly older versions.

## Between 0.4.38 and 0.5

See the [releases page](https://github.com/brianmayclone/anyos/releases) for these versions.

## v0.4.38 — 2026-03-13

### Bug Fixes

#### Ventoy Black Screen Fix (VBE Framebuffer Offset)
- **Root cause**: bochs-drm (Linux DRM driver) allocates framebuffers at arbitrary offsets within VRAM via GEM/VRAM helpers, then sets VBE registers `X_OFFSET` (reg 8) and `Y_OFFSET` (reg 9) to point the display start to that offset. CoreVM was always reading from VRAM base address `0xE0000000`, missing the actual framebuffer at e.g. offset `0x300000`.
- **New FFI**: `corevm_vga_get_fb_offset()` — reads VBE offset registers and calculates the byte offset into VRAM where the active framebuffer starts
- **vmmanager + vmctl**: Both updated to read from `0xE0000000 + vbe_offset` instead of `0xE0000000`
- **Result**: Ventoy 1.1.10 GUI now renders correctly at 1024×768×32

#### BAR2 MMIO Layout Fix (QEMU bochs-display Compatibility)
- **SvgaDispiMmioProxy**: Corrected QEMU BAR2 MMIO layout — VBE DISPI registers live at offset `0x500` within BAR2 (not at offset 0), VGA I/O ports at offset `0x000`
- Fixes VBE register reads/writes from Linux bochs-drm driver running inside guest

### Features

#### CoreVM Device Improvements
- **CMOS/RTC**: Full date/time registers (seconds through year), status register A/B/C with periodic interrupt support, NMI masking, 13 standard CMOS RAM fields
- **fw_cfg DMA**: Complete DMA read transport (`FW_CFG_DMA_CTL_READ`), `etc/e820` table generation from memory map, `etc/acpi/tables` and `etc/acpi/rsdp` ACPI table serving
- **AHCI**: COMRESET/COMINIT handshake (SStatus transitions), PxIS register accumulation, proper PxCI bit clearing after command completion
- **PS/2 Controller**: Output buffer status tracking, sequential scan code delivery, proper status register bit management
- **SVGA**: Text mode detection from VBE register writes (BPP=0 or enable-bit cleared), improved mode change logging

#### vmctl CLI Enhancements
- Enhanced framebuffer diagnostics with VBE offset display
- Improved screenshot capture using correct VRAM offset
- Better graphics mode detection and status reporting

#### KVM Backend
- Duplicate memory region detection and removal before re-registration
- SIGALRM-based timer for periodic KVM_RUN exit handling
- Improved vCPU cancel/exit tracking

### Statistics
- **15 files changed**, ~880 lines added, ~264 lines removed
- **5 commits** since v0.4.37

---

## v0.4.0 — 2026-03-11

### Features

#### Fullscreen Mode Support
- **Alt+Enter toggle**: Windows registered as fullscreen-capable can enter/exit fullscreen via Alt+Enter
- **Ctrl+Alt+Del escape**: System-wide hotkey to force-exit fullscreen mode
- **Compositor integration**: Full-screen window hides menubar, background, and other windows; `damage_all()` ensures correct redraw on exit
- **Automatic SHM resize**: anyui automatically resizes window SHM buffer to screen dimensions on enter and restores original size on exit — no per-app resize code needed
- **Direct framebuffer access** (kernel syscalls `sys_grant_framebuffer` / `sys_revoke_framebuffer`): Maps GPU framebuffer at VA 0x19000000 into fullscreen app for zero-copy rendering
- **LibGL fullscreen rendering**: `gl_init_fullscreen()` / `gl_swap_buffers_fullscreen()` copy rendered frames directly to the mapped framebuffer, bypassing SHM compositing
- **IPC protocol**: New commands CMD_SET_FULLSCREEN_CAP (0x1030), CMD_REQUEST_FULLSCREEN (0x1031), CMD_EXIT_FULLSCREEN (0x1032) with corresponding responses and events
- **GLDemo**: First fullscreen-capable app — Phong-shaded 3D scene renders at native screen resolution in fullscreen

#### Stack: Kernel -> Compositor -> libcompositor -> libanyui -> App
- Kernel: `sys_grant_framebuffer` / `sys_revoke_framebuffer` syscalls (259/261), `unmap_page_in_pd` for foreign address space unmapping
- Compositor: `enter_fullscreen()` / `exit_fullscreen()` with layer visibility management, `FullscreenCapability` per window
- libcompositor: 3 new DLL exports (set_fullscreen_capable, request_fullscreen, exit_fullscreen)
- libanyui: Fullscreen events (EVENT_FULLSCREEN_ENTER/EXIT), automatic window resize on transitions
- libanyui_client: `Window::set_fullscreen_capable()`, `on_fullscreen_enter()`, `on_fullscreen_exit()`, `get_fullscreen_info()`
- libgl: `gl_init_fullscreen()`, `gl_exit_fullscreen()`, `gl_swap_buffers_fullscreen()` with FXAA support

### Statistics
- **26 files changed**, ~1,087 lines added
- Full-stack feature spanning kernel, compositor, 6 libraries, and 1 app

---

## v0.3.164 — 2026-03-11

### Performance

#### libgl Rasterizer — Heap Allocation Fix
- Eliminated per-frame heap allocations in `draw()` and `draw_elements()` that caused gradual FPS degradation (60 FPS → 4 FPS over time)
- Replaced `Vec` clones with raw pointers, stack-allocated arrays, and reusable static buffers
- Prevents heap fragmentation in long-running 3D applications

#### CoreVM Optimizations
- Enhanced control flow and memory management in the x86 virtual machine engine

### Features

#### ARM64 Architecture (v0.3.164)
- Improved exception handling with better fault diagnostics
- Enhanced SMP initialization sequence
- Improved syscall management for AArch64

#### ACPI & Interrupt Routing
- Implemented DSDT with `_SB.PCI0._PRT` for proper PCI interrupt routing
- Direct GSI (Global System Interrupt) routing for PCI devices
- Enhanced IOAPIC and LAPIC debugging output
- LAPIC LINT0/LINT1 properly unmasked for PIC interrupt acceptance
- Improved IRQ vector mapping with better LAPIC priority handling
- Refactored LAPIC timer handling with proper IRQ fallback logic

#### CoreVM x86 Emulation
- Added `RDFSBASE`, `RDGSBASE`, `WRFSBASE`, `WRGSBASE` instruction support (FSGSBASE)

#### Clock App
- Migrated to modern anyui framework
- Added countdown timer with desktop notifications

#### Physics Engine (libgl)
- Added `linear_damping` property for rigid bodies

#### Settings App
- Added toggle for serial verbose output

### Bug Fixes
- Fixed PIC delivery logic with proper fallback to LAPIC
- Improved terminal rendering and input handling
- Fixed compositor window input handling edge case

### Statistics
- **50 files changed**, ~3,100 lines added, ~1,000 lines removed
- **18 commits** since v0.3.161

---

## v0.3.161 — 2026-03-09

### Major Features

#### Terminal Emulator Rewrite
- Complete rewrite from legacy UI to the modern **libanyui** framework
- **7 color themes**: Default, Dracula, Solarized Dark/Light, Monokai, Nord, Gruvbox, One Dark
- **Unicode support**: CJK wide characters (2-column rendering), combining/diacritical characters
- **Hyperlinks**: OSC 8 protocol with Ctrl+Click to open
- **5000 line scrollback** (up from 500) with visual scrollbar and regex search
- Full **ANSI escape sequence** support: 256-color, true-color, bold, italic, underline, strikethrough, blink, reverse video
- **Alternate screen buffer** for vi/nano/htop
- **Mouse tracking** (modes 1000, 1002, 1003, 1006 SGR)
- **Bracketed paste mode**
- **Shell features**: Job control (bg/fg/jobs/Ctrl+Z), logical operators (&&, ||, ;), pipes, redirection (>, >>, 2>, <), variable expansion ($VAR), command substitution ($(cmd)), here-documents (<< EOF)

#### Physics Engine (libgl)
- New **rigid body dynamics engine** integrated into libgl.so
- Collider types: sphere, infinite plane, axis-aligned box
- Configurable gravity, mass, restitution (bounciness)
- Semi-implicit Euler integration for stable time-stepping
- Per-body forces, impulses, and angular velocity
- **20 new C FFI exports** (libgl total: 105 exports)

#### Signal Handling & Job Control
- Enhanced `kill()` syscall: now accepts signal parameter (SIGKILL, SIGTSTP, SIGCONT, etc.)
- **13 signal numbers** documented and implemented (SIGHUP through SIGTTOU)
- New `ThreadState::Stopped` for proper job control
- `try_waitpid()` returns STOPPED status (0xFFFFFFFD)
- SIGCONT properly clears pending stop signals
- New `send_signal()` helper in anyos_std

#### Window Management
- **Edge snapping**: Drag windows to screen edges for half-screen tiling
- **Window tiling**: Auto-arrange all windows in a grid layout
- Improved modal dialog z-ordering above popup menus

### New Applications

- **Notifications** — Desktop notification history viewer with DataGrid UI and JSON persistence
- **Forger** — 3D voxel world with Minecraft-style block terrain (uses libgl physics + software rasterizer)

### Improvements

#### FTP Client (`ftp`)
- 5 new local commands: `lpwd`, `lcd`, `lls`, `lmkdir`, `lrm`
- Tab completion for remote files
- Improved help with separated remote/local command sections

#### `ls` Command
- `--color` flag for colorized output (blue=directories, cyan=symlinks, green=executables)

#### libanyui
- **Tooltip system** with 500ms hover delay
- `anyui_canvas_draw_text()` for text rendering on Canvas widgets
- Font rendering to raw pixel buffers

#### Kernel
- New `SYS_SET_SERIAL_VERBOSE` syscall (283) for runtime serial debug output control
- `serial_verbose_println!()` / `serial_verbose_print!()` macros for conditional driver logging
- Improved signal delivery and scheduler re-entry after SIGCONT

#### Forger (3D Demo)
- Half-resolution rendering for performance (4x pixel reduction)
- Reduced view distance and chunk generation for software rasterizer stability
- Backface culling enabled

#### GL Demo
- Physics integration demo with bouncing spheres
- Skybox and improved scene rendering

### Bug Fixes
- `glUniform1f()` now correctly broadcasts value to all 4 components
- Fixed window drag accidental snapping (only snaps when mouse actually moved)
- Fixed modal dialog z-order above popup menus
- Improved VNC keyboard input handling

### Statistics
- **184 syscalls** (was 183)
- **105 libgl exports** (was 85)
- **29 GUI applications** (was 27)
- **152 files changed**, ~9,700 lines added, ~2,700 lines removed

---

## Previous Releases

See git log for earlier release history.
