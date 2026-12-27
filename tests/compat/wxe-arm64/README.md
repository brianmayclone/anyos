# ARM64 WXE user-mode probes

From the repository root, use the matching Clang, LLD and LLVM tools
and a host Rust compiler.

```sh
python3 -B scripts/arm64/build-wxe-user.py
python3 -B tests/compat/wxe-arm64/check.py .work/wxe-user
python3 -B tests/compat/wxe-arm64/unwind.py
```

The first command builds seven DLLs and seven freestanding PE32+ tests.
The second validates their imports, service stubs and exports using LLVM
and the production PE reader. The third executes the unwind decoder on
the host. None of these commands boots the guest.

Use a private guest disk with the ARM64 WXE loader and services enabled.
Place the DLLs in `C:\Windows\System32` and the EXEs in writable
`C:\test`. Keep at least one ordinary nonempty ASCII environment variable.
Run each EXE as a separate process. Success is **42** for all seven.

| Image | Checks |
| --- | --- |
| wxe-ntdll.exe | Native termination |
| wxe-threads.exe | Thread return, TEB and handle lifetime |
| wxe-seh.exe | Two deliberate access faults, software exceptions, recovery and finally |
| wxe-console.exe | MSVCRT arguments, environment, heap and file I/O, four TLS workers, condition barrier and 100000 serialized increments |
| wxe-memory-order.exe | Two-way payload publication via SRW, events and Interlocked |
| wxe-process.exe | KernelBase, module lookup, console, timers, virtual memory, FLS cleanup, file search and unhandled filter |
| wxe-stdio.exe | UCRT FILE round trip, mixed variadic slots, initialization and exit callbacks |

Check the output for both `wxe-console OK threads=4 rounds=100000` and
`wxe-stdio OK atexit=3`. The latter proves the callbacks ran in reverse
order before process termination.

These probes supply their own mainCRTStartup. They exercise selected
MSVC and MinGW runtime interfaces without linking the vendor startup
objects. Wildcards remain unexpanded. Alertable waits have no user APC
delivery, FLS covers the current thread's default fiber and heap calls
use WXE's process heap. UCRT uses accessors for process data. Direct
MSVCRT data imports require the loader's CRT variable mapping.
