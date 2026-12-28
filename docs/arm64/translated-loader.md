# Loading an AMD64 Windows program on ARM64

This is a proposal against the local source at `e41f76512`. At that revision
`kernel/src/task/loader/windows.rs` calls `inspect_pe_headers` from
`inspect_pe_inner`. On ARM64 it returns `FOREIGN_PROGRAM` for both 0x8664
and 0x014c. **No AMD64 DLL is loaded by that path today.** The following
design covers unmanaged AMD64 PE32+ only. Keep the existing rejection
when translation is disabled or incomplete.

Below, loader paths start at `kernel/src/task/loader/`, service paths at
`kernel/src/syscall/windows/`. Runtime paths start at the repository root.
See also [the service inventory](translated-services.md).

## DLL selection

| Image | Current source or proposed location | Selection rule |
| --- | --- | --- |
| Native ARM64 | `libs/libwxecore/src/rootfs_arm64.rs`, `native_files` and `install_wxe_dlls` | Keep `/System/Library/WXE/arm64` as the native source and `/System/var/wxe/drive_c/Windows/System32` as native System32. |
| AMD64 system DLLs (proposed) | `/System/Library/WXE/amd64` | Map the translated process's logical `C:\Windows\System32` to this separate AMD64 set for system DLL lookup. Keep the native bootstrap's dependencies in the native namespace. |
| Application DLLs | `windows.rs`, `ensure_wxe_module_loaded` and `windows/assembly.rs`, `imports` | Preserve applicable assembly bindings, package directories and application-local provider rules. Check each DLL's machine before mapping. Never take ntdll from the application directory. |

Choose the machine once for the child, then carry it in the load context
and registered process state. Make `wxe_system32_path`, `contract_host`,
`windows/image.rs::dll64` and the loaded-module lookup use that choice.
A matching file name alone cannot identify a module across two machines.
Use the same policy for `windows.rs::load_plugin` and the service
`mod.rs::wxe_load_library`, including forwarded and delayed imports.
Do not globally redirect file I/O or reuse SysWOW64 for AMD64.

Start with AMD64 `ntdll.dll`. Add the EXE's imports and follow each DLL's
imports and export forwarders through `resolve_imports_for_image` and
`resolve_export_by_name`. Resolve contracts through `windows/api_set.rs::host`.
Track visited modules and reject an incompatible dependency before any
initializer runs. The exact DLL set depends on the program.

For the console example in [the translator plan](steam.md), the direct
import is `kernel32.dll`. Its dispatch path uses `kernelbase.dll` and
`wxegdi.dll`. The sampled AMD64 wxegdi also references ntdll, kernel32,
ucrtbase, ole32, user32, gdi32, comdlg32, oleaut32, secur32 and the
api-ms-win-crt-locale-l1-1-0 contract. With user32 present the loader
also tries riched20 unless the package provides it. This example does
not establish the full dependency closure of another build.

## Processor identity

Use one immutable guest profile per process. Set it before constructing
the environment, process block or shared-data mapping. A native child of a
translated parent must receive the native profile. The existing
`WindowsX86_64` scheduler tag is also used for native ARM64 PE32+.

| Observable | Existing producer | Proposed behavior |
| --- | --- | --- |
| System information | Service `mod.rs::system_info` reads the build-selected `PROCESSOR` from `arm64.rs` on ARM64. | Select by current process for guest queries. Use the existing AMD64 pair (9, 8664) for translated code and ARM64 (12, 0) for native queries. Preserve a separate native-system view. |
| Environment | Loader `windows.rs::profile_environment`, `default_environment_entries`, `wow64_environment` and `windows/pe_arm64.rs::processor_entries` | Derive the AMD64 identifier, level, revision and architecture from the emulated CPU model. Reconcile inherited variables. Do not copy ARM MIDR fields or mark AMD64 as 32-bit WoW64. |
| Shared data | Service `shared_data.rs::show`, `fill` and `tick`, with `processor_arm64.rs::features` | Today a single page is filled once. Use a distinct read-only page per compatible profile at the same guest address. Update clocks on each active page. Advertise only supported guest features and keep the native architecture field tied to its native meaning. |

Keep CPU count, affinity mask, guest feature reporting and emulated CPUID
consistent. Never rewrite a global page when a child changes machine.

## Two stacks per translated thread

