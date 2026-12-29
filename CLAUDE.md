# anyOS Project Notes

Kept short on purpose: this file is sent with every request. Details belong in `docs/`, plans in `docs/roadmaps/`.
The user communicates in German.

## Build

- Setup, build and start step by step: `docs/building.md`
- In an existing build folder: `cd build && ninja`. If a change to an `.asm` file is not picked up, `touch kernel/build.rs`
- The Rust version comes from `rust-toolchain.toml`. `tools/surf-host` builds with `cargo +stable`
- A running QEMU keeps its old disk image. Restart it after a rebuild

## Structure

| Folder | Content |
| --- | --- |
| `kernel/` | Rust kernel (`no_std`), x86-64, higher half at 0xFFFFFFFF80000000. Rights, memory, processes, file systems, calls. No user interface |
| `drivers/` | Drivers by kind. `kernel/src/drivers` only manages buses and registration |
| `libs/` | Everything two programs need: `stdlib` (anyos_std), `libanyui` + `libanyui_client`, `libwebview`, `libjs`, `libfont`, `libgl`, ... |
| `apps/`, `bin/` | GUI apps (`/Applications/`), commands (`/System/bin/`) |
| `system/` | Compositor, daemons, layer runtimes |
| `docs/` | `README.md` is the index. `architecture.md`, `syscalls.md`, `stdlib-api.md`, `libanyui/`, `services.md` |

Layers for foreign programs: LXE (Linux), WXE (Windows), AXE (Android), MXE (macOS). Each has `bin/<x>`, its calls under `kernel/src/syscall` and `docs/<x>/`. anyOS Studio lives in `apps/anycode`, virtual machines in `bin/avm`.

Dependencies point downwards only: apps -> libraries -> stdlib. No library knows an app, no app includes the source of another one with `#[path]`. One file, one task: new files stay below about 800 lines. Moves and changes of behaviour go into separate commits.

New programs are registered in `cmake/UserPrograms.cmake` (`add_rust_user_program()`, `add_app()`). Templates, JSON, clipboard, dialogs, data grids and app capabilities: `docs/app-templates.md`.

## Kernel facts

- GDT: Null 0x00, KernelCode64 0x08, KernelData 0x10, UserCode32 0x18, UserData 0x20, UserCode64 0x28, TSS 0x30+. With RPL: CS32 0x1B, DS 0x23, CS64 0x2B
- 64-bit programs use SYSCALL, 32-bit programs INT 0x80 in compatibility mode
- User stack: 8 MiB with ASLR, unmapped guard page at the bottom, overflow ends the thread with SIGSEGV
- `SYS_DETACH(child_tid)` (314) lets a child survive the end of its parent
- **DS/ES on ring transitions:** before IRETQ to user mode, DS and ES **must** be set to 0x23. The CPU clears them when DPL < new CPL and IRETQ does not restore them. Affected: `kernel/asm/x86/interrupts.asm`, `kernel/src/task/loader.rs` (user mode entry, trampolines, fork return). Not needed in `kernel/asm/x86/syscall_fast.asm`

## User interface pitfalls

- A toolbar starts at size (0,0) and is invisible: set its size, padding and the size of every button
- Icon and text do not both fit into a button 28 px high
- Add DOCK_TOP, BOTTOM, LEFT and RIGHT first, DOCK_FILL last. The first DOCK_BOTTOM is the lowest

## Rendering

Test changes to `libwebview`, `libfont` or `libjs` on the host with `tools/surf-host` (`docs/surf-host.md`). These crates must build for anyOS and with their `host` feature. Follow the W3C and WHATWG specifications, not the behaviour of other browsers.

## Rules

- Commits name their ticket (`Refs #N`). Never force push, never stage or reset files of others
- No personal data, private paths, credentials or foreign binaries in the repository
- Changes to drivers or tested programs update `docs/driver-compatibility.json`, `docs/hardware-tests.json` or `docs/app-compatibility.md`
