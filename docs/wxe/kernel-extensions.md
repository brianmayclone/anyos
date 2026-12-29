# WXE Kernel Extensions

This document describes the kernel-side Windows compatibility layer planned
for `wxe`.

## ABI Personality

The thread ABI selects the loader and syscall dispatch path.

| Personality | Meaning |
| --- | --- |
| `AnyOs` | Native anyOS syscall ABI and loader behavior. |
| `LinuxX86_64` | Linux x86_64 syscall ABI, Linux path translation and Linux ELF64 startup. |
| `WindowsX86_64` | Windows x86_64 NT syscall ABI, Windows path translation, PE32+ startup and WXE DLL environment. |
| `WindowsI386` | [PE32 compatibility mode](pe32.md) with a 32-bit TEB, stack and runtime on x86-64. |

`SYS_WXE_SPAWN` selects the Windows personality from the PE header. Fork-style
inheritance is not a Windows primitive and must not reuse LXE `fork` semantics.
Later WXE process creation should be modeled through Windows process APIs
(`CreateProcessW`/`NtCreateUserProcess`) and use a fresh PE loader path.

Normal anyOS spawn and LXE spawn are unchanged. The Windows path is explicit so
native apps and Linux ABI processes never enter Windows syscall semantics by
accident.

## Syscall Entry and Dispatch

x86_64 `SYSCALL` still enters the common kernel syscall path. In
`syscall_dispatch_64`, the current thread personality selects the dispatcher:

- `AnyOs` goes to the normal anyOS syscall table.
- `LinuxX86_64` goes to `kernel/src/syscall/linux/`.
- `WindowsX86_64` and `WindowsI386` go to `kernel/src/syscall/windows/`.

The WXE syscall ABI is the Windows x64 `ntdll` convention:

| Register/source | Meaning |
| --- | --- |
| `RAX` / `EAX` | WXE NT service number |
| `R10` | arg1 copied from user `RCX` by the `ntdll` syscall stub |
| `RDX` | arg2 |
| `R8` | arg3 |
| `R9` | arg4 |
| user stack | arg5 and later, after the Windows x64 shadow space |
| return `RAX` | `NTSTATUS` or success payload, depending on service |

The WXE-owned `ntdll.dll` is the syscall ABI boundary. Windows syscall numbers
are not stable across Windows releases, so WXE must define an explicit syscall
profile for its own `ntdll.dll` and document that profile. Direct raw syscalls
from third-party binaries are not a Tier-0 compatibility contract.

Unsupported service numbers are logged on the serial console and return
`STATUS_NOT_IMPLEMENTED`:

```text
wxe nt: unsupported service <name>(<nr>) rip=<rip> args=<a1>,<a2>,<a3>,<a4>,...
```

The current WXE-owned NT service profile is:

| ID | Service | Current status |
| --- | --- | --- |
| `0x0001` | `NtTerminateProcess` | implemented for current process |
| `0x0002` | `NtTerminateThread` | implemented for current thread |
| `0x0003` | `NtClose` | implemented for std handles and fd-backed handles |
| `0x0004` | `NtReadFile` | implemented for fd-backed handles |
| `0x0005` | `NtWriteFile` | implemented for fd-backed handles |
| `0x0006` | `NtDelayExecution` | implemented for relative 100 ns intervals |
| `0x0007` | `NtQuerySystemTime` | implemented as Windows FILETIME |
| `0x0008` | `NtQueryPerformanceCounter` | implemented as uptime-ms with 1 kHz frequency |
| `0x0009` | `NtAllocateVirtualMemory` | implemented with anonymous page mappings |
| `0x000a` | `NtFreeVirtualMemory` | implemented for anonymous mappings |
| `0x000b` | `NtProtectVirtualMemory` | validates pointers; protection change is a no-op for now |
| `0x000c` | `NtQueryInformationProcess` | implemented for class 0 basic info |
| `0x000d` | `NtQueryInformationThread` | implemented for class 0 basic info |
| `0x000e` | `NtCreateFile` | implemented for WXE DOS/NT paths backed by anyOS fd handles |
| `0x000f` | `NtOpenFile` | implemented for WXE DOS/NT paths backed by anyOS fd handles |
| `0x0010` | `NtQueryInformationFile` | implemented for FileStandardInformation |
| `0x0100`-`0x010a` | WXE private Win32 helper calls | module/export lookup and first Win32 file helpers used by generated DLLs |

