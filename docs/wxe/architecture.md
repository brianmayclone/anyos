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
