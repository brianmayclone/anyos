# Registry of Windows programs

The registry has one file for the machine and one for each user, in
`/System/var/wxe/registry`. Only the pages in use are in memory. Changes
collect there and reach the disk together, at the latest about a second later.

## Parts

| Part | Task |
|---|---|
| `libs/libregstore` | Format of a file: ordered records in pages of 4 KiB with checksums, a bounded cache, commits |
| `kernel/src/syscall/windows/hives` | Files, writer thread, rights, takeover of older registries |
| `libs/libwxecore/registry_store.h` | Access of the registry functions for 32-bit and 64-bit programs |
| `libs/libwxecore/src/registry_store.rs` | Access of the native parts of WXE |
| `libs/libwxecore/registry*.h`, `registry.c` | Windows functions, access lists, views, notifications |

Volatile keys stay in a volume in memory (`registry.rs` in the kernel), and
application hives (`RegLoadAppKey`) in a section that their programs share.

## Programs with 32 and 64 bits

As on Windows, `HKLM\SOFTWARE` exists once for each kind. `HKLM\SYSTEM` and
the list of time zones are the same for both (`shared_place` in `registry.c`).

Under `HKCU\Software\Classes`, WXE separates CLSID, DirectShow, Interface,
Media Type and MediaFoundation by architecture. ProgIDs remain shared.
An explicit view on a child lookup below CLSID applies to that lookup.
The parent keeps its view. Switching views on a volatile class is unsupported.

Older installations may have registered an x86 DLL in the shared branch.
When the 32-bit CLSID is absent, a read-only open of the full
`CLSID\{GUID}\InprocServer32` path through HKCR or the corresponding HKCU
path can still find the default value and `ThreadingModel`. WXE checks
the DLL header at the absolute drive path without loading the module.
This fallback neither moves keys nor enumerates old registrations.
Missing files, expandable paths and 64-bit DLLs do not qualify.

To reproduce the update test, build `tests/compat/build-pe-user-legacy.sh`
with an output directory. Put both test DLLs at the root of drive C in
a disposable guest. Run `alt.exe` with the old WXE, update WXE alone,
then run `verify.exe`. Both programs should exit with zero.
`build-pe-user-classes.sh` builds the separate cross-view probes.

Earlier versions had a second `HKLM\SYSTEM` for 32-bit programs. On the first
access after an update, the kernel (`hives/merge.rs`) copies what only that one
has. Values that are already there win, and a key with its own access list gives
nothing to one that exists. The former keys stay in the file, but nothing reads
them. If the step is interrupted, it begins again.
If there is never enough room, or a value is damaged, each start tries again,
and 32-bit programs do not see the former keys.

A service, or a key below one, stays behind if it or a key above it has its own
access list, and the system log names it. An ordinary user could have changed
such a key, and services run with rights over the machine.

An older version of anyOS still finds the former keys, but not what changed
since. What it adds there is not taken over again.

`tests/compat/windows_shared_system.c` checks this in both widths,
`windows_system_rights.c` that an ordinary user changes nothing there, and the
KUnit suite `windows_registry_files` the takeover.

## Reusing a deleted key name (#57)

Build the [registry probe](../../tests/compat/build-pe-registry-store.sh)
and run each executable with the argument `reopen` in a fresh test VM.
Use a standard account with no existing `HKCU\Software\WXEReopenProbe`.
The [test](../../tests/compat/windows_registry_store.c) keeps the first
handle open while deleting and recreating the key. It expects query, set
and delete through the old handle to return `ERROR_KEY_DELETED` (1018)
and the new handle to retain the DWORD value 42.

On anyOS 0.6.7900 (`22acbee0c433`), both PE32 and PE32+ failed this test.
The original key held 11. After deletion the old handle returned 1018 on
query. Once the key was recreated, the old handle read the new value 42.
Writing 7 through the old handle succeeded. The new handle then read 7
as a four-byte DWORD. Deleting the value through the old handle also
succeeded. The new handle then returned `ERROR_FILE_NOT_FOUND` (2).
This case is separate from restart persistence.

### Enumerating after replacement by a second process

Build both [shared registry probes](../../tests/compat/build-pe-registry-shared.sh).
In an isolated VM, put them on drive C as `rs64.exe` and `rs32.exe`.
Run each twice, passing its own path and then the other executable’s
path prefixed with `@`. For example, to start a 32-bit child from the
64-bit parent, run `wxe run /system/var/wxe/drive_c/rs64.exe @c:/rs32.exe`.
The [probe](../../tests/compat/windows_registry_shared.c) uses
`HKCU\Software\WxeShared\Cursor`. The parent key remains after the test.
Use a fresh overlay after an interrupted run.

On the same 0.6.7900 baseline, the parent listed A and B. The child
deleted the key, recreated it with C and D and exited with status 0.
The parent returned 1001 in all four PE32 and PE32+ pairings. This means
that repeating index 1 on the old handle returned B, then restarting at
index 0 on that handle returned C. A fresh handle listed C and D.
The test requires error 1018 for both calls on the old handle.

