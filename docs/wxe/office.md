# Microsoft Office on WXE

[Windows compatibility matrix](../app-compatibility.md#windows-apps) · [Reproduce the offline check](#reproduce-the-offline-check)

## Opening Office installers from Downloads

On 30 December 2026 we used Surf on a disposable copy of an anyOS
0.6.9436 ISO installation with its first personal administrator account.
Microsoft 365 Apps required sign-in before the desktop suite download.
We stopped at that page.

The Office Deployment Tool 16.0.20527.20150 started from Downloads in
both Finder and Surf. Both launches showed the extraction folder picker
without showing the license dialog first. We cancelled both. The EXE
matched the root test and a separate Microsoft download (3,308,152 bytes,
SHA-256 `28bc762075c758b5ef841fe94487565168deeed59f78ded5d5dfdfb08a9e827a`).

In each launch WXE logged a temporary file followed by error 5 from
`restricted_directory` (mode `0xf00`) and error 123 from `create_directory`.
The first launch then tried to open `\eula.txt` and got error 2. The log
does not identify the path or operation requested from the first service.
Both parent and child exited with code 0 after cancellation.

For [#2883](https://github.com/brianmayclone/anyos/issues/2883) we repeated
both launches on a fresh copy of the same personal installation with only
the kernel replaced (`78ec7f1c8bc1`, reported version 0.6.9439). Surf
downloaded the same EXE again, verified by SHA-256. Finder and Surf both
showed the license text with the acceptance box unchecked. In both runs
`create_directory` returned 183 (already exists) and WXE successfully
opened `eula.txt` under the user's full temporary path, first in
`OWP0001.tmp` and then in `OWP0002.tmp`. Neither previous error recurred.
We cancelled both dialogs before acceptance or extraction. This check
covers the first administrator account only.

For comparison we used Surf as root on a disposable anyOS 0.6.9436
LXE image. Its metadata named an older commit. We compared the kernel ELF,
Surf, Finder, compositor, WXE and WXE UI in the base build with the release
build at `84c2e0fd67`. All six matched. We used the
[desktop download procedure](../../tests/compat/windows_apps.md#office-downloads-through-the-desktop)
without a guest terminal or a manual copy into drive C.

- Microsoft 365 Apps required sign-in to install the desktop suite. We
  stopped there.
- The Office Deployment Tool 16.0.20527.20150 opened its license dialog
  from both Finder and Surf's download list. We cancelled both launches.
- For Microsoft 365 Access Runtime, the German 64-bit link downloaded
  `OfficeSetup.exe`. Double-clicking it in Surf's download list started
  the 32-bit bootstrapper from `/Users/root/Downloads`. WXE logged a
  successful open of `C:\Users\root\Downloads\OfficeSetup.exe`. The
  64-bit Click-to-Run service and client started and the download window
  showed the Access icon.
- We saved the German 32-bit download as `OfficeSetup für Access (1).exe`.
  Finder and Surf displayed the same name.

## Office files in Downloads on 1 January 2027

We started each original German x64 Office program twice in one offline
guest. We passed a file in `C:/Users/root/Downloads/` to the executable
with `wxe run`. The inputs were synthetic files placed in Downloads before
boot. This checks opening by path. It does not exercise browser downloads
or Finder associations. The guest used a disposable overlay of an existing
installation, the rescue desktop and no Office account. The kernel, WXE,
WXE UI and compositor were built from `502ea39c8c` with additional runtime
files from `5647ae911dbe`. We did not independently verify the Office
build number in this run.

| Application | First open | After closing the window and opening the same file again |
| --- | --- | --- |
| Word | `word.docx` showed the title “word”, “January Word 3136”, three words and page 1 of 1. | The text and page count appeared again. Both processes exited with code 0. |
| Excel | `excel.xlsx` showed “January” and “Excel” in row 1 and 3136 and 7 in row 2. | The same four cells appeared again. Both processes exited with code 0. |
| PowerPoint | `slide.pptx` showed one slide with three text boxes. The [title](https://github.com/brianmayclone/anyos/issues/3176) was “Downloadsslide.pptx”. | A new process offered a read-only copy. It showed the slide and a separate document lock warning. |

In PowerPoint we returned from print preview with Escape and closed the
window with Alt+F4. The next launch from a second terminal tab encountered
sharing violation 32 on `~$slide.pptx`. We closed the read-only window with
its title bar button. Both processes still accumulated samples when the
test ended. This [lock after closing](https://github.com/brianmayclone/anyos/issues/3175)
is distinct from [the automation case](https://github.com/brianmayclone/anyos/issues/2679)
where a new process did not start.

All three applications reported an expired trial and disabled editing.
We could only reopen the original files. Saving changes remains untested.
Ctrl+P reported [no installed printers](https://github.com/brianmayclone/anyos/issues/2247)
in all three applications. Word and PowerPoint showed a preview. Excel
said preview was unavailable. The printer selector showed a
[digit 6](https://github.com/brianmayclone/anyos/issues/3174) at its right
edge. There was no PDF printer, so no printed PDF to reopen. The earlier
PDF export results below cover a different operation.

## Word startup and App-V reads on 30 December 2026

We compared WXE at `9f9a86548be4` (A) with a private experiment (B) that
copied App-V registry files of at least 256 KiB from read-only file views
into the parser's existing buffer. Each run used a fresh overlay of the
same offline installation, the kernel from A and the WXE UI from
`a71286e53c96`. The guest used KVM, four CPUs, 6 GiB and NVMe. We ran
`wxe setup` again after the runtime had settled and checked the installed
`wxegdi.dll` and `msi.dll` hashes after shutdown.

From the launch command we sampled the screen every 0.8 seconds. We took
the first frame that stayed within 0.05% of the final image for at least
three samples. We cropped out the menu bar and dock, resized to 256 × 166
and counted RGB channel differences of at least 14. We checked the final
images against the theme picker over Word and the start page without it,
respectively. We returned to the terminal between launches. This measured
visible readiness, without opening a document or checking process exit codes.

| Pair and order | First start A / B (s) | Second start A / B (s) | First 20 s A / B (MiB) | Second 12 s A / B (MiB) |
| --- | --- | --- | --- | --- |
| 1 AB | 18.49 / 10.44 | 4.05 / 3.25 | 274.51 / 248.91 | 63.61 / 36.74 |
| 2 BA | 7.23 / 16.84 | 1.62 / 3.25 | 272.36 / 250.61 | 71.67 / 36.67 |
| 3 AB | 8.02 / 4.02 | 3.22 / 1.62 | 274.89 / 286.30 | 67.23 / 35.71 |

We repeated one A run where the picker first appeared on the second
launch and one B run with host I/O pressure above 20%. QEMU counted
reads for the whole guest. On the second launch the median fell from
67.23 to 36.67 MiB and from 1,280 to 774 read requests. Assigning each
request to the file at its starting cluster puts roughly 33 and 1 MiB,
respectively, in App-V registry files.

The median first and second times were 8.02 and 3.22 seconds for A,
10.44 and 3.25 for B. On 27 December the corresponding Word medians
were 6.0 and 1.2 seconds in seven guests with a different system build.
Host load varied widely. These runs show lower repeat read traffic,
with no reliable improvement in startup time.

## German x64 deployment checks on 29 December 2026

On anyOS 0.6.8685, the Office Deployment Tool completed two fresh installations
in separate VMs with the original system files. Both returned 0. The German
64-bit builds were 16.0.18025.20140 from local media with CDN fallback disabled
and 16.0.20326.20498 downloaded directly from Microsoft. MSI verification passed
in both runs. The [registry protection warning](https://github.com/brianmayclone/anyos/issues/2678)
remains open. Neither test signed in or accepted the license agreement.

For both installations, automation saved and reopened a DOCX, an XLSX and a
PPTX with one blank slide. On 20326, two immediate PowerPoint follow-up calls
failed at [Presentations.Open](https://github.com/brianmayclone/anyos/issues/2679).
Two fresh processes opened the same file after a guest restart. All three files
retained their hashes. Outlook reached the license dialog. Activation and
manual editing remain untested.

### Earlier deployment attempts on 0.6.8375

The initial NVMe checks used anyOS 0.6.8375 with WXE from b7edaf3f12.
These checks did not establish a complete installation.

- **Online, 16.0.20326.20498.** The original deployment tool previously
  stopped with 0xc06d007f while loading RpcBindingCopy. After the
  [local RPC fix](https://github.com/brianmayclone/anyos/issues/2662),
  a second Click-to-Run process and OfficeC2RClient started. Setup wrote
  FileSystemMetadata.xml and displayed the download screen. On two attempts
  the host process ended with status 143 during the download. Neither
  guest log showed a setup error before capture stopped. The cause is unknown.
- **Offline, 16.0.18025.20140.** All 14 media checksums matched and CDN
  fallback was disabled. The integrator reported error 1603 for
  [C2RInt.16.msi](https://github.com/brianmayclone/anyos/issues/2673)
  through attempt 20. The guest reported 6,981 MiB free at one check.
  We stopped this run after about 16 minutes. The setup service could not create
  GAC_MSIL. After directory creation succeeded, MSI verification still
  compared a shared SYSTEM registry value with an earlier assignment.

On a copy of the interrupted offline installation, kernel `c6fc3983f0f5`
and WXE build `d6d26bbd2346` allowed directory creation and verified the
final assignment. The integrator and Click-to-Run helper exited with 0.
The CA_ActionPaneACEs warning (1603) remained. The original deployment
tool's exit status is unknown.

Without signing in, COM scripts saved a DOCX and an XLSX and reopened both
after a cold start of a copy of the guest disk. Both file hashes matched
the originals. PowerPoint saved and reopened a PPTX with one blank slide
in the same process. Outlook reached the license agreement. The testers
left it unanswered. Manual editing was untested.

### PowerPoint presentation creation and SaveAs on 29 December 2026

The offline German Office 18025 installation resumed from the stopped
[MSI test](https://github.com/brianmayclone/anyos/issues/2673). Each
follow-up booted a copy of the same saved guest with both fixes. The guest
used anyOS 0.6.8375, four virtual CPUs and 6 GiB of RAM. No account was
signed in. The test did not accept any prompts.

A first automation attempt with no slides returned 0x80020009 from
`SaveAs(path, 24)`. After a restart a separate test added one blank slide,
saved the presentation, closed it and reopened it in the same process.
That comparison also changed two optional arguments.

The following checks varied the window argument to `Presentations.Add`,
the number of slides and the optional third argument to `SaveAs`. The
format was always 24 (PPTX). When supplied, the third argument was 0.

| Creation call | Slides | SaveAs arguments | Outcome |
| --- | ---: | ---: | --- |
| Add(0) | 0 | 2 | Saved 29,599 bytes |
| Add(0) | 1 | 2 | Saved 30,516 bytes |
| Add(0) | 0 | 3 | Saved 29,583 bytes |
| Add(0) | 1 | 3 | Saved 30,505 bytes |
| Add() | 0 | 2 | Saved 29,788 and 29,775 bytes in two boots. A second Add failed in both. |
| Add() | 0 | 3 | Saved 29,781 bytes. Quit failed. |
| Add() | 1 requested | 2 or 3 planned | Slides.Add failed in both boots before SaveAs. |

The four Add(0) cases shared one process and the probe exited with 0.
The other five probes returned 6 twice, 10 once and 21 twice. The [failing calls](https://github.com/brianmayclone/anyos/issues/2674)
reported 0x80048240 through the Automation exception record.
A privacy prompt was visible in one capture. Its role remains unconfirmed.
All seven saved archives passed CRC checks and contained parseable
presentation XML and the expected number of slide XML files. There
was no manual editing or visual comparison of slide content.

## Word privacy screens after the Office update on 28 December 2026

The [update test](https://github.com/brianmayclone/anyos/issues/2494)
used an experimental system and no signed-in Office account. In the
recorded Word session the license agreement appeared first. A separate
page explained required diagnostics and offered **Weiter**. The next
page offered both **Optionale Daten senden** and **Keine optionalen Daten
senden**. The pointer was over the latter in the capture. A further
page described connected experiences and showed **Fertig**.

The following captures show the Word start page and a blank document.
Word reported that the trial had expired and editing was disabled. The
process exited with code 0. The privacy screens therefore did not prevent
this session from reaching a document. The captures do not establish which
choice was saved, whether it persisted after restart or what data was sent.
This was a review of the earlier run, separate from the fresh installations
and the PowerPoint automation failure above.

## Current desktop results

**Word reaches the document window.** The German x64 build displays a blank page,
the ribbon and the status bar. The Insert tab now lays out multi-line labels
[around inline icons](../../libs/libwxecore/dwrite_layout.h). The earlier
[Browse failure](https://github.com/brianmayclone/anyos/issues/2455)
was fixed. The [additional choice on the Open button](https://github.com/brianmayclone/anyos/issues/1528)
and the [RTF check](https://github.com/brianmayclone/anyos/issues/1202)
remain open.

[![Word showing the German Open view on the anyOS desktop](../../assets/screenshots/anyos-word-open-wxe.png)](../../assets/screenshots/anyos-word-open-wxe.png)

In an earlier deployment, the original installer installed Word, Excel,
PowerPoint and Outlook with Click-to-Run. All four start in German and show their complete windows in the
test VM. Word opens an empty document, Excel and PowerPoint reach their start
pages, and Outlook shows the folders of a profile without an account. **Without
a license Office does not edit**: it says so in a red bar, and Excel and
PowerPoint create no new files. The Microsoft sign-in page opens from the
programs with WebView2. What works after a sign-in is not tested yet.

[Teams](https://github.com/brianmayclone/anyos/issues/1407) comes as a separate
MSIX. The unchanged client starts in the test VM with a local WebView2 runtime
and shows its welcome page about a minute after the boot. **Sign in** opens the
Microsoft sign-in page, which accepts typing. The dialog does not open in every
run. Calls, notifications and everything after the sign-in are untested. The
Dock shows a terminal icon. With the [Direct3D 11 provider](directx.md#direct3d-11-for-pe32)
the browser of Teams draws with Direct3D and DirectComposition. In the test VM,
which has no GPU, the welcome page appears 26 to 47 seconds after the start.

WebView2 is found through the policy for a
[Fixed Version folder](https://github.com/brianmayclone/anyos/issues/1682).
The browser draws without the 3D device. The
[Evergreen installer](https://github.com/brianmayclone/anyos/issues/1187)
uses a separate 32-bit updater even for the x64 distribution and does not
finish yet. Keep both distributions in private test overlays.

The WXE `ApiInformation` compatibility profile reports Foundation 1.0 and
Universal 2.0 for the supported WinRT subset. These versions describe the
projection used by the composition APIs. WXE implements only selected members
of those contracts. Check individual types and members for availability.

### MSIX packages

Open an `.msix` or `.appx` file in the Finder. WXE checks the signature, shows
name, version and publisher, and asks before it installs the package. Its
applications then appear in the launcher. The same on the command line, for the
current user:

```
wxe package info /path/package.msix
wxe package add /path/package.msix
wxe package remove <full name>
```

These run `appxdeploy.exe` in `C:\Windows\System32` with the same arguments.
The exit code is the `HRESULT`. Nothing reaches the disk before these checks
have passed (`win32/msix_archive.c`, `msix_deploy.c`):

- the signature in `AppxSignature.p7x` with its timestamp, chain and revocation
  lists, below one of Microsoft's two code signing roots,
- the signed digests of all archive records, of the central directory, of
  `[Content_Types].xml`, `AppxBlockMap.xml` and `AppxMetadata/CodeIntegrity.cat`,
- the publisher in the manifest against the subject of the signer,
- architecture and version, a newer installed version stays.

Every block of 64 KiB is compared with the block map while the files are
written to `C:\Program Files\WindowsApps\<full name>`. The registration in
`HKCU\Software\Classes\Local Settings\...\AppModel\Repository\Packages`
follows as the last step, so an interrupted installation leaves no package.
An older version of the same family is removed afterwards.

A failed installation deletes the files and registry values it has written.
One that was killed leaves a folder without a registration, which the next
attempt removes. Links in such a folder are removed and not followed.
`tests/compat/test_msix_install.py` runs the installer on the build machine
with changed archives, maps and signatures, names that lead out of the folder,
links, a full disk and a failing registry. `windows_authenticode.py --package`
checks real signatures and foreign certificates.

#### Python Install Manager 26.5

On anyOS 0.6.9436, the first personal administrator downloaded
`python-manager-26.5.msix` from python.org in Surf and opened it from
Downloads in Finder ([#2875](https://github.com/brianmayclone/anyos/issues/2875)).
Both `appxdeploy.exe` and its launcher returned `0x8009200D`
(`AUTH_BAD_MESSAGE`). WXE could not process the signature message.
The installer in 0.6.9436 used the same warning for several errors,
including a missing signature and an untrusted root. The current installer
reports that it could not read the package signature for this status.
The exact field and the signer’s trust chain remain unknown.

WXE accepts the Microsoft package signature profile described above.
The additional vendor checks in `authenticode_vendor.h` cover PE, MSI and
CAB files only. The package check stops before installation on this error.
They accept one or two authorities below a pinned root, as Microsoft’s signing
service for other vendors uses them (`windows_authenticode_chain.py`).
The result applies to this MSIX from Finder. The WinRT staging API and
standalone Python installers have separate paths.

The [offline dialog test](../../tests/compat/windows_msix_messages.py)
compared the two front ends on the same technical root guest
(`a71286e53c96`). A local package with an unreadable signature returned
`0x8009200D` in both runs. Only the warning text changed. For a package
without a signature, both runs returned `0x800B0100` and the dialog
contents matched pixel for pixel. Neither test installed a package.

#### Package identity and trust data

A process belongs to a package if its program lies in the folder of a
registered package whose manifest names the same identity
(`win32/package_identity.c`). The AppModel functions and
`Windows.Storage.ApplicationData` then answer with that identity. It grants
nothing: capabilities, file and registry virtualization, extensions of the
manifest and access control are not implemented. Packages of other signers are
rejected, because only the Microsoft roots are known.

The roots and revocation lists live in `C:\Windows\WXETrust`. Signature checks
download missing ones from Microsoft and renew the lists after three days
(`win32/trust_store.c`). Without a connection the existing files are used, and
checks fail while something is missing or expired.

The x64 package of Teams 26334.1703.5459.7547 (307 MB, 10 983 archive
members) installs in 52 seconds in the test guest on a system without
prepared files, and Teams shows its sign-in page about 19 seconds after its
start. A package with one changed byte fails with `0x80096010`. Tests:
`tests/compat/build-pe-desktop-package.sh` for the identity and
`tests/compat/windows_authenticode.py --package` for the signature.

## Installation evidence

In an earlier run, the German offline installer published the application
files. A launcher run reached **100%** and returned zero. Completion of all background work and
license activation remain unverified. The sections below also record earlier
failures so that individual setup and startup regressions can be reproduced.

| German x64 deployment · 16.0.18025.20140 | Result |
| --- | --- |
| Package verification | Seven cabinets and four catalogs passed signature checks |
| Extraction | All 11,073 files present in staging match the expected sizes and SHA-256 digests |
| Staging | [CompleteStaging](https://github.com/brianmayclone/anyos/issues/341) completed with SHA-256 verification. The [mapping fix](https://github.com/brianmayclone/anyos/issues/730) restored write access for the creator of both sections used by RepoMan. |
| Offline registry | The [registry worker](https://github.com/brianmayclone/anyos/issues/369) merged and staged the registry |
| File publication | [RepoMan](https://github.com/brianmayclone/anyos/issues/388) completed publication using the copy fallback on exFAT |
| Manifest merge | [App-V registration](https://github.com/brianmayclone/anyos/issues/450) completed in the administrator test. Setup read the merged AppX manifest (6,281,937 bytes) after the [CompareStringW fix](https://github.com/brianmayclone/anyos/issues/555). |
| Manifest transforms | MSXML accepted [both stylesheets](https://github.com/brianmayclone/anyos/issues/557) and [completed both transformations](https://github.com/brianmayclone/anyos/issues/563) in the installer. A separate reference comparison matched all 95,186 output elements. |
| Shell folders | Setup activated [KnownFolderManager](https://github.com/brianmayclone/anyos/issues/566) and enumerated 24 folders. PE32 and PE32+ probes verified folder definitions and retrieval by canonical name. |
| Configuration | Setup resolved [Shell32 ordinal 165](https://github.com/brianmayclone/anyos/issues/585) and wrote two XML files in the Click-to-Run catalog. The run with [DOS attributes](https://github.com/brianmayclone/anyos/issues/593) and [file timestamps](https://github.com/brianmayclone/anyos/issues/598) passed the previous `ConfigurePackage` failure. |
| Package publication | [XPath predicate support](https://github.com/brianmayclone/anyos/issues/606) cleared the XML error in `PublishPackage`. With [USERENV profile expansion](https://github.com/brianmayclone/anyos/issues/609) available, Click-to-Run selected `AppVRegistered` and advanced beyond 66%. |
| Apply configuration | WXE created all four [symbolic links](https://github.com/brianmayclone/anyos/issues/619) in the guest. The deployment passed the earlier error 30088-45. |
| Update initialization | The [system task scheduler](cli.md#scheduled-tasks) registered both [machine schedules](https://github.com/brianmayclone/anyos/issues/749). Office confirmed the frequent update task and completed `INITUPDATES`. |
| Licensing integration | The [software protection client](https://github.com/brianmayclone/anyos/issues/629) opens a local session. The worker stores XrML documents and invalidates unverified cached application policies. |
| Windows Installer integration | Both the core and German integration packages installed in the offline guest. [Repeated install requests](https://github.com/brianmayclone/anyos/issues/977) now verify the existing product. |
| Software protection redistributable | An isolated [original MSI test](https://github.com/brianmayclone/anyos/issues/978) passed installation, a runtime refresh, repeat verification and removal. |

### Integration and licensing

The earlier deployment stopped at 67% with error 30015-16 (2) when
Windows could not launch `schtasks.exe`. With [WXE task support](https://github.com/brianmayclone/anyos/issues/734),
Office launched the utility nine times and marked `INITUPDATES` complete.
The overall progress then advanced to 78%, 81% and 92%.

The first run skipped missing tasks and unsupported XML imports. In a
subsequent deployment WXE registered both LocalSystem tasks. The guest
tests verified scheduled execution, reboot persistence and rejection of
user attempts to register a system task. End-to-end Office update delivery
and service monitoring remain unverified.

The previous license integrator exited with **0x80070424**. With the
[WXE licensing worker](https://github.com/brianmayclone/anyos/issues/629),
the installer opened three local sessions. The first attempt to store an
XrML file returned **0x80070057**. The 1,369,735-byte file exceeded
the original 1 MiB limit. With a 4 MiB transport limit the worker stored the
original file. The next delay import, `SLGetSLIDList`, failed with
`0xc06d007f`. The client now supports queries mapping documents to files
and back. Both guest architectures passed lookup and deletion tests.
The next full setup reached 92% and stopped at a missing
`SLGetLicenseInformation` import. WXE can now return explicit description,
license type and version strings from a stored license by ID. Missing values
return an error. The offline deployment subsequently reached the Office integration
MSIs. The first redistributable attempt returned Windows
Installer error 1620. With [MSI resource costing](https://github.com/brianmayclone/anyos/issues/978), all three packages installed and the integrator reported success. Office then queued `ONLINEINTERACTION` at 95%. The [predefined registry root fix](https://github.com/brianmayclone/anyos/issues/986) let setup advance to 100%. A worker exception followed in that run. A subsequent deployment with updated event permissions reached 100% and the launcher exited successfully. Application startup is tested separately.
Dismissing the dialog led to an
[unhandled C++ exception](https://github.com/brianmayclone/anyos/issues/47)
in the Click-to-Run worker while the launcher continued to wait.

The 45-minute guest run on baseline `06f15fd3c489` reached 100% without
a normal exit from the launcher. A second deployment reported an access
denial when reopening a [named event](https://github.com/brianmayclone/anyos/issues/996).
WXE now recognizes [Authenticated Users](https://github.com/brianmayclone/anyos/issues/999)
for a verified desktop session. Dedicated 32-bit and 64-bit probes passed.
The installer still needs an end-to-end run with this change.

The native worker uses private pipes for each session. The PE32 and PE32+
probes check context creation, absent products, invalid documents, stale
handles and cleanup. The document store retains original XrML bytes in
the protected WXE database. A document ID identifies stored data only.
Signature validation, entitlement verification and activation require a
trusted licensing provider. WXE reports no licensed product.
`SLDepositMigrationBlob` rejects invalid handles and leaves files untouched
when migration is unavailable. The Windows service manager still has no
`sppsvc` registration.

The tested deployment catalog contains `SPPRedist.msi` but no
`sppc.dll`, `slc.dll` or `sppsvc.exe`. The MSI includes a **legacy**
Office client and service. At `VersionNT >= 602` the package selects Windows
SPP, excluding those legacy components. The
[Office Deployment Tool settings](https://learn.microsoft.com/en-us/deployoffice/office-deployment-tool-configuration-options)
describe activation options. They provide no documented way to omit
licensing integration for this Windows package. Offline media do not
supply the missing Windows service.

The redistributable installs the original Visual C++ DLLs in both
System32 and SysWOW64. WXE restores the [generated fallback](https://github.com/brianmayclone/anyos/issues/979)
on removal. The deferred installer action calls
[`SLPersistApplicationPolicies`](https://learn.microsoft.com/en-us/windows/win32/api/slpublic/nf-slpublic-slpersistapplicationpolicies).
Without a trusted provider, WXE invalidates the corresponding cache
entry. The PE32 and PE32+ probes both verified that a later load
reports `SL_E_APPLICATION_POLICIES_MISSING`. A successful cache
update grants no license or activation.

### Testing Word and Excel separately

The following runs document earlier startup blockers. See the [current desktop results](#current-desktop-results) for the latest application behavior.

The launch tests use a copy of the published files captured before rollback.
The [package loader](https://github.com/brianmayclone/anyos/issues/621)
finds the shared Office modules. Both programs now continue past the
[partial memory commit](https://github.com/brianmayclone/anyos/issues/632)
and [image protection](https://github.com/brianmayclone/anyos/issues/638)
failures. They reach [registry initialization](https://github.com/brianmayclone/anyos/issues/652).

WXE now reads the [UI language from the Office package](https://github.com/brianmayclone/anyos/issues/664).
With a fresh user profile, Excel loads the German XLINTL32.dll and Word
loads the German MSOINTL.dll. [Excel](https://github.com/brianmayclone/anyos/issues/631)
resolves the synchronization and DPI queries and exits with status 0
before opening a workbook. [Word](https://github.com/brianmayclone/anyos/issues/677)
passes OLE initialization and reaches GDI bitmap and brush creation.
A cold start from the 45-minute deployment loaded `WINWORD.EXE` and
exited with status 139 in `Mso20Win32Client` after about five seconds.
A second guest using the same installed files with the
[process time](https://github.com/brianmayclone/anyos/issues/998)
and event membership fixes stopped at the same point.

A subsequent run with [Win64 ACL support](https://github.com/brianmayclone/anyos/issues/1000)
passed that fault and displayed the blue Word startup window. Two guests
then exited with `0xc06d007e` on a delayed
[WindowsCodecs.dll import](https://github.com/brianmayclone/anyos/issues/1002)
before opening an editable document.

With the imaging, COM and window API changes, Word passed the delayed
import in two separate deployments. Both reached a German Word 16.0
dialog reporting startup error 6. The same dialog appeared when starting
with `/a` or `/safe` using [the WXE launcher](cli.md).
The cause of this application error remains [under investigation](https://github.com/brianmayclone/anyos/issues/677).
The launch tests do not establish that installation or activation completed.

### Monitoring the installer

The [setup window](https://github.com/brianmayclone/anyos/issues/726)
previously closed with error 30058 when the same UI thread requested
a second top-level window. WXE can now allocate both surfaces (656 × 400
and 659 × 403) and route drawing calls to their respective handles. The
latest preview shows the Microsoft logo, application icons, German heading
and status text after the [WIC](https://github.com/brianmayclone/anyos/issues/1014) and [DirectWrite](https://github.com/brianmayclone/anyos/issues/957) changes. The [progress bar](https://github.com/brianmayclone/anyos/issues/887)
now advances in blue. The installer draws into a 32-bit bitmap using
reversed clip corners. WXE normalizes the corners before intersection
and retains the bitmap’s high byte during solid RGB fills. Use the
scenario progress and worker exit status to distinguish
a UI failure from an installation failure. A successful launcher exit
alone cannot confirm that Office installed.

### Deployment inventory

The deployment operation moved from state 2 to state 4. In the application
directory, 11,068 files matched the size and SHA-256 digest recorded in
the deployment database. The 13 empty placeholders and
[five nonempty files](https://github.com/brianmayclone/anyos/issues/452)
were absent. Whether Office intentionally excluded those five files is
still under investigation.

On exFAT, Office copies the payload when a hard link is unavailable.
Allow space for both the staged files and the installed copy during this
phase. The service can stay at 57% while it copies several gigabytes.
In two overlapping diagnostic VM runs, the Office publication timer
fell from 19 min 27 s to 4 min 8 s with
[sampled WXE serial traces](https://github.com/brianmayclone/anyos/issues/437).
These timings cover publication alone and depend on the diagnostic setup.

The bootstrap programs run in [WXE compatibility mode](pe32.md).
Selecting `OfficeClientEdition="64"` changes the application architecture.
The installer itself still needs Win32 support.

## Click-to-Run progress

The original 32-bit preparation window now displays its white class
background and the Microsoft logo without an extra anyOS title bar.
The Win64 service uses the same native font masks and line wrapping as
Win32. The installer requests 11-pixel Segoe UI text at 100% scaling.
WXE uses a substitute font when Segoe UI is unavailable.

The [installer notification](https://github.com/brianmayclone/anyos/issues/451)
now displays its three lines of German text. WXE dispatches synchronous
messages on the window’s owning thread and honors `DT_NOCLIP` when the
initial text rectangle has zero height. The auxiliary window stays hidden
when the installer closes it during error handling.

During configuration, App-V uses a [Win64 thread pool](https://github.com/brianmayclone/anyos/issues/455)
to run work on anyOS threads. The integration worker reaches AppVCatalog,
which queries the [local profile](https://github.com/brianmayclone/anyos/issues/462)
through USERENV. The Win64 compatibility test checks profile type, token
access and the UTF-16 directory buffer size.

The local RPC server can register multiple authentication services before
listening. Only WINNT and Negotiate can match a local caller. Registering
Kerberos alone grants no access. Domain authentication remains unsupported.

The x64 service can unwind nested C++ exceptions, inspect dynamic types,
extract signed cabinets and verify version 2 catalogs. In the 17928.20148
Italian test it read the signed OfficeVersion attribute using the
Microsoft application root policy. The neutral catalog in that release
fails the supplemental timestamp certificate check. The original English
language cabinet also fails that check. See [#314](https://github.com/brianmayclone/anyos/issues/314).
A catalog signature only authenticates the list. Each payload still
requires a separate check against its listed digest.

A separate German x64 deployment using build 16.0.18025.20140 passed
the seven CAB and four catalog signature tests. Both XMLDOM guest probes
passed. The service selected the requested product, registered the
catalogs and started `OfficeC2RClient.exe`. The white preparation window
now displays the German status text. Its progress applies to the bootstrap
stage only. Application installation and launch still require verification.

The worker dynamically loads RepoMan and its sibling MSIX library. WXE
initializes imported libraries in dependency order and provides the COM
task allocator through `CoGetMalloc`. Both PE architectures exercise
allocation, resizing and freeing across the IMalloc and CoTaskMem APIs.
The runtime supports same-process thread queries and short path requests
on volumes without 8.3 aliases. The BCrypt implementation covers SHA-256
and random bytes. Restart Manager enumerates files open by same-user WXE
processes. MSDelta decompression remains unsupported.

The legacy [CryptoAPI Base provider](https://github.com/brianmayclone/anyos/issues/471)
supports verification-only contexts and MD5 for compatibility with App-V.
The package and catalog checks retain their SHA-256 verification paths.

The Win64 loader reports error 127 when a named or ordinal export is
missing. A [guest probe](https://github.com/brianmayclone/anyos/issues/475)
compares five API set lookups with their existing WXE implementations.
A second test loads a DLL twice and calls
[`FreeLibraryAndExitThread`](https://github.com/brianmayclone/anyos/issues/362)
on a worker. The remaining reference stays usable. WXE tracks explicit
references and retains mappings until process teardown. Final DLL detach
and reclamation during the process lifetime remain open.

Win64 file ranges are shared across WXE opens of the same normalized
path. The guest probe exercises shared and exclusive ranges, high offsets,
exact unlocking, conflicts with ReadFile and WriteFile, and release at
close. Conflicting overlapped lock requests fail immediately. There is no
queue for deferred lock completion. These locks do not cover non-WXE
opens or memory mappings. `FlushFileBuffers` on a writable regular file
calls the native anyOS filesystem synchronization path.

The Win64 shell stream reads the neutral manifest directly from the
deployment folder. Clones have separate cursors on the same file handle.
With small WXE heap allocations sharing pages, the 1280 MiB guest
indexed the neutral and German manifests and grew the operations database
from 229,376 to 11,792,384 bytes. The earlier SQLite transaction error
occurred on retry after an allocation failure. Sampling frequent WXE
service traces let the worker validate 11,086 tasks in 12.4 seconds.
The original worker now queries [native disk geometry](https://github.com/brianmayclone/anyos/issues/339)
through `GetDiskFreeSpaceW`. Both PE probes check the cluster counts
against the byte total from `GetDiskFreeSpaceExW`.

The STREAM task prepared 11,304 ranges across the two data files and
[extracted package files](https://github.com/brianmayclone/anyos/issues/329)
under `Microsoft Office/Updates/Download/PackageFiles`. A file in this
staging area does not establish that the installer has registered Office
or that Word and Excel can launch.

The separate progress client gets past Direct2D factory creation. Window
and device-context targets use software rendering. The native guest probes
verify solid colors, clipping and transforms. The [Win64 D3D11 subset](dlls.md#direct3d-11)
supports offscreen targets through the kernel GPU driver and a software
renderer. Early tests reported error 30018 during FlexUI initialization.
See [Monitoring the installer](#monitoring-the-installer) for the latest visual checks.

## Earlier English retail tests

The test used the [Microsoft Office Deployment Tool](https://www.microsoft.com/en-us/download/details.aspx?id=49117)
16.0.20527.20150 and the English Microsoft 365 Apps retail medium
16.0.17928.20148. A fresh x86-64 anyOS guest booted from a private UEFI disk
with external networking disabled. Each test used the built-in WXE loader.

| Component | PE architecture | Result |
| --- | --- | --- |
| ODT self-extractor | i386 | Launched a second PE32 process. The initial test returned `0xffffffff` after requesting `DeactivateActCtx`. That run predates [activation context support](https://github.com/brianmayclone/anyos/issues/258) |
| Extracted ODT `setup.exe /configure odt.xml` | i386 | With the local x64 data set, read the XML through MSXML 6, opened a preparation window and started the signed 64-bit Click-to-Run executable. The launcher was waiting at 60 seconds |
| Retail disc `Setup.exe /autorun` | i386 | Launched `Office\Setup32.exe` and returned 0. Its child verified the signed bootstrap and version cabinet, read the product metadata and launched Click-to-Run. The worker created its local RPC endpoint, read the task configuration and loaded the Office UI library |
| `InspectorOfficeGadget.exe` from `i320.cab` | i386 managed PE | A separate launch stopped at `mscoree.dll!_CorExeMain` with code 127 |
| Retail `Office/Setup64.exe` | i386 | With the x64 bootstrap cabinets staged, setup presented a 352 × 216 window. It passed the profile-root lookup and exited with 3. No installation was confirmed |
| `OfficeC2RClient.exe` from `i640.cab` | AMD64 | The C++ throw at RVA `0x1984f2` reached the application exception filter. Terminated with `0xe06d7363` |
| `OfficeClickToRun.exe` | AMD64 | Executed its original C++ handlers, including a rethrow. The worker saved its installation settings and queued the `INSTALL` scenario. The `PROMPTUSER` task loaded `C2RUI.dll` |
| `IntegratedOffice.exe` | AMD64 | Launched the adjacent `OfficeC2RClient.exe`. In a follow-up run the parent returned 3 and the client continued independently until its C++ exception |

The retail probe passed the [window storage fault #110](https://github.com/brianmayclone/anyos/issues/110),
[dialog dispatch #111](https://github.com/brianmayclone/anyos/issues/111),
[nested exceptions #115](https://github.com/brianmayclone/anyos/issues/115),
[service lookup #116](https://github.com/brianmayclone/anyos/issues/116),
[WinRT string handling #118](https://github.com/brianmayclone/anyos/issues/118),
[COM error transfer #119](https://github.com/brianmayclone/anyos/issues/119),
[package discovery #120](https://github.com/brianmayclone/anyos/issues/120),
[drive-type queries #121](https://github.com/brianmayclone/anyos/issues/121)
and [known folder resolution #125](https://github.com/brianmayclone/anyos/issues/125).
A [32-bit stack trace #129](https://github.com/brianmayclone/anyos/issues/129)
identified a null string read at RVA `0xb2a5` following a request for
`FOLDERID_UserProfiles`. The [profile root #132](https://github.com/brianmayclone/anyos/issues/132)
now resolves to `C:\Users`. Both runtimes also support retrying a failed
[InitOnceExecuteOnce callback #130](https://github.com/brianmayclone/anyos/issues/130)
and publishing its result after success.

[ShellExecuteEx #138](https://github.com/brianmayclone/anyos/issues/138)
uses the native WXE child loader. Both Windows ABIs can open a local
executable by path, optionally keep its process handle and specify a
working directory without changing the parent. The Unicode version
can expand environment variables in the file and directory names. The
guest probes exercise quoted arguments, mixed-case `open`, child exit
status and handle ownership. The verb `runas` asks for an administrator, see
[Authorization](../authorization.md#windows-programs-that-need-an-administrator).
Other verbs are outside this subset.

These are separate diagnostic runs. The self-extractor did not complete.
The runner staged the extracted setup using cabextract. A trace of
`/configure` confirmed a successful local XML load and queries for
`IXMLDOMElement`. Further runs passed [CRT conversions #148](https://github.com/brianmayclone/anyos/issues/148),
[the SSE2 power helper #152](https://github.com/brianmayclone/anyos/issues/152)
[strtoll #153](https://github.com/brianmayclone/anyos/issues/153),
[SHLWAPI #154](https://github.com/brianmayclone/anyos/issues/154),
[thread cancellation scopes #160](https://github.com/brianmayclone/anyos/issues/160)
and [timer callbacks #161](https://github.com/brianmayclone/anyos/issues/161).
The deployment tool progressed past the separate missing imports for
`wcsftime`, `__stdio_common_vsscanf` and `FormatMessageA`.
This does not establish that all deployment settings
were applied. A failed dynamic lookup can be optional.
The [URLMON subset](https://github.com/brianmayclone/anyos/issues/82)
classifies HTTP and HTTPS as Internet or restricted, never locally trusted.
It refuses unsupported policy actions. The PE32 and PE32+ WinINet tests
open a direct local connection and verify the actual HTTP status, headers
and response body. The [status callback tests #135](https://github.com/brianmayclone/anyos/issues/135)
check inheritance, replacement, cancellation during handle creation and
full-width request contexts. Synchronous notifications cover handle
creation and closing, starting a send, waiting for a response and
receiving headers. DNS events, exact wire-byte send counts, asynchronous
completion, Office CDN access and proxy login remain unverified.

The individual helper probes predate the deployment test. The newer
[Win64 exception path #191](https://github.com/brianmayclone/anyos/issues/191)
allows the loaded runtime to run its own language handlers. The original
worker now uses [extended mutexes #203](https://github.com/brianmayclone/anyos/issues/203)
and [WinRT strings #205](https://github.com/brianmayclone/anyos/issues/205).
[Shared CRT conversions #206](https://github.com/brianmayclone/anyos/issues/206)
fixed the null end-pointer fault after a missing `wcstol` call. The
original worker now parses its [security descriptor](https://github.com/brianmayclone/anyos/issues/215)
and creates named mutexes and events under native access checks.
The [locale lock](https://github.com/brianmayclone/anyos/issues/221) and
[heap size queries](https://github.com/brianmayclone/anyos/issues/233)
now resolve in the Win64 runtime.

The first useful on-disk worker log showed error 126 while loading RPCRT4.
The process began shutdown before it attempted to record a volatile
registry value. With the new [local RPC implementation](https://github.com/brianmayclone/anyos/issues/237),
the worker registers the endpoint, starts its local server and enters
installation mode. With [Win64 MSXML 6](https://github.com/brianmayclone/anyos/issues/243)
the original installer reaches task creation. Both deployment paths
previously reported worker exit 17001 during scenario selection.

After the [XML attribute](https://github.com/brianmayclone/anyos/issues/250)
and [C++ cast](https://github.com/brianmayclone/anyos/issues/247) fixes, the
worker recognized its scenario. [Shared file descriptors](https://github.com/brianmayclone/anyos/issues/256)
let worker threads persist the installation settings. When the prompt task
loaded the signed UI library, existing workers needed its
[thread-local storage](https://github.com/brianmayclone/anyos/issues/255).
The loader now initializes these slots and rolls them back when an
initialization routine rejects a library.

The installer subsequently queried embedded manifests, registered raw
input, loaded its icon and created a Win64 window. WXE handles
[window data and callbacks](https://github.com/brianmayclone/anyos/issues/269),
[notification icons](https://github.com/brianmayclone/anyos/issues/275),
[work area queries](https://github.com/brianmayclone/anyos/issues/282),
[dialog messages](https://github.com/brianmayclone/anyos/issues/288) and
[native system colors](https://github.com/brianmayclone/anyos/issues/284).
The visible-window probe checks focus changes, disabled buttons, Enter,
Escape and dispatch of application messages through a subclass.

The original worker registered `ClickToRunSvc` in the WXE machine hive.
Its error dialog showed 0-2031 (17002). The worker log identified the
earlier error 30088 while setting service permissions. After the
[DACL implementation](https://github.com/brianmayclone/anyos/issues/291)
the retail worker reached `StartServiceW`. The WXE service records do
not modify native anyOS services. [Service startup](https://github.com/brianmayclone/anyos/issues/287),
full deployment, activation and interactive use of Word and Excel remain open.

### Local RPC checks

The ncalrpc transport uses kernel mailboxes scoped by the caller's anyOS
identity. A guest test starts a PE32 child that binds to a Win64 server
and exchanges UTF-16 strings, an output integer and a return value.
A truncated request fails before the manager runs. The test also checks
denied endpoints, unsupported authentication and shutdown.

The [local RPC dispatcher](https://github.com/brianmayclone/anyos/issues/815)
can run up to four calls concurrently, subject to the server's maximum.
Bindings have no deadline by default. Set `RPC_C_OPT_CALL_TIMEOUT` in
milliseconds to limit a call, or use zero or `INFINITE` to remove the limit.
Run both executables built by `tests/compat/build-pe-rpc-timeout.sh rpc32.exe rpc64.exe`
under WXE. Exit zero verifies nested dispatch, cancellation and reuse
of a binding while a late reply is pending.

The same [test](../../tests/compat/windows_rpc_timeout.c) checks
[`RpcBindingCopy`](https://github.com/brianmayclone/anyos/issues/2662).
The copied client binding has its own handle and keeps the local endpoint,
authentication service and timeout. The test changes one binding and frees
it, then calls the server through the other. It checks both release orders.
The server checks whether the call uses WINNT authentication. This test
does not cover network RPC or deployment of Microsoft 365.

For [`RpcServerRegisterIf3`](https://github.com/brianmayclone/anyos/issues/466)
the kernel captures the interface descriptor during registration and
checks the caller identity recorded when the message was sent. The
PE32 and PE32+ tests verify that a denied request never enters the
callback. They also exercise slot reuse and default registration.

#### Services and ordinary accounts

Endpoints belong to the account that opened them. A program reaches those of its
own account, and otherwise those of the system account whose access list grants
it. An endpoint of the system without a list does not exist for others, a list
that leaves the caller out answers with 5. COM endpoints always stay within an
account.

`RpcImpersonateClient` in such a service runs the thread with the user, group and
limits of the caller until `RpcRevertToSelf`, and the kernel checks files, the
registry and services accordingly. Only the system account can do that. The
process, new threads, child processes and its COM classes keep their own account.
`ImpersonateLoggedOnUser` and `SetThreadToken` work the same way. The token of a
caller can be queried and used, but it does not start a program as that user.

An ordinary account starts a service if the access list stored with the service
grants it `SERVICE_START`. In these lists authenticated users, interactive users
and `BUILTIN\Users` stand for every account of a person. A service without a list
starts only for administrators. The caller passes the name and the arguments, and
the kernel (`windows/service_request.rs`) reads everything else from the registry
of the machine. Conditions:

- The caller is a program of the user signed in at the computer, not a sandbox
  or a service.
- The program of the service is in `Common Files`, `System32` or `SysWOW64`, with
  all links resolved. Ordinary accounts cannot change these folders.
- The services in `DependOnService` already run.

The service runs as `windows-setup` and inherits nothing from the caller. Users
cannot stop, change or delete services, even if the list allows it: the handle
opens, and `ControlService` answers with 5. The test is
`tests/compat/build-pe-user-service.sh`.

Click-to-Run depends on this: at the first start of an Office program by a new
account it asks the service to publish the package for that account.

To test, build `tests/compat/build-pe-rpc-account.sh acct64.exe`, start
`wxe run acct64.exe serve &` as root, change to another account with `su` and run
`wxe run acct64.exe`. Exit code 0 means that all checks passed.

The [NDR32 interpreter](https://github.com/brianmayclone/anyos/issues/238)
supports explicit primitive bindings and a subset of Oi2 procedure
descriptors. The server uses its own compiled procedure and type tables.
A host-side check exercised synthetic arguments for 64 procedures from
each of the x64 client and server modules, with address and undefined
behavior sanitizers. This checks marshalling. The actual Office operations
still need separate end-to-end verification. NDR64, network RPC and
domain authentication are outside this implementation.

The full offline suite also ran the optional
signed-file query against the original deployment tool and returned 0.
[The metadata decoder #167](https://github.com/brianmayclone/anyos/issues/167)
reads the product description from the nested Authenticode message.
Both PE formats can now [copy file contents #170](https://github.com/brianmayclone/anyos/issues/170)
through WXE handles. File timestamps and extended attributes are still
missing. Parsing signed metadata alone cannot establish publisher trust.

The Win64 runtime now provides [MSI queries and installation](installer.md),
Winsock startup and address resolution, COM apartment lifetime and
anonymous event creation with wait and modify access. [COM activation #56](https://github.com/brianmayclone/anyos/issues/56)
is restricted to a registered class factory in the same process, apartment
and native anyOS user and group. The Win64 SSPI provider supports outbound
Schannel TLS 1.2 with the [certificate check](../certificates.md#windows-programs) of anyOS. It does not
provide Windows integrated authentication. WXE refuses external COM or RPC
requests. [Remote COM security #52](https://github.com/brianmayclone/anyos/issues/52)
remains open.

The AMD64 integration helper previously faulted at RVA `0x1ba11` on
two different threads. Repeating the run from the WXE DOS profile first
isolated missing [current-process path queries #64](https://github.com/brianmayclone/anyos/issues/64).
A later worker needed [system directory queries #63](https://github.com/brianmayclone/anyos/issues/63).
With those paths, [local account queries #67](https://github.com/brianmayclone/anyos/issues/67)
and [message waits #68](https://github.com/brianmayclone/anyos/issues/68),
the helper progressed to [locale and version queries #69](https://github.com/brianmayclone/anyos/issues/69),
[process tokens #70](https://github.com/brianmayclone/anyos/issues/70)
and the current desktop session. With [VERSION.dll #72](https://github.com/brianmayclone/anyos/issues/72)
and [native child processes #73](https://github.com/brianmayclone/anyos/issues/73)
it reached the adjacent client by its relative name. WXE started the client
in a separate address space. The helper exited with code 3 during client
initialization. That code alone does not establish a specific Windows error.
The separate [child lifetime test #74](https://github.com/brianmayclone/anyos/issues/74)
checks that an ordinary parent exit leaves the child running. The next
networking work includes [WinINet #75](https://github.com/brianmayclone/anyos/issues/75).

Track [Office installation #38](https://github.com/brianmayclone/anyos/issues/38),
[native PE32 execution #41](https://github.com/brianmayclone/anyos/issues/41),
[MSI queries #44](https://github.com/brianmayclone/anyos/issues/44),
[Winsock #46](https://github.com/brianmayclone/anyos/issues/46) and
[Win64 exception handling #47](https://github.com/brianmayclone/anyos/issues/47).
The PE32 follow-ups cover [dialog resources #48](https://github.com/brianmayclone/anyos/issues/48),
[Win32 exceptions #49](https://github.com/brianmayclone/anyos/issues/49) and
[event providers #50](https://github.com/brianmayclone/anyos/issues/50).

## Reproduce the offline check

Build an x86-64 anyOS image and install the host tools described in the
[compatibility guide](../../tests/compat/README.md), including KVM,
OVMF and `cabextract`. Supply original Microsoft media you are authorized
to use. Keep the files and logs private. The runner verifies SHA-256
hashes before extracting the cabinets, prepares a temporary disk and
removes it after the run. Use a new output directory for each run.

```sh
python3 tests/compat/windows_office.py \
  --odt /path/to/officedeploymenttool_20527-20150.exe \
  --output build/office-check
```

To test the original disc launcher, point the runner at a mounted
Microsoft 365 `O365ProPlusRetail.img` (en-US, 16.0.17928.20148).
This probe runs offline with only the root executable, two setup
executables, two version cabinets and two installer cabinets. It
matches the child process ID in the serial log to its own exit code.

```sh
python3 tests/compat/windows_office.py \
  --retail-root /path/to/mounted/media \
  --output build/office-retail-check
```

Add `--cabinet-probe` to decode all four original cabinets in a PE32 guest
through the public FDI callbacks. The [LZX test](../../tests/compat/windows_office_cab.c)
checks file counts, lengths and CRC32 values against an independent extraction.
The four cabinets contain 244 entries and 187,051,487 bytes in total.
This checks decompression independently of signature validation.

For a local-source deployment attempt, combine `--odt`, `--retail-root`
and `--odt-local`. The runner stages only the four cabinets under the
deployment tool's `Office/Data` directory and rechecks the setup executable.
It sets [SourcePath and Version](https://learn.microsoft.com/en-us/microsoft-365-apps/deploy/office-deployment-tool-configuration-options)
in the XML. The retail disc launcher stays in a separate directory.
The optional `--odt-payload` mode includes the four x64 streams,
their catalogs, versioned cabinet aliases and support files. It implies
`--odt-local`. Each additional file must match the [SHA-256 manifest](../../tests/compat/office_x64.sha256).
This mode needs at least 12 GiB of guest disk and stages about 2.8 GiB of vendor files
in a private temporary directory. The x86 application streams are excluded.
The runner leaves the original setup executable and license prompt intact.

For the signed bootstrap path, supply the Microsoft Root Certificate
Authority 2010 DER certificate with `--trust-root`. The [WinTrust verifier](https://github.com/brianmayclone/anyos/issues/173)
also needs the signed DER revocation lists in the directory passed to
`--trust-crls`. Use the filenames listed by `windows_office.py --help`.
The guest checks signatures and freshness. These inputs affect only the
disposable WXE profile.

All revocation lists of a chain are evaluated. A revocation is reported before an
expired certificate and before a list that is not available.
`tests/compat/windows_revocation_order.py` tests that with an authority of its own.

The setup passes `WINTRUST_SIGNATURE_SETTINGS`. They name the signature that
counts, ask for the number of further ones, or ask for strong algorithms.
Asking for the number changes no result. These are refused: an index behind the
last signature, an unknown flag or policy, and SHA-1 under a strong policy.
`CERT_CHAIN_POLICY_MICROSOFT_ROOT` looks only at the root of a chain. An expired
certificate or a missing revocation list stays in the errors of the chain, in
the base policy and in `WinVerifyTrust`.
`tests/compat/windows_signature_choice.py` runs the checker on the host with
changed files, a foreign root and an expired signature without a time.
`tests/compat/windows_signature_settings.c` does the same with the Windows calls.

For catalogs, also pass `--catalog-root` with the DER certificate for
Microsoft Root Certificate Authority 2011. Include
`MicRooCerAut2011_2011_03_22.crl` and `MicCodSigPCA2011_2011-07-08.crl`
in the CRL directory. The [Microsoft PKI repository](https://www.microsoft.com/pkiops/docs/repository.htm)
lists the authorities. The timestamp chain still requires the 2010 root.
To exercise the production verifier on the host, run
`tests/compat/windows_catalog.py` with Python 3 and the same
`--retail-root`, `--trust-root`, `--catalog-root` and `--trust-crls` arguments.
The pinned neutral catalog is a negative test. The other five catalog
fixtures must verify, including checks that altered copies are rejected.

```sh
python3 tests/compat/windows_office.py \
  --odt /path/to/officedeploymenttool_20527-20150.exe \
  --retail-root /path/to/mounted/media --odt-payload \
  --trust-root /path/to/msroot2010.crt --trust-crls /path/to/crls \
  --output build/office-x64-check
```

To reproduce the German deployment, replace `--retail-root ... --odt-payload`
with `--odt-de-root /path/to/deployment` and supply both roots and the CRLs.
Full ODT deployments with `--odt-payload` or `--odt-de-root` get 1800
seconds for the configure command. Other invocations get 60 seconds.
Pass `--installer-timeout SECONDS` to override either default. The launcher
and its observed Click-to-Run workers share the same deadline. A pending
worker at timeout is inconclusive, even when the launcher returned zero.
Place the files listed in the [German manifest](../../tests/compat/office_x64_de.sha256)
under that directory with the indicated relative paths. The harness
copies the verified version descriptor to the unversioned v64.cab alias
inside the guest. The deployment uses a pinned version, disabled CDN
fallback and a visible setup UI. No automatic license acceptance is enabled.

The PE32 preparation and error windows use separate GDI surfaces.
The four-cabinet test displayed the installer’s own error 30015-2031 (6)
using the native font engine, with a working SysLink control in the
separate UI probe. The `i386.exe lraw` and `hello.exe lraw` fixtures test
foreground `WM_INPUT`. Press and release the left mouse button in the
client area. The probes check the packet size, header, button transitions
and token lifetime. They return 90 and 74 on success. Background device
registrations remain unsupported.

Add `--inspector-probe` to extract the package inspector with
`cabextract` and run it independently on a fresh snapshot. The
[managed runtime #141](https://github.com/brianmayclone/anyos/issues/141)
is missing. In a separate diagnostic run with the inspector in the
launcher's working directory, the original installer started it and
encountered the same missing entry point. Whether this optional package
check is necessary for installation remains unknown.

For the individual retail component probes, either command also accepts
the following options.

```text
--setup64 /path/to/Office/Setup64.exe
--i640 /path/to/Office/Data/16.0.17928.20148/i640.cab
```

The [ODT configuration mode](https://learn.microsoft.com/en-us/microsoft-365-apps/deploy/overview-office-deployment-tool)
uses a local XML file with a visible UI and automatic license acceptance
disabled. The runner supplies no account or license key. Only the optional
`--odt-payload` mode stages Office content streams from local media.
It reports launcher errors and Windows process exit codes
separately. A missing import, unhandled exception on either architecture
or guest thread crash fails the check even if the primary process exits
successfully. For an unhandled Win64 delay-load failure, WXE reports
the module and symbol or ordinal when it can validate the exception
record and the import names in the mapped image.
Optional lookups after an exception no longer obscure the last preceding
lookup. The current result is 1.
Only private staging and serial logs remain in the output directory.

## Local XML documents in PE32 and PE32+

[XMLDOM #62](https://github.com/brianmayclone/anyos/issues/62) adds an
in-process `Microsoft.XMLDOM` class to the i386 and x64 runtimes. Registered ProgIDs
and class factories retain priority. After COM initialization, a client
can use `CLSIDFromProgID` and `CoCreateInstance` to obtain
`IXMLDOMDocument` or `IDispatch`. This is a synchronous subset
of [the MSXML document interface](https://learn.microsoft.com/en-us/previous-versions/ms751206(v=vs.85)).

- [OLE Automation #544](https://github.com/brianmayclone/anyos/issues/544)
  exposes [VariantCopy](https://learn.microsoft.com/en-us/windows/win32/api/oleauto/nf-oleauto-variantcopy)
  and [VariantChangeType](https://learn.microsoft.com/en-us/windows/win32/api/oleauto/nf-oleauto-variantchangetype)
  by name and ordinal. Copies retain COM interfaces and duplicate counted
  BSTRs. Conversions support strings, booleans and integers up to 32 bits,
  including indirect values. Locale-specific parsing, arrays, records,
  dates, floating-point conversion and default-property calls remain
  outside this subset.
- [MSXML 6 activation #145](https://github.com/brianmayclone/anyos/issues/145)
  accepts `Msxml2.DOMDocument.6.0` or `CLSID_DOMDocument60` directly.
  A client can request `IXMLDOMNode` and query the same document for
  `IXMLDOMDocument2`. Its early-bound property methods expose
  `ProhibitDTD=true` and `SelectionLanguage=XPath`. Attempts to enable DTDs
  or switch query languages fail.
- [Node values #578](https://github.com/brianmayclone/anyos/issues/578)
  support native and Automation reads of `nodeTypedValue` as independent
  strings for untyped elements and attributes. The
  [dataType getter](https://github.com/brianmayclone/anyos/issues/584)
  returns the name from an explicit Microsoft `dt:dt` annotation.
  Untyped and XSD nodes return `S_FALSE` with `VT_NULL`, following
  [MSXML dataType semantics](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ms762763(v=vs.85)).
  Conversion of explicitly typed values remains unsupported.
- [Schema collections #523](https://github.com/brianmayclone/anyos/issues/523)
  expose `Msxml2.XMLSchemaCache.6.0` and both `IXMLDOMSchemaCollection`
  interfaces. Add a parsed document or local XSD file under its target
  namespace. The cache keeps a snapshot across subsequent document loads.
  Assign it to `document.schemas` for explicit `validate()` calls or enable
  `validateOnParse` to check subsequent loads. A schema violation returns
  `S_FALSE` with parse error details.
  The validator covers a subset of XSD including local named types,
  required attributes, sequences, unordered groups, boolean values and
  string length, enumeration and pattern restrictions. Full regular
  expressions, identity constraints, imported type resolution and schema
  object introspection remain incomplete. The runtime never downloads
  schemas or resolves external entities.
- [XSL templates #534](https://github.com/brianmayclone/anyos/issues/534)
  support early-bound `IXSLTemplate` and `IXSLProcessor` calls through
  `Msxml2.XSLTemplate.6.0`. Assign a free-threaded stylesheet document,
  create a processor, set a DOM input and pass string parameters.
  Results are available as a BSTR or a separate DOM. A failed transform
  leaves the destination document intact. The implementation covers
  named and matching templates, conditional instructions, computed XML
  names, selected namespace queries and string functions. It does not
  provide general XPath or XSLT, external resource loading, scripting,
  extension objects, or streams.
- `Msxml2.FreeThreadedDOMDocument.6.0` supports concurrent in-process use.
  The runtime serializes operations across free-threaded DOMs to protect
  shared trees and cross-document moves. Ordinary documents still require
  their creating thread. Moving nodes between threading models is unsupported.
- [IXMLDOMDocument3 #512](https://github.com/brianmayclone/anyos/issues/512)
  adds the early-bound `importNode` method. It copies a node into the target
  document without inserting it or changing its original parent. A shallow
  element copy keeps its attributes. Schema validation remains unsupported.
- `load` accepts a local file path in a BSTR variant. Files may use
  UTF-8 or UTF-16 with a byte order mark. `loadXML` accepts a counted
  UTF-16 BSTR. Each input is limited to 16 MiB. The parser allows up to
  128 nested elements, 128 attributes per element and 262,144 total nodes.
- [Parse error details #516](https://github.com/brianmayclone/anyos/issues/516)
  preserve the source line and local file URL across later loads. String
  input has no URL. Long lines are limited to a window of 1,024 UTF-16
  units near the error. No source file needs to remain open.
- [Local file saving #503](https://github.com/brianmayclone/anyos/issues/503)
  supports the `save` method with a local BSTR path through both COM and
  `IDispatch`. An XML encoding declaration selects UTF-8 or UTF-16. Without
  a declaration, the writer uses UTF-8. Saving to an object or stream is
  still unsupported.
- The reader rejects URLs, UNC paths and DTDs. It decodes the five XML
  predefined entities and numeric character references. It never follows
  processing instructions. Asynchronous loading and external resolution
  requests cannot be enabled.
- The DOM supports element, text, attribute and collection access, plus
  simple paths, leading descendant searches, wildcards, attribute tests,
  `text()` and up to 16 paths joined with `|`. `load` takes a local path,
  a byte array or an `IStream`. Attribute predicates can compare the result of
  `translate(@name, 'ABC', 'abc')` with a literal. Unsupported XPath
  syntax fails. Parse errors clear the current document while retained
  nodes keep their original data.
- [XPath context selection #547](https://github.com/brianmayclone/anyos/issues/547)
  returns the document for `/` and the current node for `.`.
  Both single-node queries and one-item lists retain the original COM
  object. Absolute paths from retained nodes see their original tree
  after the document is reloaded.
- [Child replacement #490](https://github.com/brianmayclone/anyos/issues/490)
  supports the [MSXML replaceChild method](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ms753687(v=vs.85))
  and `removeChild` through the vtable and `IDispatch`.
  [Child insertion #494](https://github.com/brianmayclone/anyos/issues/494)
  adds `appendChild` on both interfaces, including on an empty document
  or a self-closing element with attributes. An inserted subtree
  moves from its old parent. The removed subtree remains available through
  outstanding references. Existing child lists and attribute maps follow
  changes, while XPath results keep their query snapshot. A failed operation
  leaves both documents unchanged. The new node must already exist, for
  example as a deep clone of another element.
- [Large XML documents #496](https://github.com/brianmayclone/anyos/issues/496)
  use reserved space when appending subtrees to an unshared document.
  A deep document clone or an XPath result still referencing the old
  snapshot forces a copy before the next change.
- `SelectionNamespaces` maps XPath prefixes to namespace URIs for each
  document. For example, with `xmlns:p='urn:app'`, the path
  `/p:Package/p:Item` also matches elements in a default namespace of
  `urn:app`. The default namespace does not apply to unprefixed attributes.
  Invalid declarations leave the previous bindings in place.

The optional `python3 tests/compat/run.py --xml-probe` check runs
`wxe run /system/bin/xml.exe` without Office media. It expects exit 0.
The [probe source](../../tests/compat/windows_xml.c) uses public COM and
OLE Automation imports and exercises both vtable and late-bound calls.
To run it before the original installers, pass `--xml-probe` to
`windows_office.py`. A successful probe alone cannot establish that an
installer read its configuration or completed deployment.

## Native Win64 runtime coverage

The standard `hello.exe` probe exercises these functions without Microsoft
software, including failure paths. The [PE32 probe](pe32.md#tests) covers the i386 runtime separately.

- UTF-16 ordinal comparisons support counted strings and single-unit
  uppercase mapping. `CompareStringEx` supports a limited default,
  invariant and en-US comparison. Full linguistic collation is pending.
- The runtime handles WinMain argument tails, initial wide environment
  access, bounded string copies and decimal conversion with range errors.
- `LoadLibraryExA` supports the existing WXE search path and System32
  lookup. Unsupported data-file and resource mappings fail explicitly.
- `InitOnceBeginInitialize` and `InitOnceComplete` share atomic process
  state, permit retries after failure and publish an aligned context.
- [Application completion queues and waitable timers #55](https://github.com/brianmayclone/anyos/issues/55)
  share code with PE32. The guest tests FIFO delivery, full-width keys,
  worker wakeups, manual and automatic reset, periodic timers, cancellation
  and synchronized list operations. [Positioned Win64 disk I/O](https://github.com/brianmayclone/anyos/issues/228)
  completes inline, publishes the byte count and status, then signals
  the event. An [associated completion port #1252](https://github.com/brianmayclone/anyos/issues/1252)
  also receives the key, request address and byte count of each successful
  Win64 overlapped transfer. The binding follows the open file description
  across duplicates and expires on final close.
- `ReadDirectoryChangesW` supports requests that end at a completion port, with
  an event or with a routine, and calls that block. Changes between two
  requests on one handle belong to the second.
  Access times and changed permissions can be asked for along with other changes
  but are never reported.
  Pending directory snapshots are checked every 100 ms, less often if a look
  takes longer than 10 ms, including subdirectories on request.
  `GetQueuedCompletionStatus` does so while waiting, and one thread for
  requests without a port. Closing the
  directory cancels its pending requests. Each process can have 32 watches,
  with at most 4,096 entries and 24 levels per watch. Changes between
  snapshots can be missed. Renames appear as removal and creation. Waiting
  on an event alone does not drive directory comparisons. Synchronous and
  APC directory requests, deferred disk transfers, concurrency throttling
  and named timers remain unsupported.
- The guest exercises message-only windows, cross-thread posting, filtered
  peeks, callbacks and timeouts. Wait-any supports native handles and
  pending messages. [Win64 alertable waits #223](https://github.com/brianmayclone/anyos/issues/223)
  observe handle signals and timeouts with an empty APC queue. The guest
  checks three auto-reset events, selection order and an infinite wait
  woken by another thread. APC delivery, alertable message waits and
  atomic multi-object wait-all remain unsupported.
- [Registered window messages #65](https://github.com/brianmayclone/anyos/issues/65)
  and clipboard format names are scoped by anyOS UID until reboot.
  The catalog stores up to 512 names per user and 4096 overall. Each name
  is limited to 255 UTF-16 units.
- The clipboard shares text with anyOS and between Windows programs, up to
  1 MiB of UTF-8 after converting Windows line endings to LF.
  `CF_TEXT`, `CF_OEMTEXT` and `CF_UNICODETEXT` are converted into each
  other. Pictures and other formats stay inside their process.
- The Win64 profile answers `IsWow64Process` for the current process
  pseudo-handle. `GetVersionExW` and the read-only HKLM CurrentVersion
  major, minor and build values use `RtlGetVersion`.
- The Win64 probe checks a PE32+ version resource with fixed numbers and
  an ANSI string. It also launches a PE32 child, receives both output
  streams through an inherited pipe and queries the child's actual exit
  status. Both ABIs check [WinHTTP #66](https://github.com/brianmayclone/anyos/issues/66)
  using the local guest HTTP server and a missing path. The probe verifies
  the 404 response, headers and body without external network access.
- WinHTTP sessions opened with `WINHTTP_FLAG_ASYNC` return at once. Each
  request has one thread that runs its operations and reports completion,
  errors and cancellation through the status callback. Requests follow
  redirects by policy, accept a body in pieces and can be sent again with
  Basic credentials. Certificates are always validated in full. HTTP/2,
  proxies, client certificates and NTLM, Negotiate, Digest or Passport
  sign-in are not available. `tests/compat/windows_winhttp.c` checks both
  ABIs against `winhttp_server.py` on the host.
- The receive limit counts while nothing arrives, not for the whole transfer. A
  server that goes silent ends the read with 12002, a lost connection with 12030.
  The log service gets the reason of an answer that ended early.
- After a complete answer the connection stays open for 10 seconds, and the next
  request of the process to that server uses it (`win32/http_pool.h`). At most
  four are kept, each only for the account that opened it. A request other than GET
  and HEAD always gets a new connection, because nobody knows whether a server
  carried it out if it ends an old one at that moment. A connection with an NTLM or
  Negotiate sign-in of the program itself is never kept. When a program closes its
  request, the connection ends within three seconds, also if the server is silent.
- 64-bit programs can use the classes of `Windows.Web.Http`: the client and
  its base filter, requests, responses, their headers and content, plus
  `DataReader` and `CryptographicBuffer`. They send their requests through
  WinHTTP. Word needs them as soon as it has a network. A setting that is not
  supported yet returns an error: ignoring certificate errors, the cookie
  manager and cache control. Compression is not asked for and progress is not
  reported. `tests/compat/windows_web_http.c` checks them.
- A request goes on when the thread that started it ends. Its helper belongs
  to the process.
- WinINet uses the same objects. In a session with `INTERNET_FLAG_ASYNC`,
  calls with a context return `ERROR_IO_PENDING` and finish with
  `INTERNET_STATUS_REQUEST_COMPLETE`. Cookies follow RFC 6265 and are kept
  per process; nothing is stored on disk. There is no cache, dialog, proxy,
  FTP or Gopher session. `tests/compat/windows_internet.c` checks both ABIs.
- [WinINet HTTP decoding](https://github.com/brianmayclone/anyos/issues/75)
  is off by default. Set `INTERNET_OPTION_HTTP_DECODING` on the request
  and include the desired coding in `Accept-Encoding`. WXE decodes gzip
  or zlib-wrapped deflate as the application reads the response. A gzip
  response can contain multiple members, including empty ones. Each member
  must end with its own valid trailer.
  Responses with `Content-Range` or `Cache-Control: no-transform` stay encoded.
  Raw deflate is unsupported. A second zlib stream triggers error 12175.

  Run `tests/compat/winhttp_server.py` on the host and build the probes with
  `bash tests/compat/build-pe-internet.sh net32.exe net64.exe --decoding-only`.
  On the technical root guest at `a71286e53c96`, stock WXE rejected option
  65 with error 12009 in both ABIs. The first decoder passed eleven cases
  but failed on consecutive gzip members (exit 71). Both synchronous
  probes now pass all fifteen cases, including an empty middle member.
  Each compared 32,769 decoded bytes per coding in reads of up to 73 bytes
  and checked data availability through EOF. Truncated and corrupt final
  gzip members returned error 12175.
  The encoded controls checked the first byte and total length bounds.
  A separate synchronous check sends the same request three times, reading
  to EOF before each reuse. With decoding on, off and on again, only the
  middle response exposes `Content-Encoding` and `Content-Length`. Its
  byte count matches the encoded length. Both decoded bodies match the
  original 32,769 bytes.
  Another check closes the request after 73 decoded bytes while more bytes
  are available and the server is withholding the gzip trailer. A new
  request on the same WinINet connection handle receives only the server's
  confirmation that the original TCP connection closed.
  Both probes also passed three asynchronous cases. With a nonzero request
  context, the initial availability query completed on a worker thread for
  multi-member gzip and zlib-wrapped deflate. Both yielded all 32,769 bytes.
  A read of a gzip response with a corrupt final member delivered error
  12175 through the completion callback after at least 8,192 decoded bytes.
  These probes use a local server. They do not exercise an installer.
- [Volatile registry keys](https://github.com/brianmayclone/anyos/issues/234)
  use bounded in-memory storage. A PE32 parent exchanged values with a
  Win64 child. After rebooting the same disk the persistent reply remained
  and the volatile subtree was absent. Both ABIs also exercise value,
  key and tree deletion including mixed persistent and temporary children.
- Both runtimes share [file-backed registry keys and typed values #57](https://github.com/brianmayclone/anyos/issues/57).
  `RegQueryInfoKeyW` counts subkeys and values and reports maximum lengths
  in UTF-16 units and value data in bytes. `RegEnumKeyExW` and
  `RegEnumValueW` enumerate stored names in normalized uppercase, including
  the unnamed default value. Directory scans are bounded to 4096 entries.
  Windows security descriptors and custom key classes remain unsupported.
- The Win64 probe and optional PE32 `--crypto-probe` exercise COM activation,
  repeated security initialization, unavailable authentication packages,
  registry inventories, buffer limits, access rights and end of enumeration.
- `CLSIDFromString` parses braced class identifiers. Both runtimes resolve
  [registered ProgIDs #61](https://github.com/brianmayclone/anyos/issues/61)
  through the native registry. Missing classes stay unregistered. Legacy
  OLE 1 registration and external activation are unavailable.
- The PE32 media probe also checks [file version resources #59](https://github.com/brianmayclone/anyos/issues/59).
  It reads fixed versions, translation pairs and version strings via ANSI
  and UTF-16 entry points. WXE accepts PE32 and PE32+ files under 2 GiB,
  selects the neutral or first numeric language from the embedded resource
  and reports insufficient capacity. External MUI resources are unsupported.
- `CoCreateGuid` requires a hardware or paravirtual random source.
  `StringFromGUID2` checks the UTF-16 output capacity before writing.
- MSVC type metadata supports primitive types and qualified class, struct,
  union and enum names. Templates and unsupported encodings retain their
  decorated spelling. Byte case conversion uses the C locale.

The `exceptions.exe` fixture exercises AMD64 context capture, function
lookup, virtual unwinding and compiler-generated `__try`, `__finally` and
`__except` scopes. Its C++ test checks typed scalar catches, cleanup and
direct and helper rethrows, and a local catch in a noexcept function.
Separate runs verify that unhandled software exceptions
keep their code and that resuming a noncontinuable exception fails.
WXE handles version 1 PE unwind records and direct imports of the
C language handler or MSVC FH3 for simple values. It can dispatch to a
loaded language handler and unwind to a verified active frame. The
original runtime can interpret its own metadata. A general built-in
FH4 decoder, arbitrary C++ object matching, machine frames and hardware
fault translation remain outside this subset.

The separate `tls.exe` fixture checks the [static TLS slot fix #45](https://github.com/brianmayclone/anyos/issues/45).
Optimized Win64 executables can read vector slot zero directly. WXE now
reserves it for the executable when needed and still runs DLL initialization
first. The fixture checks the initial thread, a worker and a dynamic plugin.
It exited with 60 before the fix and the expected 43 afterwards.

## Sign-in services

Word reads its service configuration and calls SOAP services before it shows
the sign-in window. These parts are available for PE32+, `webservices.dll` and `xmllite.dll` also
for PE32, because the 32-bit setup reads the service configuration, too:

- `webservices.dll`: heaps, errors, the XML reader and writer, values by
  description, and SOAP 1.1 and 1.2 over HTTP with service proxies and faults.
  Only text encoding, buffered messages and TLS transport security exist;
  custom proxies, client certificates and listeners do not. Calls with an
  asynchronous context complete before they return.
- `CryptProtectData` and the credential store. All anyOS users share the
  Windows drive, so the kernel derives a key per effective user from
  `/System/users/directory/wxe.secret`, which only root can read. Deleting this
  file makes every protected value unreadable. Session credentials end with
  the boot.
- `mlang.dll`: names, conversion and detection for Unicode and 34 single-byte
  code pages. XmlLite reads documents in these pages when the program sets the
  MultiLanguage property. Double-byte pages are missing (#2214).

`tests/compat/winhttp_server.py` is the peer for `windows_soap.c`.
`tests/compat/build-pe-webservices.sh SOURCE.c OUT64 OUT32` builds this test and
`windows_webservices.c` for both widths, exit code 0.

## Symbols and pictures of the start page

Office opens its symbol fonts by path. `dwrite_local.h` maps such a file for
the lifetime of its stream; the reference holds the write time and refuses a
file that has changed. `dwrite_color.h` reads layered glyphs from `COLR`
version 0 and `CPAL`, a program draws the layers returned by
`TranslateColorGlyphRun`. Fonts with CFF outlines are not supported.

Previews go through WIC: `wic_transform.h` has the scaler, the format
converter and the clipper for 24 and 32 bit formats in BGR and RGB order.
Each reads only the source rows that a `CopyPixels` call needs. The flip
rotator and formats with a palette are missing.

## Windows with their own caption

Office paints the title bar and its buttons itself. WXE gives such a window
no native frame and draws nothing over it:

- `WM_NCCALCSIZE` tells whether the program takes the caption. For a maximized
  window the program removes the sizing border on all four sides, because on
  Windows this border lies outside the work area.
- A click in the caption area sends `WM_NCHITTEST` to the innermost window
  first and to its parents while the answer is `HTTRANSPARENT`. The window
  that answers gets the nonclient message.
- `DefWindowProc` carries out `WM_SYSCOMMAND` for move, minimize, maximize,
  restore and close.
- `WS_MAXIMIZE` changes within `ShowWindow`. The compositor confirms it with
  `EVT_WINDOW_MAXIMIZED`, which arrives as `WM_WINDOWPOSCHANGED` and `WM_SIZE`.
- `WM_NCACTIVATE` precedes `WM_ACTIVATE`.

A minimized window is hidden by the desktop, `IsIconic` does not report it yet.
`tests/compat/windows_caption.c` covers the calls and messages, not the clicks.

## Handles and the App-V layer

Kernel and registry handles are multiples of four, and WXE ignores their two
low bits, as Windows does. The App-V layer of Click-to-Run clears these bits
and remembers the name of a key under the result. With consecutive numbers it
mixed up `Office` and `Office\Common`, and the programs did not find the
installed language.

## Program folder registry values

For [#2484](https://github.com/brianmayclone/anyos/issues/2484), build
`bash tests/compat/build-pe-program-folders.sh dir32.exe dir64.exe`.
Run `wxe setup` followed by both programs with `wxe run`. Each opens both
views of `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion`, enumerates
the reported number of values and expects error 259 at the next index.
The [probe](../../tests/compat/windows_program_folders.c) requires each
of these six names exactly once. It queries each by name and checks
`REG_SZ`, the byte count including the UTF-16 terminator and the full path.

| Values | 32-bit view | 64-bit view |
| --- | --- | --- |
| ProgramFilesDir and CommonFilesDir | Program Files (x86) | Program Files |
| ProgramFilesDir (x86) and CommonFilesDir (x86) | Program Files (x86) | Program Files (x86) |
| ProgramW6432Dir and CommonW6432Dir | Program Files | Program Files |

All paths start at `C:\`. The Common values append `\Common Files`.

On 29 December 2026 both programs exited 0 in two offline overlays on
clean 0.6.8375 (`6fe6ecbe7f40`). The first had only the test programs.
The second also contained four legacy value files before the first boot.
To reproduce it, under `/System/var/wxe/drive_c/Windows/WXERegistry`
use both `800000023` and `800000026` with the subdirectory
`KSOFTWARE/KMicrosoft/KWindows/KCurrentVersion`. In each, create
`VProgramFilesDir~0020(x86)` and `VCommonFilesDir~0020(x86)` with literal
parentheses. Each file contains a little-endian 32-bit type 1 followed
by the corresponding NUL-terminated UTF-16LE x86 path. The kernel reported
eight keys and four values imported with none left behind. The result
covers this synthetic migration and subsequent queries. It does not
establish that a Microsoft 365 update completes.

## Class registrations a program checks at its start

Excel reads the server path below `HKEY_CLASSES_ROOT` with read and write
access, and then registers seven class objects for other processes. If either
fails, it reports a damaged installation or that object linking is unavailable.

- `HKEY_CLASSES_ROOT` shows the classes of the user, then those of the machine,
  for every kind of access. Creating a key opens the one that is already there.
  New keys still stay in a hive of their own instead of
  `HKLM\Software\Classes`.
- A key opened through `HKEY_CLASSES_ROOT` keeps that meaning: a relative name
  finds its subkey in every hive with classes. Listing the subkeys still shows
  only the hive of the opened key.
- `RegCreateKeyEx` creates missing parents one by one if `NtCreateKey` refuses
  several levels. The Click-to-Run libraries replace `NtCreateKey` with such a
  function.
- `CoRegisterClassObject` of 64-bit programs takes local and remote contexts,
  single, multiple and separate use, and suspended classes. The registering
  process finds its own classes, and other processes can
  [activate them](dlls.md#com-objects-in-other-processes-pe32-and-pe32).

Test: `tests/compat/windows_class_objects.c`.

## Files and handles between the processes of a browser

WebView2 splits its work over several processes. Its storage service may not
open files, so the browser opens them and passes them on with
`DuplicateHandle`:

- A regular file passes to another PE32+ process with the rights of the handle,
  or with the desired rights if the handle has them. This includes files that
  are open for writing or appending only. A file with `DELETE` access, an
  overlapped file and an inheritable copy are refused.
- A handle without read access does not read. `ReadFile` reports error 5.
- `CreateProcess` returns a handle of the kernel, which other processes can take
  over. `ReadFileEx` and `WriteFileEx` on a pipe report through their routine.

If the storage service gets no answer, `localStorage` waits forever and the
page stays empty without a message. Test: `tests/compat/windows_child_owner.c`.

## Dialogs of Office

Office creates a dialog hidden and without a size, adds its controls and gives
it a size last. A PE32+ window with a title bar therefore is a real window from
the start. A hidden window without a title bar and without a size stays a
receiver of messages without pixels.

- The rich edit fields come from the `riched20.dll` of the package. A class
  that a program registers as `RichEdit20A`, `RichEdit20W` or `RICHEDIT50W`
  comes before the simple control of the desktop. The complete library of an
  App-V package comes before WXE's own `riched20.dll` as well.
- `imm32.dll` keeps input contexts and what a program sets in them. No input
  method is installed, so nothing composes text, and a window has a context
  only after the program assigned one.

The licence agreement of Office is such a dialog. It appears before the first
document. Only the user can accept it.

Tests: `tests/compat/windows_unsized_dialog.c`,
`tests/compat/windows_input_context.c`.

### The dialog to open a file

"Browse" in Word uses `IFileOpenDialog`. Before it shows the dialog, Word asks for a
selection of several files, sets a default extension and adds a menu to the button
"Open" through `IFileDialogCustomize`. If one of the controls is refused, Word gives up
without a message.

`win32/dialog_controls.c` remembers these controls with their items, states and values.
The dialog of anyOS does not show them yet. A program reads back what it has set itself,
the menu of the button "Open" gives its first item. The dialog gives one file, also if a
program allows several. `tests/compat/windows_dialog_controls.c` does the steps of Word.

### Excel waits until it is in front

Before a dialog or another workbook, Excel waits until its main window has heard
`WM_ACTIVATEAPP`. There is no time limit: without the message Excel ignores all input after
"Browse" on the page "Open". `win32/app_activation.c` keeps which threads are in front. All
top-level windows of a 64-bit thread hear the change, a change between two of them is none.
Programs with 32 bit do not get the message yet. `tests/compat/windows_app_activation.c`.

## Hidden windows

A window that is not shown gets no `WM_PAINT`, nor do the windows inside it.
This holds for the message loop, `UpdateWindow` and `RedrawWindow`. What is to
be painted waits until the window is shown. Word depends on it: under
automation it works invisibly, and painting a half-built document ended it.

## Files of the package and temporary files

- The files of an App-V package also appear at the places where they would be
  after an ordinary installation, for example below `C:\Program Files\Common
  Files`. This holds for programs of the package only.
- `FILE_FLAG_DELETE_ON_CLOSE` removes a file with its last handle, also when a
  program ends without closing it. Office marks open documents with such files
  (`~$name`).

Tests: `tests/compat/windows_package_files.c`,
`tests/compat/windows_delete_on_close.c`.

The last thread of a program closes its files before the kernel marks it as
ended (`windows::close_files`). Closing can wait for the disk with the file
system locked, and an ended thread never continues. After a crash, or if the
last two threads end at the same moment, the reaper closes what is left
(`cleanup_ended_process`, `release_remains`). Tests:
`tests/compat/windows_exit_files.c` and `tests/compat/windows_exit_owner.c`.

A program that ends with its last thread has the end code of that thread, and
one that crashes has the code of the exception.

## Automation

Word, Excel and PowerPoint create, change, save and reopen documents through
OLE Automation.

- Objects such as `Range` are dispinterfaces that wrap an interface.
  `ITypeInfo::Invoke` calls them through the vtable. A parameter marked
  `[lcid]` gets the language of the type library, so that Excel recognizes
  English function names in formulas.
- Excel closes itself after its last workbook unless a program still holds it.
  It learns about these programs through `IExternalConnection`.

Test: `tests/compat/windows_automation_strings.c`.

### Reopen a presentation from independent clients (#2679)

Use a disposable offline guest with PowerPoint installed and no open Office
sessions. Each client calls `Application.Quit`. Build the PE32+ client on
the host with `tests/compat/build-pe-powerpoint-open.sh build/open2679.exe`.
Place it at `/System/bin/open2679.exe` in the guest and put a known good
one-slide presentation at `C:\Windows\Temp\reopen.pptx`.

Run both clients in a single guest shell command to minimize the gap.

```sh
wxe run --status /System/bin/open2679.exe && wxe run --status /System/bin/open2679.exe
```

After the first PowerPoint process exits, run one client as a control.

```sh
wxe run --status /System/bin/open2679.exe
```

Each client should open the presentation read-only without a window,
close it, quit and exit with 0. Check the three client exits and
the separate `POWERPNT.EXE` launches in the serial log. Exit 17 alone is
ambiguous. The failing Open call in #2679 produces both
`ppt-open Open 80020009` and `ppt-open scode 80004005`.

On anyOS 0.6.8685 the same independent-client sequence failed with
German x64 Office 16.0.18025.20140 and 16.0.20326.20498. The comparison
used the same earlier client binary on both guests and a one-slide file
saved by each Office version. The first client succeeded. The second
failed on Open without a recorded PowerPoint launch. The control started
a new PowerPoint process and succeeded without rebooting.

A separate diagnostic WXE build traced class registration and activation
on 16.0.20326.20498. After Quit returned and the first client exited,
the same PowerPoint process accepted a second activation through its
still registered multiple-use class factory. It created the dispatch
interface successfully. Open failed about 4.7 seconds before PowerPoint
revoked that registration. No running object table lookup was recorded.

In the successful control, PowerPoint revoked the registration before
the second client started. A new process served the request while the
previous process was still alive. The trace does not explain why Open
failed inside PowerPoint during shutdown.

### Courier New in Word, Excel and PowerPoint

On 28 December 2026 the following scripted tests used Office 16.0.18025.20030
in an anyOS 0.5.7746 VM without signing in. The original WXE build at
`1e02ed9929` exposed one family to Word. Its PDF used Inter for Courier New.
Excel retained the requested name for three cells, but reported no printer
when exporting PDF ([#2247](https://github.com/brianmayclone/anyos/issues/2247)).

With [the WXE changes](https://github.com/brianmayclone/anyos/issues/2516)
through `31326d686e` on the same guest version, Word listed nine logical
families. At 11 pt, 30 lowercase i characters, 30 uppercase W characters
and 30 mixed characters put the following marker at 270.75 pt in each case.
In the saved PDF all three lines ended at the same horizontal position.
Word embedded JetBrains Mono NL. PowerPoint still measured 20 lowercase i
characters and a marker at 98.50 pt and 20 uppercase W characters with the
same marker at 366 pt. The text-only PDF still had no fonts.

### PowerPoint export test

A separate run of PowerPoint 16.0.18025.20030 on anyOS 0.5.7746 in a VM
at `1e02ed9929` exported three Courier New text boxes to a blank PDF page.
The following control adds two non-text objects.

For [#2517](https://github.com/brianmayclone/anyos/issues/2517), use a blank
960 × 540 pt slide in a presentation created with `Presentations.Add(0)`.
Add the same 24 pt text in Courier New and Inter in two separate text boxes
at (40, 40) and (40, 120). Put a solid red rectangle and an embedded picture
below them. Check that `Shapes.Count` is four before exporting.

On 28 December 2026, PowerPoint 16.0.18025.20030 in an anyOS 0.5.7746 VM
under WXE at `1e02ed9929`
reported success for `SaveAs(path, 32)`. The PDF page drew the background,
rectangle and picture. It contained no text operators or font resources.
At 72 dpi both text boxes were entirely white. The PPTX saved from the same
presentation contained both strings and their requested font names in
`ppt/slides/slide1.xml`. A text-only slide therefore looks blank in the PDF.
`Slide.Export(path, "PNG", 960, 540)` returned `E_FAIL` and left an empty file.

For the windowed comparison, open the saved PPTX read-only with
`Presentations.Open(path, -1, 0, -1)`. PowerPoint counted all four objects.
Without a signed-in account, both exports returned `E_FAIL`. There was no
PDF and the PNG was empty. This leaves the windowed PDF contents untested.
