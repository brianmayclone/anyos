# MXE · macOS Extensibility Experience

MXE runs unmodified macOS programs on anyOS. This page records the design
decision and its reasons. For what works today see [README.md](README.md).

## Decision

MXE is an own implementation with permissively licensed parts. It has three
layers:

1. **Host** (`system/mxe/runtime`): a static x86-64 ELF program written in
   Rust. It maps Mach-O images, binds symbols and provides the C level of
   `libSystem`. It uses the Linux system call ABI that the anyOS kernel
   already offers to LXE and AXE.
2. **Libraries**: Objective-C, C++ and the frameworks are Mach-O libraries
   compiled from source with Clang and `ld64.lld` against our own headers.
3. **Parsers** (`libs/libmacho`, later `libs/libdmg`): safe Rust without
   operating system dependencies. Disk images are read in an ordinary user
   process. The kernel gets no HFS+ or APFS driver, so a damaged image can
   at worst end the installer.

### Why the host uses Linux system calls

macOS programs reach the kernel through `libSystem`. That library, not the
system call numbers, is the stable interface. MXE replaces it and is free to
choose what lies below.

- macOS and Linux share the System V calling convention on x86-64, including
  variable arguments. Mach-O code can call functions of the host directly.
- macOS keeps its thread pointer in GS, Linux in FS. Both fit in one process.
- The same host runs on a Linux development machine. Most tests need no VM.

Programs that issue Darwin system calls themselves need separate handling in
the kernel. This is not implemented.

### ARM64

Our libraries exist as source, so they can also be compiled for ARM64. The
translator then runs the program together with these libraries. The crossing
to native code lies at the C level, where signatures are known. Crossing at
Objective-C level would need the signature of every message.

The translator itself is shared with AXE
([#2218](https://github.com/brianmayclone/anyos/issues/2218)).

## Alternatives and licences

Licences as reported by the projects in December 2026.

| Project | Licence | Use in MXE |
|---|---|---|
| Darling | GPL-3.0, parts APSL | None. It targets Linux with its own server process, and its licence does not fit the anyOS image. |
| Apple objc4, dyld, Libc | APSL-2.0 | Reference for file formats and interfaces. No code is copied. |
| GNUstep base and gui | LGPL and GPL parts | None. Their binary interface differs from macOS. |
| GNUstep libobjc2 | MIT | Reference. Its class layout differs from Apple's. |
| Cocotron | MIT | Candidate for Foundation, AppKit and CoreGraphics. |
| swift-corelibs-foundation (CoreFoundation), libdispatch, Swift runtime | Apache-2.0 | Candidate |
| LLVM libc++, libc++abi, libunwind | Apache-2.0 with LLVM exception | Candidate |
| MoltenVK | Apache-2.0 | Reference for Metal. It maps Vulkan to Metal, MXE needs the opposite. |

A candidate enters the tree only after its files are checked individually and
recorded in `third_party/ORIGINS.md`.

## Rules

- No files from macOS: no frameworks, shared cache, Rosetta, fonts, icons or
  sounds. This also applies to tests.
- No decompiled or leaked Apple code.
- MXE does not bypass FairPlay, App Store receipts, trial periods or other
  licence checks. An encrypted program is rejected with a clear message.
- A program counts as working only after it was started and operated in an
  anyOS guest.
