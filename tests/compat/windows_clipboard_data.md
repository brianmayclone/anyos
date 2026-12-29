# Clipboard probes for WXE

Run `bash tests/compat/build-clipboard-data.sh OUTPUT` after building the host
tool `anyelf` (or set `ANYELF` to the tool on the shared base). Put the three
outputs in `/System/bin` on a disposable offline VM overlay. These probes
**replace the clipboard**. Use a fresh guest without shared clipboard access,
real files or accounts. Record the base commit and guest version.

Run each command as a separate process. Use `wxe run /System/bin/clip32.exe MODE`
or `wxe run /System/bin/clip64.exe MODE` for Windows and `clipnative MODE` for
anyOS. A writer (`p`) reads its item back before exiting. A reader (`g`) never
sets the clipboard. Exit 0 means the requested check matched. Check the writer
first and discard any run where a control failed.

| Case | Preparation | Writer | Reader |
|---|---|---|---|
| Native text to Windows | Native pfiles | Native ptext | Windows gtext |
| Windows text to native | Native pfiles | Windows ptext | Native gtext |
| Native URI list to Windows | Native ptext | Native pfiles | Windows gfiles |
| Windows file list to native | Native ptext | Windows pfiles | Native gfiles |
| Windows file list between processes | Native ptext | Windows pfiles | Windows gfiles |
| Windows bitmap between processes | Native ptext | Windows pdib | Windows gdib |

Repeat for both Windows widths, including 32 → 64 and 64 → 32. After each
preparation, check the earlier format is unavailable to the reader before
publishing it again, so stale data cannot pass. For the bitmap, also run
`clipnative gtext` after the writer exits. A match means the previous text
is still present. A mismatch alone does not demonstrate image transfer.
There is no native image format specified by these probes.

The bitmap is a 2 × 2 uncompressed 24-bit DIB with padded rows. The file
list contains two synthetic paths, including a space and a non-ASCII letter.
The native comparison uses the corresponding percent-encoded file URIs on
the default WXE drive C with CRLF endings. It checks this exact representation,
not file access. No files need to exist.

Windows exits 1–2 indicate bad arguments or window creation failure, 10–13
a publication error, 20 an unavailable format, 21–24 an open, handle, size
or lock error, 25 different bytes and 26 a close error. Native exits 1–2
indicate bad arguments or connection failure, 20 no data or timeout, 21
another format and 25 different bytes. Neither peer prints clipboard contents.

## Guest results on 28 December 2026

