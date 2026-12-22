# anyCode: status and stages

Goal: anyCode covers the daily work of a professional native IDE. It builds
anyOS apps, drivers and the kernel on anyOS itself. The tools run in LXE.

The reference is what Visual Studio 2026 documents publicly for native code,
drivers and the kernel. Sources, read on 2026-12-22:
[debugger](https://learn.microsoft.com/en-us/visualstudio/debugger/debugger-feature-tour),
[profiling](https://learn.microsoft.com/en-us/visualstudio/profiling/profiling-feature-tour),
[release notes](https://learn.microsoft.com/en-us/visualstudio/releases/2026/release-notes) (in part),
[driver development](https://learn.microsoft.com/en-us/windows-hardware/drivers/develop/) and
[editions](https://visualstudio.microsoft.com/vs/compare/). The edition table
could not be read reliably, so this list does not claim which edition has a
feature.

Status: **works** was operated in a guest. **partly** works with the gap named.
**missing** has no usable implementation. **unchecked** exists in the source but
was not operated for this list.

| Area | Feature | Status | Notes |
|---|---|---|---|
| Editing | Problems while typing, C and C++ | works | clangd in LXE |
| Editing | Suggestions with types and symbols | works | C, clangd |
| Editing | Problems and suggestions, Rust | works | rust-analyzer. Build scripts and macros only run after the first build in a session |
| Editing | Description under the pointer | works | |
| Editing | Quick actions | partly | request works, no fix was offered in the test so far |
| Editing | Format document | unchecked | |
| Editing | Characters outside ASCII | missing | the editor control only takes ASCII from the keyboard |
| Navigation | Go to definition, across files | works | |
| Navigation | Find all references | works | results use the search panel |
| Navigation | Find a symbol in the project | missing | server support is prepared |
| Refactoring | Rename across files | works | open files stay undoable, others are written |
| Projects | Build a Cargo project in LXE | works | saves changed files first |
| Projects | CMake, Make, Node.js in LXE | unchecked | |
| Projects | New app from a template | unchecked | |
| Projects | New driver, new kernel workspace | missing | |
| Tool setup | See which tools exist | works | |
| Tool setup | Install tools from anyCode | partly | Rust installed as administrator, a download cancelled. A full disk, no network and a standard account are untested. On exFAT `libc6-dev` cannot be unpacked, so C and linking need the prebuilt Linux |
| Tool setup | Sources matching the running system | missing | builds do not record their commit |
| Debugger | Breakpoints, stepping, stack, locals, watch | missing | the panels exist, the backend does not |
| Debugger | Conditional breakpoints, attach, crash dumps | missing | |
| Debugger | Drivers and kernel in a test VM | missing | AVM has no debug port |
| Profiling | CPU, memory, system calls, kernel events | missing | |
| Testing | Test list and run | unchecked | |
| Testing | Coverage | missing | |
| Git | Status, commit, history | unchecked | |
| Git | Merge view | missing | |

## Stages

1. **Language servers.** Problems, suggestions, navigation, rename.
2. **Tool setup.** Workloads for C/C++, Rust, anyOS apps, drivers and the
   kernel. anyCode shows what is missing and its size, asks once and installs in
   LXE. Opening a project never installs or runs anything.
3. **Matching SDK.** A build records its commit. anyCode loads exactly these
   sources, headers and symbols and verifies them. If they are not available it
   says so and does not use others.
4. **Driver path.** New project, build, load, output, unload, in a test VM.
5. **Debugger.** GDB as the front end over its remote protocol: a debug server
   for anyOS processes, then a debug port in AVM for drivers and the kernel.
6. **Tracing and profiling.** Nothing is slowed down without a recording.
7. **Daily work.** Tests with coverage, merge view, symbol search, input of all
   characters, window layout.
