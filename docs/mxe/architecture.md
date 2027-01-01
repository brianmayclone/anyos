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

Our libraries exist as source, so they are also compiled for ARM64
(`MXE_ARCH=arm64 system/mxe/libraries.py`). The translator runs the program
together with these libraries. The crossing to native code lies at the C level,
where signatures are known. Crossing at Objective-C level would need the
signature of every message.

The translator, `libs/liba64`, is shared with AXE
([#2218](https://github.com/brianmayclone/anyos/issues/2218)). The crossing is
`system/mxe/runtime/src/arm64.rs`:

- Both sides share one address space. Code of the program is mapped readable but
  never executable, so a jump to a function of the host ends the translated code.
- Integers and floating point values go in order through registers on both
  sides, so one conversion fits most functions. `special` lists the others:
  unnamed arguments, which are always on the stack on ARM64, argument lists,
  functions as arguments, `long double` and pairs of floats.
- A function of the program that native code calls gets a small native function
  in its place (`callable`). Never store an address of the program where native
  code calls it without this step.
- Each thread has a second stack for the program. TPIDRRO_EL0 points to the block
  with its thread-local variables.
- A signal that arrives within translated code waits until the current piece of
  code ends, because the registers of the program are only known there.
- A fault of the program itself (bad access to memory, undefined instruction,
  BRK) is precise: `a64_fault` gives the registers before the instruction, and
  `runtime/src/arm64/faults.rs` calls the handler like macOS does, on the signal
  stack if there is one. The handler can change registers and the program
  counter or leave with `siglongjmp`. Java needs this: HotSpot finds null
  pointers and stops its threads through such faults.
- A thread can also have its faults sent to a port (`thread_set_exception_ports`,
  `runtime/src/sys/exception.rs`), in Intel code too. It waits while the receiver
  reads and changes its registers with `thread_get_state` and `thread_set_state`.
  SpiderMonkey offers WebAssembly only with this. Ports of the whole process
  and registers of threads that run are refused.
- Translated code is shared by the threads and stays in memory until the program
  ends. For installed programs it also goes to a file in
  `~/Library/Caches/org.anyos.mxe`, so the next start need not translate again.
  Other programs of the user can write there. So the file is sealed with a key
  from the anyOS keyring, which `mxe` gives only to the processes it has started
  (`code_key.rs` on both sides). Every block is copied, checked and only then
  used. A process that gives up its rights forgets the key before, and can still
  use what it has opened. Images of translated programs have the same addresses
  in each start, or the kept code would not fit.
- Before a `fork`, all other threads leave translated code. The child would
  otherwise inherit locks of the translator that nobody releases.
- Dates (`NSDate`) usually live in the pointer itself, as on macOS: one bit marks
  such a pointer, four name the class, 59 hold the value (`system/mxe/objc/runtime.h`,
  `__NSTaggedDate` in `foundation/value.m`). Programs such as kitty keep dates
  without counting references and crash otherwise. Code that reads the first word
  of an object has to ask `small()` or `MXE_IS_SMALL` before.
- `setjmp`, thread-local variables and the messenger of Objective-C are written
  in ARM64 assembly, since they work with registers of the program.
- Loops over many pixels belong into the runtime (`runtime/src/sys/pixels.rs`),
  since the code of our own libraries is translated as well. Painting, scaling
  and converting pictures there reduced the translated code of VLC from 32.9 to
  12.4 seconds of processor time in runs of 45 seconds with a 720p video, on the
  development computer under other load. Sound that came late: 19 parts before,
  3 after.

## Loading a program

[`dyld.rs`](../../system/mxe/runtime/src/dyld.rs) does what the dynamic linker of
macOS does:

1. It picks the code for the processor out of a universal file. The Intel half
   runs if there is one, unless `MXE_ARCH=arm64` is set. A program protected by the
   App Store is refused with a message.
2. It maps the program and then every library it names, each one once. A library
   that is missing ends the start, unless the program marks it as optional or it
   is one of macOS: then only the functions in it are missing.
3. `@executable_path` is the folder of the program and `@loader_path` that of
   the image that asks. `@rpath` tries the run paths of the image that asks, then
   those of the images that loaded it, then those of the program and of all others.
4. Only when everything is mapped, it fills in the addresses, libraries first. An
   image may use a name without saying which library has it.
5. Constant data becomes read-only and the initializers run.

A library opened later with `dlopen` goes the same way. If it fails halfway, the
list of images is as before.

Names of libSystem that belong to the host come from
[`symbols.rs`](../../system/mxe/runtime/src/symbols.rs). Everything else is a real Mach-O
library below `/System/mxe/root`, built by
[`libraries.py`](../../system/mxe/libraries.py). XML is one example: libxml2, libxslt,
libexslt and expat are the free originals, and Foundation reads XML with libxml2.

Questions about the system (`sysctl`) are answered in
[`sysctl.rs`](../../system/mxe/runtime/src/sys/sysctl.rs). Programs are told macOS 14.7,
and the real number of processors and size of the memory.

## Language

Programs read the language of the desktop as `LANG`, which the `mxe` command sets
([`language.rs`](../../libs/libmxecore/src/language.rs)). CoreFoundation picks the best
translation that a program brings with it, and English if none fits.

## Short ways

Some functions of libSystem are on the side of the program (`libmxe_quick.dylib`),
because they call it back often or are done before the way to the host is:

- Sorting and searching with a comparison of the program
  ([`system/sort.c`](../../system/mxe/system/sort.c)).
- For ARM64 also copies up to 128 bytes, short texts and locks that nobody holds
  ([`system/quick-arm64.c`](../../system/mxe/system/quick-arm64.c)). A way to the
  host and back costs about 30 ns there.

The host takes its functions for text from
[`libs/libfasttext`](../../libs/libfasttext/strings.c), which looks at sixteen bytes at
a time. The test `quick` compares all of them with simple versions.
[`libs/libraster`](../../libs/libraster/raster.h) turns outlines into rows of
coverage. CoreGraphics gets them in blocks and only adds the colour.

## Folders of a user

Mac programs keep their settings in `~/Library`, for the administrator in
`/Users/root/Library`. `mxe` closes these folders to other accounts at every
start (`libs/libmxecore/src/private`):

- The rights go from the outside to the inside, and are looked at after each
  change. A folder is only touched when nobody else can replace a part of the
  way to it. The administrator uses no `HOME` for which that is not so.
- What belongs to another account is moved to `From other accounts` in the home
  folder. It is never used and never deleted.
- Until everything below is looked at, the top folder has the rights `0x9B00`
  instead of `0xF00`. So a start that was interrupted, or something that could
  not be read, is tried again.
- If a folder cannot be protected, the program does not start and a window says why.

A program that had a file open before keeps it until it ends. Downloads and
unpacked packages lie in `~/Library/Caches/org.anyos.mxe/work` and are installed
through the handle that was checked.

## Metal

In progress. With `MXE_METAL=0` programs see no Metal device.
Qt Quick draws without Metal, except with `MXE_METAL=1` or if the program itself
is linked with Metal, like Shotcut for its preview.
Metal is mapped to Vulkan, so the graphics driver of anyOS does the work. MXE never
runs shaders as processor code by itself.

| Part | Source |
|---|---|
| Framework for programs | [`small/Metal`](../../system/mxe/small/Metal) |
| Layer that shows finished pictures in a window | [`quartz/metal.m`](../../system/mxe/quartz/metal.m) |
| Devices, memory, pipelines and commands on Vulkan | [`metal`](../../system/mxe/metal) |
| Compiled shaders to SPIR-V | [`metal/air.cpp`](../../system/mxe/metal/air.cpp) |
| Shaders as text to compiled ones | [`msl`](../../system/mxe/msl) |

Missing: tessellation, argument encoders, indirect command buffers, texture buffers,
function constants in compiled libraries, tile functions for targets with several
samples, and `MetalPerformanceShaders`.

MXE knows Vulkan only, no card and no maker. Which card does the work is decided
by anyOS behind that interface.

| Way | State |
|---|---|
| [Graphics interface of anyOS](../graphics-api.md) with Mesa's Venus, for all cards | Works in virtual machines that share a card of the host, tried with a GeForce RTX 5090. Real cards are planned there. |
| Lavapipe on the processor, if there is nothing else | Works in MXE, also [used by AXE](../axe/graphics.md) |

MXE tries the devices reported by Venus in order. It skips CPU devices and
releases each unsuitable device before trying the next one. If none works,
MXE releases the Vulkan instance and tries local Lavapipe.
The first successful choice lasts for the process. Set `MXE_METAL=trace` to
print the selected driver and Vulkan device name once.

For the Windows graphics service test, pass `--macos DIR` to
`tests/compat/windows_graphics_service.py`. Put `metal` (built from
`tests/mxe/metal.m`), `test.metallib` and the matching `mxe-host` in DIR.
On older images, use `--kernel` and `--wxe` to supply a matching kernel and
WXE with `WxeGraphicsWorker` in the overlay. With `--as-card` the test
requires a new service worker and a Venus device.
Without it the test expects local rendering. Both runs compare the device
reported by Metal with the host trace and check rendered pixels and compute
results. The model runs on the CPU and cannot establish hardware support.

- Compiled shaders (`.metallib`) hold LLVM bitcode. The LLVM in `mxe-host` reads
  it, and a translator of MXE writes SPIR-V for Vulkan.
- Programs may also bring shaders as text. Metal is a kind of C++, so Clang reads
  it, with a [small patch](../../system/mxe/msl/clang.patch) and a
  [standard library](../../system/mxe/msl/metal_stdlib.h) written for MXE from the
  public description of the language. The result takes the same way as a compiled shader.
- Command buffers, textures, samplers and pipelines become the objects of Vulkan.
- Vulkan has only words of 32 bits in the memory of a thread group. Threads write
  bytes there with two atomic steps, so those beside them stay as they are.
- `MTLDevice` reports what the Vulkan driver can do, and the name of the real card.
- What a program may use is asked through Vulkan when it starts, and Lavapipe always remains. A card that fails is reported to the
  program as a removed device.
- Private buffers lie in the memory of the graphics card, and the program has no
  pointer to them. They are cleared together with the first commands that use
  them. `hasUnifiedMemory` is false with a card that has memory of its own, so
  programs ask for private buffers there. This matters most where kernels write
  many small values that are not next to each other. With an RTX 5090 in a
  virtual machine, spreading a picture of 1280 x 720 over three planes took
  65 ms in the memory of the computer and 0.4 ms in that of the card.
- `newBufferWithBytesNoCopy` puts memory of the program itself into a buffer. Its
  pages change places with those of the card, and the kernel brings the contents
  along, also what other threads write meanwhile
  ([`metal/shared.cpp`](../../system/mxe/metal/shared.cpp)). They stay for the next
  picture. Memory that another process has as well, or that the program may only
  read, is copied before and after each use instead
  ([`metal/copied.cpp`](../../system/mxe/metal/copied.cpp)). Such a buffer is not
  found if a shader reaches it only by its address.
- The pages come back before a `fork`, except those of buffers that the program still
  uses. A child that touches these before `exec` crashes. `posix_spawn` is not concerned.
- One function hands a finished picture to the compositor: picture, size, distance of
  the lines, format, and when the buffer is free again. Today the processor copies each
  picture once, since the compositor cannot show a buffer of the card yet.

Without a graphics card the threads of Lavapipe run at a lower priority than the
program, so its sound goes first.

## Films

A picture that a program wants to share (`kCVPixelBufferIOSurfacePropertiesKey`) lies
in an `IOSurface`, also if it consists of planes for brightness and color. Browsers
hand it to another process this way. A pool gives a surface out again when nobody
uses it. As contents of a layer the host turns it into pixels (`system/mxe/quartz/film.m`).

VideoToolbox decodes H.264, HEVC and ProRes with FFmpeg and encodes H.264 with
[OpenH264](../../third_party/openh264) and ProRes with FFmpeg. Both are built into
`mxe-host` from [`system/mxe/video`](../../system/mxe/video), under the LGPL and the BSD licence.
A decoded picture becomes a Metal texture without a copy. There is no encoder for HEVC.

## Linear algebra

BLAS and LAPACK in Accelerate come from [CLAPACK](../../third_party/clapack),
unchanged and with a small Fortran runtime of MXE.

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
