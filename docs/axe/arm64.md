# ARM64 code in Android apps

Status: apps that only have ARM64 libraries install and start like any other.
AXE prefers an x86-64 build where a store offers one. Libraries for 32-bit
ARM are not supported, and AXE says so.

## Choice: dynarmic

| Candidate | Result |
|---|---|
| dynarmic (0BSD) | A64 frontend and x86-64 backend as a library, callbacks for memory, system calls and exceptions. Chosen. |
| QEMU user mode (GPL-2.0) | Complete and used as the reference for correctness. A whole process emulator, and slower. |
| Berberis (Apache-2.0) | The public code decodes RISC-V only. |
| FEX, box64 | Translate x86 for ARM hosts, the opposite direction. |

The parts dynarmic links are under 0BSD, MIT and Boost licenses.

## Library: libs/liba64

`include/a64.h` is the whole interface. It runs user code and knows nothing
about Android: system calls, code addresses and changed code are callbacks,
memory is that of the process. AXE and MXE share it.

`scripts/build_a64.py OUTPUT [--ndk BIN]` builds one static archive from
pinned sources, for Linux or for Android. `dynarmic.patch` holds our changes:

- Atomic instructions (LSE, LDAPR) and exclusive accesses use the locked
  instructions of the processor instead of one global lock.
- Ordered loads are plain loads, barriers only cost something where x86-64
  needs one.
- Scalar floating point stays in vector registers.
- Branches and conditional selects use the flags of the processor while they
  still belong to the last comparison, instead of reading them from memory.
  The way back to the start of a loop comes first.
- Translation goes on behind a conditional branch, up to 128 instructions and 16 ways
  out. Short loops are repeated inside one block. Registers are then written back
  only where a block is left, in code of its own that is rarely run.
- Address calculations become part of the load or store, and flags survive
  instructions that do not change them.
- Every indirect jump and every return looks for its target itself, which the
  processor predicts better than one shared jump.
- Short functions become part of the block that calls them, if `stable` says that their
  code does not change. Dropping the translation of such a function also drops the
  blocks it is part of. Translating takes up to 7 % longer for it.
- Halves of vectors stay in vector registers.
- A value that is needed again is copied to a free register, not to memory.
- `yield` no longer raises an exception.
- Unknown instructions stop at once. Before, the translator read on behind
  them, even past the end of the code.
- A block has room for 256 instructions at first and grows if it needs more. Room for
  4096 went back to the system after every block, which was two thirds of all system
  calls while a .NET app started.
- A thread needs little memory before it runs code: no translations of its own
  instead of 3.9 MB, and its jump table of 16 MB only takes up the pages in
  use. Firefox with one page went from 6.8 to 2.8 GB on Linux.
- Translating keeps the `errno` of the app.
- No signal handler of its own. Faults belong to the process. Its handler of
  SIGSEGV or SIGBUS can ask `a64_fault(cpu, &ip)`: for an access of translated
  code to memory it changes the instruction pointer, and `a64_run` returns
  `A64_FAULT` with all registers as before that instruction. This has to be
  asked for with `exact_faults` in `a64_config`: then every translated block has
  a table behind its code. Registers are not written before each access, the table
  names the code that writes them after a fault. In the measurement below this
  costs about a tenth on average, a loop that only copies takes twice as long.
  Without it `a64_fault` returns 0. A shared cache can hold both kinds.

Native functions can be called without leaving `a64_run`: with `call` in
`a64_config` the owner gets every address that `fetch` refused, with all registers
complete, and may run the guest again inside. This saves about 10 ns per call.

An exclusive store compares the value, not whether the address was written
in between. A value that changed and changed back is not noticed (ABA). The
usual loops made by compilers are not affected.

`tests/axe/arm64/check.sh` tests the interface with code that changes itself,
77 atomic cases, every condition after 35 kinds of comparison and random data processing
instructions against QEMU, and
four threads that share counters, a lock and a store-load ordering test.
`blocks.py` compares random programs with branches, loops, loads, stores, vectors
and conditional selects, once more with exact faults, and once more with memory that is not accessible.

