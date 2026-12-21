# anyOS desktop UI review

16 December 2026 · x86-64 · anyOS 0.4.1426 · baseline through `e8da3c49b` and a follow-up guest build

The strongest parts of the desktop are the restrained [login screen](../assets/screenshots/anyos-login.png), the grouped [Settings dashboard](../assets/screenshots/anyos-settings.png) and the [Activity Monitor overview](../assets/screenshots/anyos-activity.png). They give the eye a clear starting point. Apply that hierarchy first to the global menus, first launch and the small utility windows. The most disruptive problems involve unreadable text, obstructed controls and contradictory system information.

## What was checked

I examined all 51 application bundles in the built image, including eight in Management. I tried launching 50 in offline anyOS guests. Two media apps returned without a window. I reviewed Installer separately from existing ISO captures. This measures the first screen a user sees. It does not establish that every workflow works.

| Guest | Coverage |
| --- | --- |
| 1024 × 768, 100%, dark | Application launches, menus, dialogs, Settings pages, Dock hover and placement, overlap and resize |
| 1024 × 768, 100%, light | Live switch in General, relaunch, Clock, Calculator, anyUI Demo |
| 2560 × 1440, light, 150% and 200% | Menu layout, first-run invitation, Finder, Settings, Terminal, Save, Studio, Activity Monitor and selected apps. Tray popups at 200% |
| 2560 × 1440, 200%, dark | Live theme switch and selected relaunches |

I used snapshot copies of the development UEFI image under QEMU/KVM with four vCPUs, 2 GiB RAM, AHCI, VGA and no NIC. The initial sweep used the tree around `5a707b87f`. I repeated selected checks after the desktop, storage and dialog changes through `e8da3c49b`. The scaled runs used a temporary in-guest client of displayd and anyUI. Guest logs confirmed the resulting mode and scale. The development session used root, English and a German keyboard layout.

**Evidence key.** Linked screenshots live in the repository. Short capture names such as `current/settings` refer to local, untracked `build/diagnose/ui-review/current/guest-settings.png`. Each directory also contains `guest.log`. Other local evidence below is relative to `build/diagnose/` unless specified. The repository screenshots illustrate the named surfaces. Specific defects refer to the indicated guest captures.

## Follow-up verification

The observations below describe the baseline. I rebuilt the affected programs, compositor and libanyui separately and repeated these checks on disposable guest images. Local references beginning with `p1` identify the follow-up.

