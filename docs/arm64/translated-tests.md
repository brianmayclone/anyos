# First AMD64 console tests on ARM64

This is a test plan for the second [loader design](translated-loader.md)
with the decisions in `b8a32bca7`. All results below are expectations.
Use small, project-owned AMD64 PE32+ programs with a direct entry point,
a private scratch directory and a fresh process for each case. Keep one
AMD64 TEB per guest thread. Inspect the ARM64 bootstrap for zero Windows
imports and verify its native return path before running these cases.

Capture raw stdout, stderr, exit status, first failing service and guest
RIP separately. Give each probe a deadline and report timeouts separately
from crashes. Use exit status zero for success unless specified. Record
events in preallocated storage and print them after initialization so
that callbacks do not depend on console I/O. Run a native ARM64 control
alongside the translated case and compare its output with its own baseline.

## Console sequence

The middle column names the first new dependency beyond process startup.
See the [service inventory](translated-services.md) for register layout
and operations that need a guest continuation.

| Probe | First dependency | Expected observation |
| --- | --- | --- |
| Output | Inherited standard handle and WriteFile | Write the three bytes `OK\n` to redirected stdout. Count is 3, stderr is empty and ExitProcess(37) reaches the parent as 37. |
| File | CreateFileW with a writable scratch path | Create a fresh file, write bytes 41 00 42, close and reopen. Read exactly those three bytes, then zero bytes at EOF. Close and delete it. Check the fifth and later arguments on the AMD64 stack. |
| Arguments | PEB process parameters and GetCommandLineW | Supply `probe.exe "two words" "" Ω`. Compare the raw UTF-16 line including quotes. With the fixture's argument parser expect four arguments, including the empty third one. |
| Environment | UTF-16 environment block and GetEnvironmentVariableW | Inherit `ProbeKey=Grün`, read `PROBEKEY` as four characters, then check an absent variable for ERROR_ENVVAR_NOT_FOUND. PROCESSOR_ARCHITECTURE reads AMD64 and the ARM64 control still reads ARM64. |
| Static TLS | PE TLS directory and guest GS base | Initialize a TLS word to 7. The process callback sees 7 and writes 9 before entry. Entry sees 9. A native scratch allocation preserves both the word and a guest LastError sentinel. |
| Private DLL | AMD64 import binding and loader attach | Load an application-local DLL dynamically. Its DllMain records process attach, its export returns 42 and explicit unload records process detach once in a caller-owned log. A separate failed attach leaves no live module. |
| Handled fault | Windows recovery entry and guest exception dispatch | In a guarded test function cause integer division by zero. The matching handler records EXCEPTION_INT_DIVIDE_BY_ZERO and the guest instruction address once. Execution reaches the post-handler marker and exits normally. |
| Threads | CreateThread (0x027a), then resume and wait | Create suspended. Before resume the event log is empty. After resume the worker sees its own TLS initializer, writes 11 and returns 23. Join observes 23, distinct TEBs and stacks, and the original main-thread value 9. Close the handle. |

## Loader controls

Use a test fixture that supplies known mapping ranges and records entry
counts. Keep all checks local to the fixture. Compare with a normal
guest allocation and a known application DLL so a blanket failure or
empty enumeration cannot pass.

| Case | First dependency | Expected observation |
| --- | --- | --- |
| Registration | Native bootstrap registration | The designated native program registers once. A second registration fails and the first entry still receives the handled fault. A separate wrong-origin fixture cannot register. |
| Windows dispatch | Windows ARM64 fault dispatcher | A guest fault enters the registered handler on the recovery stack. Record one entry and check its stack bounds. A nested fault or insufficient recovery stack ends that process with one diagnostic and no retry loop. |
| LXE control | Ordinary Linux signal delivery | A separate LXE fixture raises a handled SIGUSR1. Its handler runs once, execution resumes and the Windows entry count stays zero. |
| Release | VirtualFree | Releasing a translator reservation fails. The reservation remains occupied and the next guest marker runs. Releasing a matching guest reservation succeeds. |
| Permissions | VirtualProtect | A change on a translator page fails and its original protection remains intact. A guest data page accepts the same valid change. |
| View lifetime | UnmapViewOfFile | Removing a translator view fails and leaves it mapped. An ordinary guest view unmaps successfully. |
| Address space | VirtualQuery | Each recorded translator address lies in a returned region whose state is reserved or committed. No such region reports MEM_FREE. |
| Module list | Guest loader enumeration | The executable and loaded private DLL appear. No module range overlaps the translator. |
| Toolhelp | Module snapshot and iteration | A fresh snapshot contains the private DLL and executable and omits the translator. Close the snapshot handle. |

Repeat the thread case with guest stack growth at the guard page
(0x0319). Check growth relative to guest RSP while native SP remains
inside its own stack. Until worker stopping exists, expect rejection of
0x0318 modes 0 and 3. Once available, check stop during a blocked wait
and verify that thread exit (0x0002) leaves the main thread alive.

## Expected AMD64 service traces for output and arguments

These are source predictions for the direct-entry programs above. Assume
eager binding, no CRT startup, no guest TLS callbacks, no DLL initializers
with side effects, uncontended locks and no open child jobs or registry
hives. Use explicit ExitProcess in both fixtures. The argument fixture
compares UTF-16 locally and reports its result only through the exit code.

**Startup.** The loader maps images, resolves imports, prepares the PEB,
TEB and command-line pointers and selects the entry. Those are loader
operations. They contribute no AMD64 service issued by the fixture.
In kernel/src/task/loader/windows/tls/start_x86.rs an empty startup
sequence goes directly to entry. Otherwise each attach callback gets
three register arguments (module, reason 1, null). Its own calls depend
on the image. A failed DllMain instead ends startup via 0x0001 with two
register arguments (0, 0xc0000142). Log any bootstrap registration or
native translator allocations separately. Their sequence cannot be
deduced from the AMD64 program.

