# anyOS Project Notes

Kept short on purpose: this file is sent with every request. Details belong in `docs/`, plans in `docs/roadmaps/`.
The user communicates in German.

## Codex delegation

The main agent coordinates the work and owns GitHub issue updates. Handle
trivial tasks directly. For larger tasks, automatically delegate relevant
parts to the available roles below. Use the configured model for each role.

- `explorer` locates code and traces dependencies.
- `architect` plans complex changes and evaluates tradeoffs.
- `developer` implements scoped changes.
- `tester` writes and runs regression tests.
- `reviewer` checks correctness, security and performance.

Run independent work in parallel within session limits. Assign disjoint
files to writers and serialize access to shared build outputs. Wait for
prerequisites before starting dependent work. For substantial changes,
have tester and reviewer independently verify the integrated implementation.
Resolve escalations centrally and summarize results and remaining risks.
If a role is unavailable, perform its checks directly and disclose any gaps.

## Driver compatibility

Every agent changing device matching, driver functionality or test coverage
updates the relevant records in `docs/driver-compatibility.json` in the same
milestone. Coordinate edits with the main agent when several drivers change.
Split inventory-only, diagnostic and operational matches. Record exact IDs,
subsystem restrictions, source, scope and test evidence. Host fixtures do
not prove physical operation. Leave stability null until repeatable runtime
evidence supports a conclusion. Run `python3 tests/compat/driver_catalog.py --write`
and `python3 tests/compat/driver_catalog.py --check`. Commit the generated
Markdown index alongside the JSON.

## GitHub Issues

- Track development work in [GitHub Issues](https://github.com/brianmayclone/anyos/issues). At the start of a task, search open and closed issues for the same scope. Reuse an existing issue when possible. Automatically open an issue for a new feature, reproducible bug or independent follow-up.
- Use a concise technical title, the affected subsystem, reproduction steps or acceptance criteria, and an appropriate label. Keep chats, personal information, private paths, credentials, raw logs and third-party binaries out of public issues and commits.
- Update the issue when a test changes the diagnosis, a blocker appears or a fix lands. Link commits with `Refs #N`. Use `Fixes #N` only when the acceptance criteria have been verified and the change will land on the default branch. Confirm the resulting issue state after pushing. Keep partial work open with a concrete next step.
- When GitHub is unavailable, retain a private pending update and retry when access is restored. Avoid duplicating issues or posting repeated status messages.

## Publishing progress

- Commit each coherent, tested change with its issue reference. During longer tasks, publish independently verified milestones as they pass, even when the overall feature is still in progress.
- In a shared checkout, coordinate index writes and commit only the paths or hunks you own. Report the commit, test result and remaining limitations to the coordinator immediately. The coordinator handles pushes to the shared branch.
- Fetch before publishing, integrate upstream changes and repeat affected checks. Push each verified milestone promptly without waiting for unrelated work. Respect explicit instructions to keep changes local.
- Verify the remote branch contains the commit and check the linked issues. Close only verified work. If publication fails, record the unpushed commit and blocker, report it and retry when access is restored.

## Shared anyOS compatibility VMs

Use one coordinated baseline per test round. The coordinator runs
`python3 tests/compat/common_base.py refresh` after integrating main. It
fetches main, reuses an unchanged build and publishes a complete UEFI
baseline in `build/common-base/current`. Check the resolved manifest and
record its commit with results. For an explicit first-install test use
`build/common-base/clean`. Keep old versions while guests reference them.

Agents boot that disk with `linux_gui.boot(..., fresh=True)` in snapshot
mode or create a private overlay with `common_base.py overlay`. Inject only
the application or test files being changed. Do not copy old sysroots or
run mkimage per guest. If a kernel change requires a new baseline, coordinate
one refresh. See [the VM guide](docs/compat-vms.md).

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
