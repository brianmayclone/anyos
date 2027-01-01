# WXE console utilities

Both system directories contain executables for the commands below. Each
uses the calling account and the ordinary Windows APIs in WXE. Unsupported
operations fail. These tools do not implement every switch of their Windows
counterparts.

| Command | Scope |
| --- | --- |
| `choice /c yn /t 0 /d n` | Select a single ASCII letter or digit. Returns the one-based index, or 255 on invalid input. Also accepts `/m`, `/cs` and `/n`. |
| `where [/q] pattern` | Search the current directory and PATH, using PATHEXT for names without an extension. A path in the pattern limits the search to that path. Duplicate full paths are suppressed with ASCII case folding. Exit 2 if the result exceeds 4096 paths or 131072 UTF-16 units including terminators. |
| `findstr /i /c:"two words" file` | Search one UTF-8 file or standard input for a literal. ASCII case folding, line numbering, inversion and begin/end anchors are available. Lines are limited to 65536 bytes. Regular expressions are unsupported. |
| `xcopy source target /i /y` | Copy a file or directory into a directory. Use `/e` to descend into subdirectories and `/y` to allow replacement. |
| `robocopy source target [mask] [/e]` | Copy matching regular files between directories, replacing existing files. Returns 1 on copies, 0 when none matched, 8 on failure or 16 for invalid arguments. No mirroring, pruning or ACL changes. |
| `tasklist` | Print process names and IDs from a local snapshot. |
| `taskkill /f /pid number` | Terminate one accessible process of the same account. No name matching or process trees. |
| `reg query key [/v value]` | Read a local key, named value or default value (`/ve`). Supports strings, expandable strings, DWORD and binary. |
| `sc query [service]` | Read one local service status or list active services. |
| `icacls path` | Display the security descriptor in SDDL form. No permission changes. |

The copy commands reject recursive traversal past 32 levels and entries
reported as reparse points. They do not roll back earlier copies on error.

## Regression tests

Build `tests/compat/build-pe-utilities.sh OUT64 OUT32` from the repository root.
Run each output without arguments in a disposable WXE guest as a personal
user. Each should return zero. The probes check output, return codes, copied
bytes, a private HKCU key and termination of a child started by the probe.
