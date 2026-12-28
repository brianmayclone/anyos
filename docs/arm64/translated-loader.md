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
