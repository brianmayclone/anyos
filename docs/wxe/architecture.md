# WXE architecture

WXE is in beta. This page is for people who change it. It shows which part does what, how a
Windows function gets from a program to the kernel, and where new code belongs.
For what works today see [README.md](README.md). The map of all layers and the way
from the double click to the first instruction are in the
[architecture guide](../architecture.md#programs-from-other-systems).

## Parts

| Place | Task |
|---|---|
| [`kernel/src/task/loader/windows/`](../../kernel/src/task/loader/windows/) | Loads PE files: sections, relocations, imports, TLS, activation contexts. `pe32.rs` does it for 32-bit programs |
| [`kernel/src/syscall/windows/`](../../kernel/src/syscall/windows/) | The calls WXE programs make: files, handles, memory, threads, windows, services, RPC |
| [`libs/libwxecore/src/`](../../libs/libwxecore/src/) | Rust: sets up drive C, generates the system DLLs, runs the `wxe` command and the installers |
| [`libs/libwxecore/`](../../libs/libwxecore/) (C files) | The Windows functions themselves. They run inside the Windows program |
| [`libs/libwxeui/`](../../libs/libwxeui/), [`bin/wxeui/`](../../bin/wxeui/) | Connects windows to the anyOS desktop |
| [`bin/wxe/`](../../bin/wxe/), [`bin/wxelaunch/`](../../bin/wxelaunch/) | The command, and the start from the Finder |
| [`tests/compat/`](../../tests/compat/) | Test programs and the regression |

Rights are checked in the kernel only. The C files run with the rights of the
program and could be bypassed by it, so a check there is never a protection.

## The way of a function

anyOS ships no Windows files. A program imports names such as
`kernel32.dll!CreateFileW`, and WXE has to answer them. The two kinds of
programs do this differently.

**64-bit programs (PE32+).** `src/wxedll.rs` generates one DLL file for each
system DLL while drive C is set up. The route tables in `routes/` say what
stands behind each name:

| Route | Meaning |
|---|---|
| `forward:wxegdi.dll!Name` | Goes on to a C function. `wxegdi.dll` holds all of them, not only drawing |
| `forward:other.dll!Name` | Another system DLL has the function |
| `nt:0xNN` | A small stub that calls the kernel under this service number |
| `win32:area:name` | A stub written in `wxedll.rs`, mostly a WXE kernel service |

**32-bit programs (PE32).** There is one library, `wxe32.dll`, for all system
DLLs. The loader looks up every import there by its name. `system()` in
`pe32.rs` and `lookup()` in `win32/runtime.c` list the DLL names that lead to it.
The route tables do not apply.

Both need Clang and LLD for the build. The C files use no C library.

## Kernel or program

A Windows function runs in the program whenever it can. The kernel has a part
only where one of these is true:

- It decides about rights, or about something several programs share: files,
  handles, processes, named objects, who owns a window.
- It changes memory, threads or processes.
- It waits, or wakes somebody who waits.
- Something has to be put in order when a program ends without warning.

Converting text, taking apart a structure or a command line, computing sizes and
drawing do not belong there. Some older files still do such work in the kernel,
for example `crt.rs`, `codepage.rs` and parts of `ui/`. Do not add to them.

The way of a call: the stub of the function loads the service number and enters
the kernel. `serve` in `syscall/windows/mod.rs` finds the module for this number.
The module copies what it needs from the program, checks it, does the work and
returns an `NTSTATUS` or a result. The C function turns that into the return
value and `GetLastError` of Windows. The verbose log names most calls, see
[debugging](debugging.md).

A start of a program: `task/loader/windows.rs` reads the headers and maps the
file, `loader/windows/shared.rs` maps the system DLLs, `tls.rs` and `ldr.rs`
prepare what the first thread expects, and `variables.rs` the environment.
32-bit programs go through `pe32.rs` instead. Start-up code of the program and
its DLLs then runs in the program, never in the kernel.

## Who may do what

A Windows program has the account of the person who starts it, and the rights of
that account on every file. An access list of Windows can take rights to a file
away, but never give more than anyOS allows.

| Who | Account |
|---|---|
| An ordinary program | The person who is signed in |
| An approved installation and the services it creates | `windows-setup` (900). Windows code takes it for an administrator, the rest of anyOS for an ordinary account |
| A program with a restricted token | The same account with fewer rights. The kernel holds the limits, and children keep them |

Rules for new code:

- Ask for rights in the kernel, at the moment of the action, and for what was
  actually opened. Copy a path or a structure once, then only use the copy.
- Named objects of different accounts are separate. The exceptions for services
  are listed in [What a service and root share](kernel-extensions.md#what-a-service-and-root-share).
- If in doubt, refuse with the error Windows has for it.

## Files and paths

Drive C is the folder `/System/var/wxe/drive_c`. There is no other drive letter.

| Path in a program | Meaning |
|---|---|
| `C:\Folder\file`, `\Folder\file` | Below the folder of drive C |
| `C:file`, `file` | In the current folder |
| `\\?\C:\…`, `\??\C:\…` | The same as `C:\…` |
| `C:\Users\NAME\Desktop`, `Documents`, `Downloads`, `Music`, `Pictures`, `Videos` | The folder of the user, `/Users/NAME/…`. There is no second one ([user-folders.md](../user-folders.md)) |
| `C:\Users\NAME\…` | The rest of the profile, such as `AppData`, on drive C. Each account has its own |
| `C:\Users\Default\…` | The former name of the profile of the current user. Services have no other |
| `C:\anyOS\…` | Any other place of anyOS, such as `C:\anyOS\Volumes\STICK`. Only a name, no list shows it |
| `/Users/…` | A path of anyOS, used as it is |
| `C:\Windows\Sysnative` | For 32-bit programs: the real `System32` |
| `\\.\pipe\name` | A named pipe, not a file |
| `NUL`, `CONIN$`, `CONOUT$` | Nothing, and the console |

`dos_path_to_native` in `syscall/windows/mod.rs` does this translation. Every
service that takes a path uses it. A second translation somewhere else would
sooner or later give another answer to the question whose file it is.
`native_to_dos_path` is the way back. Each place has exactly one name there.
What is outside of drive C is decided in `places.rs`, before any right is
checked. The rights are those of the real place.

Handles for files are descriptors of anyOS. What Windows adds is kept beside
them: sharing modes and deletion on close in `sharing.rs`, locked ranges in
`sharing_ranges.rs`.

## Adding a function

1. Write it once, for both widths if possible. `WIN(Name, bytes)` declares it.
   The number is the size of its arguments in 32-bit programs.
2. List a new file in `build.rs` (64 bit) and `win32/build.rs` (32 bit).
3. Add a route for each DLL that exports the name.
4. If it needs the kernel, use an existing service or add one in
   `kernel/src/syscall/windows/`. The kernel checks every pointer and right.
5. Write a test program in `tests/compat/` that fails without the change.

A system DLL that is new for 32-bit programs has to be named in `pe32.rs` and
`win32/runtime.c` too.

Do not invent a result. A function that cannot do its work returns the error
Windows has for that, and the log names a function that is missing.

## Where files belong

Today the place of a C file does not say for which programs it is. `win32/` holds
files for 32 bit, for 64 bit and for both. `gdi.c` is the 64-bit version and
`win32/gdi.c` the 32-bit version of the same functions.

New files follow this layout. Existing files move step by step.

| Folder below `libs/libwxecore/` | Content |
|---|---|
| `common/AREA/` | Built for both widths. The normal case |
| `win64/AREA/` | Only for 64-bit programs |
| `win32/AREA/` | Only for 32-bit programs |
| `routes/dll/`, `routes/ui/` | One file for each system DLL with the names it exports. `routes.rs` puts them together |

`AREA` is one of `kernel`, `window`, `gdi`, `text`, `graphics`, `shell`, `com`,
`rpc`, `xml`, `crypto`, `net`, `installer`, `registry`, `crt`, `media`, `print`.
Areas are used instead of DLL names because many functions are exported by several
DLLs. The routes alone know the DLL.

- Versions for 32 and 64 bit have the same area and the same file name.
- A header declares, a `.c` file implements. Small inline functions on hot paths
  may stay in a header.
- A file has one task. Above 1500 lines, look for a split.
- Moving code and changing what it does are separate commits.

### Functions that exist twice

About 220 functions have a 32-bit and a 64-bit version, 126 of them in the two GDI
files. Before two versions become one, compare them. A difference is either a
mistake in one of them, which gets its own commit and test, or intended, which gets
a comment. Never drop one version silently.

## Optional system modules

The generated System32 images for `cryptbase`, `cryptnet`, `devobj`,
`drvstore`, `msasn1` and `wldp` have independent export tables. The PE32
runtime uses distinct, pinned handles for dynamic lookups. Only
`cryptbase!SystemFunction036` (ordinal 9), which uses the existing system random
source, and `wldp!WldpGetLockdownPolicy`, which reports that no policy is set, are
available in this set. A missing function fails lookup even
when another module exports the same name. Loading a module establishes
neither a driver match nor certificate, policy or driver-store support.

Build `tests/compat/build-pe-driver-dependencies.sh OUT32 OUT64` and run each
output without arguments to check module identities and dynamic exports.

## Local Windows object names

The process borrows a cached handle from `BaseGetNamedObjectDirectory`.
The kernel associates its directory with the account and session. A second
thread gets the same handle. A local duplicate has query and traversal
rights only. The handle is neither inheritable nor waitable. The directory
supports type, name and basic information queries. Enumerating its contents
and resolving arbitrary relative NT paths are outside this interface.

Local `\\.\mailslot\` names identify a reader within one account. Opening a
writer also checks the pipe capability and the reader's access policy. The
last reader closes the slot. Writers to an old slot cannot address a new
reader that later takes the same name. The queue holds at most 256 messages
and 256 KiB per slot, with up to 64 live names per UID and 128 overall.
A short read leaves the next message in place. Only synchronous transfers
are supported.

Use `tests/compat/build-pe-mailslot.sh OUT32 OUT64` and
`tests/compat/build-pe-directory-object.sh OUT32 OUT64` to build the probes.
Each takes no arguments for the local check. The mailslot probe also accepts
`listen`, `foreign` and `send` for a separate, concurrent two-account check.

For a pipe read, pipe peek or mailslot read, prepare the destination pages
outside the queue lock. The initial check uses the bytes to be copied,
which can be fewer than the caller's capacity. After preparing the pages,
check the queue again. A failed copy leaves the pending data in place.

Pipe writes check the space available, copy the permitted prefix outside
the channel lock, then check the connection and space again. If the
client changes during that copy, the pipe discards the copied bytes.
Mailslot writes also copy the source before locking the queue.

Run both outputs of `tests/compat/build-pe-queue-output.sh OUT64 OUT32`
to exercise reads, peeks and writes on separate pages of a private file
view and of the program image. The test reopens the file read-only before
mapping it so that a writable handle cannot force an eager snapshot.

## Tests

| Test | What it checks |
|---|---|
| `tests/compat/windows_*.c` | One Windows program for each subject, for 32 and 64 bit where both exist. It ends with 0, or with the number of the check that failed |
| `tests/compat/build-pe-*.sh` | Builds such a program with Clang and LLD. No Windows SDK is needed |
| `tests/compat/run.py` | Starts programs in a fresh virtual machine and compares the exit codes |
| Host tests of `libwxecore` | Rust parts without a kernel, such as the installer: `cargo +stable test --lib --features host` with the target of the host |
| Kernel tests | `kernel/src/**/*_test.rs`. They start with the kernel in a virtual machine |

A fixed mistake gets a test that fails without the fix. Results with real
programs go to the [list of tested applications](../app-compatibility.md).

## Further reading

- [Kernel extensions](kernel-extensions.md): services, handles, memory, isolation
- [DLL surface](dlls.md): routes and generated DLLs
- [32-bit programs](pe32.md)
- [Windows and drawing](ui.md), [DirectX](directx.md)
- [Registry](registry.md), [installers](installer.md), [.NET](managed.md)
- [Debugging](debugging.md)