The native loader currently has a single stack. `windows.rs::write_teb`
writes its randomized high address at TEB+0x08, the first usable address
above the guard at +0x10 and the reservation base at +0x1478. The self
pointer is at +0x30, client IDs at +0x40/+0x48, TLS vector at +0x58 and
PEB at +0x60. See also `windows/tls.rs::install` and the worker path in
service `threads.rs::Storage::initialize`.

For translation, allocate two disjoint reservations with independent
guards. Keep the existing ARM64 TEB for X18 and a separate AMD64 TEB for
emulated GS. Each TEB's three stack fields describe only its own stack.
Keep the native SP and guest RSP in the thread's execution state. The TEB
holds bounds, not a second live stack pointer. The guest TEB points to
the guest PEB and TLS vector. Preserve the same external process and
thread IDs. Synchronize last error across the service boundary where the
Windows API requires it.

Set native SP to a 16-byte boundary. For each guest function invocation
reserve a guest return slot and 32 bytes of home space, with RSP modulo
16 equal to 8 at entry. Return to a guest continuation recognized by the
translator. Do not place an ARM64 return PC on the guest stack. Update
only the affected stack's limit when its guard moves. Route guest faults
using guest RIP and RSP, including faults during DLL initialization.

## From process creation to the first guest instruction

1. **Classify the EXE.** In loader `windows.rs::load_and_run_with_args_x86_64`
   inspect machine, optional header and subsystem. The proposed branch
   admits 0x8664 with magic 0x20b only when the runtime is present. Keep
   normal bounds, relocation and image protection checks. Leave 0xaa64
   on its native path.
2. **Prepare the address space.** Extend `load_pe_image_into_pd` with
   separate native bootstrap and guest mappings. Resolve the guest DLL
   closure above. `install_import_stub_page` currently selects native
   stubs at build time. An unresolved guest import must fail or enter a
   guest-compatible fallback. Keep native addresses out of the guest IAT.
3. **Build process and thread data.** Use `install_wxe_process_block`,
   `write_peb`, `write_teb` and `windows/tls.rs::install` with the selected
   profile. Reserve executable TLS slot zero when required. For each DLL
   in `init_order`, collect its TLS callbacks and then its DllMain.
   Append EXE TLS callbacks and the EXE entry. `windows/ldr.rs::install`
   should describe only guest-visible modules in the guest loader list.
4. **Select the native entry.** Today `windows/pe_arm64.rs::first_thread`
   finds native ntdll's WxeProcessStart and WxeProcessExit and stores
   PEB, exit address and startup list on the native stack. For translation
   select an ARM64 bootstrap with a checked descriptor containing the
   guest TEB, PEB, stack bounds, entry and ordered guest calls. Keep the
   ordinary native initialization list separate. The 24-byte records in
   `windows/tls/start_arm64.rs::push_start` are data. The x86 startup
   sequence built by `windows/tls/start_x86.rs::attach` is machine code.
5. **Publish the thread.** Retain `spawn_blocked_windows`, identity and
   handle setup, `try_store_pending_program` and `start_windows_process`
   in the existing order. The pending entry and SP must be native.
   Preserve creation in the suspended state. In `loader.rs`,
   `user_thread_trampoline` takes the pending entry, obtains X0, X30
   and X18 from service `arm64.rs::start_registers`, then calls
   `jump_to_user_mode`.
6. **Enter translated execution.** Native startup in
   `libs/libwxecore/arm64/start.c::wxe_process_start` uses
   `start.h::wxe_attach` to call native functions directly. Never pass it
   guest callback addresses. The proposed bootstrap initializes emulated
   registers and GS, then starts the translator at the first guest TLS
   callback, DLL entry or EXE entry in list order. For attach calls set
   guest RCX to the module base, EDX to DLL_PROCESS_ATTACH and R8 to
   zero. Stop on a false DllMain result with STATUS_DLL_INIT_FAILED.
   Only after successful initialization does the EXE receive control.

Acceptance requires simultaneous native and translated launches with
different DLL roots, independent stack bounds and consistent processor
views. Trace the first guest PC separately from the EXE entry. Repeat
with a failing initializer, a wrong-machine DLL and a suspended child.
These are proposed checks. No executable or kernel change accompanies
this document.

## Second design — one guest DLL namespace and an import-free ARM64 bootstrap

Keep the first design above for comparison. In this alternative the
kernel maps a self-contained native program alongside the guest image.
It contains the translator, the startup loop and the host service table.
No ARM64 ntdll, CRT or other native DLL participates in process startup.
AMD64 DLLs still follow the guest lookup and initialization rules above.
This is a proposal. It adds no service numbers or running loader.