A fresh offline x86-64 VM with 4 GiB ran anyOS 0.6.7900
(`22acbee0c433`, clean image) with the three probes above (#2522).
All writers read their own bytes back. Each reader ran after the writer
exited. The earlier format was absent in every preparation check.

| Transfer | Result |
|---|---|
| Native text to both Windows widths | Both matched |
| Windows text from either width to native and both Windows widths | All six matched |
| Native URI list to either Windows width | Both reported format unavailable (20) |
| Windows file list from either width to native | Both reported a different format (21) |
| Windows file list between Windows processes | All four combinations reported format unavailable (20) |
| Windows DIB between Windows processes | All four combinations reported format unavailable (20) |

After each DIB writer exited, the native reader still matched the text
set before the test. This checks stale text only. The probes did not test
native image transfer, simultaneous readers or access to the named files.

## File list boundaries

Run each check with both PE widths. The synthetic confidential text is
the same control string as plain text. Never use a real secret.

* After native `pprivate`, Windows `gtext` must succeed and `gfiles` must
  return 20. Native `gprivate` must still match format 3.
* After native `poutside` (a sibling of the drive root) or `pescape`
  (an encoded parent component), Windows `gfiles` must return 20.
* After native `pfiles`, Windows `jgfiles` must return 20 while unrestricted
  `gfiles` succeeds. Repeat with `ptext`, `jgtext` and `gtext`.
* After native `ptext`, run Windows `jpfiles`. Verify native `gtext` still
  succeeds. Repeat with native `pfiles`, Windows `jptext` and native
  `gfiles`. A successful local read in the writer does not prove publication.

Use `clip64.exe` as the parent for all job checks. Prefix the command with
`j` for a PE32+ child or `j32` for a PE32 child, for example
`wxe run /System/bin/clip64.exe j32gtext`. Keep both executables in the same
directory. The parent assigns the suspended child to a job with only the
requested direction disabled. Codes 30–36 indicate a setup or child error.

On the clean 0.6.7900 guest above, the original PE32 parent exited 127
in all four job cases because WXE32 lacked CreateJobObjectW. No restricted
PE32 child ran in that attempt. The PE32+ parent blocked text reads
and left the native file list intact after a restricted text write.
Neither restricted nor unrestricted readers could retrieve files on that
image. Both widths read synthetic format 3 as text and left its format intact.

After native `pfiles`, native `gshort` checks that a buffer ending exactly
after the first URI line is refused (26 on failure), that a 64 KiB buffer
returns both entries (27), and that a 65537-byte write is refused (28).
It then rechecks the original bytes with the raw compositor API.


Native `pmax` writes 1024 distinct URI lines of 64 bytes each. It compares
all 65536 bytes, rejects a write one byte larger and repeats the comparison.
Native codes 29–32 identify a write, read, size rejection or preservation failure.

For the separate Finder check, use a disposable folder `C:\clip2522` with
two synthetic files. Select both in ascending name order in Finder and copy.
Run `gfinder` on each Windows width to check `grün.txt` before `one file.txt`.
For the reverse check, `pfiles` still publishes `one file.txt` first. Use
native `gfiles` to verify the order before pasting into an empty directory
with Finder. Compare both destination files with the original bytes.

On the clean 0.6.7900 guest (`22acbee0c433`), the native peer built with
`47d941d4f2` passed `pfiles`, `gshort` and `gfiles`. A 56-byte read buffer
was refused, a full buffer returned both lines (111 bytes), and the list
survived an attempted 65537-byte write. This checks only the native client.

On the same clean image, all 31 invocations in the follow-up reference run
matched their expected statuses. The native peer passed `pmax`, `pfiles`
and `gshort`. The PE32+ parent started both PE32 and PE32+ children. In
each width the unrestricted text read succeeded, the restricted read
returned 20, and a restricted text write left the native file list intact.
The restricted file writer also left the control text intact. File reads
returned 20 even without restrictions, so this run cannot establish
enforcement for file lists. It used the original guest kernel and WXE.

### Mixed formats in a single selection

Prepare native `ptext` and verify native `gtext`. Run Windows `pfilestext`
(files first), then repeat from preparation with `ptextfiles` (text first).
Each writer offers both formats in one open/close cycle, then reopens the
clipboard and checks both local values. After it exits, require native
`gfiles` to return 0 and `gtext` to return 21. In separate processes of
each Windows width, require `gfiles` to return 0 and `gtext` to return 20.
Repeat with each writer width. The desktop holds only one format.

## File lists on anyOS 0.6.8108

On 28 December 2026 a private offline x86-64 VM with 4 GiB and four
virtual CPUs ran kernel and wxeui from `332bf4036a` with the USER32
changes in `fad42bb657`. The WXE build started before the three
Cargo header dependency lines were added. The image omitted the Android
runtime because its prebuilt package was unavailable. A fresh overlay
received WXE and the three probes from `f53f26a1a0`. After `wxe setup`,
all 97 invocations returned the expected statuses, including refusals.

| Check | Observation |
|---|---|
| Native URI list to PE32 and PE32+ | Both matched both paths in order |
| Windows file list to native and Windows readers | All six combinations matched after the writer exited |
| Plain text | Both native-to-Windows and all six Windows-to-reader combinations matched |
| Restricted jobs in both widths | Reads returned 20 while unrestricted reads succeeded. Writes left the previous native item intact for both text and files |
| Sibling of drive C and encoded parent component | Both Windows widths reported format unavailable (20) for each list |
| Synthetic confidential text | Both widths read text, refused files and left format 3 intact |
| Native buffer checks | A 56-byte buffer was refused. Both 111-byte and 65536-byte lists survived attempted 65537-byte writes |
| DIB | All four Windows reader combinations returned 20. The previous native text remained available |

The file checks compared two UTF-16 paths and their encoded URIs.
They did not open the files, run Finder or test native image transfer.

### Mixed selection results

On 28 December 2026 a second fresh overlay of the same 0.6.8108 image
and WXE build ran the mixed probes from `d598af10be`. All 36 invocations
matched the expected results. Each PE32 and PE32+ writer offered files
first in one run and Unicode text first in another. All four writers
reopened both formats locally. After each writer exited, the native,
PE32 and PE32+ readers matched the file list. The native text check
reported a different format (21) and both Windows text checks reported
unavailable (20). The desktop therefore kept the file list in both orders.

### Finder and Windows file lists

On 28 December 2026 two fresh overlays of the same offline 0.6.8108 VM
used the WXE build above. We installed Finder, the compositor, libanyui
and libcompositor from the [Finder change](https://github.com/brianmayclone/anyos/issues/2557).
The first run used Finder tree `911aeab39854` and the repeat used
`0feabb4562dc`. An earlier automation attempt expected a 750×480 window
and timed out before copying. Both completed runs matched the actual
884×552 window at 1024×768.

1. In Finder, select both files in `C:\clip2522`, copy and close Finder.
   Both `clip32.exe gfinder` and `clip64.exe gfinder` returned 0 for
   `grün.txt` followed by `one file.txt` in display order.
2. Before each Windows write, replace the clipboard with native text
   and check that the previous list is unavailable. Run each Windows
   probe with `pfiles`. After each writer exits, verify the reverse
   order with `clipnative gfiles`, then paste in Finder into a separate
   empty folder on drive C.
3. Sync and stop the guest. In both runs the source and both destinations
   contained the original names and identical bytes for both files
   (17 and 11 bytes respectively). Screenshots showed both selected
   files and each destination before and after the paste.

The Windows readers checked paths. Finder performed the file copies.
Cut and paste and bitmap transfer were outside this test.

## Clipboard ownership after a thread returns

Build with MinGW headers in `MINGW_INCLUDE` and run each program without
arguments in a disposable guest. Both programs empty the clipboard.

```sh
bash tests/compat/build-pe-child-thread.sh owner32.exe owner64.exe clipboard
```

Each worker opens the clipboard for a hidden popup and empties it.
While the worker holds it, the main thread must see the same owner and
opening window. Opening with NULL must fail with error 5. Closing and
emptying must each fail with 1418. Two events order these checks before
the worker returns 37. The first worker closes the clipboard, verifies
that it still owns the contents, and destroys its window. The second
returns with both still open.

After each thread exits, the main thread queries the opening window,
owner and window validity before attempting to open with NULL. The low
four bits cover explicit cleanup and the high four cover implicit cleanup.
Within each group, 1 means the old opening window remains, 2 the old
owner remains, 4 the window still passes `IsWindow` and 8 reopening fails
with access denied. Other failed checks exit with 256 plus the line number.

On 29 December 2026 both programs ran offline on clean 0.6.8375
(`6fe6ecbe7f40`, four vCPUs, 4 GiB). All four workers returned 37.

| Program | Explicit cleanup | Implicit cleanup | Exit |
| --- | --- | --- | ---: |
| PE32+ | Cleared, reopened | Cleared, reopened | 0 |
| PE32 | Stale owner, reopened | Stale opening window and owner, access denied | 178 (0xB2) |

All four former windows failed `IsWindow`. The PE32 paths in
`win32/messages.c` release the window record and queue without the
clipboard cleanup present in the PE32+ paths in `window64.h` and
`messages.c`. The guest logged desktop stalls of 629 ms before launch
and 937 ms during PE32+. This covers process-local ownership (#1115).
External writes, data transfer and Word were outside the test.

### Unrelated thread control

The expanded probe first has the main thread open and empty the clipboard
for its own popup. Two other threads each create a separate popup, check
the opening window and owner, and fail to open the clipboard with error 5.
The first destroys its popup explicitly and the other returns with it open.
After each return the main thread checks its own window, both clipboard
references and its ability to empty the clipboard before closing it.

In a fresh guest on the same clean build both unrelated threads returned
38 in each executable format. The main thread passed both checks. The
subsequent owner tests repeated the original results, PE32+ 0 and PE32
178. A 618 ms desktop stall preceded both launches.
