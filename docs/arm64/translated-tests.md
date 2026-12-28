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