### Ownership and entry

* The kernel validates the bootstrap as an independent ARM64 image.
  Check the final linked artifact for imports, TLS initializers, relocation
  requirements and compiler helpers. An empty source dependency list does
  not prove an import-free binary. Reserve its address ranges before mapping
  guest modules. Keep it out of the guest PEB loader list.
* Adapt the existing `windows.rs::load_pe_image_into_pd` and
  `windows/tls.rs::install` paths to produce the guest image, DLLs, TLS,
  PEB, TEB and a read-only list of initialization records. The native
  startup loop consumes those records as guest addresses. It never uses
  `wxe_attach` to call them directly. Keep dynamic loading under the same
  guest resolution policy to avoid two competing module inventories.
* Replace `pe_arm64.rs::first_thread` for translated launches with a
  pending native bootstrap entry and a private native stack. Pass a
  descriptor to that entry. The current `arm64.rs::start_registers`
  obtains the first argument and link from the stack. Supply a native
  termination landing point and keep the guest entry in the descriptor.
* Use one guest TEB per thread. X18 and emulated GS base both identify
  it. StackBase, StackLimit and DeallocationStack describe the guest
  stack only. Store the native reservation, guard, saved SP, recovery
  stack, execution phase, stop request and guest register checkpoint
  outside the TEB. The kernel must retain authoritative native bounds
  independently of user-writable data. Do not infer native SP from GS.
* Only Windows-facing operations update guest LastError. The private
  native service interface returns explicit status. This avoids
  synchronizing two error slots and prevents a diagnostic or allocator
  operation from changing a successful guest call's last error.

### Fault and stop delivery

In `faults.rs` classify by the saved native PC, fault address, thread
phase and current stack bounds. The kernel must have a registered
native recovery entry and an independently usable recovery stack before
the first guest instruction. Preserve a minimal fault record and resume
at that native entry. A fault in a translated block needs a precise guest
PC and a recoverable register checkpoint. Only then construct the AMD64
exception record and CONTEXT and enter the guest dispatcher through
translation. Distinguish guest stack growth from native stack exhaustion.
A failure inside the bootstrap, an unknown block or a nested failure in
recovery terminates with diagnostics instead of fabricating a guest fault.

A suspend request in `threads.rs::suspend` sets a pending flag and wakes a
blocked worker. A translated block boundary or interruptible host call
publishes a coherent guest checkpoint and acknowledges the stop. Park
without holding loader or cache locks. Handle a request between checking
the flag and sleeping with an expected-value wait. Bound the latency of
long blocks and report a timeout when a safe stop cannot be reached.
An arbitrary suspended ARM64 frame does not supply guest CONTEXT.
Keep context editing and debugger exception delivery unavailable until
the corresponding guest operations are implemented.

Exceptions of the program itself go to its x64 dispatcher (service 0x2002 of
the translator, `faults/translated.rs`). `faults64.exe`, a test that also runs
on x86-64, passes with two differences that stay for now:

- No ARM64 processor we use can trap in floating-point code. An unmasked SSE or
  x87 exception never arrives; the result is the masked one.
- The upper eight bits of an address are ignored, as programs for Linux and
  Android need it. An x86-64 program that sets only these gets no fault, other
  addresses with wrong upper bits fail as on x86-64.

### Thread lifetime

For a child thread allocate its guest TEB, TLS vector and stack, then
the private native record and stack. Create a blocked native worker at
the same bootstrap, publish its identity and initial guest state, and
honor CREATE_SUSPENDED before any callback. On first resume run guest
thread-attach notifications in loader order and enter the guest start
routine with a translated return continuation. On normal exit perform
guest detach notifications and TLS cleanup, publish the guest exit code
and signal waiters. The reaper releases native stack storage only after
the worker has stopped executing. A failed initialization must unwind
only completed steps. Forced termination cannot rely on user callbacks.

### Which table operations require a native SVC?

The table below gives the minimum host boundary for this design. A row
marked direct needs kernel participation, possibly through an existing
native primitive. It does not imply a dedicated new syscall per name.
Keep it separate from the translated Windows service frame described in
[translated-services.md](translated-services.md).

