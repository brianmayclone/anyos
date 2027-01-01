# Classic Windows packages in the Store

Run the library tests from a workspace that includes the Store dependency.

```sh
cargo +stable test -p libmsstore --lib --features host,installation --target x86_64-unknown-linux-gnu
```

The host suite covers installer selection, receipt parsing, competing catalog
entries, fixed arguments, cancellation and MSI cache verification. It never
launches WXE. Use a disposable copy of an ISO installation for the checks
below. Record the build, account role, package ID, source, version and full
digest. Keep the system prompt and final Store state in separate screenshots.
Do not include account details or credentials in reports.

## First Windows menu sync in a new account (#3104)

Use a fresh private overlay with the offline Windows runtime and a personal
account that has never launched a Windows program. Place synthetic executables
under `Tools` on drive C and local shortcuts targeting them under
`ProgramData/Microsoft/Windows/Start Menu/Programs`. Use a text product
version, a numeric product version and an executable without version data.

1. Run `wxe apps` as the account's first WXE command. Check exit status 0
   and the saved list in the account's `AppData/Local/anyOS/start-menu`.
2. Read each new launcher's `Info.conf`. Compare the first two versions
   with the executable metadata and check for an empty third version.
3. Repeat the command. Require exit status 0 again, the same version
   fields and no duplicate launchers.

Check the exit status of each sync independently of the metadata reader.
The first command can publish all shortcuts yet fail to save the list.

### Check the visible version in Settings