To enumerate value names instead of subkeys, use two prefix characters,
for example `wxe run /system/var/wxe/drive_c/rs64.exe @@c:/rs32.exe`.
The probe calls `RegEnumValueW` without requesting the value data.
In all four pairings on 0.6.7900, the old handle returned
`ERROR_FILE_NOT_FOUND` (2) at index 1 and succeeded with C at index 0.
The new handle listed C and D. All four child processes exited with 0.
Both old-handle calls should return 1018. Repeating the subkey test with
the same binaries again returned B and C on the old handle.

Use `@=c:/rs32.exe` or `@=c:/rs64.exe` to keep the value name B and
change its contents. This case checks the observed enumeration order
A, B before replacement and C, B afterwards. At index 1, the parent
initially read B with string data B. After the child replaced the key,
all four pairings on 0.6.7900 returned B with the new string D through
the old handle (REG_SZ, four bytes including the terminator). Index 0
then returned C. The fresh handle confirmed C and B with data D for B.

### Running all 14 replacement checks

From the repository root, choose a new output directory for each run.
The [runner](../../tests/compat/windows_registry_reopen.py) uses a fresh
offline overlay and a standard account. It checks both single-process
cases and all four parent and child combinations for each of the three
enumeration modes. Each child must finish successfully. The runner
reports nonzero parent exits together at the end. All 14 checks failed
on the 0.6.7900 baseline described above.

```sh
mkdir -p build/registry-probes
bash tests/compat/build-pe-registry-store.sh build/registry-probes/store64.exe build/registry-probes/store32.exe
bash tests/compat/build-pe-registry-shared.sh build/registry-probes/rs64.exe build/registry-probes/rs32.exe
python3 tests/compat/windows_registry_reopen.py --probes build/registry-probes --output build/registry-result
```

## Memory

At most 16 MiB for the machine and 4 MiB for each user, never more than 1/64
of the memory for the machine unless that is below 4 MiB. Above 32 MiB for all,
the kernel gives pages back that it can read again. If too many changes wait,
the next one waits until they are written.

With less than 128 MiB of free memory, each file goes down to 2 MiB within half
a second, before the kernel has to take memory from programs. With less than
16 MiB it keeps 128 KiB. That is enough to read and for small changes. The pages
come from all of the memory, not from the lowest 64 MiB that drivers need.

## Safety

- A commit writes changed pages to free places, waits for the disk, and then
  writes one of two heads. After a power failure the last complete commit
  counts. Up to about a second of changes can be missing.
- A change happens as a whole or not at all, also when the disk cannot be read
  or memory runs out in between.
- `RegFlushKey`, `sync`, shutdown and restart write everything at once.
- Every page has a checksum. A damaged one leads to
  `ERROR_REGISTRY_CORRUPT` (1015), never to wrong data. If one head is damaged,
  the state of the other one counts, which is one commit older.
- The kernel never replaces a damaged file by itself. WXE tells about it when a
  program starts. `wxe repair --registry` renames damaged files to `former-…`
  and begins empty ones. Those who may not change the keys of the machine can
  only do this with their own.
- Trouble with the file of one user does not affect the others.
- A program can be ended while it waits for the disk. Whoever ends a program
  first lets a change that is under way finish.
- The file grows before a change is accepted that could need it. With a full
  disk, changes fail with `ERROR_DISK_FULL` (112), what was accepted is still
  written, and reading and removing go on.
- Programs cannot open, list, move or delete the files, not even as root, and
  neither through links nor mounts. The files also belong to root alone (0600).
- The kernel checks each access: only root and approved installations change
  the keys of the machine, and users get only their own keys.
- An access list can open a key to the users of the computer, as setup programs
  do for a key that their program writes later (`hives/grants.rs`). It counts
  only for keys of a program below `HKLM\SOFTWARE`, never for SYSTEM, Classes,
  Clients, Microsoft, Policies or RegisteredApplications, and not for programs
  in a sandbox. Only root and approved installations set such a list. Users can
  write values up to 64 KiB, 1024 entries per key, and nothing new once the file
  has 256 MiB (error 1450). As on Windows, a service with more rights must not
  trust what it reads in such a key. If an administrator changes the list while
  a change is under way, the former list may count once more.

## Accounts

A new account can get the number of one that was deleted. Before it is made, the
file of the earlier account becomes `former-NUMBER-1` (or a higher last number)
and an empty one takes its place. No program reads the former file.

## Older versions

They kept a folder for each key and a file for each value in
`C:\Windows\WXERegistry`. On the first access the kernel copies them into the
new file. With a large program such as Office that takes a minute or two, once.
Programs started meanwhile wait, and WXE tells about it. If the takeover is
interrupted, it begins again. The old folder stays, but
nothing reads it afterwards. After a return to an older version of anyOS, that
version sees the state from before the change.

If somebody used an older version in between, the start after the next update
counts the entries of the old folder that are newer than the takeover, and
writes their number to the system log. They are not merged.