| Operation | Boundary | Contract and limitation |
| --- | --- | --- |
| allocate | Direct for reservations | Obtain aligned address ranges and committed pages. Suballocate small objects locally. Account for both stacks and include release in the lifetime contract. |
| map | Direct | Map an authorized backing object, validate offsets and lengths, return the actual range and provide a matching unmap operation. |
| protect | Direct | Change page permissions under the process memory policy. Synchronize guest mapping changes with translation invalidation. |
| clear | Local for zero fill | Clear owned writable memory locally. If clear means instruction-cache synchronization, make that a distinct operation with a documented visibility guarantee. |
| map_code | Direct for executable mappings | Require platform-controlled publication, no simultaneously writable and executable view, and instruction-cache synchronization before another worker can enter the code. Retire a mapping only after its readers leave. |
| wait | Direct when blocking | Compare a word and park atomically with a deadline. Report value changes, timeout and interruption distinctly. |
| wake | Direct for parked workers | Wake the requested number of waiters on the same process-local key. A local fast path is sufficient when no worker is parked. |
| thread | Direct | Create blocked workers at the designated native entry, implement stop notification and exit, and preserve guest identity and completion status. |
| time | Local when supported | Read a coherent monotonic shared clock with its frequency. Use a native query when that clock is unavailable or the caller needs a different time domain. |
| log | Direct for output | Format locally and pass a bounded message to the diagnostic sink. Recovery must not depend on allocation or a guest DLL. |
| fail | Direct for final exit | Record the original fault and exit through a non-returning host operation even if the guest stack is unusable. |

### AMD64 DLL set for the eight console probes

Scope is the direct-entry fixtures in [translated-tests.md](translated-tests.md)
with explicit kernel32 imports, no CRT startup and no shell argument parser.
The private test DLL exports its own function and DllMain. Build that PE
separately with an AMD64 target and no default libraries. The table traces
the WXE routes, including dependencies the application never names.

| Probe | AMD64 path | First issue with translated dispatch |
| --- | --- | --- |
| Output | kernel32 → kernelbase.GetStdHandle, then wxegdi.WxeDispatchWrite and WxeDispatchExit | Standard handle is a local stub. Exit and write need the runtime already mapped. |
| File | kernel32 → kernelbase.CreateFileW and wxegdi.WxeDispatchRead/Write/Close, kernel32.DeleteFileW | 0x0106 and 0x029a pass the filter. Check the guest stack for trailing arguments. |
| Arguments | kernel32 → kernelbase.GetCommandLineW | Local pointer read. Populate the AMD64 command line before entry. |
| Environment | kernel32.GetEnvironmentVariableW | 0x0221 passes the filter. |
| TLS | Loader, AMD64 ntdll and the fixture TLS directory | No extra DLL for static TLS. The loader must enter the callback with guest GS and the guest stack. |
| Private DLL | kernel32 → kernelbase → wxegdi.WxeLockedLoadW/WxeLockedFree, plus the test DLL | GetProcAddress uses 0x0102. DllMain needs a guest continuation. |
| Handled fault | ntdll → wxegdi.KiUserExceptionDispatcher, __C_specific_handler and RtlUnwindEx | Guest exception entry, context and continuation require separate handling. Bind the C handler via ntdll for this fixture. |
| Threads | kernel32 → kernelbase.CreateThread, wxegdi.WaitForSingleObject and kernelbase.GetExitCodeThread | The msvcrt.asm leaf requests 0x027a. It is embedded in the DLL. Status 0x027c passes. |

**Build inventory.** Paths below are relative to `libs/libwxecore`.
The four core images alone do not satisfy the existing runtime's imports.
An AMD64 wxegdi.dll in the local ARM64 build cache gave the following
direct dependency set with `llvm-readobj --coff-imports`. Recheck every
new build before packaging, including forwarded exports and cycles.

| AMD64 files | Producer on the x86-64 path | ARM64 builder gap |
| --- | --- | --- |
| ntdll.dll, kernel32.dll, kernelbase.dll | build.rs generates routes and assembles msvcrt.bin. src/rootfs.rs calls src/wxedll.rs build_profile_dll at installation, including cmdroutes for ntdll. | Expose the AMD64 PE emitter as an offline host step with the same route precedence, seeds and leaf records. |
| wxegdi.dll | build.rs links Win64 C objects, exception64.asm and proxy64.asm with lld-link. It directly imports kernel32 and ntdll plus all eight files below. | Select the x64 objects independently of the native target. Keep the import libraries and the exception entries. |
| user32.dll, gdi32.dll, comdlg32.dll, ole32.dll, ucrtbase.dll | Same profile emitter with DLL and UI routes. | Generate even for a console program while wxegdi imports them. Check for additional resolved forwarders. |
| api-ms-win-crt-locale-l1-1-0.dll, secur32.dll, oleaut32.dll | build.rs links locale.dll, secur32.dll and oleaut32.dll. rootfs.rs gives locale its API-set name. | Stage under those Windows names. The cached first two import kernel32 and the third imports ucrtbase. |