In a fresh snapshot, point the first test shortcut at the 64-bit PuTTY 0.85
executable. Verify the file against the [publisher's SHA-256 list](https://the.earth.li/~sgtatham/putty/0.85/sha256sums)
before staging it. Keep the executable outside the repository. No program
launch is needed. Use the other two shortcuts as controls.

After the sync, open Settings and search for Apps. Compare the three rows
with their respective `Info.conf` files. PuTTY supplies the text
`Release 0.85` and a numeric product version of 0.85. The list should show
`v0.85`, the numeric control should show its own version, and the entry
without version data should have neither a placeholder nor a lone `v`.

### Refresh existing shortcuts (#3078)

In the same account, create three shortcuts to programs with product version
1.0 in the personal Windows start menu. Publish them with `wxe apps`. Keep the
shortcuts in place and replace only their targets with the three files above.
Run `wxe apps` twice, checking exit status and metadata after **each** run.
The two known versions must change on the first run and stay the same on the
second. The third launcher loses its stale version. A legacy 1.0 without a
`version_source` is hidden in Settings. A real 1.0 from the executable
remains visible. Compare all fields other than `version` and
`version_source` byte for byte.

## External removal of a Windows shortcut (#3078)

In a disposable guest with a Windows application installed, open its
details from **Installed**. Switch to another window and return without
changing anything. The same details should remain open.

Remove the application in Settings while the Store stays open. Once its
shortcut is gone, return to the Store without pressing **Refresh**.
The obsolete detail page should close and the installed list should no
longer offer that shortcut. Repeat with a different app's details open.
Those details should remain visible.

For an offline check of the Store alone, add a test bundle to a private
overlay under `/Applications/Probe.app`. Its `Info.conf` needs a name, an
ID and a Windows shortcut reference.

```ini
name=Aaa Probe
id=test.removed3078
version=2.3
wxe_link=Probe.lnk
```

Rename only this fixture's `Info.conf` in the guest while the Store is in
the background. Check the same list and detail transitions. This exercises
shortcut discovery without running an uninstaller or testing permissions.

On the fresh English 1024×768 fixture image, the first two installed apps
must be Aaa Probe and About anyOS. Run each case on a separate temporary
snapshot of that same fixture image with Pillow installed on the host.

```sh
python3 tests/compat/store_shortcut_removed.py --image build/shortcut-fixture.qcow2 --nvme --output build/shortcut-removed
python3 tests/compat/store_shortcut_removed.py --image build/shortcut-fixture.qcow2 --nvme --output build/shortcut-other --other
```

Inspect `verify-detail.png` and `verify-returned.png`. The first run should
return to Installed. The second should stay on About anyOS. In both runs,
`verify-list.png` should show one fewer app and no Aaa Probe.

## Local shortcut icons (#2322)

Use a clean English 1024×768 guest with Pillow on the host. The test puts
four synthetic Windows shortcuts into a temporary overlay. Two use the
Studio icon from this repository. For each category, check the neutral
placeholder and local artwork in Installed and on the detail page. No
Windows executable or network connection is required.

```sh
python3 tests/compat/store_shortcut_icons.py --base build/common-base/clean --nvme --output build/shortcut-icons
```

## Offline retry and oversized product information (#3045)

Use a fresh image containing the updated Store and an English 1024×768
desktop. The test requires Pillow and sends the searches `pdf24 creator`
and `putty` to the German Microsoft catalog.

```sh
python3 tests/compat/store_catalog_retry.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-catalog-retry
```

With the virtual link down, the first search must offer **Retry**. After
reconnecting, retrying the same query must show **No free Microsoft Store
results**. The PuTTY search must then show **Microsoft Store included**
and a result. The test checks the button fill and label positions and saves
the three states as `offline`, `skipped` and `included`. It never chooses Get.

This is a live catalog check. On 31 December 2026 the manifest for
`XPFD51H3VQZFM0` exceeded 512 KiB. If the results change, inspect the
screenshots and check the current manifest before diagnosing a regression.
The library tests cover fixed and chunked response limits independently.

## Keyboard search

Use an offline English desktop with online search enabled. Type `putty`
into the search field. Check that the local result remains visible and
the **Search Microsoft Store** button is idle. Press Tab until the focus
outline reaches that button. Press Enter and check that the unavailable
message offers **Retry**. Return to the search field without changing the
query. Press Shift+Tab once to focus the PuTTY result and again to reach
**Retry**. Press Space to retry.

For an exact count in a temporary test build, log a fixed marker just
before the call to `libmsstore::search` in the Store worker. Omit the
query. Check for zero markers before Enter, one after Enter and two after
Space. Moving focus alone must never start a search.

## Search settings by keyboard

In a disposable English profile with Microsoft searches enabled, search
locally for `putty`. Press Ctrl+F, Tab and Enter to open Store settings.
Use Tab and Space to turn off Microsoft searches, then Escape to close.
The local PuTTY result and query should remain, with no online search
button. Reopen settings and check that the box is still clear. Repeat
the toggle and Escape to restore the previous setting and search button.
Open settings again and use Tab twice, then Enter on **Close**. Verify
that the query and both search options are unchanged.

## First launch without consent

On a fresh English 1024×768 desktop, run the offline check with Pillow.
The test opens Updates and Installed, returns to Discover, declines the
terms and checks that the same page appears on the next launch. Compare
`verify-terms.png` and `verify-reopened.png` to confirm the unchecked box
and disabled Accept button. Inspect the two maintenance pages separately.

```sh
python3 tests/compat/store_decline.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-decline
```

## Keyboard review of the selected edition

The original offline regression in `store_keyboard.py` assumes that
the catalog appears immediately after the launch permission prompt.
On a fresh image with first-use terms, it stops before the search.
Use `store_decline.py` for that first-launch flow. A failure to focus
a result while the terms are visible does not establish a keyboard bug.

For images that open directly to the catalog, run the keyboard test with Pillow.

```sh
python3 tests/compat/store_keyboard.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-keyboard
```

The test checks the result focus, the review window of the Store process,
the restored view after Escape and the return to the result list. It then
turns off Microsoft searches, restarts the Store in the same profile and
checks that the local result remains while the online button stays hidden.
Finally it restores the option. This offline check covers the visible setting
across a process restart. It does not measure network traffic. Inspect
`verify-review.png` for the publisher, version and URL. The test does not
read the text or approve installation.

Open the offline Store, press Ctrl+F and type `putty`. Press Shift+Tab once.
Check that the outline surrounds the icon, title and description while
**Get** remains outside it. Press Enter. The PuTTY page should open with
**Linux** selected and no installation prompt. Press Ctrl+F again.
Check that the query and detail page are unchanged. Press Shift+Tab to
focus **Windows**. Press Enter and check that only the edition changes.
No installer review should
open yet. Press Ctrl+F again and then Shift+Tab twice to reach
**Get**, passing the alternative **Linux** card.
Check the focus outline. Press Enter once and verify that **Review
installation** shows PuTTY, WinGet, the version and the installer URL.
Press Escape. Check that the Windows card remains selected and **Get**
still has focus. Compare the page with the capture taken before Enter.
Check the log for any new installer staging file or WXE launch during
the dialog and after dismissal. Press Alt+Left to return to the PuTTY
result. A second Alt+Left should leave the list unchanged.

For a two-column search grid, type `editor` and press Shift+Tab. Check
that Right moves focus to the next column and Down stays in that column.
Press Space and compare the detail title with the last focused result.
Check that no installer starts. Repeat on the second results page.
Press Alt+Left and verify that the search text, page number and visible
results match those before opening the detail page.

## Microsoft Store entries without an installer (#2899)

Use an English 1024×768 desktop with a fresh profile, network access and
Pillow. This test submits `windows calculator` to the German catalog.

```sh
python3 tests/compat/store_listing.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-listing
```

Check `verify-result.png` and `verify-details.png` for **Windows Calculator**
by Microsoft Corporation. Both views should show **Not supported yet**
without a **Get** button. The script checks label widths in the English
layout. Verify the wording visually. **Hide unsupported apps** should
remove the entry in `verify-hidden.png`. Clearing the filter should restore
the same listing in `verify-restored.png`. This checks catalog display only.

## Switch between PuTTY installer sources (#2899)

Use a fresh English 1024×768 profile with the bundled WinGet catalog,
network access and Pillow. This check submits `putty` once to Microsoft,
then disconnects the guest network before repeating the search.

```sh
python3 tests/compat/store_sources.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-sources
```

The test opens the Windows review using the keyboard and dismisses it
with Escape five times. Inspect the source lines in `verify-local.png`
(WinGet), `verify-live.png` (Microsoft Store) and `verify-restored.png`
(WinGet again after turning off online search). Re-enabling the option
should leave WinGet selected in `verify-enabled.png`. The disconnected
search should show Retry in `verify-retry.png` and still offer the same
WinGet installer in `verify-offline.png`. The automated checks
compare the source label widths, the product, publisher and version
area, and the restored review body. They also check the log for unexpected
installer activity. No installation is approved.

Both catalogs listed PuTTY 0.85.0.0 on 31 December 2026. A change to
either listing or to the English layout requires reviewing the captures.

## Slow transfers

On a disposable personal account, request a verified classic package into a
private temporary directory. In the progress callback pace the file writer
to about 12,000 bytes per second for a 3,846,144-byte package. This takes
more than five minutes and stays within the additional time earned by those
bytes. Verify the download succeeded, then remove the file without running
it. Disconnect the guest network and repeat the download. Verify a bounded
failure and absence of the final file.

Start a fresh download online and disconnect the network after the first
64 KiB. Allow buffered bytes to drain. Check that the transfer fails, that
neither the final file nor its temporary part remains, and that the time
from the last progress event stays bounded. The host test separately exercises
split payloads, the clock wrapping around and unchanged catalog deadlines.

## Install and reopen

1. Choose a classic EXE from WinGet, such as 7-Zip. Install it and check the
   actual version and launcher in the menu. Reopen the Store offline and
   check that Open starts the intended application.
2. After installing PuTTY from the Microsoft Store, call `install` again
   with the product from `installed_products()` and then with the bundled
   WinGet entry. Check for `Already installed` and `Already installed from
   another listing`, respectively. Neither attempt should create a staging
   folder, fetch a payload, request approval or start another installer.
   Confirm the original installation still appears exactly once. The host
   test also simulates a conflicting receipt or shortcut appearing during
   the download, before setup starts. A changed receipt for the selected
   product must stop setup even if the package would otherwise look like
   an update.
3. For an MSI such as PuTTY, verify the launcher, WXE receipt and original
   cached package after a restart. Confirm the full SHA-256 digest matches
   the download. Check that an unrelated launcher in the same folder does
   not appear as a second installation of this product.

## Isolate a damaged receipt

In the disposable guest, place a truncated private file named
`winget.Example.Tool.receipt` in the account's Store receipt folder.
Check that a warning appears in the log and the original bytes stay intact.
Install an unrelated product and reopen the Store. Its verified launcher
and supported actions should remain available. A damaged receipt cannot
supply an uninstall command. Setup must stop if its own receipt is damaged
or if an existing installation cannot be attributed to a verified receipt.
Directory, ownership, permission and I/O failures must still stop the scan.

## Cancel and remove

1. Run each cancellation case on a fresh copy. Cancel the system prompt for
   an EXE requiring approval and check WXE status 1223. For a machine MSI
   the Windows Installer status should be 1602. Check for one Store attempt
   and no new receipt or staging folder. An unavailable authorization path
   (1925 or 740) is a separate error.
2. With an authorized installation, remove the product. Confirm that the
   launcher and corresponding registration are gone, then reopen the Store
   offline. A menu shortcut alone must never authorize an EXE uninstaller.
3. On a disposable copy only, change the cached MSI bytes. The Store should
   reject this installation as unverified and refuse removal by product code.

## MSI authorization across process boundaries

Use the x64 PuTTY entry from Microsoft Store on a disposable installation
with a personal account. Check the command shown in the system prompt and
the process that actually runs after authorization. The initial process
alone cannot verify this transition.

| Installer architecture | Expected engine in the prompt | Expected executable type in the guest log |
| --- | --- | --- |
| x64 | `C:\Windows\System32\msiexec.exe` | `pe32+` |
| x86 | `C:\Windows\SysWOW64\msiexec.exe` | `pe32` |

1. Cancel installation at the system prompt. Confirm status 1602, no second
   engine process, and **Get** on the selected edition.
2. Start a new installation from **Get** and approve it. Match the child
   process to its parent using the guest log. Both engines must match the
   selected architecture and exit successfully. Confirm **Open**.
3. Cancel **Remove**. Confirm status 1602, no second engine, the removal
   cancellation message and the same installed edition.
4. Choose **Remove** again and approve. Check both engines against the
   recorded installer architecture. Confirm successful removal and **Get**.

For step 1 on x64, run the following check in a clean English 1024×768
guest with network access and Pillow.

```sh
python3 tests/compat/store_msi_cancel.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-msi-cancel
```

The test compares the visible PuTTY 0.85.0.0 review with the previously
inspected pixels before requesting a download. If the review changes,
inspect the product, publisher, version, source and terms before updating
the reference. Check `verify-prompt.png` for the System32 command,
`verify-cancelled.png` for cancellation and `verify-returned.png` for
**Get**. The test compares the button with the original **Get** and
requires status 1602 from both the x64 engine and its parent. It selects
**Get** again, compares the reopened review with the original and presses
Escape. It compares the details revealed under the review with the same
area before retrying. Check `verify-retry.png` and `verify-dismissed.png`.
No error alert or second Windows process should appear. The test never
enters an administrator password.

Run the x86 case separately with a matching package. A successful x64 run
only verifies the x64 row.

## Evidence boundaries

Only programs with matching local Store receipts are listed. A successful
setup exit without a matching launcher is inconclusive. The worker keeps
the verified installer in a unique, owner-only folder under the account's
`.msstore` directory until WXE returns. Another process of that same user
can still change files between verification and execution. Treat a full
progress bar, a launcher alone and a privileged technical run as separate
observations from a completed installation on a personal account.

## Timing an interactive x64 MSI installation (#2699)

Use a single boot with one Store operation at a time. Confirm **Open** and
the matching receipt separately. In the serial log find the approved
System32 msiexec child TID and the MSI ProductCode from the ownership path.
Run the following command with those values.

```sh
python3 tests/compat/store_msi_timing.py verify.log "$child_tid" "$product_code"
```

The four columns below are consecutive intervals in milliseconds from five
personal-account PuTTY 0.85 x64 guest traces, ordered by child runtime.

| Parent start to child start | Child runtime | Child exit to WXE exit | WXE exit to first durable receipt staging write |
| ---: | ---: | ---: | ---: |
| 10841 | 149 | 39 | 5 |
| 11735 | 192 | 90 | 3 |
| 7865 | 295 | 84 | 5 |
| 11869 | 308 | 51 | 4 |
| 8590 | 367 | 111 | 7 |

Download precedes the first interval. That interval includes interaction
and approval. WXE can still synchronize shortcuts after the child exits.
The final interval includes Store discovery and staging. Receipt readback,
rename and UI refresh happen later. The log lacks a transaction ID on the
staging write, so discard concurrent runs. The tool requires a single
matching ownership commit and a single durable dirty receipt write between
the wrapper start and the next WXE invocation after its exit.

These traces cover different scenarios with uncontrolled cache state.
For comparisons repeat the same interaction on the same baseline with a
fixed installer digest and cache state. Record download and removal separately.

### Isolated receipt publication (#2699)

A separate offline NVMe guest run measured the complete `storage::save`
call, including staging, sync, close, readback, comparison and rename.
The guest used clean baseline `72189c53e8eb`, UID 1000 and a release build
of the library at `b2adcd2dc7` with a temporary test entry point. The
storage implementation was unchanged.

| Operation | Calls | Full save in ms, min / median / max | First durable staging write to return in ms, min / median / max |
| --- | ---: | ---: | ---: |
| Create | 10 | 2 / 3 / 4 | 2 / 2.5 / 4 |
| Replace | 10 | 2 / 3 / 3 | 2 / 3 / 3 |

To repeat on an empty disposable account, use ten distinct synthetic
product IDs. Use the menu and registration pair from the matching tests
and valid bundled MSI metadata. For each ID, pad the description with
`a` until the encoded receipt is 1,022 bytes. Save it, then replace it
with the same length of `b`. Sample `uptime_ms()` immediately before and
after each save. Outside the timed interval, reload the inventory after
each call and check its count, damage flag and the exact encoded bytes
of the new record. All 20 reloads passed. Each interval contained two
durable commits for the same unique staging path, dirty then clean.

This measures one boot with a growing inventory and warm caches after
the first write. The clock resolves whole milliseconds. The intervals
overlap the interactive series at staging, so do not add them to those
measurements. This fixture excludes WXE, shortcut discovery and UI work.