## Measurement

`tests/axe/arm64/compare.py`, best of five runs on a Ryzen 9 9950X that
was also busy with other work. Values are multiples of the native time.
All results were identical to native code.

| Test | native (ms) | 23 December | 26 December, before | now | now, `exact_faults` |
|---|---:|---:|---:|---:|---:|
| hash | 85 | 2.8x | 2.5x | 1.8x | 1.8x |
| sort | 112 | 2.2x | 1.9x | 1.5x | 1.5x |
| calls | 31 | 3.6x | 3.8x | 2.5x | 2.9x |
| interp | 62 | 3.2x | 2.8x | 2.0x | 2.2x |
| virtual | 78 | 2.1x | 2.4x | 1.9x | 2.0x |
| copy | 49 | 3.5x | 3.5x | 1.1x | 2.3x |
| table | 28 | 3.8x | 3.7x | 1.5x | 2.0x |
| nbody | 50 | 3.5x | 3.5x | 2.6x | 2.6x |
| mandel | 24 | 5.1x | 3.8x | 1.7x | 1.7x |
| blend | 42 | 3.2x | 3.6x | 1.9x | 1.7x |
| matrix | 108 | 2.1x | 1.7x | 1.3x | 1.3x |
| atomic | 128 | 2.1x | 1.8x | 1.7x | 1.9x |

Geometric mean without `atomic`: 2.9x before, now 1.75x. With `exact_faults` 3.2x
before and now 1.95x. The first column of results is from an earlier run. QEMU 10.2.1
was at 8.8x there.
dynarmic without our changes was at 3.2x in an earlier run, and at 15.0x in
`atomic`. 
Apps start hardly faster: in one comparison with kept translations OpenTTD
used 2.2 instead of 2.5 s of processor time and Unciv 1.5 instead of 1.6 s.
Most of a start is not translated code.

This was measured on a Linux host, not in anyOS.

## Bridge: bin/axe/runtime/bridge

ART loads `libaxebridge.so` as its native bridge when the APK has libraries
for ARM64 and none for x86-64. Only the libraries of the app are translated.
ART, libc, graphics and every other system library stay native.

- Both sides share one address space. A pointer means the same everywhere.
- Integers, pointers and floating point values follow the same order in both
  calling conventions, so one conversion fits almost every function without
  a list of signatures. Special functions exist only where the two differ:
  variable arguments, structures such as `stat`, signals, threads, `dlopen`
  and JNI calls with variable arguments.
- ARM64 code is never executable for the processor. When native code calls
  an unknown callback, the fault leads into the translator.
- The app sees an ARM64 device in `Build` and `os.arch`.
- Some apps bring only a small helper for x86-64 and forgot the program itself.
  If the ARM64 code is more than four times as large, AXE runs that.

### Faults an app answers itself

Go, Mono and .NET turn a read at an empty address into an exception of their
language. When such a library is loaded, `want_exact_faults` gives every thread
exact faults from its next call on, which costs time (see the table above).
Other apps stay without. The handler runs in place of the interrupted code with
all its registers, can change them, and either returns or leaves with
`longjmp`. A fault inside the handler ends the app, as in Linux. The guest can
never block these signals: Go blocks all of them around the start of a thread,
and ART needs them.

`tests/axe/bridge` calls a library in both directions. A call out of
translated code takes about 27 ns (before 37 ns), a callback about 290 ns on the machine above while it was busy.

## Translated code is kept

All threads of an app run the same copy of their translations. They stay in memory
until the app ends, and the next start translates again.

- Nothing in translated code belongs to a thread. Its callbacks and tables are in
  its state, which a register points to.
- Code is read and translated without a lock. Writing the block takes it.
- A link from one block to the next is a relative distance at an address divisible by 4.
  It is changed in one piece, while other threads run the code.
- A block that is dropped gets a jump at its start to code that looks for the new one.
  Its memory is not used again, because a thread may still be in the middle of it. When
  the memory is full, all threads go over to a new area.

