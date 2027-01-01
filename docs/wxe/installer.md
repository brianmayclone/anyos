# WXE Installer inventory

PE32 and PE32+ clients can query the WXE Windows Installer inventory.
It records locally registered file components and patches. A malformed inventory reports a configuration error.
When the inventory file is missing, a Win64 process launched from an App-V
package can also query that package’s machine Installer component registrations.
WXE reads the package’s virtual registry hives on demand and keeps the results
local to the process. It accepts registered executable and library paths
under the package root and virtual Common Files directory. For an uncached
product, WXE checks the feature’s registered component IDs against those paths.
The feature must have a matching file component. A missing registered binary
reports the feature as absent. WXE leaves the shared inventory untouched.
Without either source the inventory is empty.

The separate WXE installer for declarative file packages writes a package
receipt for removal. It does not publish component or upgrade registrations
to this inventory. A downloaded MSI, its ProductCode property, or a file
on disk alone does not count as a registered product. Advertised products,
registry key paths, repairs and remote sources remain unsupported.

| Entry point | Ordinal | Coverage |
| --- | ---: | --- |
| `MsiEnumClientsW` | 37 | Enumerate products that register a component |
| `MsiGetProductCodeW` | 66 | Return the first registered client of a component |
| `MsiEnumRelatedProductsW` | 205 | Enumerate distinct products with an explicit matching upgrade code |
| `MsiEnumProductsW` | 45 | Enumerate distinct registered product GUIDs |
| `MsiEnumComponentQualifiersW` | 39 | Enumerate qualifiers and application data for a published group |
| `MsiGetComponentPathW` | 173 | Resolve the registered product and component and check its key path |
| `MsiUseFeatureExW` | 193 | Query the Win64 feature state in no-detection mode |
| `MsiGetPatchInfoW` | 179 | Query the registered local package path of a patch |
| `MsiProvideQualifiedComponentExW` | 203 | Query existing components in existing, no-detection and no-source-resolution modes |
| `MsiProvideQualifiedComponentW` | 109 | The same for the first product that publishes the component |
| `MsiProvideComponentW` | 107 | Path of a component of an installed feature |
| `MsiProvideComponentFromDescriptorW` | 106 | Path behind an advertised COM or shell descriptor |

The ANSI variants of the last four use ordinals 202, 108, 104 and 105.

The inventory file is `C:\Windows\Installer\wxe-components.tsv` within the
WXE drive. It contains UTF-16LE text with a byte order mark, up to 1 MiB or
4096 rows. Each row has six required tab-separated fields
and an optional seventh field.

1. Braced product GUID
2. Braced component GUID
3. Absolute file path on drive C
4. Published component group GUID
5. Qualifier
6. Application data
7. Braced upgrade GUID from the product's UpgradeCode property

Older six-field rows remain readable. An absent or empty seventh field
records no upgrade relationship. All rows for a product must agree on
the upgrade code, ignoring ASCII case. A published component group
identifies a qualifier group and cannot substitute for an upgrade code.
`MsiEnumRelatedProductsW` uses a zero-based product index. It returns
each matching product once and reports `ERROR_NO_MORE_ITEMS` at the end.

Sort by product GUID ignoring ASCII case. Leave fields four through six
empty for components without a published qualifier. A row registers a
component. The key path must also exist for an existing-file query to
succeed. Removing the key file changes the component's state to absent.

Patch registrations use a separate `C:\Windows\Installer\wxe-patches.tsv`
with the same encoding and size limits. Each row contains a patch GUID,
a tab and an absolute local package path on drive C. Sort by patch GUID
ignoring ASCII case. Duplicate codes invalidate the inventory.
`MsiGetPatchInfoW` returns the registered `LocalPackage` path or
`ERROR_UNKNOWN_PRODUCT` for an unregistered patch. This query does
not verify the cached file. WXE has no automatic patch registration yet.

The compatibility suite builds `tests/compat/windows_msi.c` into the x64
`hello.exe` fixture. Run it in the suite's disposable guest with a fresh
WXE drive. It checks sparse ordinal lookup and an empty catalog, creates
a small payload and its registration with exclusive file creation, checks
UTF-16 lengths and invalid parameters, then removes the payload and index.
It also exercises a corrupt index. An existing inventory is never replaced.


Build standalone PE32 and PE32+ inventory probes with
`bash tests/compat/build-pe-msi.sh /tmp/msi32.exe /tmp/msi64.exe`.
Run them sequentially in a disposable WXE drive. They additionally
exercise static ordinals 179 and 205, patch path length queries,
short buffers and invalid upgrade or patch registrations.

## Session properties and destinations

A database from `MsiGetActiveDatabase` provides the temporary `_Property`
table. Every `MsiViewExecute` reads the current session values. Fetched
records keep their values. Projections and one equality condition are
supported. Directory targets that only follow from the `Directory` table
are not listed. A database opened from a file has no `_Property` table.

The command line of an installation can assign any `Directory` identifier
except the standard folders, for example `INSTALLDIR`. The value must be an
absolute path on drive C. The receipt records the selected paths, so
repeats, queries and removal use the same destination. WXE cannot move an
installed product and returns `ERROR_PRODUCT_VERSION` for a different path.

`ALLUSERS` accepts an empty value, `1` or `2` when a product is installed. The
receipt records the chosen scope for repair and removal.

Build the probes with `tests/compat/build-pe-msi-properties.sh OUT.exe i386`
or `x64` and put the package from `windows_msi_payload.wxs` at
`C:\Session.msi`.

The session accepts `@` after the first character in a Directory key,
including keys used as parent references. This extension is local to
directory costing. The general MSI expression grammar is unchanged.
Build the PE32 probe with
`sh tests/compat/build-pe-msi-dirs.sh OUT.exe --directory-keys`
using wixl, msiinfo and msibuild. Place the resulting sibling
`Session.msi` at `C:\Session.msi` and run the executable. It reads parent
and child properties after costing, retargets the parent, and checks
that a rejected path containing `..` leaves the child unchanged.

## Windows Installer service

WXE provisions `msiserver` as a demand-start service in the shared Windows
service database. Setup installs the anyOS service executable in System32
and preserves an existing service registration, including a disabled start
mode. Installation media can prepare the service offline without launching
a Windows process.

A permitted caller can use `StartServiceW` for one operation. Without
arguments the service checks the local product catalog. With two arguments
it accepts `/i` and an absolute MSI path on drive C, or `/x` and a product
GUID. The service uses the same WXE MSI APIs and transaction worker as
Windows applications. The caller retains its anyOS identity. The service
exits after each operation. A successful service start alone does not
confirm a completed transaction.

The regression uses a disposable guest. Compile
[`windows_msi_payload.wxs`](../../tests/compat/windows_msi_payload.wxs)
with two nonempty source files named `hello.txt` and `second.txt`, and put
the resulting package at `C:\service.msi`. Run
`tests/compat/build-pe-msi-service.sh build/service-probes` on the host,
then run each generated EXE through WXE in the guest. Both probes must
return 0. They query the configuration, start the service, install the
sample, check for the installed file, remove the product and check that
the file is gone.

## Office integration and shared registry values