| Step | Win64 call and argument count | Service arguments | Guest stack arguments |
| --- | --- | --- | --- |
| Output 1 | GetStdHandle(-11), 1 | None. The kernelbase stub sign-extends ECX. | None |
| Output 2 | WriteFile, 5 → WxeDispatchWrite, 5 → WxeWriteFile, 5 | 0x02ba, 5. R10 = stdout pseudo-handle, RDX = buffer, R8 = 3, R9 = address of count. | One. The 64-bit null OVERLAPPED pointer at guest RSP + 40 must be readable. |
| Output 3 | ExitProcess(37), 1 → WxeDispatchExit, 1 → WxeExitProcess, 1 | 0x0001, 2. R10 = -1, RDX = 37. | None |
| Arguments 1 | GetCommandLineW, 0 | None. The stub reads the pointer at WXE_CRT_SCRATCH_BASE + 0x808. | None |
| Arguments 2 | Local parse and comparison, then ExitProcess(0), 1 through the same chain | 0x0001, 2. R10 = -1, RDX = 0 on success. | None |

**Trace check.** Expect exactly 0x02ba then 0x0001 for output and only
0x0001 for arguments under those assumptions. The translated transport
0x2000 takes one native pointer to the seven-word register record per
forwarded service. Count the number in guest RAX once. The native
transport adds no guest stack slot. The 40-byte offset is the return
address plus 32 bytes of home space at the service stub.

**Source checks.** Under libs/libwxecore, follow routes/dll/kernel32.dll.txt
and kernelbase.dll.txt to src/wxedll.rs. In win32/pipes.c a null overlap
skips descriptor and completion-port work. The kernel still reads slot
five in kernel/src/syscall/windows/overlapped.rs before processing bytes.
In win32/children.c the exit path sets the shutdown flag, releases child
state and calls wxe_registry_exit from registry_hive.h. With empty tables
and no contention these scans issue no services. The final exit_process_stub
expands the one-argument API into the two-argument termination service.

## Expected AMD64 service traces for files and environment

Use the same direct startup, register order (R10, RDX, R8, R9) and
two-argument exit as above. Offsets below are bytes relative to guest
RSP at the service. Neither fixture prints output. The parent assigns
an unused absolute scratch path and sets the environment before launch.

### File round trip

Use an ordinary synchronous disk file, no directory watches and no
overlapped operation. Supply a valid count pointer on every transfer.
Make the second read a **positive-length** request at EOF.

| Step | Service | Argument count and registers | Stack slots |
| --- | --- | --- | --- |
| CreateFileW | 0x0106 | 7. Path, GENERIC_WRITE, share 0, null security attributes | +40 CREATE_NEW (1), +48 FILE_ATTRIBUTE_NORMAL (128), +56 null template |
| WriteFile | 0x02ba | 5. Handle, address of 41 00 42 (hex), 3, count pointer | +40 null |
| CloseHandle | 0x0003 | 1. Write handle | None |
| CreateFileW | 0x0106 | 7. Same path, GENERIC_READ, share 0, null security attributes | +40 OPEN_EXISTING (3), +48 128, +56 null template |
| ReadFile | 0x02b9 | 5. Read handle, destination, 3, internal count pointer | +40 null |
| ReadFile at EOF | 0x02b9 | 5. Same handle, destination, 1, internal count pointer | +40 null |
| GetFileType inside WxeDispatchRead | 0x0290 | 1. Read handle. FILE_TYPE_DISK (1) keeps EOF successful with count zero. | None |
| CloseHandle | 0x0003 | 1. Read handle | None |
| DeleteFileW | 0x029a | 1. Same path | None |
| ExitProcess | 0x0001 | 2. Current process (-1), status 0 | None |

In kernel/src/syscall/windows/mod.rs, wxe_create_file reads slots five
and six on this path. Creation is a DWORD even though the slot is eight
bytes wide. The seventh argument is part of the call ABI and is unused
here. In libs/libwxecore/win32/pipes.c, WxeDispatchRead passes a local
count to WxeReadFile and copies it back on success. Its extra file-type
query occurs only on a successful empty read with nonzero request size.
For ordinary handles dispatcher.c routes WxeDispatchClose through
dispatch_close (WxeCloseHandle). The generated stub converts NtClose
status to a Boolean.

### Environment lookup

Use a fixed 32-unit UTF-16 destination. Do not query sizes first. Start
a separate native ARM64 control process to check its architecture value.

| Step | Service | Argument count and result | Stack slots |
| --- | --- | --- | --- |
| GetEnvironmentVariableW for PROBEKEY | 0x0221 | 3. Name, buffer, 32. Inherited ProbeKey=Grün yields 4 and a terminator. | None |
| GetEnvironmentVariableW for a known absent name | 0x0221 | 3. Name, buffer, 32. Returns 0 and sets error 203. | None |
| GetLastError immediately | Local | 0. Read 203 at guest GS + 0x68. | None |
| GetEnvironmentVariableW for PROCESSOR_ARCHITECTURE | 0x0221 | 3. Name, buffer, 32. Expect 5 and AMD64. | None |
| ExitProcess | 0x0001 | 2. Current process (-1), status 0 | None |

The environment path in kernel/src/syscall/windows/crt.rs folds ASCII
key case and counts UTF-16 units. A null buffer or insufficient capacity
for a present value would return the required size including the
terminator. The missing-key error distinguishes absence from an empty
value. All numbers are source predictions from the AMD64 routes and
src/wxedll.rs, pending a translated guest trace.