| Change | Result |
| --- | --- |
| Live appearance | The new [window event](libanyui/anyui-api.md#window) refreshes app-defined colors when the compositor publishes the palette. The LXE invitation remained readable behind other windows. Settings sidebar, page and selection switched together in both directions. See `p1-desktop_theme/invitation-light`, `p1normal/light` and `p1trays/toggled`. Clock received a separate follow-up below. |
| Menus | At 150% and 200%, the logo, titles and dropdowns have separate measured areas. Keyboard navigation selected Settings past a separator. Clicking Settings from the logo menu launched it. Calculator had one title and retained its own commands (`p1mid/app`, `p1mid/system`, `p1scaled/choice`, `p1scaled/app`, `p1scaled/file`, `p1trays/settings`, `p1normal/menu`). The unimplemented Sleep command is disabled. Tile Windows now follows the English system menu. Full localization remains open. |
| Tray | The four panels opened below the 48-pixel menu bar. Sound used light colors and Escape dismissed it. See `p1trays/input`, `bt`, `net`, `sound` and `gone` in the same set. The first pass exposed fixed pixel sizes in panel contents. Live resizing and dismissal during simultaneous panel changes still need testing. |
| Updates | General and Dashboard agree on 0.4.1426. Launching Software Update opened [Settings → Update](system-updates.md) and started `/System/bin/sysupdate`. The no-network result offered a retry (`p1normal/general`, `p1normal/launched`, `p1-desktop_theme/guest.log`). A separate [online installation](system-updates.md#settings) verified the public release after this offline check. The legacy mirror client remains available explicitly. The launcher still prompts for its bundle permissions on first run. |

[Desktop appearance](../tests/graphics/desktop_theme.py), [window chrome](../tests/graphics/window_chrome.py), [Terminal tabs](../tests/graphics/terminal_tabs.py) and [file dialogs](../tests/graphics/dialogs.py) passed at 1024 × 768. Run each with Python 3 from the repository root against a fresh development image. The appearance test expects the first-run LXE invitation and uses an offline snapshot.

### Small displays and HiDPI

The second pass covered Clock and four status panels at 640 × 480 and
1024 × 768 with 100% scale, 800 × 600 with 150%, and 2560 × 1440 with
150% and 200%. All eight world clocks were reachable by scrolling.
Start, pause and reset worked in Timer. The input menu switched from
German to US at 200%. The panel buffers now use the display scale.
Clock still uses fixed UTC offsets. Physical Bluetooth, network and
audio devices and long device lists remain untested. Local captures
are in `p2finalsmall`, `p2finalstack`, `p2final150`, `p2clock200` and `p2tray`.

The LXE first-run prompt now scrolls its explanation while keeping the
buttons visible. At 640 × 480 with 200% scale, Page Down, starting the
bootstrapper, reporting the offline error and dismissing it all worked.
The prompt also fit at 800 × 600 with 150% and 1024 × 768 with 100% and
200%. See `lxe01`, `lxe05` through `lxe08`.

[AVM](avm-control-center.md) was added after the 51-bundle audit. Its
separate checks covered the German interface at 100% and 150%, a live
appearance change, keyboard and relative pointer input.

## Baseline findings in priority order

### 1. Keep text readable through a theme change

Leave the first-run [LXE invitation](../assets/screenshots/anyos-lxe-setup.png) open and switch to light appearance. At both scales, the heading and description almost disappear. In `light/first` the sampled foreground and background were approximately `#E6E6E6` and `#F5F5F7`, about 1.15 to 1 contrast. The same issue is visible in `current/first`. The lower explanation and buttons remain readable. Clock's timer has a similar problem at 100% and 150% (`daylight/clock`, `light/clock`). In `daylight/general` the Settings sidebar still has its dark fill after the rest of the window switches. Reopening Settings restores the matching sidebar.

The reverse switch leaves a light sidebar against dark content (`dark/toggled`). Review `apps/lxemanager/src/ui.rs::build`, `apps/clock/src/main.rs::TEXT_PRIMARY` and the sidebar colors in `system/compositor/settings/src/main.rs`. Refresh all colors derived from the theme, including custom canvases and cached panels. Exercise both switch directions with several windows open. The result should match launching each app in the new appearance, including inactive labels and focus rings.

### 2. Use one scale and geometry for the menu bar, popups and input

At 200% the system logo paints over the start of **Settings**, **Finder**, **Activity Monitor** and **Studio**. At 150% the gap is already down to about two physical pixels. The bar is 48 pixels tall at 200%, yet application titles remain tiny. Input, Sound, Network and Bluetooth panels start around y = 26–28 and tuck under the bar. Sound stays dark in light appearance. After Escape and opening the system menu, Sound remains open beside it (`tray/apple`, `current/traymenu`).

Compare `light/settings`, `retina/finder`, `retina/anycode`, `current/settings` and `current/trayinput`, `traybt`, `traynet`, `traysound` in the same set. In `system/compositor/compositor/src/menu/`, check `types.rs` (13 px type, title origin 30, system target 28), `mod.rs::recompute_title_layout` and `rendering.rs`. Share measured logo bounds, baseline, row height and hit rectangles with the popup owners in `system/compositor/{inputmon,audiomon,netmon,btmon}`. Test the first and last pixel of each target. Opening another menu or pressing Escape should dismiss the previous one.

The compositor prepends an app menu in `menu/mod.rs::set_menu`. Calculator also supplies its own name, producing **Calculator Calculator** (`daylight/calculator`, `apps/calc/src/main.rs`). Check Shell, Font Viewer and Screenshot for the same duplication. Merge app commands under a single title. Translate “Fenster anordnen” in `menu/dropdown.rs` with the rest of the system menu.

### 3. Reserve the actual work area

Moving the [Dock](../assets/screenshots/anyos-dock-settings.png) to the left covers Settings sidebar icons and parts of labels. On the right it overlaps the window edge. At the bottom it obscures the last world clocks and the foot of Mouse Test (`tray/left`, `tray/right`, `defaults/clock`, `settings2/mouse test`). Clock uses a fixed, non-resizable height of 700 in `apps/clock/src/main.rs`.

Recompute the available rectangle on edge, size, mode and scale changes. Keep title bars and actions reachable, constrain oversized initial windows, and scroll secondary content. Test all three edges with Settings already open, then launch Clock again. Repeat after restoring a saved window position.

### 4. Make Settings trustworthy

On the same image, Dashboard and Update show **0.4.1426**, General shows **1.0**, and the separate Software Update app shows **0.4.0** (`settings2/settings`, `settings2/update`, `settings2/general`, `more/software update`). General has a literal version in `system/compositor/settings/src/page_general.rs`. Compare the fallback in `apps/updater/src/main.rs::current_system_version`. Use a single installed version source and distinguish system updates from package updates. The offline Update page already gives a clear retry action.

In General, Sound and Notifications are created as enabled toggles without change handlers in `build_preferences_card`. Connect them to the actual services and the user's ConfD preferences or omit the switches until ready. Check after logging out and back in. In Devices, the IDE and AHCI controllers appear as “Drive 1” and “Drive 2” (`tray/devices`, `page_devices.rs`). Group controllers separately and name real disks by model and capacity. Network shows zero addresses with no adapter, while the tray explains the missing hardware more directly. Use that explanation on the page too.

### 5. Give every launch a useful next action

Image Viewer and Video Player ask for permission, then return to the desktop on a fileless launch. The usage messages in `more/guest.log` and the early returns in `apps/{imgview,videoplayer}/src/main.rs` explain the outcome. Open a file picker, with a clear cancel path. For VM Manager, replace the empty black preview and tiny plus with **Create a virtual machine** and **Open existing** until a VM exists (`more/vm manager`).

After declining the LXE invitation on this development image, opening LXE Manager offers **Resume** and **Remove** and reports a missing shell (`retest/lxe manager`). Check what `apps/lxemanager/src/inspect.rs` considers a partial installation on a factory-clean image. Preserve recovery for real interrupted installs. LXE Shell should link back to setup. ASL Manager presents another Debian installation path and ASL Console shows a connected status alongside an invalid runtime state (`more2/asl manager`, `more2/asl console`). Explain which choice runs Linux apps and which starts a separate VM.

## Desktop details and regression checks

| Surface | Observed result and follow-up |
| --- | --- |
| Dock corners and right edge | At rest the top highlight tapers on both sides. I could not reproduce a permanent gray extension at the right edge. Hovering over Settings produces a pale disk reaching the shelf edge. It follows the pointer to Terminal and disappears on exit. Compare `tray/dockstill`, `tray/dockend` and `tray/dock`. Check the translucent white fill in `system/compositor/dock/src/render.rs::draw_selection`. Reduce the hover fill during magnification and preserve a distinct keyboard selection. |
| Close, minimize, maximize | Enlarged Terminal corners show clean poles on the colored circles. The [window test](../tests/graphics/window_chrome.py) passed bounds, symmetry, rounded content and Settings page replacement. The permanent gray F1/F2 chips next to the circles distract from window titles. Show them while the shortcut modifier is down. |
| Terminal | The [tab regression test](../tests/graphics/terminal_tabs.py) passed menu overlap, edge click, growth, restore and partial exposure. The missing tab bar did not recur in those cases. The new-tab plus remains a conspicuous dark square on pale tabs (`light/scaled-terminal`). Use the tab strip's own hover and inactive colors in `system/utilities/terminal/src/main.rs`. |
| Runner and permissions | Previously Runner covered the Clock permission title and description (`defaults/clock-perms`). Both `check/clock-perms` and `current/clock-perms` show an unobstructed prompt after the launcher change. The prompt still adds a generic blank sheet in the Dock. Associate the sheet with the requesting app. |
| Open and Save | The [dialog test](../tests/graphics/dialogs.py) passed selection, replacement, sidebar, menu, cancel, save and reopen on the earlier image. After the personal-folder change, a new Notepad [Save dialog](../assets/screenshots/anyos-save.png) starts at `/Desktop` for root, with the name selected, at 100% and 200% (`check/save`, `current/save`). Earlier it opened in the app bundle. Check a second user, unwritable locations and overwrite confirmation next. |
| Finder and [desktop files](../assets/screenshots/anyos-desktop-files.png) | Existing `desktop-dev/screen/guest-{dropped,copied-back}.png` show transfers both ways. `desktop-dev/reg/initial/guest-moved.png` and `restart/guest-document.png` show a moved document and the reopened file after reboot. In `check/finder` the status strip is now neutral, but launch still opens root with swap and system directories visible. Prefer Home or Desktop. Use a volume label and capacity before disk numbers. Reserve opaque icon-caption backgrounds for selection. |
| Tray | The light keyboard indicator is readable again in `current/trayinput`. Align no-device messages, panel padding and dismissal across all four panels. Test long network names, large device lists and simultaneous connection changes with real adapters. |

## Installation, storage and account flows

- **Login and [profile](../assets/screenshots/anyos-profile.png).** The circular portrait and initials fallback give clear account identity. Check long account names, several users, keyboard focus and the same selected picture after a new session. Keep keyboard hints close to the active account.
- **[Installer](../assets/screenshots/anyos-install.png).** The step sequence, single forward action and separate erase confirmation are easy to follow in `install-ui/final-{Welcome,Disk,Review,Progress,Done}.png` from the earlier ISO. Show enough model, bus and capacity information to distinguish two identical disks. Move filesystem terminology into advanced choices. This was an image review of those states.
- **[Disk Utility](../assets/screenshots/anyos-disk-utility.png).** The usage bar and disabled system-volume actions read clearly. With `/boot` selected, “Unmount all volumes” suggests a step that is inappropriate for the running system (`check/disk utility`). Explain that editing the startup disk requires another boot medium. In `volumes/gui1/guest-{preview,format,delete,create,mounted}.png` the preview foregrounds sector counts. Lead with the selected volume, old and new capacity, whether data moves, and what will be lost. Distinguish **Erase contents** from **Delete partition** on confirmation.

## Application and shared control audit

The capture sets below use the lower-case launch name unless a different name is given. The anyOS Code bundle displays the name AnyCode Studio. The recommendations concern the observed state.

| Area and evidence | What to keep or change |
| --- | --- |
| [AnyCode Studio home](../assets/screenshots/anyos-studio-home.png) and [editor](../assets/screenshots/anyos-studio.png), `more2/anycode`, `retina/anycode` | Open Folder and New Project are prominent. Missing tools collapse per environment. All three groups fit at 1024 × 768. Toolbar symbols and secondary labels are very small at 200%. The embedded terminal echoes the command twice in `studio/shell/guest-pwd.png`. |
| Activity Monitor, `tasks/ui-complete/guest-{overview,processes,cpu,memory,storage,network,system,compact}.png` | Keep the consistent cards, graphs and compact view. Raise contrast on chart labels, distinguish task and process counts, and group generic service glyphs by type. |
| Surf, `defaults/surf`, `retina/surf` | A new tab presents an empty white canvas even in dark mode. Theme the empty surface and put focus and a hint in the address bar. Preserve authored page colors. Older guest videos in `build/videos/` show a cut-off logo and horizontal scrollbar in `bild-anyos-119.mp4` at 4 s, the separate in-page desktop in `strati-anyos-119.mp4` at 5 s, and chart strokes extending outside their dark area in `speedometer-anyos-131.mp4` at 425 s. Recheck those frames on a new guest build. No host Surf run was used. |
| anyUI Demo, `defaults`, `daylight`, `light` | Cards, fields, radio buttons and checkboxes remain recognizable. The primary action, pills and selected state compete in the same blue. The asterisk button lacks a visible purpose. Standardize switch colors with Settings. Check long translated labels against measured text and icon widths. |
| Calculator, Clock, Paint, Keyboard, Font Viewer, Screenshot, About anyOS, App Store, `defaults` | Calculator keeps a dark keypad in light mode. Clock mixes German timer hints into English. Paint's color swatches are small beside oversized text-size buttons. Give the dense keyboard grid a clear active layout name. Large font samples clip. Explain disabled Selection in Screenshot. Keep About compact. Soften Store category badges so Get remains primary. |
| Notepad, Diff, Icon Browser, `more2`, `retest/icons` | Tone down the always-blue Notepad status bar. Replace “(none) vs (none)” with two file choices. Many labeled icon tiles still have empty previews after waiting five seconds. Verify both filled and outline rendering and show an explicit fallback. |
| anyMail, anyzilla, Markdown Viewer, Clipboard Manager, Notifications, `more` | Wrap the provider instructions clipped mid-sentence in `retest/provider`. Align anyzilla's language with the menus. Allow room for Save As next to the file status in Markdown Viewer. Move secondary clipboard commands into a menu. Explain the empty notifications list. |
| FTP Settings, VNC Settings, Web Manager, Event Viewer, Disk Usage, `more` | FTP controls extend beyond the initial viewport. Keep Apply accessible. Mask the visible VNC password by default. Avoid sharing the raw capture. Prioritize status and next action above dense management tables. Let low-priority columns collapse before adding horizontal scrolling. |
| AMI Console, Config Explorer, Service Manager, Diagnostics, Backup & Restore, Mouse Test, anyTrace, `manage`, `settings2`, `retest/trace` | Leave margins around dense tables and avoid clipped headings. Explain the effect of stress tests before starting one. Replace “ExternalRef” with a destination name. Keep Mouse Test coordinates and status visible together. Searching for “trace” launched anyTrace while “anytrace” did not. Index both the bundle and display names. |
| GL Demo, anyBench, Minesweeper, Shell, Assistant, Forger, `more2`, `manage/forger` | In `apps/gldemo/src/main.rs`, the live FPS text contacts the last switch. Reserve a measured counter width and expand HW and RT in tooltips. Keep anyBench's clear test tabs. Improve Minesweeper icon contrast on the dark Dock. Give Assistant its own icon. Forger and Assistant open in German in this English session. Increase Forger subtitle contrast. |

## Next verification pass

1. Repeat the theme and scale matrix with Settings, the LXE invitation and a file dialog already open. Compare fresh launch and live change at the same scale. Add fractional scales, 4K, multiple displays and German labels.
2. Extend [desktop file tests](../tests/graphics/desktop_files.py) with name collisions, canceled drops, volume removal and a second account. Exercise Dock auto-hide, keyboard-only navigation, focus restoration and reduced motion.
3. Check dialogs under real network, Bluetooth, audio and storage conditions. Capture error and recovery states. The offline guest did not validate those devices, online updates, Linux or Windows application scaling, full installation, accessibility tools or every destructive flow.
4. Measure input latency and frame pacing while scrolling, dragging and opening menus. Still images and the sampled older videos cannot establish current performance.
