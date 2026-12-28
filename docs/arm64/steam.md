# Steam and Intel games on ARM64

Design for review, based on anyOS revision `44b57a8c1`. No translator has been
integrated or tested here. The first decision is whether a small user-mode
experiment with FEX is worth pursuing. The first deliverable would be a
repository-owned Intel program printing a known result on ARM64. Running the
Steam client and running a game are separate milestones.

## Decision and prerequisites

Use the [ARM64 plan](plan.md#4-windows-programs-for-x86-and-x64) as the
starting point. Evaluate one instruction translator behind a proposed
`libs/libx86run` interface, with two operating system adapters. Start with
WXE x64, then PE32, then the separate LXE path. Native ARM64 applications
stay on their current path. A Windows game launched by a Linux client would
also need a launch and process integration layer. Defer that combination
until each client can start a same-platform child.

The plan lists FEX as MIT and Box64 as an alternative. The local review
uses FEX 2612.1 at `89de358992ff7d14a789010f320d067866d9697d` (see
the local SHA256SUMS for component revisions). Keep answers to these
questions with the build recipe.

1. Can the CPU core run as a library in an anyOS user process with our own
   memory, thread, call and fault handlers? Inventory dependencies on Linux
   signals, virtual memory, timers, executable mappings and host libraries.
   Check the availability of both x86 modes and precise guest state on exit.
2. Which licences cover the core, generated tables, submodules, build tools
   and linked runtime libraries? Record each version, licence file, required
   notices, redistribution conditions and any local patches. Review optional
   components separately. Exclude GPL-only dependencies under the project
   policy. Require review of any unresolved dependency before distribution.
3. What host instructions and page sizes are required? Check the baseline
   ARM64 CPU and the target hardware separately. Record unsupported features
   and whether an existing anyOS user API supplies each host operation.

Evaluate **FEXCore alone**. Leave the Linux frontend, command-line launcher,
guest root filesystem and Linux syscall handling outside the proposed
library. WXE and LXE already own different process environments. Require a
minimal link test with a list of undefined symbols and an inventory of
runtime calls. Identify which dependencies the core can omit, which need
an anyOS adapter and which would require new host services. Record the
licence of each retained component, including code generators and their
outputs. The existing plan's project-level licence entry cannot settle this.

### Local archive review

The root CMake file enters both FEXCore and Source. In
`FEXCore/Source/CMakeLists.txt`, the static library uses an object target
and FEXCore_Base. Inspect fmt, xxHash, FEXHeaderUtils, CodeEmitter,
cephes_128bit and unordered_dense first. Check conditional dependencies
such as VIXL, Zydis, dl and atomic against the actual target configuration.
A separate static target alone does not establish a standalone link.
The local integration team reports a standalone Linux host caller running
x64 and i386 arithmetic without the Linux frontend. This smoke test leaves
the anyOS callbacks, fault handling and application compatibility open.

The following inventory records the top-level notices in the supplied
archives. It does not cover every bundled file or determine which objects
will enter a final binary.

| Archive | Notice file | Observed notice |
| --- | --- | --- |
| FEX | LICENSE | MIT |
| cpp-optparse, unordered_dense, Zydis | LICENSE in each | MIT |
| fmt | LICENSE | MIT terms |
| VIXL | LICENCE | Three-clause BSD terms |
| jemalloc_glibc | COPYING | Two-clause BSD default with file-specific exceptions |
| xxHash | LICENSE | BSD-2-Clause for the library |
| range-v3 | LICENSE.txt | Boost 1.0, libc++ (Illinois/NCSA or MIT), Elements of Programming and SGI STL notices |
| rpmalloc | LICENSE | Permission to use, copy, modify and distribute (ISC wording) |
| Vulkan-Headers | LICENSE.md | Apache-2.0 or MIT according to file |
| drm-headers | Individual headers | Mixed notices, including MIT and GPL-2.0 variants with Linux-syscall-note |

### Core dependencies in the source tree

* `FEXCore/Source/CMakeLists.txt` links FEXCore_Base to fmt, xxHash,
  FEXHeaderUtils, CodeEmitter and cephes_128bit. The core also uses
  unordered_dense. CodeCache.cpp includes xxhash.h. CodeEmitter is an
  interface target with an MIT notice in CodeEmitter/Emitter.h. Retain
  the FEX MIT notice and check individual utility headers.
* F80Fallbacks.h uses Common/SoftFloat.h, which includes cephes_128bit.h
  and SoftFloat-3e headers. `External/cephes/CMakeLists.txt` builds
  cephes_128bit from the bundled 128bit sources and links softfloat_3e.
  The two Cephes names refer to one source package and its target.
  `External/cephes/LICENSE` describes BSD permission and reproduces
  correspondence allowing modification. It gives no precise BSD variant.
  Keep that evidence for review. The SoftFloat 3e notice in
  `src/extF80_add.c` carries three-clause BSD terms.
* VIXL links for the simulator or disassembler. Zydis depends on
  ENABLE_ZYDIS. The build also selects dl outside MinGW, synchronization
  on MinGW, mincore for MinGW ARM64EC and atomic for GCC.
* Source/Common links range-v3 and cpp-optparse. The LinuxEmulation
  CMake file adds drm-headers. None is a direct FEXCore_Base dependency.
  Check the final link and generated headers before freezing this list.

### Release review of x87 arithmetic

Keep extended register storage even if a program loads a control word
requesting 24 or 53 significant bits. In FEX 2612.1, under
`FEXCore/Source/Interface/Core`, `OpcodeDispatcher/X87.cpp` 631–637 stores
the new FCW. In `Interpreter/Fallbacks/F80Fallbacks.h` 12–28, bits 9–8
select SoftFloat precision 32, 64 or 80 for PC values 00, 10 or 11.
These select 24, 53 or 64 significant bits. Value 01 is reserved.
Rounding direction comes from bits 11–10. Square root and basic arithmetic
use that state (209–214 and 261–294). See also SoftFloat-3e's
`src/s_roundPackToExtF80.c`. Some operations explicitly force 80-bit
precision, including the sine and cosine handlers at 218–243.

The reduced path in `OpcodeDispatcher/X87F64.cpp` 48–56 ignores PC.
Binary64 arithmetic cannot guarantee the same results. With round-to-nearest
and PC=24, 1 + 2^-24 rounds to 1 in the selected x87 precision but remains
distinct in binary64. With PC=53, multiplying 2^1023 by 2 then dividing by
2 can retain a finite x87 result while binary64 overflows at the first
operation. Keep the intermediate on the x87 stack. Test both examples
with masked exceptions, compare the status word and extended result,
then change PC with populated registers. These are proposed tests.

### Cephes provenance and outstanding release checks

The ARM64 extended fallback calls below come from
`FEXCore/Source/Common/SoftFloat.h`. In F80Fallbacks.h, FYL2XP1 adds one
before invoking FYL2X and FSINCOS invokes both sine and cosine.

| x87 instructions | Helper and source line | Bundled C source |
| --- | --- | --- |
| FSCALE, F2XM1 | exp2l 350, 373 | exp2ll.c |
| FYL2X, FYL2XP1 | log2l 399 | log2ll.c |
| FPATAN | atan2l 422 | atanll.c |
| FPTAN | tanl 449 | tanll.c |
| FSIN, FCOS, FSINCOS | sinl 475 and cosl 501 | sinll.c |

Inventory under `External/cephes/src/128bit` from the bundled notices.
These identify source families. Exact upstream revisions and local edits
still require comparison before shipment.

| Files | Evidence |
| --- | --- |
| atanll.c, sinll.c, tanll.c | Stephen L. Moshier, Cephes 2.2, December 1990 |
| exp2ll.c, log2ll.c | Moshier, Cephes 2.2, January 1991 |
| floorll.c, polevll.c | Moshier, Cephes 2.2, July 1992 |
| mtherr.c | Moshier, Cephes 2.0, April 1987 |
| mconf.h | Moshier, Cephes 2.3, June 1995 |
| constll.c | SoftFloat-format constants, no individual origin notice found |
| Impl.cpp, ../../include/cephes_128bit.h | FEX namespace bridge to the C routines, no individual origin notices found |

Before distribution, verify the scope of the BSD correspondence for each
adapted file and the origin of the constants and bridge. Keep range-v3
outside the core inventory unless a selected target pulls it in. Its
LICENSE.txt also includes the separate Stepanov and McJones notice and
the Hewlett-Packard and Silicon Graphics notices under SGI STL. Match
the actual retained headers to the applicable notices before release.

### Windows adapter inventory

FEX 2612.1 contains ARM64EC and WOW64 adapters under Source/Windows.
Four headers under include carry LGPL-2.1-or-later notices (`wine/debug.h`,
`wine/unixlib.h`, `winnt.h` and `winternl.h`). Plan independent declarations
for anyOS. Keep these headers outside the proposed core.

The lists below compare call names in each Module.cpp and Common C/C++
sources and headers with Defs/ntdll.def and Defs/wow64.def. The comparison
uses llvm-readobj on ARM64 ntdll.dll built at 52880302b. It excludes CRT
names with ambiguous providers, local Native wrappers, inline TEB access
and pseudo-handles. Conditional paths are included. A name match does
not verify ABI or behavior. Indirect calls require a separate link review.
The WXE build has no wow64.dll.

#### ARM64EC/Module.cpp and ntdll.dll

Exported (2) — NtQueryInformationThread, NtTerminateProcess.

Missing (6) — NtGetContextThread, NtSuspendThread,
ProcessPendingCrossProcessEmulatorWork, RtlImageDirectoryEntryToData,
RtlLocateExtendedFeature, RtlWow64SuspendThread.

#### WOW64/Module.cpp and ntdll.dll

Exported (6) — NtAllocateVirtualMemory, NtContinue, NtQueryInformationThread,
NtRaiseException, NtTerminateProcess, RtlCaptureContext.

Missing (6) — NtGetContextThread, NtSuspendThread, RtlWow64GetCurrentCpuArea,
RtlWow64GetThreadContext, RtlWow64SetThreadContext, RtlWow64SuspendThread.

#### WOW64/Module.cpp and wow64.dll

Missing (2) — Wow64ProcessPendingCrossProcessItems, Wow64SystemServiceEx.

#### Common/ and ntdll.dll

Exported (18) — NtAllocateVirtualMemory, NtClose, NtCreateFile,
NtDelayExecution, NtFreeVirtualMemory, NtOpenFile, NtProtectVirtualMemory,
NtQueryInformationFile, NtQueryObject, NtQuerySystemInformation,
NtQuerySystemTime, NtReadFile, NtSetInformationFile, NtTerminateProcess,
NtTerminateThread, NtWriteFile, RtlInitUnicodeString, RtlNtStatusToDosError.

Missing (60) — LdrDisableThreadCalloutsForDll, LdrGetDllFullName,
LdrGetDllHandle, LdrGetProcedureAddress, NtAllocateVirtualMemoryEx,
NtCreateSection, NtCreateThreadEx, NtDuplicateObject, NtFlushInstructionCache,
NtGetCurrentProcessorNumber, NtLockFile, NtMapViewOfSection, NtOpenKeyEx,
NtQueryAttributesFile, NtQueryValueKey, NtQueryVirtualMemory,
NtSetInformationThread, NtUnlockFile, NtUnmapViewOfSection,
NtWaitForSingleObject, RtlAcquirePebLock, RtlAcquireSRWLockExclusive,
RtlAcquireSRWLockShared, RtlAllocateHeap, RtlClearBits,
RtlCreateUnicodeStringFromAsciiz, RtlDeleteCriticalSection,
RtlDosPathNameToNtPathName_U, RtlEnterCriticalSection, RtlFindClearBitsAndSet,
RtlFreeAnsiString, RtlFreeUnicodeString, RtlGetCurrentDirectory_U,
RtlImageDirectoryEntryToData, RtlImageNtHeader, RtlInitAnsiString,
RtlInitializeConditionVariable, RtlInitializeCriticalSection,
RtlInitializeSRWLock, RtlLeaveCriticalSection, RtlMultiByteToUnicodeN,
RtlMultiByteToUnicodeSize, RtlQueryPerformanceCounter,
RtlQueryPerformanceFrequency, RtlReleasePebLock, RtlReleaseSRWLockExclusive,
RtlReleaseSRWLockShared, RtlRunOnceExecuteOnce, RtlSleepConditionVariableSRW,
RtlTryAcquireSRWLockExclusive, RtlTryAcquireSRWLockShared,
RtlTryEnterCriticalSection, RtlUnicodeStringToAnsiString,
RtlUnicodeToMultiByteN, RtlUnicodeToMultiByteSize, RtlWaitOnAddress,
RtlWakeAddressAll, RtlWakeAddressSingle, RtlWakeAllConditionVariable,
RtlWakeConditionVariable.

No downloads are part of this design. Obtain specific approval for the file,
source and size before acquiring any dependency, runtime, client or game.
Keep third-party application files and user data outside the repository.
If the core depends on unavailable host services, report the smallest
missing interface for separate review before any kernel work. Keep the
existing native rejection path usable if the experiment is disabled.

## Execution boundary

The [liba64 interface](../../libs/liba64/include/a64.h) provides a local
precedent in the opposite direction. Reuse its separation of CPU state,
callbacks and shared translations. Keep each guest process in a separate
anyOS process. Keep one CPU state per guest thread and share the translation
cache only inside that process. The adapter owns image loading, guest memory
permissions, TLS, callbacks and mapping guest handles to host objects.

| Proposed operation | Contract |
| --- | --- |
| Create a process | Select i386 or AMD64 and a fixed CPU feature profile. Reserve guest address ranges before loading native helpers. |
| Start or resume a thread | Supply PC, stack, registers, flags, FS/GS bases, x87, SIMD and floating-point state. Preserve native ARM64 TLS separately. |
| Run until an event | Return a typed event for a service call, callback return, fault, stop or unsupported instruction. Include the guest PC and the resume PC where they differ. |
| Handle a fault | Reconstruct the state at the faulting guest instruction, including the failing address and access type. The adapter delivers a guest exception or signal. A translator failure remains a host error. |
| Change a mapping | Update permissions and invalidate all code derived from changed pages, including overlapping blocks and aliases. |
| Exit | Stop other threads, drain callbacks, release mappings and native handles, then report the guest exit status. |

Begin with same-address guest mappings where feasible. Restrict guest memory
operations to guest mappings and enforce their read, write and execute
permissions. Do not expose host code addresses or native callback pointers
as guest function pointers. Use typed guest entry points and preserve nested
calls, including a callback that calls back into the same service. Keep
translation metadata and native stacks outside guest allocations. The
translation boundary itself is not a process sandbox.

### Proposed C interface for libx86run

These names describe an anyOS contract for review. They make no assumption
about FEXCore symbol names. Use opaque process and thread handles, a
size-tagged configuration with ABI version and callback context, fixed-width
guest addresses and explicit error returns. Keep C++ types and exceptions
inside the adapter to the selected backend.

| Operation | Ownership and result |
| --- | --- |
| `x86_process_create`, `x86_process_destroy` | Own mappings and cache metadata through adapter callbacks. Release the process after the last thread and callback. |
| `x86_thread_create`, `x86_thread_destroy` | Create one guest CPU for the given process and initial state. Destruction requires a stopped CPU. The OS adapter owns the host thread. |
| `x86_get_reg`, `x86_set_reg`, `x86_get_state`, `x86_set_state` | Read or write a scalar register by ID or a sized state buffer including vectors and x87. Allow access only while stopped or from the current thread's callback. |
| `x86_run`, `x86_stop` | A single host thread runs the CPU. Another thread can request a stop. Report the reason and guest PC at a precise boundary. |
| `on_syscall`, `on_native_call` | The first callback identifies the guest instruction and service number. The second receives a registered guest entry address. Each returns resume, stop or fault and sets the return state on success. An unknown address is a fault. |
| `x86_translate_fault` | Given host PC, fault address, access type and saved host context, recover the guest instruction, guest address and restart state. Return unhandled for faults outside translated code. Keep PC maps alive through in-flight faults. |
| `x86_invalidate` | Take process, guest base and byte length. Mark every overlapping block stale across threads. Complete only once the adapter can safely reuse the range. |

The first backend test must show a native callback entering guest code again
and a guest memory fault resuming after the adapter repairs a mapping. If
precise state cannot be recovered, stop before enabling exceptions or signals.

### Windows via WXE

The [ARM64 loader](../../kernel/src/task/loader/windows/pe_arm64.rs) uses
machine `0xaa64`. The [spawn test](../../tests/compat/wxe-arm64/spawn.c)
expects error 216 for both Intel fixtures. Retain that test without the
opt-in translator. Select the adapter by the PE machine and optional header
together. Reject mismatches and unsupported mixed images before mapping.

* **AMD64 PE32+.** Start with a small Intel image and a generated guest
  import table for console output and exit. Exercise register and stack
  arguments, shadow space, vector returns and callbacks. For wider coverage
  evaluate translated AMD64 WXE DLLs first, then the plan's ARM64EC/ARM64X
  route after proving mixed-call and unwind support. Ordinary ARM64 DLL
  entry points cannot serve as x64 imports directly.
* **i386 PE32.** Translate the application and the matching WXE 32-bit
  DLLs. Adapt the [existing call gate](../../libs/libwxecore/win32/gate.asm)
  at its service boundary. Preserve the [PE32 allocation policy](../wxe/pe32.md#address-space),
  including large-address-aware images. Keep pointers, stack slots,
  exception frames and COM vtables at guest width. Test cdecl, stdcall,
  thiscall, stack cleanup, callbacks and pointer returns above 2 GiB.
* **WOW64 and mixed images.** Compare the candidate's WOW64 entry contract
  with the WXE PE32 gate before adopting it. A new 32-bit process needs
  an i386 entry PC, a low initial stack, FS-based thread state and a 32-bit
  loader view. Switch to a private native stack at service entry and restore
  guest state on return. Do not mix that path with ARM64EC. For ARM64EC
  first prove one x64 caller, one native callee and one reverse callback
  with stack unwinding. Evaluate ARM64X packaging only when the loader can
  select the right image view and process its metadata.

* **Both modes.** Construct guest PEB, TEB, TLS and loader lists, including
  the correct FS or GS view. Exercise DLL attach and detach, delay imports,
  structured exceptions and context restoration. Route each child by its own
  image header. Keep inherited handles, working directory, environment,
  pipe lifetimes and wait status consistent across changes of architecture.

### Host services for libx86run

**Open prerequisite for WXE.** At d9818d509 the section implementation
keeps all views non-executable. See [sections.rs](../../kernel/src/syscall/windows/sections.rs)
428–459, 488–497 and 613. The ARM64 DLLs expose CreateFileMappingW and
MapViewOfFileEx, but those names alone cannot satisfy the paired code
mapping contract. At e657b3d30, libx86run/src/memory.cpp requires shared
backing for two views and fex.patch fixes their spacing at 128 MiB.
Disable translation when this contract cannot be met. No ability to
create executable section views is assumed here.

#### Linux host archive evidence

scripts/build_x86run.py 84–93 combines adapter and host objects and the
static dependencies with ar -M. Inspected local ARM64 archive SHA-256
`26753c338cb6ba672dc40a86218e511bc3409e2070d3ac3c93118f7cb2e1d184`.
Its 166 members reference 1,512 distinct undefined names before resolving
members against each other. Subtracting globally defined names leaves
194. A relocatable link retaining all 11 public x86_ functions leaves
170 undefined names. The four unresolved softfloat_* names from the
archive scan disappear in this second check. Neither count is a final
executable link result.

```sh
export LC_ALL=C
llvm-ar t libx86run.a | wc -l
llvm-nm -uj libx86run.a | sed '/:$/d;/^$/d' | sort -u > undef
llvm-nm -gj --defined-only libx86run.a | sort -u > defs
comm -23 undef defs > external
ld.lld -r --gc-sections $(awk '/^x86_/ {print "-u " $1}' defs) libx86run.a -o used.o
llvm-nm -uj used.o | sort -u | llvm-cxxfilt
```

Examples surviving the partial link include mmap, mremap, madvise,
memfd_create, ftruncate, mprotect, munmap, __clear_cache, pthread_mutex_lock,
pthread_rwlock_rdlock, std::condition_variable::wait, both std::chrono
clocks, gettid, __errno_location, getcpu, uname, prctl, syscall, openat,
pread, pwrite, flock, stderr, fwrite, _setjmp and _longjmp. The C++ ABI
also needs exception and RTTI support, allocation, locales, strings,
streams, compiler atomics and unwinding. Trace remaining file and system
calls to their call sites before deciding which optional features to omit.
The host target explicitly includes range-v3 headers in CMakeLists.txt.

#### ARM64 WXE name comparison

Compared the 170 partial-link references above with the named exports
of 30 ARM64 DLLs from the local comdlg32 trial build based on 67f7de9d2.
Excluded the five wxe-* fixtures. There are 22 exact names and 148
absences. This is a spelling check across DLLs. It cannot establish
calling convention, data layout or object format compatibility. In
particular, avoid passing a Linux FILE pointer to a Windows CRT.

| Group | Exact matches | Missing names |
| --- | --- | --- |
| C runtime, allocation and math | abort, atan2, calloc, cos, exp2, fmod, free, log2, malloc, memchr, memcpy, memmove, memset, realloc, remainder, sin, strcmp, strlen, tan | __isoc23_strtoll, __isoc23_strtoull, aligned_alloc, bcmp, malloc_usable_size, memalign, posix_memalign, sincos, valloc |
| Files, paths and diagnostics | fflush, fputc, fwrite | __overflow, access, close, fflush_unlocked, flock, flockfile, fstat, ftruncate, funlockfile, getdents64, lseek, mkdir, open, openat, pread, pwrite, stat, stderr, stdout, unlinkat, write |
| Address space and publication | None | __clear_cache, madvise, memfd_create, mmap, mprotect, mremap, munmap |
| Threading and host queries | None | __errno_location, __libc_single_threaded, getcpu, getpid, gettid, nanosleep, prctl, pthread_mutex_lock, pthread_mutex_unlock, pthread_rwlock_rdlock, pthread_rwlock_unlock, pthread_rwlock_wrlock, syscall, uname |
| Compiler, unwinding and jumps | None | _Unwind_Resume, __aarch64_cas16_acq_rel, __aarch64_cas1_acq_rel, __aarch64_cas4_acq_rel, __aarch64_cas8_acq_rel, __aarch64_ldadd4_acq_rel, __aarch64_ldadd8_acq_rel, __aarch64_ldadd8_relax, __aarch64_swp4_acq_rel, __cxa_allocate_exception, __cxa_atexit, __cxa_begin_catch, __cxa_end_catch, __cxa_free_exception, __cxa_pure_virtual, __cxa_throw, __dso_handle, __dynamic_cast, __netf2, __trunctfsf2, __udivti3, __unordtf2, _longjmp, _setjmp |
| C++ ABI | None | All 73 mangled names beginning with `_Z` (see the partial-link command above) |

Use native services for the host table below. WXE sections fail the
executable-view requirement in this revision. Without a verified host
provider, keep translation disabled on this WXE path. The Linux proof
can continue separately. An anyOS result on the Linux ABI does not
demonstrate support in the Windows section API.

#### Code memory under Windows

The main branch adds views of sections that can be executed. Two separate
views are certain, one to write and one to execute. One view with both is
not. The memory belongs to one process, without a name and not inherited.
The adapter for WXE makes these calls, in this order:

1. `CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_EXECUTE_READWRITE |
   SEC_RESERVE, 0, size, NULL)`. Without `SEC_RESERVE`, WXE would take all
   of the memory at once in each process.
   The first piece has 16 MiB, each later one twice as much, up to 128 MiB.
2. `VirtualAlloc(NULL, 128 MiB + size, MEM_RESERVE, PAGE_NOACCESS)` and
   `VirtualFree(place, 0, MEM_RELEASE)` to find a free range. If another
   thread takes it before the next step, all starts again, at most 16
   times. After that the process ends with a message about code memory.
3. `MapViewOfFileEx(section, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0, size,
   place)` for the code.
4. `MapViewOfFileEx(section, FILE_MAP_WRITE, 0, 0, size, place + 128 MiB)`
   to write it. The distance is part of the generated code.
5. `CloseHandle(section)`. The views keep the memory.
6. `VirtualAlloc(MEM_COMMIT)` in the view to write, 1 MiB at a time and
   before code is written there. The other view shows the same pages. The
   last page is never added and stops a write past the end.
7. After each change `FlushInstructionCache` for the address of the code.
8. `UnmapViewOfFile` for both views, once no thread runs in there.

Small helpers of 16 KiB are private memory. They are written once, before
`VirtualProtect(PAGE_EXECUTE_READ)`.

#### LLVM libc++ host service mapping

The separate local LLVM libc++ inventory (174 names in fex/bare/need.txt,
28 December) includes locale, wide text and condition variables. Keep it
separate from the 170-name GNU link above. The Windows calls below are
candidate backends. The local ARM64 kernel32 export list includes the
thread, lock, time, conversion and virtual memory calls below. Each
adapter still needs tests for the specified semantics.

| Input family | Proposed mapping and limits |
| --- | --- |
| pthread_self, gettid, getpid, pthread_join, pthread_detach | Give each native worker a durable record with GetCurrentThreadId and a real handle. GetCurrentProcessId identifies the process. WaitForSingleObject joins, then read the pointer-sized result from the record. CloseHandle exactly once on join or detach. Keep detached records alive through exit. |
| pthread_key_create, pthread_getspecific, pthread_setspecific, __errno_location | Use FlsAlloc, FlsGetValue and FlsSetValue for worker state with explicit destructor passes at thread exit. Reserve a separate errno slot. Check fiber switching before relying on FLS for thread identity. |
| pthread_mutex*, pthread_rwlock* | Use exclusive SRW locks for normal mutexes, critical sections for recursive ones. Validate mutex attributes and try-lock errors. Track shared or exclusive acquisition per owner because pthread_rwlock_unlock omits the mode required by ReleaseSRWLockShared or ReleaseSRWLockExclusive. Account for repeated read locks. |
| pthread_cond_* | InitializeConditionVariable, SleepConditionVariableSRW or SleepConditionVariableCS with matching mutex, WakeConditionVariable and WakeAllConditionVariable. Convert absolute deadlines to remaining milliseconds rounded up, recheck after wakes, and reject destruction while busy. |
| clock_gettime, nanosleep | QueryPerformanceCounter and QueryPerformanceFrequency for monotonic time. GetSystemTimePreciseAsFileTime for realtime with epoch conversion. Use a relative waitable timer for sleep. Verify clock rate on multiple cores and report unsupported interruption semantics. |
| mmap, munmap, mprotect, __clear_cache | VirtualAlloc, VirtualFree, VirtualProtect and FlushInstructionCache for private code. Track reservation bases and subranges. Treat memfd_create plus shared aliases as a separate section requirement. Do not silently substitute private copies. Defer mremap and madvise until their flags are known. |
| malloc family, aligned_alloc, memalign, posix_memalign, valloc, malloc_usable_size | Use one allocator with alignment metadata and checked arithmetic. Preserve the underlying HeapAlloc pointer for HeapSize and HeapFree. Never pass an adjusted address to HeapReAlloc. |
| mbr*, mbs*, mbtowc, wcr*, wcsnrtombs, btowc, wctob | Keep per-stream partial sequences. Use MultiByteToWideChar and WideCharToMultiByte for complete UTF-8 input and explicitly convert UTF-16 surrogate pairs to Linux 32-bit wide characters. Test invalid and incomplete sequences separately. |
| locale*, *locale, *_l, cat*, str*, wcs*, wmem*, ctype, printf and scanf families | Start with the C locale and private thread-local locale objects. Keep collation, classification, numeric parsing, wide formats and variadic decoding in the source ABI. Reject unsupported locales. Do not pass an ELF va_list to Windows. |
| open*, stat family, directory, file and stdio operations | Maintain a descriptor table over CreateFileW, ReadFile, WriteFile and CloseHandle. Preserve positional I/O offsets and directory-relative resolution. Keep FILE, stdout and stderr inside the source runtime. Defer flock until cross-handle semantics are verified. |
| sysconf, getrlimit, uname, prctl, syscall, dladdr, dl_iterate_phdr | Expose only reviewed host queries. Inventory operation numbers first. PE modules cannot stand in for ELF program headers. |
| Math, memory primitives, compiler helpers, __cxa_atexit, jumps and abort | Link matching target runtime routines. Keep binary128 helpers and jump buffers private to the producing ABI. Run shutdown callbacks before releasing the runtime. |

#### Proposed C boundary

Keep on_call and executable in x86_config. Supply a separate versioned
host table at process creation. The owner keeps it alive until the last
thread exits. Status returns use zero for success and a defined host error
otherwise. The host supplies page size, feature bits and timing units in
a versioned capability structure. The following declarations are design
notes only.

```c
struct x86_host_caps;
struct x86_host_ops {
    uint32_t version, bytes;
    void *user;
    int (*map)(void *, size_t, unsigned, void **);
    int (*protect)(void *, void *, size_t, unsigned);
    int (*unmap)(void *, void *, size_t);
    int (*code_pair)(void *, size_t, size_t, void **rx, void **rw);
    void (*release_pair)(void *, void *rx, void *rw, size_t);
    int (*publish)(void *, void *rx, void *rw, size_t);
    int (*wait32)(void *, uint32_t *, uint32_t expected, uint64_t deadline_ns);
    void (*wake32)(void *, uint32_t *, unsigned count);
    void *(*thread_get)(void *);
    int (*thread_set)(void *, void *);
    uint64_t (*clock_ns)(void *, unsigned which);
    void (*log_bytes)(void *, unsigned level, const char *, size_t);
    int (*features)(void *, struct x86_host_caps *);
};
```

Use host-local atomics and locks. Wait only while the value still matches,
rechecking on wake or interruption. Use monotonic deadlines. Keep the
host thread slot distinct from guest TLS. The existing x86_fault entry
remains the caller's fault interface. No C++ exception crosses the C ABI.

| Service | WXE native ARM64 | LXE native ARM64 | MXE native ARM64 host |
| --- | --- | --- | --- |
| Ordinary pages | NtAllocateVirtualMemory, NtProtectVirtualMemory, NtFreeVirtualMemory | mmap, mprotect, munmap | Host libc mapping functions with MXE address tracking |
| Paired code and publication | Section views blocked as above. Require verified instruction synchronization. | Check memfd_create, ftruncate and shared mappings on the target, then cache synchronization | Verify the same Linux host contract in the MXE process. Guest Mach mappings remain separate. |
| Lock wait and wake | WaitOnAddress and WakeByAddressSingle/All | pthreads and futex | Host pthreads and futex |
| Thread data | TlsAlloc, TlsGetValue, TlsSetValue | Host TLS or pthread keys | Native runtime TLS independent of Mach thread data |
| Time and diagnostics | QueryPerformanceCounter with frequency conversion, native diagnostic sink | clock_gettime and stderr | Host clock and MXE logger |
| Host capabilities | GetSystemInfo and validated ARM64 feature queries | Native CPU features and page-size query | Native ARM64 capabilities before guest feature translation |

The inspected Linux archive references glibc-specific symbols such as
__isoc23_strtoll and __libc_single_threaded and GNU libstdc++ symbols
including std::__cxx11. Use a matching ARM64 GNU C/C++ toolchain for
the LXE proof. [build-mxe-guest.py](../../scripts/arm64/build-mxe-guest.py)
builds a static aarch64-unknown-linux-gnu MXE host. Test static host
libstdc++, compiler runtime and unwinder with that libc, independently
of Darwin libc++. For WXE, a native ARM64 PE rebuild needs a compatible
host CRT, C++ library, ABI and unwind implementation. Evaluate a matched
libc++ and libc++abi port with the native CRT. No such link is established.
Guest AMD64 ucrtbase and msvcp cannot supply native ARM64 dependencies.
The callback table alone cannot replace compiler runtime or libc symbols.

### Stage 2a — AMD64 console program on ARM64

Use a freestanding PE32+ CUI fixture with a custom entry point and three
kernel32.dll imports. Request standard output with GetStdHandle(-11),
write the three bytes `OK\n` synchronously, require BOOL success and a
DWORD count of three, then call ExitProcess(42). Give failures distinct
codes. Check captured bytes and child status separately. This isolates
the Win64 API from CRT startup, printf, a GUI and guest exceptions.

#### DLLs and build products

The fixture imports only kernel32.dll. Follow the normal AMD64 route files
under `libs/libwxecore/routes/dll`, including forwarded exports.

| Operation | Path |
| --- | --- |
| GetStdHandle | kernel32 to kernelbase, then sign_extend_ecx_stub in src/wxedll.rs. The result is a sign-extended pseudo-handle. |
| WriteFile | kernel32 to kernelbase to wxegdi!WxeDispatchWrite. In win32/pipes.c 58–61 the synchronous case calls kernel32!WxeWriteFile. |
| ExitProcess | kernel32 to kernelbase to wxegdi!WxeDispatchExit. In win32/children.c 1372–1377 cleanup precedes kernel32!WxeExitProcess. |

Those three DLLs describe the API path. The full runtime also needs the
imports of the implementation DLLs. A local AMD64 wxegdi.dll inspected
with `llvm-readobj --file-headers --coff-imports` listed kernel32, ntdll,
ucrtbase, ole32, user32, gdi32, comdlg32, oleaut32, secur32 and
api-ms-win-crt-locale-l1-1-0. Include the .dll suffix for each. Repeat
on the selected build and walk imports and forwarders to closure with a
visited set. The loader also tries riched20 when user32 is present.
Record unresolved imports and fail the test on any executed fallback.
The local import sample is not a minimal redistributable manifest.

* In [build.rs](../../libs/libwxecore/build.rs), Clang targets
  x86_64-pc-windows-msvc, NASM emits win64 objects, and lld-link builds
  wxegdi.dll with /machine:x64, /dll, /noentry and /nodefaultlib.
  Generated import libraries provide link-time names only.
* [rootfs.rs](../../libs/libwxecore/src/rootfs.rs) embeds the linked image.
  The non-AArch64 installation path builds kernel32 and kernelbase via
  wxedll::build_profile_dll with DLL_ROUTES and UI_ROUTES. It prepares
  ntdll and API sets separately. Generate the AMD64 set offline from this
  profile and keep it in its own machine-specific tree. Preserve native
  ARM64 System32 and resolve guest forwarded and delayed imports against
  the guest tree, including dynamically loaded modules.

#### Service boundary

In [wxedll.rs](../../libs/libwxecore/src/wxedll.rs), append_syscall moves
RCX into R10, puts the WXE number in EAX and emits x64 SYSCALL (0F 05).
Handle that instruction as a guest service event. The number space is
specific to anyOS WXE. Low NT services and private 0x02xx services both
occur here. Validate each supported service and its arguments explicitly.

* Synchronous WriteFile uses 0x02ba. R10 holds the handle, RDX the buffer,
  R8D the length, R9 the writable DWORD count pointer and guest
  [RSP + 40] the null OVERLAPPED pointer. The fifth argument follows
  an eight-byte return address and 32 bytes of home space.
  [overlapped.rs](../../kernel/src/syscall/windows/overlapped.rs) checks
  the count pointer and reads argument five even for a synchronous call.
  NtWriteFile (0x0005) instead takes nine arguments and an IO_STATUS_BLOCK
  and returns NTSTATUS. Keep those contracts separate.
* exit_process_stub selects NtTerminateProcess (0x0001), with the current
  process pseudo-handle in R10 and status in EDX. A successful exit ends
  the process. Include cleanup calls in the observed service trace.
* Marshal approved events through the native WXE ABI. X8 selects the
  service and X0–X7 hold arguments one through eight. For a synchronous
  write, X4 must come from the checked guest stack slot. Preserve the
  native stack and X18. Return the result to guest RAX, with guest
  continuation state and last error synchronized. See the
  [native ABI](../arm64-wxe-abi.md) and
  [ARM64 dispatcher](../../kernel/src/syscall/windows/arm64.rs).

#### Loader decisions to review

1. The rejection occurs in [windows.rs](../../kernel/src/task/loader/windows.rs)
   at inspect_pe_inner around lines 2063–2070, before first_thread.
   The child launcher maps FOREIGN_PROGRAM to error 216. Keep this result
   for disabled translation, unavailable runtime and unsupported PE32.
   Select translated AMD64 only for machine 0x8664 with optional magic
   0x20b and a validated supported image. Keep 0xaa64 native. Preserve
   normal header, section, permission, relocation and subsystem checks.
2. Carry the selected machine in the load context through dependent DLL
   inspection and lookup. Keep separate guest and host loader state.
   Reject mixed images and preserve the existing managed-image policy.
   Guest import fallbacks must never execute ARM64 IMPORT_STUBS as x64.
3. [pe_arm64.rs](../../kernel/src/task/loader/windows/pe_arm64.rs)
   first_thread currently resolves native ntdll!WxeProcessStart and
   WxeProcessExit and passes PEB, exit and initialization list on the
   native stack. Preserve this for native launches. For translation,
   enter a native user-space bootstrap with a checked descriptor for
   the guest image, entry RVA, stack bounds, TEB, PEB and initialization
   records. The native PC always names ARM64 code.
4. Initialize guest GS to its TEB, set up Win64 home space and entry
   RSP modulo 16 equal to 8, and run guest TLS callbacks and DLL startup
   before the guest entry. Audit tls::install for host-specific records
   before reusing its output. Keep guest addresses out of native callback
   slots. Test missing runtime, malformed headers, wrong-machine DLLs,
   redirected stdout and the native ARM64 control case alongside success.

### Stage 2b — one translated thread per native WXE thread

This proposal refers to WXE at d9818d509 and the separately inspected
libx86run at e657b3d30. The C interface in that revision supersedes the
tentative names above for this stage. No kernel changes are assumed to
exist for translated threads.

#### Ownership and startup

Choose a native ARM64 user-space starter in the process. Keep native
ntdll responsible for native startup. The starter owns one x86_process
with wide enabled and a stable per-thread record containing the Windows
TID, guest TEB address, stack bounds, x86_thread, outstanding service and
stop generation. Pin the record while a request is pending. Remove it
before TID reuse and destroy the process after the last thread exits.

* [windows.rs](../../kernel/src/task/loader/windows.rs) 60–68 reserves the
  block at 0x00007ffee0000000. The process PEB is at 0x00007ffee0001000
  and the initial TEB at 0x00007ffee0008000. Lines 322–325 publish IDs and
  the scheduler's Windows thread base. Lines 741–746 set stack bounds,
  Self (+0x30) and PEB (+0x60). Preserve these guest addresses. Supply
  separate native stack bounds and native runtime bookkeeping so that
  guest stack walks never cross into the starter.
* [threads.rs](../../kernel/src/syscall/windows/threads.rs) 360–412 and
  491–504 initialize each worker's own TEB, TLS vector, shared PEB pointer
  and TID. In the proposed translated path, the starter must initialize
  x86_state.gs_base from that thread's guest TEB before x86_thread_create.
  The scheduler base feeds native X18. It cannot initialize emulated GS.
  See libx86run/src/state.cpp 19 and 41 for gs_cached round trips.
  Test GS:[0x30], GS:[0x48], GS:[0x58] and GS:[0x60] in two threads.
* Each native owner calls x86_run on its own thread object and handles
  X86_CALL, X86_TRAP, X86_FAULT or X86_STOP after return. Follow
  libx86run/include/x86run.h and src/thread.cpp 71–78. Only read or
  change state outside execution or inside that thread's on_call.

#### From a host fault to guest exception dispatch

1. On the failing owner thread, preserve the native exception frame and
   supply x86_host and the fault kind to x86_fault. In src/fault.cpp,
   X86_FOREIGN leaves the native handler responsible. X86_RESUME means
   restore the modified host frame. The helper may have completed an
   alignment repair or arranged to leave the run loop after handler
   return. Never apply the PC adjustment twice. A stop doorbell produces
   X86_STOP. A guest INT3 produces X86_TRAP with vector 3.
2. On return, fetch guest x86_state. Use
   [faults/x86.rs](../../kernel/src/syscall/windows/faults/x86.rs)
   describe and prepare as the reference. For vector 14 report
   0xc0000005 with access kind (read 0, write 1, execute 8) and the
   failing guest address. At e657b3d30, fault.cpp sets event.error to
   zero for access faults. Preserve the access kind separately from
   the host fault before leaving the handler. A blanket read diagnosis
   would misreport writes. Keep host_pc out of the guest record.
3. For INT3 report 0x80000003 at the breakpoint instruction. The native
   x86 path subtracts one from a post-INT3 RIP. First test the saved RIP
   of a known one-byte breakpoint. The existing host.c INT3 test at
   line 179 checks vector and RCX only. Adjust once if it points past
   the instruction. Verify a handler can advance past it exactly once.
4. Reuse the AMD64 guest dispatcher. On a checked, aligned guest stack
   prepare the 64-byte packet used by faults/x86.rs (IP, saved flags,
   original RSP, code, parameter count, two parameters and zero). Clear
   TF, DF and AC for dispatch and resume guest translation at the AMD64
   wxegdi!KiUserExceptionDispatcher with the interrupted registers.
   [exception64.asm](../../libs/libwxecore/exception64.asm) 115–160
   constructs the aligned 1232-byte AMD64 CONTEXT with RIP at 248,
   RSP at 152 and FXSAVE at 256. [exception.c](../../libs/libwxecore/exception.c)
   1093 builds the EXCEPTION_RECORD and dispatches it. Keep the existing
   unhandled-exception outcome for stack failure or recursive dispatch.
   Test handler continuation and second-chance termination separately.

#### Suspension and context requests

Use the AMD64 [remote64.c](../../libs/libwxecore/win32/remote64.c)
contract, lines 92–193. After Windows handle and access checks, route a
translated target to its owner. Start with same-process targets. A child
in another address space requires an authenticated OS-mediated request
to that process. Never pass an x86_thread pointer across processes.

1. Return the prior suspend count. On the first request, pin the target,
   request x86_stop and wait for an acknowledged generation without
   holding the registry lock. Let the owner reach X86_STOP before parking
   it. Freezing the native thread first prevents acknowledgement.
2. If the owner is in a service, use a stable service-boundary snapshot
   and mark SERVICE_ACTIVE when requested. Defer changes until the call
   finishes. Account for the pending stop on guest re-entry. Wake waiters
   on exit and reject stale generations.
3. For READ_CONTEXT (5), pack the requested groups from x86_get_state
   into remote64.c's 696-byte KernelContext by field name. Its register
   order differs from x86_state. The guest wrapper fills ThreadContext.
   For WRITE_CONTEXT (6), merge only selected groups into the parked
   snapshot, preserving GS base and unrequested vector state. Validate
   flags, guest PC and stack before x86_set_state. Resume execution at
   count zero. Verify nested stops, an unchanged readback and controlled
   register edits. Keep unsupported debug and extended state explicit.
   src/state.cpp exports only selected x87 status bits. Full floating
   point fidelity needs a separate round-trip test.

### Linux via LXE

Follow the [LXE architecture](../lxe/architecture.md) and
[ELF loader](../../kernel/src/task/loader/linux.rs). First use a static ELF
with write and exit. Next load a guest-width interpreter and libraries in a
separate Intel runtime tree. Supply the guest ELF class, `AT_PLATFORM`,
`AT_HWCAP`, entry point, program headers and interpreter base. Keep the
native ARM64 system and its libraries available to the translator.

For translated x64, capture RAX and RDI, RSI, RDX, R10, R8, R9 at
`syscall`. Pass the guest number, PC, arguments and resume state through a
validated LXE adapter. The internal dispatch already uses x86-64 numbers.
In [arm64.rs](../../kernel/src/syscall/linux/arm64.rs), `call` first checks
filters, then converts native ARM64 numbers and open flags. A translated
caller needs the same policy checks against the original guest ABI and
PC, followed by canonical SyscallRegs and Linux dispatch. Avoid converting
x64 numbers or flags a second time. Preserve restart and signal semantics.
The existing ARM64 trap path cannot accept raw x64 numbers. This proposal
requires a reviewed guest entry contract before enabling the adapter.

For i386 `int 0x80`, extract the layout rules from
[dispatch32](../../kernel/src/syscall/linux/i386.rs), including socketcall
unpacking, split offsets, IPC and width-specific results. Retain the guest
ABI checks. Separate x86 interrupt entry, selectors and TLS installation
from portable argument handling. In the [signal implementation](../../kernel/src/syscall/handlers/signal/i386.rs),
share the legacy and RT frame layouts and i387 conversion rules. Supply
translated register state in place of InterruptFrame and restore through
the translator after validating the signal frame. Keep GDT updates and
hardware interrupt return on native x86. Test the
i386 time and pointer layouts, TLS descriptors, futexes, clone, signal
frames, sigreturn, shared mappings, fork and exec. Map unimplemented calls
to the documented LXE error. Reject unsupported entry mechanisms explicitly.
Check the interpreter and every helper for architecture before execution.

## Memory, threads and code generation

* Start with x86 total store ordering for guest memory. Preserve load/load,
  load/store and store/store ordering, store forwarding and the permitted
  store/load relaxation. Include accesses made by native helpers to shared
  guest data. Require atomic locked operations and correct fence semantics.
  Check unaligned, overlapping, cache-line and page-crossing cases. A lock
  private to the translator cannot serialize unrelated native accesses.
* Run message passing, store buffering, locked compare/exchange and
  producer/consumer tests against native Intel results. For message passing,
  observing the ready flag must imply seeing the preceding data. For store
  buffering, both reads may see the initial values without fences. Forbid
  that outcome with a full fence between each store and its following load.
  Run on four real ARM64 cores as well as in emulation.
* Use 4 KiB guest pages initially. Check host page granularity before launch.
  Reserve an independent low-address layout for Linux i386. Exercise null,
  end-of-page and near-4-GiB addresses and 32-bit wraparound. Reject a host
  mapping conflict instead of silently truncating a pointer.
* Require paired code views as described below. On guest writes or remapping,
  invalidate affected blocks, stop stale incoming branches and wait for
  executing threads to leave before reuse. Defer disk caching.
* Expose only tested CPUID and XSTATE combinations. Test x87 precision,
  MXCSR rounding and exceptions, SSE register preservation and any advertised
  AVX features. Record missing instructions and the first guest PC without
  collecting user data.

### Code publication review for FEX 2612.1

Reserve two views of one backing object at a fixed distance for each arena.
Keep the executable view read-only and the write view non-executable.
Use executable addresses for labels, PC-relative arithmetic, lookup maps,
fault PCs and stored targets. Convert only a checked destination range
to its writable counterpart. Leave ordinary scratch buffers unchanged.
Guard both ends, retire both views together and fail closed if the host
cannot provide the mapping or cache synchronization contract.

Source review checklist under FEXCore/Source/Interface/Core unless noted.
Check the final build against this list, including conditional paths.

| Site | Destination to review |
| --- | --- |
| SharedCodeBufferManager.cpp 21–45 | Allocate, guard and release both views. Keep allocation offsets relative to the execution base. |
| CodeEmitter/CodeEmitter/Buffer.h 28, 46, 56 | Route scalar emission through dcn, string copies through EmitString and padding through Align. Emitter.h 758–791 revisits labels through the same cursor. |
| Dispatcher/Dispatcher.cpp 41–62, 721 | Give the dispatcher emitter both views. Publish its execution entry points only after synchronization. |
| JIT/JIT.cpp 901–1117, 1139, 1184 | Keep temporary emission and tail edits in scratch. Convert the final block copy and the host-byte copy destinations. |
| JIT/JIT.cpp 523, 534, 601, 605, 614 | Review live caller and thunk updates and the embedded HostCode field. Preserve atomic alignment, order and target address semantics. |
| CodeCache.cpp 569–645, 706–720, 961–1001 | Review both relocation emitters, direct restoration and staging/remapping. A replacement mapping must preserve common backing. Disable restoration until tested. |
| FEXCore/Source/Utils/ArchHelpers/Arm64.cpp 2116–2160 | Include alignment-handler updates to the faulting and adjacent instructions. |

Require host-supported instruction publication across both aliases and
all executing cores. Test initial emission, concurrent linking, unlinking,
invalidation and teardown on real hardware. Reject execution from the
write view and writes through the execution view.

### Alignment and externally requested stops

For an alignment fault in a known translated block, `x86_translate_fault`
calls FEXCore's `HandleUnalignedAccess` with the saved host state. Apply
its signed resume adjustment exactly once, including zero. If unhandled,
reconstruct the guest fault without advancing the guest PC. Test an
eight-byte access starting four bytes before a cache-line boundary,
checking adjacent bytes, flags and a single completion. Repeat across an
inaccessible page and require the expected guest exception.

SuspendThread requests a stop and waits for a consistent guest instruction
boundary or a reconstructible saved state. Cover a running block, a blocked
service and a callback. Keep the PC map pinned, materialize deferred flags
and spill integer, vector and x87 state. GetThreadContext reads that snapshot
in the requested guest layout. SetThreadContext validates the requested
groups and updates the snapshot. Resume through dispatch with the revised
PC only when the suspend count reaches zero. Test nested stops, a changed
PC and a changed register without repeating an already completed service.

### State and limits of libx86run

The library in `libs/libx86run` runs our own x86-64 and i386 programs,
see `tests/compat/x86run-arm64`. No memory is writable and executable. A
thread stops at the start of a block and at jumps back, also in loops
that end with a conditional jump, and continues with the same result.

* A stop does not interrupt loops inside of one instruction such as
  `REP MOVS`. The thread stops after that instruction.
* The code mapping is shared memory. After a fork of a Linux program the
  child needs code memory of its own, which is part of stage 3.
* The question whether to stop costs no measurable time.
* `LDAPUR` waits like `LDAR` on several Cortex cores (ARM erratum 3877900),
  which FEX only knows by the identity of the core. A virtual machine may
  hide that, so libx86run always uses `LDAPR`.
* The kernel sets `SCTLR_EL1.nAA` like Windows does. Ordered accesses may
  then cross 16 bytes without a fault. This differs from Linux on purpose,
  where such an access of a program ends with SIGBUS. Processors without
  this ability still fault and take the way through `x86_fault`.
* Across 16 bytes such an access is ordered, but no longer in one piece.
  Usual x86 processors keep it in one piece within a cache line. Only
  accesses with `LOCK` stay in one piece everywhere.

Middle of 15 runs on the same computer, 10 million rounds, in ms. Prism ran
on Windows, the others in virtual machines, anyOS with WHPX.

| Part | native | Prism x64 | Linux x64 | anyOS x64 |
| --- | --- | --- | --- | --- |
| 64-bit integers | 8.6 | 9.3 | 17.1 | 16.9 |
| floating point | 5.8 | 5.1 | 5.4 | 5.1 |
| ring of pointers | 29.0 | 34.4 | 35.6 | 34.6 |
| loads and stores | 5.2 | 5.1 | 3.7 | 3.8 |
| unaligned | 4.2 | 3.9 | 36.7 | 4.6 |

* Two threads never saw stores or loads in the wrong order in two runs of
  300 million rounds under Prism, but over 70 million times in plain ARM64
  code. This suggests that Prism keeps the order, but does not prove it.
* Fixed addresses below 0x10000000 are refused to position-independent
  programs by LXE, but usual x86 programs start at 0x400000.

## Graphics path

Use the [WXE DirectX records](../wxe/directx.md) and
[LXE Vulkan notes](../lxe/vulkan.md) to choose tests. Those results describe
other configurations. The [AXE ARM64 probe](../../tests/compat/axe-arm64/vulkan.py)
builds an Android program with its own Vulkan loader. Reuse its
[compute and triangle fixtures](../../tests/graphics/vulkan_probe) as an
independent reference. The AXE loader cannot substitute for a Windows or
Linux Vulkan interface.

| Guest | First proposed path to an ARM64 Vulkan provider |
| --- | --- |
| Windows D3D11 | Matching Intel DXGI and DXVK binaries under translation, then a Vulkan bridge. Test x64 and PE32 independently. |
| Windows D3D12 | After D3D11, evaluate the x64 vkd3d-proton path with a separate feature and queue check. Leave PE32 D3D12 out of scope. |
| Linux Vulkan | Guest Vulkan loader and a guest-width ICD bridge to the native provider. Validate the Linux window system interface independently. |

Keep resource creation, shader execution and command submission observable.
Return guest thunks from procedure lookup. Convert dispatchable handles,
64-bit non-dispatchable handles, pointer arrays, structure chains and
callback data by the guest ABI. Track mapped buffer lifetimes and explicit
flushes. Test creation, submission, fence completion and destruction before
presentation. Start with a CPU renderer such as lavapipe. Compare readback
pixels and compute output, then exercise resize and present on an anyOS
window. Record software and hardware results separately. Frame timing must
include translation, bridge overhead, rendering and presentation.

## Timing against Prism

After correctness passes, compare identical, locally built Windows Intel
fixtures on anyOS and Windows with Prism on the same ARM64 machine, where
available. Match bitness, inputs, thread counts, power settings and CPU
affinity. Keep one-core and four-core measurements separate. If either
environment is virtualized, record the hypervisor, vCPU count and memory
allocation. Exclude instruction-emulated QEMU results from this comparison.

Measure fresh-process launch to first output, repeated calls within one
process, a fixed compute loop, callback round trips and a contended queue.
Collect wall time, CPU time and peak resident memory when available. Run
at least ten samples per case and report median and range with output
checksums. Distinguish cold compilation from reused in-process code.
Compare the same offscreen rendering workload only when the providers
match. Otherwise report end-to-end frame times separately. Keep LXE results
in a separate table against native Intel Linux fixtures. There are no
Prism measurements in this proposal.

## Acceptance sequence

Each row requires a separate result for the indicated guest ABI. Record
revision, CPU profile, core count, renderer, expected output, observed
output, first failure and repeatability. Keep native ARM64 and Intel
regression results alongside the translated runs.

Stage numbers identify work items in this design. Run the shared concurrency
checks and Windows graphics, sample and client milestones before the LXE
track. Repeat those checks for Linux after stage 3. This ordering concerns
translated applications only.

| Stage | Evidence required to proceed |
| --- | --- |
| 0. Review | Pin the candidate revision, inventory dependencies and licences, and resolve or explicitly defer missing host services. |
| 1. CPU | Repository-owned x64 and i386 fixtures agree with Intel reference registers, flags, memory and fault PCs. A disabled translator still returns WXE error 216. |
| 2. WXE | x64 then PE32 console output and exit, a worker thread, loader callbacks, a handled fault and a child of different bitness pass. |
| 4. Concurrency | No forbidden memory outcomes or stale translated blocks in repeated real-device tests. Record iteration counts and any timeouts. |
| 5. Graphics | Compute data, triangle pixels and presentation pass. Repeat with [D3D11](../../tests/compat/windows_d3d11.h) and later [D3D12](../../tests/compat/windows_d3d12.c) on supported routes. |
| 6. Application | A repository-owned sample opens a window, accepts input, plays audio, saves state, restarts and exits with all helpers stopped. |
| 7. Steam | Only after separate approval, check installer, update, helper startup and interactive sign-in independently, following the [WXE Steam test](../wxe/steam.md). Stop at empty account fields. Track Linux client results separately. |
| 3. LXE | Static then dynamic ELF64 and ELF32 fixtures pass, including file I/O, signals, TLS, a futex wake and child exit. |
| 8. Game | A separately approved, locally available title reaches gameplay, renders and accepts input, saves, reloads and exits. Record client dependency, frame times and memory growth. A menu alone does not pass. |

Windows kernel drivers, copy protection and anti-cheat compatibility are
outside this proposal. Stop at an unmet requirement and report it. No client,
game, account or third-party binary is required for the initial review.
