# Desktop regression checks

Run the [x86-64 checks](revision-x86_64.md) on a disposable snapshot.
Record the build, resolution, scale, theme and language with each finding.
Compare a fresh launch with the same window left open while changing
settings. Repeat with both short English and longer German labels.

| Display | Theme and scale | Check |
| --- | --- | --- |
| 1024 × 768 | Light and dark at 100% | Open Settings, Finder and a file dialog. Check that controls stay visible, labels fit and the default action is reachable by keyboard. |
| 2560 × 1440 | Light and dark at 150% and 200% | Switch themes and scale with menus and documents open. Check text baselines, icon sharpness, pointer targets and popup placement. |
| Multiple displays, where available | Different scales | Move a window between displays, disconnect one and confirm that the window and its dialogs remain accessible. |

## Interaction checks

- [Desktop appearance](../tests/graphics/desktop_theme.py). Change the theme,
  sign out and return. Check active and inactive windows, the menu bar and Dock.
- [Window controls](../tests/graphics/window_chrome.py). Hover, press, drag
  away and release. Verify that only an intended click performs the action.
- [Terminal tabs](../tests/graphics/terminal_tabs.py). Open enough tabs to
  fill the strip. Resize, switch tabs and close one at the edge.
- [File dialogs](../tests/graphics/dialogs.py). Cancel a replacement, verify
  the original, then save a new document and reopen it.
- [Desktop files](../tests/graphics/desktop_files.py). Check name collisions,
  cancelled drops, removal of a test volume and switching accounts.

## Reporting a result

Describe the smallest sequence that reproduces the problem. Include a
screenshot for clipping or alignment errors. For stalls, record input
latency or frame times while opening menus, scrolling or dragging.
Keep personal data out of captures. Report checks requiring unavailable
devices or network access as unverified.