These IDs are also written by `wxe init` to `/System/var/wxe/db/nt-services`
for the WXE DLL generator and import diagnostics.

WXE process startup maps a fixed per-process block containing a minimal TEB,
PEB, `RTL_USER_PROCESS_PARAMETERS`, ANSI/UTF-16 command lines and ANSI/UTF-16
environment blocks. The kernel also keeps a page-directory keyed WXE process
registry for loaded-module handles and `GetProcAddress` export resolution.

## Kernel Module Layout

All files are in `kernel/src/syscall/windows/`. The first lines of each file say
what it does and where its limits are.

| Task | Files |
| --- | --- |
| Service numbers, dispatch, process records | `mod.rs`. It also still holds virtual memory, module lookup, opening files, process queries and the start of child processes |
| Handles and waiting | `handles.rs`, `waits.rs`, `event.rs`, `job_names.rs`, `atoms.rs` |
| Files | `files.rs`, `overlapped.rs`, `rename.rs`, `object_path.rs`, `sharing.rs`, `sharing_ranges.rs` |
| Pipes | `named_pipe.rs`, `pipe_files.rs`, `pipe_handles.rs` |
| Memory | `sections.rs`, `small_heap.rs`, `remote.rs`, `frees.rs` |
| Threads and processes | `threads.rs`, `priority.rs`, `toolhelp.rs`, `background.rs`, `power.rs` |
| Exceptions and debugging | `faults.rs`, `access32.rs`, `debugger.rs` |
| Libraries of a running program | `library.rs`, `resources.rs`, `unload32.rs`, `appv.rs`, `atl.rs` |
| Rights | `security.rs`, `object_security.rs`, `restrict.rs`, `protection.rs`, `secrets.rs` |
| Registry | `registry.rs`, `registry_watch.rs`, `hives/` |
| Services, COM and RPC | `services.rs`, `activation.rs`, `rpc.rs` |
| Console and C runtime | `console.rs`, `console_events.rs`, `crt.rs`, `codepage.rs` |
| Windows | `ui.rs`, `ui/` |
| Network, opening documents | `net.rs`, `open_file.rs` |
| Processor and time | `processor_x86.rs`, `shared_data.rs` |
| Diagnosis in the verbose log | `trace.rs`, `durations.rs`, `samples.rs`, `stalls.rs` |

## Initial NT Service Surface

Tier 0 should cover PE loader startup and small console CRT programs:

- Process basics:
  - `NtTerminateProcess`
  - `NtTerminateThread`
  - `NtQueryInformationProcess`
  - `NtQueryInformationThread`
  - `NtWaitForSingleObject`
  - `NtDelayExecution`
- File and console I/O:
  - `NtCreateFile`
  - `NtOpenFile`
  - `NtReadFile`
  - `NtWriteFile`
  - `NtClose`
  - `NtQueryInformationFile`
  - `NtSetInformationFile`
  - `NtFlushBuffersFile`
- Memory:
  - `NtAllocateVirtualMemory`
  - `NtFreeVirtualMemory`
  - `NtProtectVirtualMemory`
  - `NtQueryVirtualMemory`
  - `NtCreateSection`
  - `NtMapViewOfSection`
  - `NtUnmapViewOfSection`
- Time and system data:
  - `NtQuerySystemTime`
  - `NtQueryPerformanceCounter`
  - `NtQuerySystemInformation` for the narrow classes used by CRT startup
- Synchronization:
  - `NtCreateEvent`
  - `NtSetEvent`
  - `NtResetEvent`
  - `NtWaitForMultipleObjects` as soon as console runtimes need it