On 29 December 2026, two different steps in the German Office 18025
installation returned Windows Installer error 1603
([#2673](https://github.com/brianmayclone/anyos/issues/2673)).
Each run resumed a separate copy of the same stopped installation offline
on anyOS 0.6.8375 (6fe6ecbe7f40, four virtual CPUs, 6 GiB RAM).

1. The setup service could not create `C:\GAC_MSIL` before copying the
   first file. The drive root belonged to UID 0 with mode 0xf11. With the
   kernel change alone, the service created the missing directory as
   900:900 with mode 0xf11. The drive root kept its original permissions.
   The two copies of `vstoee100.tlb` contained 20,376 and 19,864 bytes.
2. The main and German language packages completed their initial writes.
   On the next call for `C2RInt.16.msi`, verification expected the 174-byte
   `EventMessageFile` from the 32-bit component. The 64-bit component had
   written 162 bytes to the same value under `HKLM\SYSTEM`.
3. With both changes, the repeat call reported an unchanged installation.
   The integrator proceeded to `sppredist.msi` and exited with code 0.
   The Click-to-Run helper also exited with code 0. The separate
   `CA_ActionPaneACEs` action still logged 1603. This run resumed the
   installation after an interruption, so it provides no exit status for
   the original deployment tool.

Setup management can create a direct child of the drive root and remove
its own empty directory. The five standard directories remain reserved.
The PE32 and PE32+ services built with
`tests/compat/build-pe-setup-service.sh build/service-probes directories`
each created a directory, received 183 on a second attempt, wrote one byte,
received 145 on removal with the file present, then deleted the file and
removed the empty directory. Both probes exited with code 0.

The extended directory probe also checks the returned access lists for
a direct child of the drive root. On 29 December 2026 the same two test
executables ran on three private overlays of clean 0.6.8685 (`5ba6077909d8`).

| Directory test | PE32 exit | PE32+ exit |
| --- | --- | --- |
| Unmodified kernel and WXE | 324 | 324 |
| Kernel preserves private mode ([#2673](https://github.com/brianmayclone/anyos/issues/2673)) | 0 | 324 |
| Same kernel and [PE32+ attribute handling](https://github.com/brianmayclone/anyos/issues/2680) | 0 | 0 |

Exit 324 means the private directory's access list had an unexpected
entry count. With both changes, `CreateDirectoryW` preserved `0xf00`
(full access for setup and root only). The default and a request for
`0xfff` both produced `0xf11`, adding read access for the setup group
and everyone. Both widths checked the SIDs and masks. A further run
also checked an invalid structure size (87), a non-inheriting list (50)
and an attributes structure without a descriptor (success). These were
service probes. We did not repeat the Office installation with these changes.

For a second-account check we used a disposable offline overlay of clean
`6fe6ecbe7f40` with its original wxeui, the same patched kernel and WXE.
This base offered a standard account. Build both `directory-access` and
`directory-reader` with `tests/compat/build-pe-setup-service.sh`. Run
`dirwrite32.exe` and `dirwrite64.exe` as root to start the setup services,
then sync and reboot the same overlay. Both services left one default and
one private directory with a one-byte file each. The default
directory and its file had mode `0xf11`. The private directory and its
file had mode `0xf00`. All retained UID/GID 900/900.

With UID 1000, `dirread32.exe` and `dirread64.exe` each checked both
services' files and exited 0. Each reader read `R` from the default file.
Opening either file for writing or the private file for reading failed
with access denied (5). In a second run both readers also tried to
create a new file with `CREATE_NEW` and delete the sample with
`DeleteFileW` in each directory. Every attempt returned error 5.
Offline checks before and after the standard login found only
`sample.txt` in each directory with the original byte (`R` or `P`).
Both readers again exited 0.

A third run checked directory listing as UID 1000 before the file tests.
In all four service and reader combinations, `FindFirstFileW` with
`*.txt` returned the one-byte file `sample.txt` in the default directory.
`FindNextFileW` reported end of search (18) and `FindClose` succeeded.
The same pattern in the private directory returned access denied (5)
on the first call. Both readers passed the listing and file checks.

The MSI worker keeps the last absolute assignment to each value in the
shared machine SYSTEM branch. It uses that plan for publication, strict
type and byte verification, rollback and removal. Key creation and relative
list operations retain their order. Separate software views remain distinct.
The host tests cover both writing orders and journal rollback. Existing
claim counts from older installations are unchanged. An older duplicate
claim may therefore keep a value after removal.

A separate guest check on 29 December 2026 tested successful removal
with a pre-existing value. Build `windows_msi_shared.wxs` with
`wixl -a x64 -o shared.msi windows_msi_shared.wxs` beside nonempty
`first.txt` and `second.txt`. Check the Component attributes (0 and 256)
and Registry row order with `msiinfo export`. Put the package at
`C:\shared.msi` on a disposable disk. Build the PE32+ caller with
`tests/compat/build-pe-msi-database.sh shared64.exe --shared`.

The two components assigned `first` and then `second-value` to the same
machine SYSTEM value. The caller checked REG_SZ type, size and every
UTF-16 unit including the terminator after installation and reinstallation.
Both cycles logged a verified unchanged installation. Both removals
returned success. A fresh key handle confirmed that an initially absent
value was absent again. When the caller had seeded `original`, the fresh
handle still returned `second-value` (exit 102).

The identical package and caller gave 102 on both clean 0.6.8685 and a
second overlay with the private directory changes above. The first
probe expected restoration of the old value. Microsoft's
[RemoveRegistryValues documentation](https://learn.microsoft.com/en-us/windows/win32/msi/removeregistryvalues-action)
instead specifies removal of the authored REG_SZ when the locally
installed component is uninstalled.
[Rollback](https://learn.microsoft.com/en-us/windows/win32/msi/rollback-installation)
restores state after a failed installation. In WXE, `shared_value` in
`msi_install.h` tracks additional claims and marks differing content
without saving the old bytes.

For a single-writer control, omit the `FirstValue` row from the WiX
source and add `-DDIRECT_REMOVE` after `--shared` when building the
caller. The exported Registry table then contained only `SecondValue`
from the 64-bit component. Each cycle removed the package directly after
installation. Clean 0.6.8685 again returned 102. The initially absent
value disappeared on removal, while the seeded value still read
`second-value` through a new handle. The result therefore occurs with
one registry writer and no reinstall.

The revised single-writer probe expects removal in both cycles. It
keeps an unrelated `Keep` value so the key stays nonempty. The package
scheduled InstallValidate at 1400, RemoveRegistryValues at 2600 and
WriteRegistryValues at 5000. On clean 0.6.8685 the caller confirmed
local feature state 3 before both removals and read back `Keep`
unchanged after each. With a seeded value it again exited 102
(installed data remained). Exit 101 would indicate restoration of the
old data. This run used a synthetic package. A native Windows comparison
is still open.

For the two-product control, keep the single-writer package, build
`windows_msi_partner.wxs` with `wixl -a x64` and a nonempty `partner.txt`,
and supply the result as `C:\partner.msi`. Select `-DTWO_PRODUCTS`
instead of `-DDIRECT_REMOVE`. Each product has a distinct component
and file path. Both write the same REG_SZ to an initially absent value.
Clean 0.6.8685 passed both removal orders (exit 0). After removing
either product first, the other feature was still local and a new
handle read the installed value. After the second removal a new handle
reported the value missing. The unrelated value survived both steps.
This covers identical data from two packages in the same registry view.

For the [mixed-view check (#2691)](https://github.com/brianmayclone/anyos/issues/2691)
run `tests/compat/build-pe-msi-shared.sh OUTDIR` with an existing empty
output directory. The script needs wixl, msiinfo, Clang and LLVM tools.
It checks both packages' Component and Registry rows, builds four
callers with the SOFTWARE control and claim diagnostics, and prints
SHA-256 hashes. Put `shared.msi` and `partner.msi` at the root of C:
on each of four disposable guests. Run one caller per guest. The first
name in `shared-partner.exe` identifies the package installed first and
the second identifies the package removed first. Read the full process
exit code. All four should be zero when both removal orders work.

To build the variants by hand, set `Win64="no"` on the partner component,
still using `wixl -a x64` for both packages. The two writers then had
Component attributes 256 (shared) and 0 (partner). The PE32+ caller used
`-DTWO_PRODUCTS` and `-DORDER_MASK=1` to remove shared first or
`-DORDER_MASK=2` to remove partner first. Add `-DINSTALL_PARTNER_FIRST`
to reverse installation. Each run used a separate clean 0.6.8685 overlay
with the same pair of MSI files and no previous Marker.

| Installed first | Removed first | Exit | Marker after first removal |
| --- | --- | --- | --- |
| shared | shared | 110 | missing |
| shared | partner | 0 | present |
| partner | shared | 0 | present |
| partner | partner | 111 | missing |

On both failures the other feature still reported local state 3 and
the fresh handle still read the unrelated Keep value. The probe stopped
before the second removal. Both successful runs removed Marker only
after the last product. WXE maps machine SYSTEM to one location in
`registry.c` (`shared_key`). In `msi_install.h`, `shared_value` records
the additional claim under SOFTWARE in the second writer's view.
Removing the first writer looks up the count in the other view. This
case is separate from the pre-existing value check above.

For an independent SOFTWARE control, add `-D SOFTWARE_CONTROL=1` to
both wixl calls and `-DSOFTWARE_CONTROL` to the two-product caller.
Both packages also write Marker under `HKLM\SOFTWARE\WxeShared2673`.
The 64-bit view receives `x64` and the 32-bit view receives `x86-partner`.
The first SOFTWARE control used line numbers as error codes. Its
exit 110 could also mean that a later check on Keep had failed.
Use the revised probe, which reports line failures as 256 plus the
source line and reserves 110 and 111 for a missing Marker after the
first removal. Read the full Windows exit code.

Add `-DTRACE_CLAIMS` to the caller for a WXE diagnostic. It reads the
test value's additional claim count in both SOFTWARE views through
fresh handles. Stages 0–4 cover the initial state, each installation
and each removal. The trace now prints eight hexadecimal digits per
DWORD to include the high mixed-content bit. Dashes indicate absence
and question marks indicate an unreadable or malformed value. The verdict
uses the visible registry values and feature states independently of
this diagnostic.

Four new clean overlays with the same MSI files confirmed the table
with the revised codes. The two SOFTWARE values stayed separate through
every completed step. Neither view had a counter at stages 0 and 1.
At stage 2 only the second writer's view held a count of 1. In both
failures it still held 1 at stage 3 even though Marker was missing.
In the two passing runs neither view held a counter after either
removal. Only these runs reached stage 4.

To separate installation and removal across boots, pass `--stage`
as the only argument to a single-order caller. After exit 0, sync and
restart the same disposable guest. Run the same caller with `--resume`.
It reopens the existing key, checks Keep, both SOFTWARE views, Marker
and both local feature states before removing a product. Trace stage
`R` reports the counters on restart. With no arguments the probe still
performs both phases in one process.

On two separate clean 0.6.8685 overlays, `shared-shared.exe` and
`partner-partner.exe` both returned 0 for installation. The former
retained a count of 1 only in the 32-bit view at stages 2, R and 3
and exited 110 on removal. The latter retained a count of 1 only in
the 64-bit view and exited 111. These cases cover one existing counter
at a time.

For simultaneous counters, use `shared-shared.exe --stage-same` or
`--stage-different` on separate clean overlays, then sync, restart and
run `shared-shared.exe --resume`. The caller writes and reads back
`second-value` or `original` respectively before installing either MSI.
Only the installers create claims.

On 0.6.8685 both installation phases returned 0. Stages 2 and R showed
a 32-bit count of 1 in both runs. The 64-bit DWORD was 00000001 for
the matching seed and 80000001 for the different seed. Removing the
64-bit writer first left the 32-bit count at 1 and either removed the
64-bit counter or left 80000000 respectively. After the second removal
the 32-bit counter was gone in both runs. The mixed bit remained alone
in the different-seed run. Both callers verified Keep and the absence
of both SOFTWARE markers, then returned 102 for the remaining SYSTEM
value `second-value` (#2685). These are successful MSI removals with
a failed value check. Transaction rollback remains untested.

Since then, a key that both widths share has one count, in the 64-bit list
(`msi_shared_value.h`). `tests/compat/windows_msi_shared.py` runs the four
callers in one offline guest. On clean 0.6.8685 the first order still ended
with 110. The same image with only the `wxe` program replaced passed all four
orders. The two SOFTWARE values stayed separate, and no count was left at the
end. Counts from older versions are covered on the build computer by
`msi_shared_value_host.c`. The value that was there before the installation
(#2685) still stays after the removal.

## Package sessions

Both x86 and x64 applications can open an MSI package with
`MsiOpenPackageW` (94), obtain a separate database handle with
`MsiGetActiveDatabase` (49) and use `MsiGetPropertyW` (74) and
`MsiSetPropertyW` (145). Each session owns its property changes.
Clearing a value hides its original default for that session. Closing the
session discards those changes and leaves the source MSI intact.

Build both architecture probes from the repository root.

```sh
bash tests/compat/build-pe-msi-session.sh session32.exe session64.exe
```

Place a trusted MSI that contains a ProductName at `C:\Session.msi` on a
disposable WXE drive and run both executables. They verify property
sizing, case sensitivity, Unicode, deletion and stale handles.

## PE64 database and installation APIs

The x64 MSI runtime can open read-only MSI databases, list persistent
tables and fetch fields through views. It accepts a single table with
a wildcard or a list of columns, and explicit qualified columns from
two tables joined on equal keys. A text column can be compared with
one bound parameter, including after a join. Executing a view again
preserves the records fetched earlier. General SQL expressions and
database writes remain unsupported. Read-only database and package sessions accept files up to 1 GiB
with 16-bit string references. Above 32 MiB, WXE retains the open file
and reads requested sectors on demand. The FAT budget is 8 MiB and
individual streams are limited to 32 MiB. Installation and custom action
workers still require in-memory packages.

To exercise the extended DIFAT reader, use a small single-FAT WiX MSI.
Copy the generated folder to `C:\game` and its `Session.msi` to
`C:\Session.msi` on a disposable WXE drive. Run both programs. Each
rejects a cycle, a reused FAT sector and an incorrect sector marker before
opening the valid package.

```sh
python3 tests/compat/msi_difat.py small.msi game
bash tests/compat/build-pe-msi-session.sh game/test32.exe game/test64.exe -DWXE_PROBE_DIFAT
```

| Entry points | Ordinals | Coverage |
| --- | --- | --- |
| `MsiOpenDatabaseW`, `MsiCloseHandle` | 92, 8 | Read-only database, view and record lifetimes |
| `MsiDatabaseIsTablePersistentW`, `MsiDatabaseOpenViewW` | 165, 32 | Catalog and column lookup |
| `MsiViewExecute`, `MsiViewFetch`, `MsiRecordGetStringW` | 159, 160, 118 | Row iteration and UTF-16 values |
| `MsiDatabaseGetPrimaryKeysW` | 26 | Table name at field zero and key columns in schema order |
| `MsiCreateRecord`, `MsiRecordGetFieldCount`, `MsiRecordClearData` | 17, 115, 167 | Mutable fields on new records and private changes to fetched records |
| `MsiRecordGetInteger`, `MsiRecordIsNull`, `MsiRecordSetInteger` | 116, 119, 121 | Signed integers, text conversion and null handling |
| `MsiRecordSetStringA/W`, `MsiGetPropertyA` | 124, 125, 73 | ANSI and Unicode record values and ANSI session lookups |
| `MsiRecordReadStream` | 120 | Chunk reads and remaining sizes for single-table binary objects with text keys |
| `MsiDoActionW` | 34 | AppSearch, immediate type 1 DLL calls and type 51 property assignments in the caller's x64 package session |
| `MsiFormatRecordW`, `MsiProcessMessage` | 171, 103 | Field and property expansion and delivery to a subscribed external UI handler |
| `MsiGetComponentStateW` | 51 | Installed state from the product inventory. A newly opened package has no costed action yet |
| `MsiInstallProductW`, `MsiConfigureProductExW` | 88, 190 | Install a supported file package and remove it by product code |
| `MsiGetProductInfoW`, `MsiQueryProductStateW`, `MsiQueryFeatureStateW` | 70, 113, 111 | Inspect a validated local package and its selected features |
| `MsiLocateComponentW` | 90 | Resolve a registered component through the component inventory |
| `MsiSetInternalUI` | 141 | Exchange process-local UI level and owner window |
| `MsiEnableLogW` | 169 | UTF-16 log with the beginning and the result of every installation and removal of this process, no detailed messages |
| `MsiRemovePatchesW` | 238 | Check the arguments and the product. No patch is ever applied, so each one is unknown (1647) |
| `MsiApplyPatchW` | 175 | Check file availability, compound storage and MSP class. Patch transforms remain unsupported |
| `MsiProvideAssemblyW` | 226 | Query published assembly paths without installing new assemblies |

The installation worker runs with the caller's identity and receives package
bytes or a product code and bounded UTF-16 installation properties over pipes.
Native pipe helpers reserve descriptor 2 as a local terminal (#3010).
The two protocol pipes occupy descriptors 0 and 1. Opening a package
or scratch file must leave the diagnostic channel intact. With verbose
serial output enabled, look for worker messages in the guest log.
The worker sends a single status word for completed installs, removals and
errors. The caller closes its request writer and reads for the end of the
reply pipe before returning that status (#2992). An interrupted exchange
skips this read. Successful package path and session queries read their
payloads instead. Pipe closure occurs during cleanup
and does not prove process exit. On normal exit a Windows process leader
waits only for its own unwatched native helpers that have begun releasing
their descriptor tables. Individual file closes can still be in progress.
All such helpers share one 100 ms deadline, computed as a tenth of the timer frequency
in ticks and rounded down to at least one tick. Waking for another thread's
exit does not restart this interval. At expiry the normal child termination
path resumes. Scheduling delays can extend elapsed time beyond this budget.
The scheduler can wake the parent
before the child's exit line is printed. Check serial ordering separately
with the two-account probe.
The [native installer guide](README.md#windows-installer-packages) covers
the supported file transactions, registry updates and AppSearch lookups.
PE64 installations store the original package and its receipt alongside
the application in one transaction. Removal verifies the cached package
and installed files before deleting them. The worker accepts explicit feature selection, install level, reboot
suppression, restart manager control and boolean public flags.
With mixed `ADDLOCAL` and `ADVERTISE` lists, WXE records advertised
features separately and reports their state through `MsiQueryFeatureStateW`.
Only local features contribute files. Automatic activation on demand and
advertised-only products still require additional installer support.
Components shared by selected features install once. For packages with
multiple features the receipt binds the selection to the package digest.
The worker rejects unknown feature names and unsupported transforms before
writing files. Repair and nested features remain unsupported.

An explicit `MsiDoActionW` call from a 64-bit application can execute a
trusted DLL stored in the package's Binary table. WXE loads x64 libraries
in the current process and reuses them across actions from the same source.
For x86 actions it launches a separate PE32 helper with the caller's
permissions. The helper receives the package and session overrides through
pipes. The caller accepts property changes only after a successful action
and rejects a stale snapshot. Each x86 call gets a fresh helper process.
For a fresh installation, WXE can schedule an unconditional sequence
of immediate DLL and property actions before CostFinalize. The worker
requests each action by name. The caller resolves the code from its
original package and keeps one live installation session. Inspection,
feature queries and removal never execute this code. A later unsupported
table can still prevent installation after an immediate action has run.

With no early actions, a live session can set `ARPINSTALLLOCATION` from
a single directory reference immediately after `CostFinalize` (#2976).
The next live action must be an immediate DLL. The worker checks both
the assignment result and the final session value against the resolved
directory. Receipt verification rebuilds the directory without running
the DLL. A nonempty `RemoveRegistry` table still blocks installation.
The host tests in `msi::preflight_tests` cover these cases separately.

For a new installation WXE supports a limited set of deferred x64
DLL actions after file and registry publication. Each action receives
a restricted session and runs under the caller’s existing permissions.
Rollback actions run in reverse order when a later action fails.
Commit actions run after the execution phase. WXE rejects unsupported
schedules and active changes to services or access control lists.
It can omit a service or permission row only when all its owning
components are known to be inactive.

Two deferred Continue DLL actions (type 3137) may share one position
between InstallInitialize and InstallFinalize when exactly one is proven
inactive by a removal guard. WXE requires an empty REMOVE property and a
false condition during costing. The guard must be `REMOVE="ALL"` alone
or follow a parenthesized group of feature state tests joined to the guard
by AND. Both DLL declarations and sequence rows still undergo validation.
When WXE checks receipt replay for explicit options or multiple features,
it requires the same inactive actions.

The x64 `--deferred-tie` fixture in `tests/compat/build-pe-msi-action.sh`
checks separate execute and removal markers on cancellation and on a new
install with ADDLOCAL=ALL. It also checks rollback, commit and uninstall.
This fixture does not establish whether an original application installs.

The x64 `--deferred-feature` fixture uses separate positions for two
type 3137 DLLs with opposite feature conditions before a commit or
cancellation. On a fresh install, a parenthesized group of feature tests
can be followed by `AND NOT REMOVE="ALL"`. The group can also be negated.
WXE distinguishes a request for local installation (`&Feature=3`) from a
previous local installation (`!Feature=3`). A known unselected feature
without advertisement or removal has no action (`&Feature=-1`).
The fixture checks the default selection and ADDLOCAL=ALL using distinct
files written by the DLLs. It checks the two branches at separate positions.

The x64 `--deferred-feature-tie` fixture puts both branches and a third
type 3137 DLL at the same position. WXE accepts this group between
InstallInitialize and InstallFinalize only when the third condition is
a single property known to be empty and the other conditions are opposite
feature guards with exactly one enabled. All three DLL declarations must
validate. A missing private property is unresolved unless its value has
been established. Two enabled actions still make the order ambiguous.
The fixture sets SKIP_EXTRA=1 first and requires error 1620 with no action
markers before testing both valid selections.

The host test `deferred_private_guard_uses_the_immediate_snapshot` supplies
a simulated immediate DLL reply to the installer worker. A missing private
property leaves the deferred condition unresolved and the worker returns
1620. An explicit empty value skips the optional DLL. A nonempty value
requests it once. Both resolved cases cancel at the next unconditional
action with 1602 before folder creation. Run the MSI host tests with
`--ignored windows_msi_phases` and wixl, msiinfo and msibuild on PATH.
The probe checks worker messages without executing a package DLL.

The companion test `deferred_private_guard_uses_the_last_post_cost_reply`
schedules two type 65 actions at the same position after CostFinalize.
It checks both calls in table order. The second simulated reply replaces
the first snapshot. Omitting a previously set key in this control yields
1620. Explicitly clearing or setting it selects the corresponding branch.
The omission tests the worker protocol. It does not show that a real
session drops earlier overrides.

The host test
`deferred_private_guards_keep_table_slots_but_need_distinct_positions`
compares two deferred type 3137 actions guarded by separate private
properties. Both rows at 1501 retain their table slots in the trace.
The worker rejects this tie with 1620 even when exactly one property
is set and the other explicitly empty. Moving the second row to 1502
lets the same simulated reply select either action, both in sequence
or neither. Omitting the second key still yields 1620. The ordered
control cancels at BeforeFolders after the selected calls.

The host test
`deferred_removal_peer_preserves_private_guard_in_both_orders`
pairs a private condition with a feature condition requiring full removal.
It reads the sequence back from each generated MSI to verify both table
orders. During initial installation the removal action stays inactive.
The key differs from the action name. Its absence still yields 1620.
Empty and nonempty values select
zero and one optional calls respectively before cancellation. This test
does not exercise uninstallation.

The host test `deferred_self_guard_requires_a_negative_live_reply`
checks a pair of deferred type 3137 actions at the same position.
One requires removal. The other tests a private property with the
same name as the action. If that override is missing, WXE asks the
live PE session after a reply from an earlier unconditional type 1
or 65 action using the same Binary. A Continue reply alone does not
establish DLL success. The check excludes declared defaults, searches,
property assignments, directory keys and asynchronous actions.
Both builds inspect at most the first 32 matching private conditions.
With known inputs and empty REMOVE, only an explicit false answer
can resolve the missing condition. The worker records no property
assignment. The removal guard still has to resolve the tie on replay.
The probe reaches cancellation before folder creation for false.
True and unknown replies leave the missing input unresolved (1620).

The host test
`deferred_triple_distinguishes_session_clear_from_replayed_assignment`
puts a private condition between two complementary feature branches at
1501. The test verifies the imported order. A simulated Prepare reply at
31 with the key missing, empty or set yields 1620 in all three cases.
An empty session override alone is unavailable when costing replays the
receipt inputs. In a separate fixture a type 51 action at 39 copies the
empty REMOVE value into the private property before CostFinalize. The
worker then requests Selected exactly once and reaches the deliberate
cancellation at BeforeFolders for all three replies. The snapshot trace
still describes the original reply in slot 2. It precedes the assignment.

For the explicit empty reply, the host test also runs strict costing on
the single-feature fixture with and without the private override. The
initial order check succeeds in both packages. Without the assignment,
the inactive set changes from Optional and Unselected to empty on replay.
With the assignment both names remain inactive. A separate order check
on replay succeeds only in that case. Features, components,
aliases, directory overrides and advertised features agree in each pair.
This check models replay inputs without installing or removing files.

For the host tests, add `--cfg 'feature="msi-snapshot-trace"'` to the
rustc command for `windows_msi_engine.rs`. Each snapshot case checks the
diagnostic lines from its own worker call, including their order, reply
count, slot and state. Only the empty reply in the triple without the
assignment should report two lost entries. The default build checks
that both kinds of diagnostic lines are absent. Tests may run in parallel.

For a diagnostic WXE build add `--features libwxecore/msi-snapshot-trace`
to the Cargo build of `wxe`. This feature is off by default. After the
live prefix completes with at least one successful action reply, the
worker inspects the last reply before merging overrides. It reports up
to 32 positive sequence rows of type 3137 with zero ExtendedType and a
single private property as the condition. Each line contains the number
of successful action replies, the sequence position, the one-based slot
and one of `missing`, `empty` or `set`. These lines omit property names
and values. The count includes standard actions. Slots follow table
order among all rows at the same position, including rows omitted from
the trace. A missing override may still have a default in the Property
table. For each missing override the diagnostic build asks the same PE
session to evaluate the single identifier and appends `live=false`,
`live=true` or `live=unknown`. This samples the session after the last
reply, before the planner processes later assignments. For the pair
described above, both builds use the same query. The diagnostic build
prints `inactive live pair position=N` when costing uses a false answer.
All other queries are diagnostic only. A pipe error stops subsequent
queries and propagates to the worker.

The same feature prints `inactive replay lost=N added=M` when the planner
compares the two sets of deferred actions excluded from ordering and
finds a difference. Lost entries were present only during initial costing.
Added entries appear only on replay. The comparison runs for packages
with option values or more than one feature in the costed selection.
An earlier failure can prevent it from running. The
line omits action names and does not change rejection of the plan.

Opening the package alone does not run DLL actions. Type 51 actions can
also set a session property using a formatted value. Standard directories
such as ProgramFilesFolder and CommonFiles64Folder use WXE shell paths.
Type 307 combines type 51 with FirstSequence. WXE plans the execute
sequence alone, so the assignment runs once at its scheduled position
when its condition holds. An explicit `MsiDoActionW` call evaluates the
assignment directly.

Type 321 runs an immediate DLL action with FirstSequence and Continue.
The session retains property changes when the DLL returns an error.
Failure to load the DLL or prepare its thread state still fails the
action. A function that the DLL does not export is passed over like one
that fails, because the package of Citrix Workspace names such a function
and installs on Windows. The 32-bit helper applies Continue before
returning changed properties to a 64-bit caller.

Build the direct-call fixture with
`bash tests/compat/build-pe-msi-action.sh OUT x86 --first-continue`.
Place its `probe.msi` at `C:\probe.msi` and run both `action32.exe`
and `action.exe`. Repeat with the x64 package and its `action.exe`.
Each client checks that SetFlag writes 7 despite returning 1602 and that
a separate action without Continue still reports 1602.

A type 65 DLL action uses Continue without FirstSequence. When it precedes
a required immediate DLL in the early plan, WXE calls it before that DLL
and keeps its property changes. A type 65 action alone does not extend the
early plan. The return value of the function and its absence are ignored.
Loading the module must still succeed. `windows_msi_missing_entry.c` checks
this with a package that `msi_database.py` writes without further tools.

Calling `MsiDoActionW(session, L"AppSearch")` uses the same lookup engine
as package installation. The caller handles read-only folder queries and
registry lookups in the requested 32-bit or 64-bit view.
A directory locator can resolve an exact filename from the Signature
table without running it. Use the `--appsearch` mode of
`tests/compat/build-msi-conditional.sh` to test this in a guest.
Found values
return to that session, while a missing result leaves the property alone.
The worker rejects unsupported searches and stale snapshots. Session
overrides sent to the worker are limited to 8192 UTF-16 code units.

To test this path, use a host with `wixl`, Clang and LLVM tools.

```sh
bash tests/compat/build-pe-msi-action.sh build/msi-action
bash tests/compat/build-pe-msi-action.sh build/msi-action-x86 x86
```

For each build, copy the generated `probe.msi` to `C:\probe.msi` in a disposable WXE drive
and run the generated `action.exe`. The two DLL entry points set a session
property and return a cancellation code. The probe checks both results.

With `msiinfo` and `msibuild` installed, append `x64 --first-sequence`
or `x86 --first-sequence` after the output directory. Use `action.exe`
for x64 and `action32.exe` for x86 with the matching package. This variant
checks the direct type 307 call and reads back the formatted folder.
The host tests check ordering around `CostFinalize` separately.

Append `--scheduled` after the architecture to build an installation
probe as well. Place `RequireFlag.msi` at `C:\multi.msi` and
`CancelAction.msi` at `C:\CancelAction.msi`. Run `scheduled.exe` to
check cancellation, property propagation, installation and removal.

Use `--scheduled-cost` with that layout to check DLL calls after
`CostFinalize`. For flat features the live
session accepts `ADDLOCAL=ALL` and includes all positive feature levels.
Named selections and explicit selection in a feature hierarchy remain
unsupported in this pass. The transaction planner still verifies the
installation and removal independently. Without
`ADDLOCAL`, a row of the Condition table gives its feature another level while
its condition is true. Two such rows with different levels are refused, as the
table has no order (`windows_msi_feature_level.c`).

The test DLL checks `CostingComplete` and `PrimaryVolumeSpaceRequired`.
The default selection uses 495 bytes (one 512-byte unit). Adding the
optional feature brings this to 1,007 bytes (two units). Counting the
shared file twice would require three units. Both successful runs
require the property written by the DLL, then remove the product.

Use `--scheduled-condition` with that layout to check a final conditional
DLL call. After costing, `SetFlag` writes `Flag=7`. The live session then
evaluates `Flag = 7 AND NOT SKIP_VERIFY` before calling `Verify`. The two
packages exercise cancellation (1602) and failure (1603). Setting
`SKIP_VERIFY=1` lets the second package install without `PUBLIC_FLAG`
and the client removes it again.

The planner can extend a known synchronous DLL call over adjacent
conditional synchronous DLLs with unique positions between `CostFinalize`
and `InstallInitialize`. It stops at feature or component state selectors,
intervening assignments and ambiguous ties.

The `--scheduled-condition-tie` fixture adds a second synchronous DLL
at the same position as `Verify`. Its condition is `REMOVE="ALL" And Not
PATCH`. An empty removal selection alone rules out this call on a fresh
install. Both declarations are validated. The transaction keeps both
rows, and the live plan checks the remaining condition regardless of
the order of the two rows. A package-defined removal property prevents
this inference. If the preceding DLL sets `REMOVE=ALL`, WXE returns 50
before dispatching either tied call. The fixture uses a cancelling DLL
for the removal row so an unexpected call would fail a success case.

Use `--scheduled-condition-odbc` to insert `SetODBCFolders` between
`SetFlag` and the tied calls. With no ODBC tables, the unconditional
standard action has no work. WXE can then evaluate the following DLL
condition in the same live session. The action stays in the transaction
sequence. A custom action with that name, a condition on the step,
a shared position or any ODBC table prevents this extension.

The `--scheduled-condition-scope` fixture inserts a type 307 action
between the first DLL and `SetODBCFolders`. Its condition is
`Not Installed And Privileged`. The package already specifies
`ALLUSERS=1` and the assignment repeats that literal. WXE can omit
this write at a unique position between costing and initialization
when the package has a single scope definition and assignment and
the command line leaves that value intact. It checks the live value
before the next DLL and verifies the transaction value independently.
The probe also makes the first DLL change the value to `2` and expects
error 50 before the cancelling DLL can run. This case does not grant
privileges or switch installation scope.

Use `--scheduled-feature-state` to append a cancelling DLL with the
condition `&Extra=2 And !Extra=3 And Not PATCH`. A fresh install has
no previously local feature, even if `ADDLOCAL=ALL` selects it for
installation. WXE validates the DLL and marks the action as skipped.
The receipt check reconstructs the original plan without calling the DLL.

This check covers unique synchronous DLL actions after the live prefix
and before `InstallInitialize`. It accepts only conjunctions of state
comparisons (`=2` or `=3`) on declared features and optional `Not PATCH`.
At least one comparison must require the previously local state
(`!Feature=3`). It does not evaluate arbitrary feature expressions.

Use `--scheduled-product` with that layout to run the standard
`ValidateProductID` action between SetFlag and Verify. With no product
key, Verify can cancel the first package with 1602. Supplying the test
value `PIDKEY=UNVALIDATED` instead must stop the installation with 1603
before Verify. This exercises the existing session handler. WXE does
not generate a product ID or validate license keys.

Use `--scheduled-stop` with the same file layout. The first DLL sets
`Flag` to 7. A type 19 error action between that DLL and Verify tests
`Flag = 7 AND BLOCK_ACTION` in the live session. With `BLOCK_ACTION=1`,
installation must return 1603 before Verify can cancel with 1602. Without
the switch, Verify runs and the usual cancellation, failure, installation
and removal checks apply. The preview can still refuse an installation
when the condition is already true before any DLL runs.

Use `--scheduled-private-stop` to test a private property in the live
session (#7). Run the PE64 client with each DLL architecture. Between
SetFlag at 31 and Verify at 33, StopIfSet tests `PrivateStop` at 32.
With `STOP_MODE=E` the DLL passes an empty string to MsiSetPropertyW
and Verify cancels with 1602. With `STOP_MODE=S` the DLL sets the value
to `yes`. Require 1603 and the worker message
`the package ends the installation with a message` before the next
Verify cancellation. Without a mode the DLL leaves the property alone
and Verify cancels with 1602 again. The live results do not distinguish
an empty value from an absent one in the exported property snapshot.

For the session identity check (#2010), run
`bash tests/compat/build-pe-msi-action.sh OUT x86 --privilege`.
Put the resulting `probe.msi` at `C:\probe.msi` in a disposable guest.
Run both `action32.exe` and `action.exe` against that same x64 package.
The clients open a session and call LaunchConditions directly. They do
not install the package or run its custom DLL.

On a standard account both clients must exit **42**. This requires empty
AdminUser and Privileged properties and a 1603 result for the Privileged
condition. Under technical root both must exit **0**, requiring both
properties to be 1 and the condition to pass. Each client checks the same
results after attempting to reverse both values with MsiSetPropertyW.
These checks do not exercise Finder, the approval dialog or a separate
installation worker.

For the worker check, build the local fixtures with
`python3 tests/compat/windows_msi_privilege.py --build OUT` using the
WiX and MSI tools from the action probe. Put the same `plain.msi` and
`gate.msi` in the root of C: on two fresh overlays of the same baseline.
Run these commands once per overlay, first with the standard account
(UID 1000), then with technical root.

```text
wxe setup
wxe run c:/windows/syswow64/msiexec.exe /i c:/plain.msi /qn
wxe run c:/windows/syswow64/msiexec.exe /i c:/gate.msi /qn
```

Check the serial logs with
`python3 tests/compat/windows_msi_privilege.py --check STANDARD_LOG ROOT_LOG`.
The control reaches the intentional DLL cancellation (1602) for both
accounts. Replacing the launch condition with Privileged makes the worker
refuse the standard account (1603) before Verify. Root still reaches Verify.
These packages do not request machine scope. This checks the quiet worker
path. It does not test the identity after interactive approval.

To check the 64-bit engine, repeat both runs on fresh overlays with
`c:/windows/system32/msiexec.exe` and use `--check-x64 STANDARD_LOG ROOT_LOG`.
Keep the same MSI files. Their two x86 custom actions require separate
PE32 helper processes under the 64-bit engine. The checker verifies each
helper’s parent and requires exactly one successful exit before both the
installer exit and the launcher report. It also checks the rest of the
invocation for conflicting exit records. Refusal before the actions must start
no helpers. The 32-bit engine runs the x86 actions in process.

For a comparison between two known properties in LaunchCondition (#2989),
build `bash tests/compat/build-msi-property-compare.sh OUT` and place both
MSIs at the root of C: on a fresh technical guest. Use SysWOW64 msiexec
with `/qn`. Run `/i c:/block.msi` first and expect 1603 before file
publication. Then `/i c:/pass.msi` and `/x c:/pass.msi` must both succeed.
The packages compare CURRENT (#10) to MinVersion (#11 or #10) as UTF-16
strings. A numeric literal on the right still requests numeric comparison.
The fixture supplies both values directly and does not test AppSearch.

Repeat on a fresh guest with `--mixed` after the output directory.
This variant uses msibuild and msiinfo to set and check code page 1252.
Both properties contain #10. The block condition also requires Label
(ä) to differ from "Ä" ignoring case. The pass condition accepts their
case-insensitive equality. Expect the same three exit codes. The worker
evaluates conditions containing non-ASCII text with the PE UTF-16 ordering
and limited case folding, requiring both branches to be understood.

For registry discovery (#7), use `--registry` instead and copy all three
packages to a fresh guest. This variant omits CURRENT from the Property
table. AppSearch at 25 requests the raw HKLM value CurrentMajorVersionNumber
from the 64-bit Windows NT CurrentVersion key before LaunchConditions at
100. Run the following with SysWOW64 msiexec and `/qn` in order.

| Command | Registry input | Minimum | Expected exit |
| --- | --- | --- | --- |
| `/i c:/missing.msi` | Missing value | #10 | 1603 |
| `/i c:/block.msi` | CurrentMajorVersionNumber | #11 | 1603 |
| `/i c:/pass.msi` | CurrentMajorVersionNumber | #10 | 0 |
| `/x c:/pass.msi` | Installed product | — | 0 |

Only the successful install should publish MsiFeatures/hello.txt (5 bytes).
This checks the two comparison thresholds without writing registry values
or distinguishing views that expose the same version.

For a host-only view comparison set `WXE_TEST_STORAGES_MSI` to an MSI
with a raw CurrentMajorVersionNumber lookup and run the MSI host binary
with `--ignored --nocapture preview_version_search`. The probe reads
metadata and supplies a simulated HKLM DWORD in just one view per case.
Root 2 is the 32-bit view and 18 the 64-bit view. Other lookups miss.
Each row reports the requested roots, number of resolved properties and
the aggregate preview refusal flag for one simulated privilege level.
The flag also covers type 19 actions that stop installation.
The following line separates LaunchCondition rows (`required`) from
type 19 conditions (`stops`) in evaluation order within each group.
Each character represents one evaluated expression, with `1` for true,
`0` for false and `?` for unknown. A zero in required or a one in stops
sets the refusal flag. An empty group means no evaluations were recorded.
An unset refusal flag cannot establish that every condition was resolved
or that installation will succeed.

The built-in host test
`version_search_separates_requirements_from_unresolved_stops` uses
synthetic MSI tables. A missing private property in its second type 19
condition leaves the preview at `required=11 stops=0?` with no refusal
flag. Strict costing rejects the unresolved condition. Supplying an empty
value gives `stops=00` and allows costing. A nonempty value gives
`stops=01` and triggers refusal.

In the LibreOffice 26.8.4 x64 metadata probe with a simulated 64-bit HKLM version
of 10, the standard account reports `required=01 stops=00`. The first
condition checks Privileged and the second compares the version. The
simulated administrator reports `required=11 stops=00`. Supplying 10
only in the 32-bit view changes the administrator result to
`required=10 stops=00`. These results describe the preview only.

With the registry fixtures above, only root 18 supplies the property.
Version 10 clears the version check in pass.msi and fails it in block.msi.
Version 1 fails both. Versions 9 and 11 clear both because the raw text
`#9` sorts after `#10` and `#11`. This comparison uses the host preview
and makes no changes to the guest registry.

To combine the registry and privilege checks, run
`python3 tests/compat/windows_msi_privilege.py --registry --build OUT`.
Use the two-account worker procedure above with the three MSIs in OUT.
After gate.msi run `/i c:/high.msi /qn` with the same engine. Pass
`--registry` alongside `--check` when checking the two logs.
AppSearch at 25 precedes LaunchConditions at 30 and both DLL actions.

| Package | Conditions | UID 1000 | Technical root |
| --- | --- | --- | --- |
| plain.msi | Minimum #10 | 1602 | 1602 |
| gate.msi | Minimum #10 and Privileged | 1603 | 1602 |
| high.msi | Minimum #11 and Privileged | 1603 | 1603 |

Compare plain and gate on UID 1000 to isolate the privilege check.
Compare gate and high on root to isolate the version check. Both conditions
fail for high on UID 1000. A 1602 result requires the deliberate Verify
cancellation. A 1603 result requires refusal before Verify.
For #2992 repeat with System32 and `--registry --check-x64` on separate
fresh overlays. Require one worker for refusal and two for the live search
and DLL path. Each must have exactly one successful exit with the installer
as parent between worker start and installer exit. A cascade message alone
cannot identify a worker.

For an automated run of the three packages, use a published LXE baseline
with both technical accounts. Build the fixture once and keep it for all
runs. For example, start with the standard account and SysWOW64.

```sh
python3 tests/compat/windows_msi_privilege.py --registry --build build/msi-inputs
python3 tests/compat/windows_msi_worker.py --packages build/msi-inputs --output build/msi-user32
```

Repeat with `--x64`, `--root`, and both options together, using a new
output directory each time. Use `--base` to pin the same resolved baseline
directory across runs. Optional `--kernel` (flat binary) and `--wxe` replace
files in the temporary overlay. Each run saves the serial log and
`inputs.json` with the baseline identity and input hashes. Verification runs
after the VM has stopped. Pass all four output directories in any order to
`python3 tests/compat/windows_msi_privilege.py --compare USER32 USER64 ROOT32 ROOT64`.
This checks that the baseline commit, disk digest and injected file hashes
match, requires each account and engine pair once and rechecks every log.

The #2992 regression run used LXE baseline `a71286e53c96`, kernel
SHA-256 prefix `3466d1d7b713` and WXE prefix `7088ceb5906b`. Six fresh
overlays used the same disk and input hashes. Each engine ran twice as
UID 1000 and once as root. In package order (plain, gate, high), UID 1000
returned 1602, 1603, 1603 and root returned 1602, 1602, 1603. The eight
intentional cancellations started two workers each and the ten refusals
started one each. All 26 workers had exactly one successful exit with
the expected parent before its installer exit in the serial log. This
observation does not guarantee log ordering under other scheduling loads.

Use `--scheduled-launch` to check a populated LaunchCondition table before
the first DLL. Run the same two packages and client as for `--scheduled`.
With `BLOCK_LAUNCH=1`, the preview refuses installation with 1603. Without
that property the live session checks the table before SetFlag changes
`Flag`. Later costing must preserve the successful check even though the
changed property would now fail it. A conditional LaunchConditions step
or a populated table after an earlier DLL remains outside this early plan.

Use `--scheduled-ignore` in place of `--scheduled` to run a type 65
producer followed by an unconditional type 1 consumer. Build once with
`x64` and once with `x86`. Both packages use a PE32+ client. With the
x86 DLL, the 32-bit helper must send the changed property back even when
the DLL returns 1602. The probe does not cover a condition on that property.

Use `--scheduled-continue` with the same file layout to test a type 321
action and a second DLL action sharing sequence number 31. The second
action has the literal condition `0`. It stays visible to validation but
cannot run or create an ordering conflict. Before costing, two active DLL calls at the same position still fail
planning, even with a disabled row between them.
The following action reads the property set before the first DLL returned
1602. Its own return value still controls whether installation proceeds.

Use `--scheduled-pair` with the same layout as `--scheduled-cost` to test
two synchronous DLLs at one position strictly between unconditional
`CostFinalize` and `InstallInitialize`. WXE uses stored table order
when all rows at that position are unconditional type 65 actions with
zero ExtendedType and valid Binary references. This ordering is a WXE
policy. The calls can depend on each other. Only their return values
are ignored. The probe requires SetFlag followed by AdvanceFlag, each
once, even though alphabetical order would run AdvanceFlag first.
Verify checks the final value after both calls return 1602.

Merged packages may retain standard action references in
`ModuleInstallExecuteSequence` and `ModuleInstallUISequence` (#3012).
WXE checks the module signature and component links. Both tables can
reference AppSearch. The execute table can also reference RemoveFiles
and InstallFiles. Each reference needs a unique positive position and
an unconditional product action of the same name. Product positions may
change during merging if their relative order stays intact. WXE rejects
relative scheduling, conditions, custom action name collisions and ties
at the referenced positions. Only the product sequence schedules actions.

In the x64 guest the synthetic package went from 1620 to successful
installation and removal. Adding a UI BaseAction of CostInitialize still
returned 1620. The original x64 package also returned 1620 without a
reported failing action. See #3013 for the separate
component reference check.

For a ModuleComponents key longer than 72 characters, WXE accepts a
valid component identifier of up to 72 characters followed by a dot
and the exact GUID suffix of the declared module (#3013). The full
key must still match a Component row and the module language must
match its signature. Ordinary keys retain their 72-character limit.
In the x64 guest a synthetic 74-character reference installed and
removed successfully. Changing the final GUID digit consistently in
the component references while leaving the module ID unchanged
returned 1620. The original x64 package still returned 1620 after
the early callbacks, with no reported failing action.

The `--scheduled-inputs` variant checks a merge module that copies standard
folders into distinct module properties before one synchronous FirstSequence
DLL call at the same sequence number. WXE preserves table order when these
unconditional assignments precede the call and the entire group precedes
`CostFinalize`. The supported sources are WindowsFolder and the 32-bit and
64-bit system, program files and common files folders. The test DLL reads
both system paths before setting its flag. Reversed rows, repeated targets
and a second DLL at the same position remain unsupported.

For a read-only check, set `WXE_TEST_STORAGES_MSI` to a local MSI and
run the host MSI test binary with `--ignored --nocapture steps_of_a_package`.
It reports up to 128 pairs of positive sequence rows with equal numbers.
The diagnostic checks literal-false DLL conditions and independent property
assignments. An unresolved pair may still depend on feature selection or
session properties. The diagnostic passes the completed early and costing
actions to the live planner. Compare `whole` with `late` to distinguish a
rejected full plan from a successful fallback with no calls. The test
reads metadata and never calls package DLLs.

The same host check reports up to 128 positive execute-sequence rows
whose deferred action type the script engine does not support. A row is
a declaration. Its presence does not mean the installer ran the action.

For WinDirStat 2.9.3 x64 (#2511), the unmodified MSI (2,486,272 bytes,
SHA-256 `96c4c4beb63c7c5ad6b1a206f96560d7a9a2b6063f3cd175a82f392977a9af5d`)
reports `unsupported deferred kind=3154 position=4001`. The action
`DoLegacyUninstall` names the installed file `File_Main` and supplies
`/LegacyUninstall` as its argument. Its type uses a File key (18) with
Continue, InScript and NoImpersonate. The supported directory command
uses a Directory key (34). The strict host planner rejects the scheduled
type before evaluating `NOT REMOVE`. The ordinary preview still reports
one unresolved action. The 1620 guest log on 0.6.10009 does not identify
the rejected row. Other checks may also prevent installation.

Match each `guard` line to a snapshot by position and slot from the same
package. The flags identify a Property row, an AppSearch destination and
a type 51 or 307 assignment with zero ExtendedType, respectively. These
declarations alone cannot establish which actions ran or supplied a value.

For up to 128 type 3137 actions, a `deferred` line identifies the last
immediate DLL declaration at a strictly earlier positive position with
the same case-sensitive Binary key. The diagnostic skips immediate rows
with a literal zero condition and requires zero ExtendedType on both rows.
This helps locate actions to trace in a live session. A shared key alone
does not establish that either action ran or set a property.

Two original Office integration actions have completed in isolated guest
probes with package-backed sessions. The 32-bit tablet check set its
property. The 64-bit native-image scheduler processed the package and
skipped compilation because the guest lacked the .NET native image
generator. These checks cover individual actions. They do not establish
a complete Office installation.

For managed assembly publication, run
`bash tests/compat/build-msi-conditional.sh multi.msi assembly.exe --assembly`.
The worker records the local key path in the caller's registry transaction.
The test distinguishes a global name from a private registration with
the same display name, checks feature selection and verifies removal.
Use `--assembly-long` in place of `--assembly` to test case-insensitive
lookup when an escaped display name exceeds the registry filename limit.
WXE stores the full identity with the file path and compares it before
returning a match.

The native image scheduler checks for `ngen.exe` under the requested
architecture's Framework or Framework64 directory and its version
directories. Assembly files alone can create these directories. The
installation goes on without native images, and .NET compiles these
assemblies while they run. With `ngen.exe` the orders are carried out in the
background after the installation, see [managed programs](managed.md).

For the optional host regression, set `WXE_TEST_LOCALIZATION_MSI` to a
local copy of the German integration MSI and run the ignored
`localized_sequence_requires_empty_service_tables` test. It checks
relative WiX scheduling, the selected files and registry values, and
rejection of a nonempty unsupported service table. `WXE_TEST_INTEGRATION_MSI`
selects the main integration package for `integration_package_plan`, which
plans it with and without installed Office programs.

Preconfigured assemblies use `C:\Windows\Installer\wxe-assemblies.tsv` with
the component inventory's encoding and size limits. Each tab-separated
row contains the display name, an optional application path, the assembly
kind (`0` for .NET or `1` for Win32) and the key file's absolute path on
drive C. Use an empty second field for a shared assembly.

Build both guest probes from the repository root.

```sh
bash tests/compat/build-pe-msi-database.sh db.exe
bash tests/compat/build-pe-msi-database.sh install.exe --install
```

Compile [the WiX sample](../../tests/compat/windows_msi_payload.wxs)
with its two input files and place the MSI at `C:\probe.msi` in a fresh
disposable WXE drive. Run the probes sequentially. The first inspects
Property, Feature and FeatureComponents. The second installs the files,
checks metadata, assembly lookup and invalid patch handling, repeats
the installation, then removes the product and checks that its
registration is gone.

An unchanged repeat request verifies the package bytes, selected
features, receipt, installed files, directory ownership and registry
values. It does not write those files or rerun deferred actions. Changes
to the source or feature set still return 1638. A damaged installation
fails verification and requires separate repair.

By default, a feature marked `FavorAdvertise` can be advertised
without placing its files on disk. Explicit local selection overrides
that preference. WXE still rejects an active service or permission
change even when the default feature selection installs successfully.

A Visual C++ redistributable can replace the generated x64
`vcruntime140.dll` in System32 only if the existing bytes match the
WXE fallback. Removal and rollback restore the generated image.
A modified DLL fails verification before removal.

Removal also deletes files of the product that were changed after their
installation, for example an XML file written by a custom action. Missing
files are skipped. If the removal fails, the changed files come back with
their changes. The installer's own records must still be intact.

The original `vc_redist.x64.exe` 14.42 runs in WXE with
`/install /quiet /norestart`. It installs both of its packages into
System32, reports success, repeats without changes and removes everything
again with `/uninstall`. This needs the following rules:

- `LaunchCondition` rows and actions of type 19 are evaluated. If one of
  them refuses, the installation ends with 1603 before any file changes.
- A DLL action is accepted without a host if its condition can only be true
  during a removal. WXE does not run it then, so WiX packages do not warn
  about products that still depend on them.
- Registry rows can refer to `[ProductName]`, `[ProductCode]`,
  `[ProductVersion]` and `[Manufacturer]`. Rows named `-` are skipped. They
  name a key to delete on removal, and WXE leaves that key alone.
- If a value already exists with the same content, WXE counts another owner
  under `Software\Microsoft\Windows\CurrentVersion\Installer\WxeSharedValues`.
  A key that programs of both widths share, such as `HKLM\SYSTEM`, has one
  count for both, in the 64-bit list. Counts that an older version left in the
  32-bit list are still used.
  Only the last removal deletes the value. Different content is replaced, as
  on Windows. It comes back if the installation fails. A removal fails if
  something other than an installation has changed the value since.
- `MsiSourceListAddSourceExW` checks its arguments and succeeds for an
  installed product. The kept package makes another source unnecessary.

### Replacing a related product

The MSI worker can replace one older product when the Upgrade table selects
the entire product and the execute sequence calls FindRelatedProducts before
RemoveExistingProducts. The worker checks the cached package against the
receipt, product code, upgrade code, version and installed files. It keeps
the file and registry changes reversible until the new package succeeds.
A failed replacement can therefore restore the old files, values, cached
package and ownership records. This transaction covers one MSI at a time.
It does not cover a whole installer bundle or a power failure.

The worker still refuses downgrades, detection-only matches, partial removal,
language filters and multiple matches. It also refuses action, feature or
component conditions that refer to the matched upgrade property. Its value
would be missing when the worker reconstructs the removal plan.
The worker requires the old MSI to fit in the
in-memory package limit. An external cabinet can be restored from installed
files. Services, self-registration, fonts, read-only files and deferred
scripts in the old package are outside this path. Unrelated products still
cannot both take ownership of the same file.

Run the ignored `windows_msi_upgrade` tests in `windows_msi_engine.rs` with
`wixl`, `msiinfo` and `msibuild` on PATH. The tests interrupt a file write
and deny the second registry write, then check recovery and removal.
For `external_media_upgrade`, point `WXE_MEDIA_OLD` and `WXE_MEDIA_NEW` to
the x64 minimum runtime MSIs, and the same variables with suffix `_EXTRA`
to the additional runtime MSIs. Each needs its own adjacent `cab1.cab`.
The host test processes each pair separately with a simulated registry.
With versions 14.0.24215 and 14.44.35211, the minimum runtime adds
`Windows/System32/vcruntime140_1.dll` after a successful retry.

To repeat the host test, set `WXE_MEDIA_RUNTIME=1` in addition to the
variables named in `tests/compat/windows_msi_media.rs`. The test then starts
with a generated runtime and checks that removal restores it.

The [multiple-feature fixture](../../tests/compat/windows_msi_features.wxs)
uses `hello.txt`, `second.txt` and `shared.txt`. Place its compiled MSI at
`C:\multi.msi`. Build the PE64 probe with
`bash tests/compat/build-pe-msi-database.sh features.exe --features`.
It verifies default selection, `ADDLOCAL=Extra` and `ADDLOCAL=ALL`,
checks the installed files and feature states and removes each installation.

For feature-level conditions, run
`bash tests/compat/build-msi-conditional.sh multi.msi levels.exe --feature-level`.
Place the package at the same path and run `levels.exe`. The package
uses a property set before CostFinalize to enable an extra feature.
Explicit `ADDLOCAL` selections bypass this condition. The probe checks
files, feature state and removal across four transactions. Conflicting
levels and unresolved selections prevent installation before file writes.

Use the same script with `--target-names` to exercise a cabinet whose
file IDs, short aliases, target names and source directory differ. The
probe opens a long file by its target name and removes each installation.
WXE limits relative file paths to 220 bytes and directory components to
54 bytes in these local transactions.

Use `--mixed-hashes` for packages with both versioned and unversioned
files. The planner verifies each supplied MsiFileHash entry, rejects
duplicate or unmatched rows, and requires complete coverage of unversioned
files when the table contains records.

For COM registration, build the test package and client with
`bash tests/compat/build-msi-com.sh multi.msi com.exe`. Install from
`C:\multi.msi` in a disposable WXE drive. The probe checks local and
in-process server paths, AppID references, version-independent ProgIDs
and removal under three feature selections. WXE stages these values
alongside Registry rows. Remote activation, service identities, icons
and custom handlers remain unsupported.

## Installer timing conditions (#2703)

Unless marked as a normal boot, the NSIS, InstallShield and Inno Setup
measurements used clean 5ba6077909d8 with verbose serial output. This includes the host screenshot
intervals. Each probe calls `linux_gui.boot` with its default
`boot_keys=("v",)`. During startup `Guest.login` sends V, enabling the
detailed spawn, file and exit records used by the probes. Logging can
affect elapsed times.

For a normal boot comparison use `boot_keys=()` and first verify that
both timing markers remain available. Record the boot mode, clock and
endpoints separately for each run. A missing log entry alone cannot
establish that a process failed to start.

### Program folders for mixed architectures (#3082)

Build the 32-bit test with NSIS 3.10 in an empty directory. Copy
`tests/compat/windows_nsis_folders.nsi` there and run
`makensis windows_nsis_folders.nsi`. Put `folders.exe` on a fresh WXE
drive, run `wxe setup` and launch the test with `wxe run`. It reads both
registry views without installing a program. Expect exit code 0.

Codes 11–13 check the default 32-bit folder and the explicit 64-bit
program and common folders. Code 21 checks `ProgramFilesDir` after
`SetRegView 64`. Codes 22 and 23 check that the explicit 32-bit
folders still point to `Program Files (x86)`. Code 31 checks the
registry value after switching back to the 32-bit view.

To test file replacement and removal, put makensis on PATH and run
`python3 tests/compat/windows_nsis_upgrade.py --nvme --base build/common-base/clean --output build/nsis-upgrade`.
Use a new output directory. The optional `--wxe` argument selects a local
WXE binary for the private overlay.

The test installs one sample under `Program Files (x86)\NsProbe`, replaces
it in place, then installs a different sample under `Program Files\NsProbe`.
Both copies must coexist. Removing the first must leave the second intact.
The test checks both temporary uninstallers' exit codes, then reads five
saved samples and checks that both directories are absent on the stopped
disk. All three installers are PE32. The samples are data files. This
checks explicit NSIS folder selection and does not simulate a vendor's
automatic migration policy.

On a clean offline guest with a matching WXE build and the IsOS correction,
the three installers, two uninstallers and both temporary workers exited
with zero. Offline readback found the original, replacement and native
samples in order. The replacement remained after the native install and the
native sample survived removal of the replacement. Neither test directory
remained after the second uninstall.

### Timing the silent NSIS fixture (#2703)

With makensis on PATH, run
`python3 tests/compat/windows_nsis_probe.py --nvme --base build/common-base/clean --output build/nsis-first`
from the repository root. Use a new output directory for each run. The test
builds its own PE32 installer, starts an offline guest with four virtual CPUs
and writes a private overlay. By default the installer copies its source as a
sample file and creates an uninstaller. Add `--binary` to replace the sample
with 1 MiB of reproducible binary data. Between the two timed processes the
guest copies the installed file outside the installation directory. After
removal, sync and VM stop the reader compares that copy byte for byte with
the input, checks that the original and the uninstaller are absent and reads
back the six phase markers.

The fixture uses `SetDateSave off` to omit input file timestamps. To
check repeatability, build with `makensis -DLAUNCH windows_nsis_probe.nsi`
twice in a directory containing the same `launch.exe` and `payload.bin`.
Save the first installer separately and change only the modification
times of those two inputs between builds. Compare the installers with
`cmp`. With NSIS 3.10, the dialog program and the 1 MiB sample, dates
of 1 January 2020 and 1 January 2025 produced identical installers.
With the default timestamp setting the two builds differed.

A separate rebuild for a fresh offline guest on clean 5ba6077909d8
(NVMe, verbose boot) matched both host builds byte for byte (SHA-256
`f2da3b92ebd5ec0b3118ba2d4a1b80db285afc66a40c3d10c324201ca86a2456`).
Setup took 125 ms and removal took 12 ms on the guest clock. The dialog
matched the inspected reference twice. Both installed files matched their
inputs and all three installed paths were absent after removal. The earlier
NSIS measurements below used the default timestamp setting.

Guest times in milliseconds on clean 5ba6077909d8 with NSIS 3.10, NVMe and
serial logging enabled were as follows.

| Measurement | First run | Repeat |
| --- | ---: | ---: |
| Setup process start to .onInit | 80 | 81 |
| Installation section | 19 | 19 |
| Setup process start to exit | 129 | 133 |
| Uninstaller start to un.onInit in its child | 226 | 244 |
| Removal section | 0 | 0 |
| Uninstaller start to last process exit | 227 | 245 |

The totals include startup. Section times include writing the opening marker.
Zero means the two GetTickCount samples fell in the same tick. The launcher
can exit before the temporary Un.exe begins deleting files. Check both exit
codes and use the later exit for the total. These two observations cover a
small silent fixture only. They exclude boot, WXE setup and shell input.

Two further runs with the copy check on the same baseline verified all
971 source bytes and all 1,048,576 binary bytes. Setup took 132 and 135 ms
respectively. Removal took 36 and 14 ms, including 35 and 13 ms through
un.onInit. Most variation occurred before the deletion section. The extra
copy changes the interval between processes, so these observations do not
isolate the effect of file size.

### Launching an installed NSIS test program (#2703)

Add `--binary --launch` to the silent fixture command above. This requires
clang, llvm-dlltool and lld-link. The installer adds a PE32 console program.
Its first API call reads GetTickCount. It writes that tick to a new file
before exiting. The probe checks the tick against the program's serial
start and exit records, compares the installed executable and sample with
their inputs and checks that removal deleted both and the uninstaller.

Both offline runs used a fresh overlay of clean 5ba6077909d8, NVMe and
verbose boot (V). The second run reused the first NSIS 3.10 installer
byte for byte (SHA-256
`be400a08b793d9b28a3dd715e5fd253e5fe36accafeddac23858350e1e094006`).
Host cache state was uncontrolled.

| Guest time in milliseconds | First run | Repeat |
| --- | ---: | ---: |
| Setup start to .onInit | 186 | 25 |
| Installation section | 64 | 115 |
| Setup start to exit | 314 | 141 |
| Installed program spawn to first GetTickCount | 3 | 2 |
| Installed program spawn to exit | 5 | 6 |
| Uninstaller start to un.onInit | 25 | 21 |
| Deletion section | 1 | 0 |
| Uninstaller start to last process exit | 27 | 22 |

The repeat reached .onInit 161 ms sooner even though the installation
section took 51 ms longer. The two runs cannot establish the cause of
that variation. In each run all four PE32 processes exited with code zero,
the installed 2,560-byte executable and 1 MiB sample matched their inputs
and all three installed files were absent after removal. The console
program has no window, so these times cover no GUI readiness checks.

### Seeing the installed NSIS test dialog (#2703)

Use `--binary --dialog` in place of `--binary --launch` with the same build
tools and a 1024×768 guest. The first run captures `verify-reference.png`
and stops before removal. Check that the “anyOS NSIS test” window shows
“Installed test program is running.” with an OK button. Repeat in a new
output directory with `--reference` pointing to that inspected image.
The host needs Pillow. The probe compares the RGB rectangle from (302, 321)
to (722, 470) exclusive, leaving out the terminal text. It checks the
match again before clicking OK and then verifies removal.

Each timed run used a fresh offline overlay of clean 5ba6077909d8 with
NVMe and verbose boot (V). The repeat reused the first timed NSIS 3.10
installer byte for byte (SHA-256
`909252ccad1e94c994987bb37b8800d6bb148343661845f38e73cb7c315fdb27`).
The earlier reference capture used a different installer containing the
same program. Host cache state was uncontrolled.

| Measurement in milliseconds | First timed run | Repeat |
| --- | ---: | ---: |
| Host Return to start of last differing capture | 6,223 | 3,443 |
| Host Return to end of first matching capture | 7,795 | 3,795 |
| Guest setup start to exit | 1,811 | 693 |
| Guest program spawn to first GetTickCount | 0 | 3 |
| Guest program lifetime including wait for click | 5,032 | 1,783 |
| Guest uninstaller start to last exit | 362 | 74 |

The host samples bound the observed transition to the reference appearance.
They do not establish when the window first accepted input or explain the
variation. Guest times use a separate clock. In both runs the four
PE32 processes exited with code zero. The separate native `wxeui` helper
exited with code 1 in each run, the dialog result for OK in
`bin/wxeui/src/main.rs`. The PE32 program checks for that result before
exiting. The installed program and 1 MiB sample matched their inputs and
all three installed files were absent after removal.

### Timing the NSIS installation folder page (#2703)

Use the fixture command with `--wizard --binary --launch` on a 1024×768
desktop. The first run captures `verify-reference.png` and stops before
installation. Inspect the “anyOS NSIS probe Setup: Installation Folder”
page for `C:\NsProbe` and the Install button. Repeat in a new output
directory with `--reference` pointing to the inspected image. The probe
checks the rectangle from (239, 223) to (785, 568) exclusive twice before
clicking Install at (728, 546). The rectangle includes the free space
display, so a change in disk size may require a new reference.

The reference and timed runs used identical NSIS 3.10 packages (SHA-256
`460e3e310d6e2eef2a75930d1afbf240f418f467b80b9ca2a890d911f7e746a4`)
on separate fresh offline overlays of clean 5ba6077909d8 with NVMe and
verbose boot (V). Host cache state was uncontrolled.

| Measurement in milliseconds | First timed run | Repeat |
| --- | ---: | ---: |
| Host Return to start of last differing capture | 2,227 | 1,979 |
| Host Return to end of first matching capture | 2,581 | 2,310 |
| Guest setup start to exit, including interaction | 2,024 | 1,729 |
| Guest init marker to installation section, including page creation and interaction | 1,817 | 1,538 |
| Guest installation section | 37 | 20 |
| Guest console program spawn to first GetTickCount | 4 | 2 |
| Guest console program spawn to exit | 7 | 5 |
| Guest removal start to Un.exe spawn | 218 | 22 |
| Guest Un.exe spawn to un.onInit | 59 | 4 |
| Guest deletion section | 12 | 0 |
| Guest removal start to last exit | 303 | 27 |

In both runs the click succeeded after the second match. The exact time
of input readiness is unknown. Host and guest clocks are separate.
Of the 276 ms difference in removal time, 251 ms occurred before
un.onInit. These two observations do not establish the cause. The zero
in the deletion section means both markers fell within one guest tick.

All four PE32 processes exited with code zero in each run. The installed
executable and 1 MiB sample matched their inputs and all three installed
paths were absent after removal.

### NSIS uninstaller startup intervals (#2703)

The probe splits `uninstall_to_init` at the recorded spawn of
`Un.exe`. The two intervals add up to that existing measurement.
Total removal ends at the later of the two process exits.

Three fresh offline runs used the byte-identical silent installer
described below on clean 5ba6077909d8 with NVMe and verbose boot.
All times are guest milliseconds.

| Interval | First | Second | Third |
| --- | ---: | ---: | ---: |
| Launcher to worker spawn (`uninstall_to_worker`) | 207 | 204 | 13 |
| Worker spawn to un.onInit (`worker_to_init`) | 6 | 5 | 2 |
| Launcher to un.onInit | 213 | 209 | 15 |
| Total removal | 213 | 210 | 16 |

Of the 197 ms difference in total removal between the first and
third runs, 194 ms occurred before worker spawn. The measurements
do not establish why that interval varied.

### Default locale lookup during removal (#2703)

WXE uses one comparison order for all supported locales. For the
user and system defaults, `CompareStringW` can therefore skip the
locale name lookup used to validate explicit language IDs.

Between the recorded starts of `remove.exe` and `Un.exe`, each of the
three baseline logs above contained 227 WXE service records, including
153 registry store calls (`0x0336`) and 51 desktop language calls
(`0x0322`). With the same installer and a WXE build containing this
change on 5ba6077909d8, the interval contained 23 service records,
including zero of either kind. Counts cover the whole log interval.
The worker started after 21 guest ms and removal finished after 25 ms.
This single result falls within the baseline range.

The PE32 and PE32+ language probes and their children returned 109
for the English desktop. They checked both default selectors, a sort
order in the upper word, invalid flags and unknown language IDs.

A separate pair of fresh guests on the same base used byte-identical
installers, payloads, console programs and language probes. The probes
also checked error 1004 for invalid flags and 87 for an unknown language
ID after clearing the previous error. Both architectures and their
children returned 109 on both builds.

| WXE SHA-256 prefix | Service records before worker spawn | Setup / program / removal (guest ms) |
| --- | ---: | ---: |
| Original `6237f08f4f3b` | 227 | 159 / 5 / 37 |
| Optimized `a219ec155fb4` | 23 | 286 / 8 / 24 |

The same 153 registry and 51 language records account for the difference.
Setup took longer in the optimized run. One pair cannot establish a
general speed change.

The probe reports total, registry and desktop language service records
between the two spawn positions in the serial log. These records carry
no process ID. Other processes may contribute. If the interval contains
no service records, the probe prints `None` because tracing may be off.

A further fresh baseline run with the same installer again logged
227 records (153 registry, 51 language). Removal took 2,954 guest ms,
including 881 ms before worker spawn and 1,085 ms between the delete
section markers. The service counts alone cannot explain this variation.

### Checking NSIS removal paths (#2703)

After sync and VM stop the probe requires the installation directory
`C:\NsProbe` to be absent and the Temp directory to exist. It derives
the temporary uninstaller path from the unique WXE spawn record and
reports the state of that file and its working directory separately.

A fresh offline run of `--binary --launch` on clean 5ba6077909d8 (NVMe,
verbose boot, NSIS 3.10, installer SHA-256
`bf2c434b452d810a8c12d2869de6d2c6e43912b50ca6b417d9f63893bff970d2`)
completed removal in 213 guest ms. Both uninstaller processes exited
with code zero. The installation directory was gone, but
`Temp\~nsu1.tmp\Un.exe` was still readable (133,387 bytes).

Seven earlier stopped overlays showed the same path pattern. The five
silent runs retained a 133,387-byte executable and the two directory
page runs retained a 135,032-byte executable. Those seven checks ended at VM stop.

For the 213 ms run, a private copy of the stopped overlay was booted
once offline without rerunning setup. The guest copied the saved test
program to a new control file before sync and VM stop. The new file
matched all 2,560 bytes of the program. `C:\NsProbe` remained absent.
The temporary directory and `Un.exe` remained present. The executable
was byte-identical before and after the boot (SHA-256
`5328ac8ab2caa3b17f156f75cbc0515b953ecf82dc9e7b57429346ae157f81ff`).

All eight stopped overlays contained the same 119-byte
`C:\Windows\wininit.ini`. Its `[Rename]` section had two `NUL=` lines
requesting deletion of the temporary directory first and its `Un.exe`
second. Both paths matched the temporary worker's recorded spawn path
and parent exactly. The rebooted copy retained the identical file
(SHA-256 `37837f17b2c90a037641c0e2f7161b7008632de8dcdb0a4442e19a060fb059d9`).

In the 213 ms run, WXE logged two `MoveFileExW` calls (service
`0x02a8`) with a null destination and flags `0x5`. The first logged
error 50 for the uninstaller launcher just before creation of
`wininit.ini`. The file grew from 61 to 119 bytes after the second
call. On this build, `kernel/src/syscall/windows/files.rs` rejects
a null destination or a set flag with mask `0x4` (bit 2) before
reading the source path.
The log alone cannot assign either source pointer to a path. The
INI contents establish the deletion requests.

### WXE launch after NSIS removal (#2778)

A second disposable copy of the same post-removal overlay booted
offline on 5ba6077909d8. The guest moved the previous entry marker
aside and ran a copy of the saved 2,560-byte PE32 test program as
`C:\restart.exe` via `wxe run`. The process started at guest tick
31,263, wrote a fresh marker for tick 31,266 and exited with code 0
at tick 31,273. The WXE launcher also exited with code 0.

After sync and VM stop, `C:\NsProbe` was still absent. The temporary
directory remained, and both `Un.exe` and `wininit.ini` matched the
original overlay byte for byte. The installer and the saved copies
of the 1 MiB payload and test program also matched. This checks one
ordinary WXE launch. The test never executed instructions from the INI.

### Moves and deletions at the next start (#2778)

`MoveFileExW` with `MOVEFILE_DELAY_UNTIL_REBOOT` appends to
`PendingFileRenameOperations` below
`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager`, in the format of
Windows (`win32/pending_moves.h`). It needs the right to write there: root or
an approved installation. Everyone else gets `ERROR_ACCESS_DENIED`, as on
Windows. NSIS then writes `wininit.ini`, which neither Windows nor WXE reads.
Only drive C is possible. A missing source is refused, which has not been
compared with Windows.

At the start of the system, `wxe --prepare-system` looks for the list before
Windows programs may run. If there is one, `services.exe /moves`
(`win32/pending_moves.c`) works through it in order and removes the value.
Without a list, no program starts for this. A failed entry is not tried again.
After a power failure in between, the next start begins with the list again.

The list is carried out with the account `windows-setup`, not as root:

- An entry can do no more than the installation that wrote it. Files that only
  root may change stay, also if root wrote the entry.
- An entry whose path leads through a link is skipped.
- A move is skipped unless root or `windows-setup` owns the source, nobody else
  may change it and it has only one name. The kernel checks this under the same
  lock as the move and follows no link (`kernel/src/fs/vfs/installed.rs`).
  Who may change the folder of the source can still put another file there that root
  or an installation has made, such as an older version, but no content of its own.
- A folder is only deleted if it is empty.

`tests/compat/windows_pending_moves.py --wxe WXE --output NEW` checks this in
both widths across a restart, `tests/compat/pending_moves_host.c` damaged lists.
On clean 0.6.8685 both widths failed at the first delayed request. The same
image with only the `wxe` program replaced passed both starts, also with a link
and a file of another user in the folder.

`tests/compat/windows_nsis_restart.py nsprobe.exe --wxe WXE --output NEW` does
the same with a real NSIS setup in the account of approved installations. After
the removal, the copy of the uninstaller in Temp was still there. The next start
deleted it. On clean 0.6.8685 it stayed. Its empty folder is not checked.

### Repeating the NSIS installation and removal (#2778, #2703)

Another offline copy of the first post-removal overlay ran the same
installer, console program and uninstaller again after boot. All four
PE32 processes returned 0. Setup took 130 guest ms, the program ran for
5 ms and removal took 631 ms. Of those 631 ms, 625 elapsed before the
temporary worker started. The installed program and 1 MiB payload
matched the first run byte for byte.

Both runs spawned the worker at `Temp\~nsu1.tmp\Un.exe`. After sync
and VM stop, `C:\NsProbe` was absent and the worker at that path had
the same 133,387 bytes. The second run logged an attribute lookup
error 2 for that path before copying the worker, so matching bytes
do not establish continuous file presence. `wininit.ini` grew from
119 to 228 bytes. Its original contents were followed by a second
copy of the same two `NUL=` lines, with the directory first. The
test checked the recorded paths only.

Three separate offline overlays on 5ba6077909d8 repeated the same
installation and removal after boot. The first baseline above had
only run the NSIS fixture. The other two guests also ran identical
PE32 and PE32+ language probes after their first removal and before
the overlays were copied. Service counts cover the interval between
the starts of `remove.exe` and `Un.exe`.

| Second removal | Original, NSIS only | Original, with probes | Optimized, with probes |
| --- | ---: | ---: | ---: |
| Registry store records | 244 | 244 | 0 |
| Desktop language records | 252 | 252 | 0 |
| Other service records | 25 | 25 | 25 |
| Guest ms to worker spawn | 625 | 159 | 105 |
| Guest ms to last exit | 631 | 187 | 165 |

The two original runs had identical service counts but differed by
444 ms in total removal time. The 22 ms difference between the two
runs with language probes does not establish a general speedup.
All three INI files matched before the repeat (119 bytes) and again
after it (228 bytes). All three contained duplicate deletion requests.

The probe counts exact `NUL=` lines under `[Rename]` in
`C:\Windows\wininit.ini` for the worker and directory identified by
the spawn record. It never follows paths from the INI. A missing file
reports `None`, while an existing file with no matches yields zero
counts. These observations do not determine whether removal passed.
The first and repeated runs yielded one and two matches per path
respectively. A fresh offline run of the same installer on 5ba6077909d8
again yielded one per path.

### Buffering NSIS timing markers (#2703)

Use `--buffer-markers --binary --launch` to keep the three timestamps
of each process in memory until its section ends. Each process appends
its three lines together after the closing timestamp. Section times
exclude writes to the marker file. Process totals still include them.
A process that exits early may leave no markers for its section.
Without the option the probe writes each marker immediately.

On clean 5ba6077909d8 with verbose boot, the buffered installer
(SHA-256 `d26d9e96acccc3bdc99b0f0b9e4fb569562d43abc29cfc82a93f311c68301dcf`)
produced six markers. The two exFAT commits for the marker file showed
44 and 87 bytes. Installation and deletion sections took 619 and 1
guest ms. Rebuilding with the same binary payload and program reproduced
both the buffered installer and the previous default installer byte
for byte. The source payload changes with the script, so use `--binary`
to compare a fixed payload.

### NSIS section times on a normal boot (#2703)

Use the saved guest file from the same fresh run. The following command
only reads the six GetTickCount markers and starts no VM.

```sh
python3 tests/compat/windows_nsis_probe.py --markers-only build/nsis-first/times.txt
```

A separate offline run on clean 5ba6077909d8 used no boot keys and kept
verbose logging off through both commands. The installer matched the
1 MiB binary run above (SHA-256
`06ae2676e13997d57c52f9d3fcb9621ac12e06f4389d1466a6d7b4cf3750f283`).
The installed copy matched the payload byte for byte. The installation
section spanned ticks 23532 to 23533 and both deletion markers read 23795.
Zero elapsed ticks only bounds the observation to one clock tick.

Setup and the uninstaller launcher each returned 0. No separate child
exit was captured. The markers alone cannot establish exit status,
startup time or total removal time. One normal run cannot isolate the
cost of verbose logging.

A separate offline boot of the same clean base used the buffered
1 MiB installer (`d26d9e96accc`) without boot keys. Verbose output
remained off through setup, launch, removal and sync. Installation
markers spanned guest ticks 23,085 to 23,087 and deletion markers
23,154 to 23,155. The installer, console program and removal launcher
each reported exit 0. Both saved copies matched their inputs and
the installation directory was absent after VM stop. The temporary
uninstaller's exit and total removal time were not recorded.

### InstallShield component metadata in an MSI session (#2703)

Run `python3 tests/compat/windows_msi_filter.py --nvme --base build/common-base/clean --output build/filter-first`
with wixl, msibuild, msiinfo, Clang, llvm-dlltool and lld-link on PATH. Use
a fresh output directory and a clean guest with serial logging enabled.
Pass `--wxe PATH` to replace only the launcher and its bundled libraries in
the private overlay. Use `--kernel PATH` with a flat kernel binary to
replace both kernel copies in that overlay. The default engine is
SysWOW64 (PE32). Repeat with
`--x64` in a separate output directory to run the x86 packages under
System32 (PE32+). Each invocation checks the engine path and architecture
in the spawn record and requires a single successful native worker exit
before the installer exits (#2992).

This synthetic test adds one ISComponentExtended row to the x86 scheduled
action fixture. All installation attempts pass PUBLIC_FLAG=1 so that the second DLL
action checks the value propagated by the first. The OS column must be
empty for this case. Entering the integer zero sets the high bit in the
MSI stream. The negative control uses 1 and must fail with 1620 before
writing the payload. This exercises the component table in an immediate
action session. It does not run an InstallShield wizard or ScriptBridge.

The probe times each msiexec process from spawn to the start of its WXE
worker and from spawn to exit. It checks the two selected file sizes,
excludes the optional file, and requires a second removal to return 1605.
After sync and shutdown it checks the input package and looks for residual
payload files and the product marker. Shell input and WXE setup are outside
the timed interval.

On clean 5ba6077909d8 the baseline took 19 ms to worker start and 43 ms
through installation. With the component row the times were 9 and 31 ms.
Both removals took 10 ms in total. These are individual observations in
one guest, with the baseline first. They cannot establish a speed advantage.

### Reading MSI action failures from a completed guest log

Run `python3 tests/compat/windows_msi_report.py verify.log` on a serial
test with one installer at a time. The JSON report pairs the engine folder
and PE architecture with the first recorded action failure, all recorded
CostFinalize failures and the process exit. Both the launcher and kernel
must report the same exit once for the installer TID before the next start.

Action messages have no process ID. The report considers only messages
between the spawn and the earlier end record. A null first failure means
no matching action message was observed. It does not imply success.
For example, LaunchConditions can fail with 1603 before CostFinalize
reports 1620 while the installer exits with 1603. Check account identity
and any approval prompt separately. Keep package-specific names local.

#### LibreOffice 26.8.4 x64 installer (#7)

Run the unmodified MSI in a fresh offline LXE overlay per case. Use
`wxe setup` followed by `wxe run c:/windows/system32/msiexec.exe /i c:/office.msi /qn`
or substitute `syswow64`. The following runs used baseline `a71286e53c96`,
MSI SHA-256 prefix `ee44cbdb322e` and diagnostic WXE `5af5c140f4ff`.

| Technical account | Engine | First recorded action failure | Process exit |
| --- | --- | --- | --- |
| root | System32 PE32+ | CostFinalize 1620 | 1603 |
| root | SysWOW64 PE32 | DLL action at sequence 98, 1633 | 1633 |
| UID 1000 | SysWOW64 PE32 | None recorded | 1925 |

The sequence 98 action uses a PE32+ DLL. The PE32 loader rejects this
architecture before calling the DLL. In the UID 1000 run the baseline
kernel reported unsupported service `0x341` during the elevation request.
This does not establish a user decision or a LaunchConditions failure.

Repeating only the root System32 case with kernel `3466d1d7b713` gave
the same action and process statuses. Both System32 logs showed a denied
46-byte write after the action failure. Its target and relevance remain
unknown. Neither log supplied the deferred property snapshot. The original Directory table contains
six keys with embedded `@`. On the same replacement kernel, WXE
`740e3940be6a` with the Directory key change no longer logged the
CostFinalize failure. The installer exited with 1620 without a recorded
action failure. Three denied writes of 67, 68 and 37 bytes leave the
worker output unresolved. This run does not establish installation.

Repeating the last System32 run with the stderr reservation (#3010)
and the same diagnostic WXE produced two snapshot lines after 18 replies.
Both reported `slot=2 override=missing`, at positions 848 and 3148.
The next message was `pre-cost actions completed`. The three denied
writes disappeared and the process still exited with 1620. The snapshot
describes the returned overrides. It does not identify which subsequent
planning check rejected the package.

### Inno Setup launcher timing (#2703)

Use a trusted, interactive single-file test installer with a license page
and no automatic installation. Run one fixture per output directory.

```sh
python3 tests/compat/windows_inno_start.py --nvme --base build/common-base/clean \
    --fixture example.exe --output build/inno-example
```

The offline guest starts the supplied EXE under the name startprobe.exe.
The test records its SHA-256, the baseline commit and the interval in guest
milliseconds from the launcher spawn to the extracted startprobe.tmp spawn.
By default it sends no input to the wizard. Inspect verify-later.png for the
page shown. Screenshot delays and desktop readiness are outside the interval.

On clean 5ba6077909d8 the three synthetic setups reached their license
pages with acceptance unselected. The observed child launch times were
234 ms for the 6.7.0 format (PE32), 241 ms for 7.1.1 (PE32) and 432 ms
for 7.1.1 (PE32+). Each package ran once in a separate guest. The packages
differ in size. Installation and removal remain untested for these fixtures.

For the English test fixtures, append `--cancel` to check cancellation.
This requires Pillow and the default 1024 by 768 desktop. After the launch
screenshots the probe sends Escape and checks the RGB pixels of the
Exit Setup prompt, including both buttons, against the inspected dialog.
It clicks Yes to exit only on an exact match. An unfamiliar dialog stops
the test. Check verify-escape.png and verify-cancelled.png. The probe identifies the temporary
setup by its unique image path and process ID. Its exit record may name
the launcher or list parent 0. The probe requires exit status 2
from both processes and the corresponding WXE status line. The WXE and
kernel records can arrive in either order.

On clean 5ba6077909d8 all three fixtures above returned 2 after cancellation.
Both PE32 temporary processes reported the launcher as parent. The PE32+
temporary process reported parent 0 in two runs. The test did not accept
a license or proceed with installation.

With `--cancel` the probe also consumes the native WXE exit status 2
before issuing `sync`. After a successful sync and VM stop, it compares
the original installer against its input SHA-256 and checks that the
temporary executable at the exact recorded spawn path is absent.
The probe also requires the enclosing Temp directory to exist and
the setup-specific `is-*.tmp` working directory to be absent.

The three cancellation checks ran on separate fresh offline overlays of clean
5ba6077909d8 (NVMe, verbose boot). Host cache state was uncontrolled.

| Fixture | Input SHA-256 | Guest ms to child | Parent at child exit |
| --- | --- | ---: | --- |
| 6.7.0 PE32 | `f2a11b64e90b6f9a61d9ad45b78598610f62e1ba891e17835fcc4b14f4b84e09` | 253 | Launcher |
| 7.1.1 PE32 | `b70d98d9611886ee2d7e0b73308bda8b2cead4730f94dc03c998d09912c051ea` | 272 | Launcher |
| 7.1.1 PE32+ | `267447321b9289939bcbb05e0f3f540ef9ee1cfc7d63a22fd38acb5cff9de24b` | 375 | 0 |

In each run the child, launcher and WXE wrapper returned 2 and the
subsequent sync returned 0. The WXE status line preceded the launcher
exit record in both PE32 runs and followed it in the PE32+ run. Both
file checks passed in each run. Other temporary files and the contents of the parent
directory were outside the check.

The additional directory check passed on the three saved title-test
overlays and in three fresh offline runs (clean 5ba6077909d8, NVMe,
verbose boot). The temporary setup started 233 guest ms after the
launcher for 6.7.0 PE32, 438 ms for 7.1.1 PE32 and 425 ms for 7.1.1
PE32+. At child exit the recorded parent was the launcher in both
PE32 runs and 0 in the PE32+ run. In all three runs the child, launcher
and WXE wrapper returned 2 and the subsequent sync returned 0.
The check covers the working directory derived from the recorded
executable path. It makes no claim about unrelated Temp entries.

### InstallShield 10.50 startup on demo media (#2703)

Use an existing, trusted copy of the Battlefield 2 demo installer from
June 2005. Point `--media` at the directory containing setup.exe.

```sh
python3 tests/compat/windows_installshield_start.py --nvme --base build/common-base/clean \
    --media /path/to/setup --output build/shield-first
```

The test puts nine setup files on a fresh offline overlay. It omits the
game payload in data2.cab. It runs setup.exe directly and sends no input
to the wizard. Both intervals start at the first PE32 setup.exe spawn.
The first ends at the second setup.exe spawn, the other at the first
successful open of the source setup.inx after that spawn. Review
verify-later.png separately to identify the visible page.

Three fresh guests on clean 5ba6077909d8 showed the wizard's Windows XP
compatibility notice without interaction. The second setup process started
after 155, 64 and 96 ms. The corresponding script opens occurred after
1770, 1009 and 1191 ms. The open record has no process ID. These intervals
measure event order only. Visibility time, installation and removal are
outside the scope of this startup test.

### InstallShield cancellation and temporary storage (#2703, #2040)

A separate offline check used the same nine files on clean 5ba6077909d8
with a diagnostic PE32 storage build based on 00335b11bf. After the XP
notice, press Escape, choose Cancel on the welcome page, confirm Exit Setup
with Yes and choose Finish on the interrupted setup page. The second setup
process returned −5015 and the launcher returned 0. After sync and VM stop,
one 1536-byte empty compound file remained in the user's Temp directory.

The diagnostic recorded the incoming StgCreateDocfile mode, the returned
root object and entry into final root cleanup. Both control files in
windows_storage32.c reached cleanup, including the temporary file created
with 0x04001012. The remaining .rra file was created with 0x1012, which
does not request STGM_DELETEONRELEASE. No final cleanup record appeared
for its root through process exit. The flag handling added for #2040
therefore does not explain this residue. This check covers cancellation only.

On 5ba6077909d8, even verbose serial output samples the DeleteFileW
and MoveFileExW services (0x029a and 0x02a8) after their first four calls
each. In two stock cancellations and the diagnostic run above, all four
initial records for each service preceded the open of the remaining .rra
file. Later calls could therefore be missing from the trace. Both stock
runs also logged service 0x029a error 32 for the second setup process,
without identifying the file.

A further offline cancellation on the same baseline recorded the source
path, return value and last error directly in the PE32 DeleteFileW and
MoveFileExW wrappers. The control moved a file, deleted it and received
error 2 on a second delete. Setup created 60a0.rra with mode 0x1012.
At guest tick 41324 the kernel reported service 0x029a error 32 for the
second setup process. The adjacent DeleteFileW record identified 60a0.rra
and confirmed a sharing violation. No final release of its storage root
was recorded. After sync and VM stop the same 1536-byte file remained.
A repeat traced the reference count of the root storage for 5cc8.rra.
Starting at one, 64 increments and 57 decrements left eight references
at the failed delete. A further run tracked the source of those references
for 6b3f.rra. Its root showed the same counts. Each direct stream cursor
retains the root once until its final release. Of 36 such cursors, 28
reached final release. The single child storage released its parent.
The eight remaining cursor references account for the full root count
when DeleteFileW returned error 32. Neither the root nor its cursors
logged another release before exit. Both control roots reached zero.

A per-cursor trace on the same baseline first timed out during wizard
preparation. A fresh run with a 120-second limit reached the expected
dialog and reproduced the sharing violation for 8c9b.rra. The controls
exercised creation, reopening and cloning and released all their cursors.
Setup created 29 direct stream cursors and reopened seven, with no clones.
Counting each cursor from creation until its final release, including
address reuse, gave 36 initial references, 117 AddRef calls and 145
Release calls. All seven reopened cursors reached zero.

The eight remaining cursors came from new index streams. Each started
at one, rose to two and returned to one. They were the two StrIndex
pairs (0 and 1, each with its hk counterpart) and the Index and hkIndex
pairs for IDs 1 and 6. Reference counts alone cannot identify the caller
responsible for a missing release.

These observations explain why the exclusive handle still blocked
deletion. They do not establish why the cursors remained open or whether
the same cancellation leaves a file on Windows.

### Comparing visible wizard frames (#2703)

After checking a run's verify-later.png by eye, repeat the same command with
a fresh output directory and append `--reference /path/to/verify-later.png`.
This optional mode requires Pillow. Keep the fixture, language, display
and theme unchanged. On the 1024 by 768 desktop, InstallShield uses the
central 480 by 448 RGB pixels. Inno uses (272, 131) to (752, 585) exclusive
to include the wizard title while excluding the text caret, clock and dock.
A match before launch fails the probe.

The host starts its monotonic clock immediately before sending Return.
After each nonmatching screenshot it waits 150 ms before the next capture.
The output gives the start of the last nonmatching capture and the end
of the first matching capture in elapsed host milliseconds. If the first
post-launch capture matches, the lower bound is zero. Compare before.png
with match.png. Short-lived intermediate frames can be missed. Sampling
adds overhead and the guest process timestamps use a different clock.

The following historical measurements used the central 480 by 448 pixels
for both installers. On clean 5ba6077909d8 the host samples bracketed the match
at 2833 to 3131 ms for the Inno 6.7.0 PE32 test license page and 5687 to
5897 ms for the InstallShield demo compatibility notice. Each later frame
still matched its reference region. Each range covers one launch only.
These samples do not establish when the controls became responsive.

Two further runs combined `--reference` and `--cancel` for the Inno 7.1.1
fixtures identified by SHA-256 in the cancellation table. Each used a
fresh offline overlay of clean 5ba6077909d8 with NVMe and verbose boot (V).
Host cache state was uncontrolled.

| Fixture | Host ms from Return to last differing capture start | Host ms to first matching capture end | Guest ms from launcher to child |
| --- | ---: | ---: | ---: |
| 7.1.1 PE32 | 3,088 | 3,406 | 302 |
| 7.1.1 PE32+ | 4,153 | 4,509 | 672 |

The sampled license page regions were identical across both fixtures.
Use the installer hash and WXE spawn records to identify the build.
In each run the previous capture differed and both subsequent captures
matched. Cancellation returned 2 from the child, launcher and WXE wrapper.
After sync returned 0 and the VM stopped, the installer hash still matched
and the temporary executable was absent at its recorded path. Neither run
accepted the license. A single sample per package cannot isolate the effect
of executable architecture.

### Checking Inno wizard titles (#2703)

The original rectangle matched all three saved license pages against
all three references. Including the title preserved the three correct
matches and rejected all six swapped references. This distinguishes the
tested window titles. Keep checking the package hash for build identity.

All three fixtures ran with the new rectangle on separate fresh offline
overlays of clean 5ba6077909d8 (NVMe, verbose boot). Host cache state
was uncontrolled.

| Fixture | Host ms from Return to last differing capture start | Host ms to first matching capture end | Guest ms from launcher to child |
| --- | ---: | ---: | ---: |
| 6.7.0 PE32 | 2,231 | 2,557 | 318 |
| 7.1.1 PE32 | 2,791 | 3,112 | 245 |
| 7.1.1 PE32+ | 5,462 | 5,917 | 639 |

Each preceding frame differed from all three references. The first match
and both later captures matched only the intended reference in each run.
Cancellation returned 2 from the child, launcher
and WXE wrapper. Sync returned 0 and both file checks passed in each run.
No license was accepted. These single runs cannot establish whether the
change in sampling area affected timing.

## Citrix Workspace prerequisites (#2815)

We ran the unchanged 26.3.20.31 setup offline on a clean x86-64 guest based
on 0.6.9171. The installer opened its progress dialog. The 32-bit
prerequisite manager loaded with no deferred imports. We supplied the
Microsoft trust roots and the two Microsoft Windows Desktop Runtime 8.0.16
installers in the local redist folder. Only the x86 installation was
observed.

The x86 bootstrapper previously failed to load its theme controls with
`0x8007000D`. The background PNG ends after 3,979 bytes in a 4,601-byte
stream. GDI+ now stops at the validated image end. The runtime, hostfxr,
host and desktop MSI logs each reported status 0. The next prerequisite
bundle returned 50 when it could not download the .NET Framework 4.8
web installer. This run did not reach Workspace or a server prompt.

A separate PE32 probe loads the fiber, synchronization and locale API
sets by name and calls the thread initialization policy through the
application model API set. It also checks that an unknown fiber contract
version fails to load. After the change, the setup log no longer reported
those five missing modules or the missing thread policy function. Three
MSI patch queries still failed to resolve. All four desktop runtime MSI
packages still installed successfully.

On 30 December 2026 the same setup ran online on a guest based on 0.6.9436.
.NET Framework 4.8 and every other prerequisite installed with status 0. The
main program starts with the 32-bit runtime of .NET 8 and reads the packages of
Workspace. Its window shows the welcome page, the license and the choice of
add-ons, and all of them can be used with the mouse. Twelve components install,
and the setup ends with status 0. The driver of App Protection is refused, as
WXE loads no kernel drivers. The custom actions that register performance
counters and set up the filter of App Protection return 1603, and the setup
continues. It cannot start Workspace at its end, because it looks for the
process of a Windows shell (#3035).
The test ran as root on a prepared disk.

On 31 December 2026 the setup was started with a double click in Downloads.

- An account that manages the computer: after the password the setup installs
  .NET 8, the Visual C++ runtimes and WebView2. The setup of .NET Framework 4.8
  ends with status 0 without installing anything, because the reported version
  of Windows includes it. See `managed.md` for the switch that it needs. The
  package `GenericUSB.msi` stores its driver, tries to start it and ends with
  1603 when that is refused. The whole setup then ends.
- Password refused: the setup ends without a message.
- An account without these rights: no password, the setup installs for the
  current user. The first package installs, the second one,
  `ICAWebWrapper.msi`, is not supported in this form yet and ends with 1620.

### Packages for the current user

A package without `ALLUSERS=1` that is installed by an account without
administrator rights belongs to this account (`src/msi/store.rs`):

| Part | Place |
| --- | --- |
| Package, receipt and lists | `AppData\Local\Microsoft\Installer` in the profile |
| Files | Where the package puts them, with the rights of the account |
| Registry rows with root -1 or 0 | `HKEY_CURRENT_USER` |
| Shortcuts | Start menu and desktop of this account |

Queries find the products of the account first, then those for all users. An
upgrade only replaces a product of the same kind. Administrators never read a
package from a profile, since its owner can change it there. They still
install every package for all users
([test](../../tests/compat/windows_msi_personal.c)).

### Drivers in an INF

`InstallHinfSection` copies the files of a section and carries out `DelFiles`,
`AddService` and `DelService`. The entry of a driver (types 1 and 2) is stored
like on Windows without the device. `StartService` answers with
`ERROR_DRIVER_BLOCKED` (1275), its state stays stopped, and nothing loads it
when the computer starts. Only an administrator can create such an entry. A
section changes nothing if a row is not supported, such as `AddReg` or
`Security` below a service, or if the account may not create services ([test](../../tests/compat/windows_oem_inf.c)).

`DiInstallDriver` and `UpdateDriverForPlugAndPlayDevices` of `newdev.dll`, and
`SetupDiInstallDevice` of `setupapi.dll`, store signed graphics packages, see
[Graphics packages](../windows-drivers.md#graphics-packages)
([test](../../tests/compat/windows_driver_install.c)). `SetupOpenInfFile` reads
up to 32 MiB. A line with an open quote cannot be read, the rest of the file
can.

### Smaller rules

- `NoImpersonate` (2048) and `HideTarget` (8192) change nothing in an immediate
  action ([test](../../tests/compat/windows_msi_missing_entry.c)).
- `[~]text[~]` in the Registry table is a list with one string, `[~][~]` an
  empty list.
- `GetExitCodeProcess` tells the exit code as soon as the program has announced
  it. A caller that waits for the end of the output can ask right away
  ([test](../../tests/compat/windows_exit_after_output.c)).

`Receiver.exe` starts with its icon in the menu bar. `SelfService.exe` opens the
Workspace window with its welcome page, which WebView2 shows. The field for the
store address takes the focus, text and the Tab key. No address was sent.
The page needs three things of a 32-bit program: the size of a shared section
from `NtQuerySection`, a STATIC window that can hold a window of the program,
and `SetParent` for the window of the browser process, see `ui.md`.

A section of a file accepts `PAGE_EXECUTE_READ` like `PAGE_READONLY`. Its
views stay without the right to execute. `LoadLibrary` maps a 32-bit program
as it does a 64-bit one: without running it and without its imports.
`MsiOpenPackage` takes `#` and the handle of an open database. Transforms
are refused, and the list of sources of a product is always empty.
Sockets of 32-bit programs can be bound to a completion port.

The WXE probes cover the task dialog by ordinal, drawing, structured
storage and both widths of popup menus, accessibility objects, restart
settings and GDI+ codecs. The restart probes register, query and clear a
command line in the calling process and check the desktop exit policy.
WXE does not automatically restart a crashed application.
The codec tests read an image with extra data and reject a corrupt
or incomplete end chunk. Run them with the other WXE probes on a base
that includes these changes.

```sh
python3 tests/compat/windows_wxe_probes.py
```
