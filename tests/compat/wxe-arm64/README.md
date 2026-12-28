# ARM64 WXE user-mode probes

From the repository root, use the matching Clang, LLD and LLVM tools
and a host Rust compiler.

```sh
python3 -B scripts/arm64/build-wxe-user.py
python3 -B tests/compat/wxe-arm64/check.py .work/wxe-user
python3 -B tests/compat/wxe-arm64/unwind.py
```

The first command builds 13 DLLs and 18 freestanding PE32+ tests.
The second validates their imports, service stubs and exports using LLVM
and the production PE reader. It also runs host tests for valid and
malformed FH3 and FH4 metadata. The third executes the unwind decoder on
the host. None of these commands boots the guest.

Use a private guest disk with the ARM64 WXE loader and services enabled.
Place the DLLs in `C:\Windows\System32` and the EXEs in writable
`C:\test`. Keep at least one ordinary nonempty ASCII environment variable.
Run each EXE as a separate process. Expect **42** except for the
deliberate DLL initialization failure below. For the window probe start
the compositor and install a matching ARM64 /System/bin/wxeui and
/Libraries/libanyui.so in the guest. The login screen suffices.

| Image | Checks |
| --- | --- |
| wxe-gdi.exe | Memory DCs, top-down and bottom-up DIBs, BitBlt and pixel checks |
| wxe-window.exe | Class registration, subclass chain, paint, FillRect, TextOutW, timer, cross-thread send and post, destruction |
| wxe-libraries.exe | Process and thread callbacks, TLS and dynamic loading |
| wxe-refused.exe | Expect STATUS_DLL_INIT_FAILED before entry |
| wxe-calls.exe | Stack arguments, invalid addresses and unknown service numbers |
| wxe-traps.exe | ARM64 assertion and division exception dispatch |
| wxe-ntdll.exe | Native termination |
| wxe-threads.exe | Thread return, TEB and handle lifetime |
| wxe-context.exe | Registers of computing, waiting and unstarted threads |
| wxe-x18.exe | Per-thread ARM64 TEB pointer under scheduling pressure |
| wxe-cxx-simple.exe | Typed throw across a call without static TLS |
| wxe-cxx.exe | FH3 and FH4, inheritance, copies, cleanups, rethrow, replacement exception, thread and local static guards |
| wxe-cxx-terminate.exe | A throw across noexcept reaches the installed terminate handler |
| wxe-cxx-runtime.exe | Global initializer, new/delete, dynamic cast, std::exception, type info, atexit and purecall |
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

Clang 21 emits FH3 on this target. The same C++ executable calls a
handwritten ARM64 function in `cxx-fh4.s` with compressed FH4 tables.
Its result depends on a cleanup funclet, a typed catch copy and indexed
continuation. The fixture tests this encoding independently of MSVC.
The local static uses the compiler's TLS epoch check. WXE keeps the
thread epoch conservative so the guard always takes the acquire path.


The ARM64 GUI probes target Unicode windows and same-process messaging.
ANSI message aliases pass scalar values without translating strings.
Window filters match the specified HWND directly. Common controls cover
initialization and subclassing. The shared GDI text path uses the UI host
for masks and lacks the DirectWrite outline fallback above 256 px/em.
