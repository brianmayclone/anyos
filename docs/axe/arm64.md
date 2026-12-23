# ARM64 code in Android apps

Status: the translator is a tested library, not yet part of AXE. ARM-only
apps are still refused with a clear message.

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
- `yield` no longer raises an exception.
- Unknown instructions stop at once. Before, the translator read on behind
  them, even past the end of the code.
- No signal handler of its own. Faults belong to the process.

An exclusive store compares the value, not whether the address was written
in between. A value that changed and changed back is not noticed (ABA). The
usual loops made by compilers are not affected.

`tests/axe/arm64/check.sh` tests the interface with code that changes itself,
77 atomic cases and random data processing instructions against QEMU, and
four threads that share counters, a lock and a store-load ordering test.
Loads and stores are only covered by the test programs.

## Measurement

`tests/axe/arm64/compare.py`, best of five runs on a Ryzen 9 9950X that
was also busy with other work. Values are multiples of the native time.
All results were identical to native code.

| Test | native (ms) | QEMU 10.2.1 | dynarmic unchanged | liba64 |
|---|---:|---:|---:|---:|
| hash | 61 | 2.4x | 2.7x | 2.8x |
| sort | 92 | 2.3x | 2.1x | 2.1x |
| calls | 23 | 9.2x | 3.4x | 3.6x |
| interp | 48 | 22.6x | 2.7x | 2.7x |
| virtual | 65 | 12.6x | 1.9x | 1.9x |
| copy | 43 | 6.0x | 3.4x | 4.3x |
| table | 20 | 3.9x | 3.9x | 3.8x |
| nbody | 43 | 21.1x | 4.6x | 3.5x |
| mandel | 22 | 7.0x | 9.9x | 5.0x |
| blend | 31 | 19.5x | 3.2x | 3.2x |
| matrix | 102 | 22.7x | 2.0x | 2.0x |
| atomic | 112 | 0.5x | 15.0x | 2.0x |

Geometric mean without `atomic`: QEMU 8.7x, dynarmic
3.2x, liba64 3.0x. `copy` became slower and is still open. QEMU leaves out
the bus lock while a program has one thread, so its `atomic` value says
nothing about apps, which always have several.

This was measured on a Linux host, not in anyOS.

## Work before the first app

1. Android's native bridge: app libraries translated, system libraries
   native, calls and callbacks converted between both.
2. Translated code kept between starts, bound to the app file and the
   translator version.
3. Faults in translated code reported to the app with its ARM64 registers.
