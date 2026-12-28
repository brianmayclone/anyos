# ARM64 WXE user-mode probes

From the repository root, use the matching Clang, LLD and LLVM tools
and a host Rust compiler.

```sh
python3 -B scripts/arm64/build-wxe-user.py
python3 -B tests/compat/wxe-arm64/check.py .work/wxe-user
python3 -B tests/compat/wxe-arm64/unwind.py
```

The first command builds 21 DLLs (including three fixtures) and 33 freestanding PE32+ tests.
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
| wxe-child.exe | Child command line, current directory, environment, stdout |
| wxe-spawn.exe | x86 and x64 rejection, inherited pipe, thread handles, context, priority, suspension, termination |
| wxe-port.exe | Completion packets, timeout, FIFO order and overlapped disk I/O |
| wxe-pool.exe | Work callback, timer, signalled wait and timeout |
| wxe-base.exe | API set import, calendar, locale, mapping, process and thread queries |
| wxe-files.exe | File operations |
| wxe-registry.exe | Registry write and read |
| wxe-random.exe | BCryptGenRandom |
| wxe-net.exe | TCP and UDP over IPv4 loopback and overlapped TCP completions |
| wxe-ole.exe | GUID creation and HGLOBAL stream |
| wxe-combase.exe | Windows Runtime string operations |
| wxe-shell.exe | Known folder path |
| wxe-paths.exe | SHLWAPI path helpers |
| wxe-version.exe | File version information |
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

## Installed runtime

The regular ARM64 image builder includes wxe, wxelaunch, wxeui, libanyui
and 18 native runtime DLLs in /System/Library/WXE/arm64. The service
manager starts setup at boot. The launcher checks the installed files
in drive C before spawning a program. Intel programs require translation.
Neither an Intel runtime nor the probe executables are part of the image.

Build the probes above and use a fresh ARM64 data disk with its matching
graphical kernel, the registry writer and the stock account picker.

```sh
python3 -B tests/compat/wxe-arm64/image.py
```

The test stages sixteen ARM64 programs on a temporary disk copy. It also
builds two minimal Intel programs (x86.exe and x64.exe) with Clang and
LLD. Keep these alongside wxe-spawn.exe for manual tests. CreateProcess
must reject both with error 216. The test signs in as UID 1000. Terminal runs each program with wxe from the drive C test directory.
The test checks all sixteen exit codes and the console marker. Use --image,
--kernel and --fixtures to select different local build outputs. QEMU virt
uses cortex-a72, virtio GPU and input devices. The kernel requires a
firmware random seed here since the CPU lacks RNDR.
The guest uses the stock German keyboard layout without a password.

## Export coverage

[Per-DLL counts](coverage.tsv) compare missing.txt from 5d7adb4dc and
a24ddad0a, grouped by the DLL before each exclamation mark. The 143 rows
include API contracts resolved through host libraries. Multiple contracts
can refer to the same implementation. The counts measure import coverage
and do not establish full behavioral compatibility.

| Library | Missing before | Missing after |
| --- | ---: | ---: |
| kernel32 | 769 | 466 |
| kernelbase | 328 | 161 |
| api-ms-win-* | 764 | 405 |
| advapi32 | 269 | 228 |
| ole32 | 123 | 101 |
| shlwapi | 115 | 64 |
| shell32 | 78 | 70 |
| bcrypt | 22 | 21 |
| version | 11 | 0 |
| combase | 35 | 21 |
| All manifest entries including unchanged DLLs | 5657 | 4680 |

Winsock uses a separate definition file outside the manifest. Comparing
named exports with llvm-readobj --coff-exports gives 82 missing before
and 21 after for ws2_32. ARM64 exports 61 matching names plus InetPtonW.

The link_scripts column counts local tests/compat/build-pe*.sh scripts
mentioning the DLL or its import library, once per script. Across 479
scripts the priority order by references was kernel32 (309), advapi32
(45), ole32 (23), shlwapi (8), ws2_32 (7), shell32 (6), bcrypt (3),
version and combase (2 each). This sample approximates application use.
KernelBase and API contracts follow the corresponding host implementations.

First-thread duplicates require same-process, same-access duplication
without inheritance. Completion ports support manual posts, disk files
and Winsock sockets. They do not throttle concurrency or handle named
pipe completions. Remaining gaps include transactional registry operations
and general COM class activation. BCrypt support covers BCryptGenRandom.