VS Code for macOS, which has nine processes with many threads, took 3.2 instead of
4.1 GiB on a Linux host, 0.97 instead of 1.55 GiB of it for translated code. The speed in
the measurement above did not change.

A bridge that is built with `-DAXE_KEEP_CODE` also keeps them in a file for the
next start: `.translated/code` in the private data of the app. That is for
measurements. No image contains such a bridge, and no setting turns the file on
in others. They delete the file of an earlier version. With the file:

- A block is only taken over if the ARM64 code it was made from is still the
  same, byte for byte. Only code of libraries is kept, not what an app
  generates itself.
- The file belongs to one APK, one build of the translator and one kind of
  processor. Otherwise it starts anew. Checksums find damaged parts, which are
  translated again.
- Every address in a block is recorded and set again when it is loaded, so
  the translator may be at a different place. Libraries of the app return to
  the place they had before. It is chosen at random once for every installed
  app, different for each. The app therefore does not get new library
  addresses at every start.
- One low-priority thread appends new blocks every two seconds. One process
  writes at a time. At 256 MiB the file is full and only read.

`tests/axe/arm64/cache.py` compares more than 500,000 stored blocks with new
translations in another process, and damages the file in 80 ways.

| Time until the content is there | before | first start | later starts, with the file |
| --- | --- | --- | --- |
| Kid3, Linux host | 3.3 to 3.8 s | 3.0 s | 1.2 to 1.3 s |
| Disc Tracker, anyOS in a VM | 19 to 21 s | 7.5 s | 6.2 to 7.4 s |

These are single runs. In anyOS 99 % of the blocks came from the file at the third start, so
what remains there is not translation.

## Apps tried

Of 48 ARM64-only apps from F-Droid and IzzyOnDroid, picked at random, 42
showed their content and stayed alive in the Android tree on a Linux host.
The others: two have no window to show or end without a document, one needs
audio and one launcher stays empty. Two show their content, but too late or
with too few colors for the automatic check. This says that they start, not that all functions work. Apps operated
in anyOS itself are in the [compatibility list](../app-compatibility.md).

Later the same day 28 ARM64-only apps were among the [modern apps and games](apps.md).
They needed the following additions:

- Go programs install signal handlers with direct system calls, use a signal stack
  and read registers that describe the processor. The bridge answers for these.
  A signal that arrives in translated code waits for the end of the block. The
  signals its handler wants blocked are then blocked by the bridge, or handlers
  would pile up until the signal stack is full.
  Signals also wait while the thread holds a lock of the bridge or is in `malloc`,
  because the handler may need both, and while its registers are saved or taken back.
- The child of `vfork` shares the memory of its parent, and with it the registers of
  the translated code. `vfork` is therefore a `fork`. Python uses it to start programs.
- Apps may bring ARM64 programs and start them as processes. `libaxe.so` notices this
  in the `exec` and `posix_spawn` functions and starts `/system/bin/axe-arm64` instead,
  which runs the program in the bridge. GoDroid plays with GNU Go this way.
  A program that makes the system call itself is not covered.

MXE, the layer for macOS programs, uses the same library. It added two things:

- Instructions that sign and check pointers work as on a processor without this
  feature: nothing is signed, and the jumps and returns that check first just go on.
- The time counters `CNTVCT_EL0`, `CNTPCTSS_EL0` and `CNTVCTSS_EL0` run at 1 GHz like
  `CNTPCT_EL0`. `tests/axe/arm64/signed.c` tests both.

## Open

1. Disc Tracker still needs six seconds in anyOS, on the Linux host one.
   Kid3 may report a destroyed mutex of a system library while it closes.
2. Handlers for faults are called only for libraries of Go, Mono and .NET, see
   below. Crash reporters of other apps do not see faults in translated code.
3. C++ exceptions cannot cross native functions, `dlclose` does nothing.
4. Vulkan runs on the processor, see [graphics](graphics.md).