- Object/query helpers:
  - `NtQueryObject`
  - `NtDuplicateObject`

Each handler returns Windows `NTSTATUS` values. User-mode WXE DLLs are
responsible for mapping NTSTATUS to Win32 `GetLastError()` codes.

## PE Loading

The WXE loader lives in `kernel/src/task/loader/windows.rs`.

Supported first-slice inputs:

- PE32+ x86_64 executable images (`Machine = AMD64`, optional header magic
  `0x20b`).
- PE32 i386 executables with optional header magic `0x10b` and a compatible
  load address or HIGHLOW relocations.
- Console and GUI subsystem headers. Each API still needs runtime support.
- Images with normal section tables, import tables, base relocations and
  optional TLS callbacks.
- ASLR-capable and fixed-image binaries where the preferred base is available.

Rejected first-slice inputs:

- DLLs as process entry points.
- ARM/ARM64 Windows images.
- Kernel drivers.
- Images with inconsistent machine and optional header types.

The loader must:

1. Validate DOS, PE and optional headers.
2. Reserve `SizeOfImage` in the process address space.
3. Map headers and sections with correct executable/writable/NX flags.
4. Apply `.reloc` base relocations when loaded away from `ImageBase`.
5. Build a PEB, TEB and process parameters block.
6. Install a WXE `ntdll.dll` and resolve imports recursively.
7. Run TLS callbacks in Windows order.
8. Enter `ntdll!LdrInitializeThunk` or an equivalent WXE loader thunk that
   calls the program entry with Windows x64 stack alignment and shadow space.

## PEB, TEB and Startup State

Console programs and CRTs expect Windows process structures to exist even when
they never call raw NT services directly.

Tier 0 must provide:

- TEB pointer through `GS`.
- PEB pointer reachable from the TEB.
- Process parameters:
  - image path
  - command line as UTF-16
  - current directory
  - environment block as UTF-16 `KEY=VALUE\0...\0\0`
  - standard handles
- Loader data list entries for the main executable and loaded WXE DLLs.
- Thread-local storage slots required by PE TLS and CRT startup.

The scheduler already stores Linux FS base for LXE. WXE should add Windows GS
base state separately so Linux TLS handling is not reused or regressed.

## Windows Path Translation

WXE supports three path syntaxes:

| Windows input | Meaning |
| --- | --- |
| `C:\path\file.txt` | DOS drive path under configured `C:` root |
| `C:relative\file.txt` | relative to `C:`'s current directory |
| `\path\file.txt` | rooted path on the current drive |
| `\\?\C:\path` | normalized extended DOS path |
| `\??\C:\path` | NT object-manager DOS-device path |

Default drive mappings:

| Drive/object | anyOS path |
| --- | --- |
| `C:` | `/System/var/wxe/drive_c` |
| `C:\Windows\System32` | `/System/var/wxe/drive_c/Windows/System32` |
| `NUL` | discard/read-empty device |
| `CONIN$` | process console input |
| `CONOUT$` | process console output |

Host-root drives such as `Z:` must be opt-in because they weaken the WXE
sandbox boundary.

Path lookup should be case-insensitive inside WXE even when the backing
filesystem is case-sensitive. The first implementation can do component-wise
case folding during path resolution; it must not globally change anyOS VFS
semantics.

## HANDLE Model

Windows `HANDLE`s are not POSIX file descriptors. WXE should maintain a
per-process handle table that can wrap anyOS objects:

- files and directories
- console input/output
- anonymous pipes
- section objects
- events/timers
- process and thread handles

The handle table should live beside, not inside, LXE's Linux fd behavior. Some
low-level storage can be shared with the kernel fd/object primitives, but the
observable semantics must remain Windows-shaped: invalid handle values,
inheritability, close behavior and waitability differ from POSIX fds.

## The shared system page