The ARM64 host has clang, NASM, lld-link and llvm-readobj. These can
produce or inspect AMD64 objects without executing guest code. The normal
build.rs returns after routes, the type library and LZX for an aarch64
target. The native scripts/arm64/build-wxe-user.py at repository root
targets ARM64. Neither path stages this separate AMD64 directory today.
A cached x64 image is evidence of its imports only. Before accepting a
package, verify machine 0x8664, resolve all import names from the guest
set, and run each probe with the native System32 kept separate.

**Service filter.** At `b8a32bca7`, kernel/src/syscall/windows/arm64/translated.rs
rejects 0x0013 (continue), 0x0014 (raise), 0x0319 (stack guard), 0x027a
(thread creation) and the entire 0x1000–0x1fff library range. The last
range matters even for ntdll exports implemented by wxegdi. The emitter
numbers them by import slot. A direct PE forwarder is different from
that service path. Also rejected are 0x0318 modes 0, 3, 5 and 6 and 0x0325
operation 5. Neither context editing nor debugger control is required
by the eight normal paths. A filter pass alone does not verify callback
delivery, stack growth or process exit.

### Trade-offs and acceptance criteria

One DLL namespace removes mixed-machine export lookup. Sharing the TEB
also means native libraries cannot assume ARM64 TEB stack fields, TLS,
unwinding or exception handlers. Audit generated stack probes, allocation,
compiler intrinsics, C++ startup and unwinding in the final bootstrap.
Guest and translator still share an address space. A private user-space
record does not establish a protection boundary. Kernel ownership of
scheduling state, validated memory operations and fault routing remains
necessary. A single native recovery entry also creates a dependency on
precise guest-state reconstruction at each faultable instruction.

Prefer this design for a first console prototype only after an import
inspection and a successful native bootstrap return test. Then verify
guest TLS order, LastError preservation across a host allocation, distinct
stack guards, a handled guest fault, worker stop during wait, suspended
creation and cleanup on failed attach. Compare a native ARM64 control
process concurrently. Retain the two-TEB alternative if the native runtime
cannot operate without Windows ARM64 TLS or unwinding.

### Decided for the first version

The second design is the one to build. These points are fixed:

* **Fault delivery stays in the Windows layer.** The translator runs on
  Linux with ordinary signals, so LXE needs no entry of its own.
  `faults/arm64.rs::dispatch` uses the registered entry and the recovery
  stack instead of the export of ntdll and the stack of the program.
* **Native ARM64 programs and x86-64 keep their path.** Changes of shared
  loader code are commits of their own, moves apart from new behavior.
* **No loops.** A fault while the entry already runs, or a recovery stack
  that is too small, ends the process with a clear message.
* **Memory of the translator.** VirtualFree, VirtualProtect and
  UnmapViewOfFile refuse it. VirtualQuery shows it as occupied. The module
  list and Toolhelp do not show it. It avoids addresses that programs
  without relocations need.
* **Origin.** The native program comes only from the system folder and is
  checked like every other system file. Without it the start of an AMD64
  program still fails with error 216.
* **Registration.** The kernel accepts the entry once, and only from this
  native program. This prevents mistakes. It is no security boundary, as
  everything runs in one process.
* **Guard page of the guest stack** (0x319 and stack growth): measured at
  the RSP of the guest, never at the native SP.
* **Threads (2b)** begin in the translator: it brings the ARM64 stack along,
  with its argument and first instruction, and the kernel checks that this
  instruction belongs to the translator. The thread of the program starts at
  the stub of the runtime as on x86-64. The block with the ARM64 stack is
  freed right before the thread ends, see `libs/libx86run/windows/threads.c`.
* **Stopping and ending single threads** goes through `x86_stop`. Until
  then 0x318 refuses modes 0 and 3 for translated programs. Service 0x0002
  only ends the calling thread. If it ever ends others, the same rule holds.

Before the first foreign program: executable views of sections, one
translator shared by all processes, a search of the generated code for X18
and `svc`, and stopping and ending of threads.
