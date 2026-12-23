# ARM64 code in Android apps

Status: translator chosen, not yet part of AXE. ARM-only apps are still
refused with a clear message.

## Choice: dynarmic

| Candidate | Result |
|---|---|
| dynarmic (0BSD) | A64 frontend and x86-64 backend as a library, callbacks for memory, system calls and exceptions. Chosen. |
| QEMU user mode (GPL-2.0) | Complete and used as the reference for correctness. A whole process emulator, and slower. |
| Berberis (Apache-2.0) | The public code decodes RISC-V only. |
| FEX, box64 | Translate x86 for ARM hosts, the opposite direction. |

The parts dynarmic links are under 0BSD, MIT and Boost licenses.

## Measurement

`tests/axe/arm64/compare.py`, best of five runs on a Ryzen 9 9950X that
was also busy with other work. Values are multiples of the native time.
All results were identical to native code.

| Test | native (ms) | QEMU 10.2.1 | dynarmic a466015 |
|---|---:|---:|---:|
| hash | 63 | 2.4x | 2.7x |
| sort | 92 | 2.3x | 2.1x |
| calls | 23 | 8.7x | 3.4x |
| interp | 46 | 22.9x | 2.7x |
| virtual | 66 | 12.3x | 1.9x |
| copy | 42 | 6.1x | 3.4x |
| table | 20 | 4.0x | 3.9x |
| nbody | 42 | 21.0x | 4.6x |
| mandel | 23 | 6.7x | 9.9x |
| blend | 31 | 19.7x | 3.2x |
| matrix | 103 | 22.3x | 2.0x |
| atomic | 112 | 0.5x | 15.0x |

Geometric mean without `atomic`: QEMU 8.7x, dynarmic 3.2x. QEMU leaves out
the bus lock while a program has one thread, so its `atomic` value says
nothing about apps, which always have several.

This was measured on a Linux host, not in anyOS.

## Work before the first app

1. Library below `libs/` without Android in its interface, shared with MXE.
2. Exclusive accesses without the global monitor lock, then the missing
   LSE instructions. Scalar floating point is the next weak spot.
3. Instruction tests with random inputs against QEMU.
4. Android's native bridge: app libraries translated, system libraries
   native, calls and callbacks converted between both.
5. Translated code kept between starts, bound to the app file and the
   translator version.