Every Windows program, 32 and 64 bit, can read the page at `0x7ffe0000`
(`KUSER_SHARED_DATA`). Programs made with Go do so before anything else.
`shared_data.rs` holds the time since the start, the system time, the tick
count, the version and folder of Windows and what the processor can do.
Features such as AVX appear only if the kernel also saves their registers.

- All programs see the same page, and none can write it. `VirtualProtect`,
  `VirtualFree` and `WriteProcessMemory` refuse it.
- Idle processors have no timer. So every processor updates the time from its
  timer and when it stops being idle, at most once in a millisecond, and only
  while a Windows program runs. Nobody waits: whoever comes second goes on.

Tests: `tests/compat/windows_shared_data.c` and the kernel tests
`windows_shared_data` and `windows_shared_data_writers`.

### AVX feature reporting

Compile [windows_vector_features.c](../../tests/compat/windows_vector_features.c)
with i686 and x86_64 MinGW GCC using `-Os -static` without enabling AVX
globally. After `wxe setup`, use `wxe run` for both executables in each guest.
The test compares feature bytes 17, 39, 40 and 41 and the corresponding
`IsProcessorFeaturePresent` results against guest CPUID and XCR0 (#1948).
The API reads the same bytes. Only the CPU checks are independent.

On 29 December 2026 three offline guests used clean 0.6.8375
(`6fe6ecbe7f40`) and identical test files.

| QEMU CPU | OSXSAVE | XCR0 low word | AVX, AVX2, AVX512F | PE32 and PE32+ |
| --- | --- | --- | --- | --- |
| `host` | Yes | `0xe7` | All reported | All three paths passed, exit 0 |
| `host,-avx512f` | Yes | `0x7` | AVX and AVX2 | AVX and AVX2 passed, AVX-512F skipped, exit 0 |
| `host,-avx,-avx2,-avx512f,-xsave` | No | Not read | All absent | Vector code skipped, exit 0 |

When OSXSAVE is absent, the printed zero for XCR0 is the initial value.
Each advertised path doubles a separate set of values and checks every
result. AVX uses `vaddps` on eight floats. AVX2 and AVX-512F use
`vpaddd` on eight and sixteen 32-bit integers respectively. An incorrect
result gives exit 6, 7 or 8 in that order. The default run checks arithmetic only.

### Vector registers across thread switches

Pass `switch` to the same executable in a guest with one vCPU and AVX.
After the arithmetic checks two threads each load a distinct pattern
into register 0 and increment a shared counter. Neither can finish a
round before both have loaded the register. One vCPU forces a switch
between the first load and its readback. The assembly block contains
no calls. The test checks each lane after every round.

Two additional offline boots on the same clean base used identical
executables. Both PE32 and PE32+ completed eight rounds with ZMM0
on `host` and eight with YMM0 on `host,-avx512f`. All four exited 0.
Desktop pauses of 697 and 482 ms respectively preceded the first
program in each guest.

A second pair of offline boots used the extended probe on the same
base. With AVX-512F, both programs also loaded a different 16-bit K5
mask per thread and round. PE32+ additionally loaded ZMM29 with the
bitwise complement of the ZMM0 pattern. The probe checked these values
across the same barrier in all eight rounds. Both programs passed, as
did the YMM0 controls with AVX-512F disabled. The guest with AVX-512F
logged a 435 ms desktop pause before the first launch.

Exit 9 indicates an unsuitable CPU count and 15 means AVX is absent.
Pattern mismatches give exit 12 for YMM0 or ZMM0, 16 for K5 and 17 for
ZMM29. Codes 10, 11 and 13 cover thread creation, synchronization and
completion failures. The probe does not measure the number of switches
or test migration between CPUs, K5 bits above bit 15 or application
behavior.

## Memory Layout

WXE uses the same kernel VM infrastructure as anyOS and LXE, but with Windows
process layout rules:

| Region | Policy |
| --- | --- |
| Main image | preferred `ImageBase` when possible, relocated otherwise |
| WXE DLLs | deterministic high user range with ASLR offset |
| Heap/VirtualAlloc | VMA-backed, page-granular, Windows allocation/protect flags |
| Stack | 8 MiB initial stack with guard page, Windows x64 shadow-space entry |
| PEB/TEB | fixed or loader-chosen low canonical user mappings, read/write user |

Do not reuse LXE's ELF `PT_INTERP`, auxv, Linux rootfs or Linux FS-base paths.
WXE has its own PE import graph, PEB/TEB state and GS-base handling.

## Spawn and Exec

Planned native syscall:

```text
SYS_WXE_SPAWN(path_ptr, args_ptr, service) -> tid or u32::MAX
```

With `service` = 1 root starts a service or a task of the machine. The program
then runs as the account of approved installations (900) and not as root.
Without that account the call fails.

### What a service and root share

An installation that root starts and its service have different accounts, 0 and
900. On Windows both are administrators and find each other. In WXE this holds:

- Mutexes, events, semaphores and jobs with a name that starts with `Global\`
  are common to both, and so are named pipes. Names without that prefix are
  not. Shared memory is only if its creator chose who may use it, with an
  access list or with one that names no limits. Memory of a file never is, and
  no view of such memory can run code.
- The access list decides. The other side counts as an administrator, not as the
  owner. Without a list administrators have access.
- A sandbox of either account, a thread that acts for a user and all other
  accounts stay outside. Their names are separate.
- If root calls the service through RPC, `RpcImpersonateClient` succeeds and the
  token of the thread names root. The thread gets no right of root and keeps
  those of the service. If the caller is a sandbox of root, the thread also
  lacks those of the service until it reverts, and the token is only good for
  identification. The service may use the token of root after the call too.
- While it answers a call of an ordinary user, the service may open the program
  that called with `PROCESS_QUERY_INFORMATION` and `PROCESS_VM_READ`. The handle
  has only these rights, also if the service asked to write as well. Every use
  checks that a call of that program is still open. After it only waiting and
  name, times and limits are left, also for copies and in other processes.
  Programs of root cannot be read.
- Whoever the service calls sees the account of the service, also while its
  thread names root. This holds for RPC, COM and pipes.
- The service may wait for the end of any Windows program and see its name,
  times and limits. A handle opened with `SYNCHRONIZE` or
  `PROCESS_QUERY_INFORMATION` has only these rights, also if the program asked for more
  to query. The kernel log notes this once. The command line, environment,
  folder, modules and memory of the other program stay closed. All other rights
  are refused.
- What root closes for others in `Windows`, `Program Files` or `ProgramData`
  then belongs to the account of installations. Files closed before this version
  move to it once, at the first start. `wxe repair` lets the next start do it
  again.
- While the service answers a call, a thread of a 64-bit service may also take the
  token of the program that called (`SetThreadToken`, `ImpersonateLoggedOnUser`).
  It then has the rights of that call, for root only the name: if a sandbox
  called, the token of another program of its user gives no more. At the end of
  the call the thread loses them, also if it is another one than the one that
  answers. Without a call of that user it is refused, and also if several calls
  with different limits are open and the thread answers none of them. No program
  can be started with such a token.
- `ImpersonateNamedPipeClient` fails for a client that is root.

So a service of an approved installation can reach signals and pipes of Windows
programs that root runs, if their access list lets administrators in.

`path_ptr` may be an anyOS path or a Windows path. The userland `wxe` tool
normalizes common command forms before calling the syscall, but the kernel
loader still validates all inputs.

Process creation from inside Windows code should later be implemented through
`CreateProcessW`/`NtCreateUserProcess`, not by exposing LXE-style `fork`.

## Isolation Rules

- WXE code must not add Windows special cases to `kernel/src/syscall/linux/`.
- LXE path state, Linux rootfs and Linux FS base must remain Linux-only.
- WXE DLL loading must not use anyOS ELF `SYS_DLL_LOAD`.
- WXE errors must be `NTSTATUS` in kernel and Win32 errors in user-mode DLLs.
- GUI subsystem binaries must fail before any user code runs in Tier 0.
