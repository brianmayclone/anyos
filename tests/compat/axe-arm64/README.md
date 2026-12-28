# Android apps on ARM64

Needs an ARM64 computer with Linux, clang, lld, debugfs and QEMU.

```
python3 scripts/arm64/build-axe-tree.py .work/axe-arm64 --sample
IMAGE_SIZE_MIB=2048 scripts/arm64/build-image.sh --axe .work/axe-arm64 --output build/arm64/anyos-axe.img
python3 tests/compat/axe-arm64/window.py
```

The first command downloads the Android 14 system image, the NDK, the Java
compiler and D8, all with fixed checksums. Whoever runs it accepts the license
of the Android SDK. `ANYOS_AXE_OFFLINE=1` uses the cache only. The tree and the
image are for this computer. They do not belong in the repository.

`window.py` signs in, opens the clock of the system image with `axe window`
and counts the pixels of its background on the desktop.

`vulkan.py NDK` computes and draws with the Vulkan driver of the tree and
checks every number and pixel. NDK is the folder
`toolchains/llvm/prebuilt/linux-x86_64` of the NDK, the shaders need
`glslangValidator`. `inside.c` runs one program of the tree without an app.

Open: the Vulkan driver for a virtual graphics card (Venus), shared services
such as microG and packages of the Store.

## MXE Metal on ARM64 Lavapipe

With an existing AXE cache and Android tree, run offline on ARM64 Linux.
Use the NDK folder described above, clang with lld, llvm-ar, llvm-as
compatible with LLVM 19, and Python 3.11 or later.

```
python3 tests/compat/axe-arm64/metal.py "$NDK" --cache "$CACHE" --tree "$AXE/tree"
```

This builds the C++ backend in `system/mxe/metal` as `libmetal.a` and
links a standalone test in `build/arm64/metal`. It assembles the AIR in
`tests/mxe/metal/shaders.ll`, dispatches 512 threads, checks 16 workgroup
sums and compares all 4096 pixels of a rendered triangle and its background.
The test links directly to the cached software driver and checks for llvmpipe.

Use `--image build/arm64/anyos-axe.img` to run in QEMU on a temporary
copy of a disk with the full AXE tree. Use `--kernel` and `--mkimage`
to override the default tools in `build/arm64`. Without `--tree` or
`--image`, the script only builds the test.

The AXE LLVM and Lavapipe libraries use Android Bionic. A static MXE host
needs separate ARM64 musl builds of LLVM, Clang and Mesa. The current
`scripts/build_mxe_mesa.py` targets x86-64 musl. This probe bypasses the
Mach-O framework, process memory imports and online MSL compiler. It
does not exercise DaVinci Resolve.

## Preparing Mesa for an ARM64 musl host

On ARM64 Ubuntu, check an existing local directory of source archives.
This runs CMake and Meson on two small, header-free C and C++ files.
The check exits unsuccessfully if the musl headers are missing, even if
the archive tests passed. With musl-dev present it also links a static
clock_gettime probe against the local ARM64 startup object and libc.a.

```
python3 -B scripts/arm64/build-mxe-mesa.py "$SOURCES"
```

Use the LLVM 19.1.7, Mesa 25.0.7 and libdrm 2.4.124 archives from AXE.
The fourth input is Ubuntu resolute's
`pool/universe/m/musl/musl-dev_1.2.5-3build1_arm64.deb` (615204 bytes).
Place the four files directly in `$SOURCES`. Their SHA-256 digests are
checked before use. The script uses local tools or unpacks trusted AXE
host tool archives from `$SOURCES/deb` and `$SOURCES/pip` into temporary
storage. It does not install or download packages.

With all prerequisites present, add `--output build/arm64/mesa-musl`
to request a full build into a new directory, with up to three Ninja jobs.
The script checks the LLVM and Clang dependency graph for shared libraries
before building the selected static archives. Intermediate files stay in
`build/arm64/mesa-musl.work`. Repeating the same command after a compile
failure lets Ninja reuse that work. Use a new output path if the sources,
patches or toolchain change.

Test the completed archive with the same AIR checks as the AXE probe.
This uses the installed ARM64 GCC arithmetic builtins and the repository's
LLVM unwinder. It builds and runs a static musl executable in a temporary
directory on ARM64 Linux.

```
python3 -B scripts/arm64/build-mxe-mesa.py "$SOURCES" --test-metal build/arm64/mesa-musl
```

The test runs the precompiled AIR shaders on the CPU Vulkan driver. It
also compiles a Metal Shading Language kernel with the local Clang
libraries, dispatches it and checks the same 16 sums after a threadgroup
barrier. Loading a Mach-O program through MXE is covered below. Venus is
outside the scope of these CPU driver tests.

## ARM64 Mach-O Metal tests

Use a separate copy of the `--full` staging tree from
[the native MXE instructions](../../../docs/arm64/mxe.md). The following
commands replace its host with a static musl executable and add both
Metal test programs. The build uses a nightly Rust toolchain with
`rust-src` and cached Cargo dependencies, LLVM tools, and the same
verified musl package as above. It links only the CPU Vulkan driver.

```sh
stage=.work/mxe-metal
dest="$stage/System/mxe"
export MXE_ROOT="$PWD/$dest/root-arm64" LP_NUM_THREADS=2
python3 -B scripts/arm64/build-mxe-mesa.py "$SOURCES" \
  --metal-host build/arm64/mesa-musl "$dest/bin/mxe-host" --runtime-ref a9cef5cff
python3 -B scripts/arm64/mxe-examples.py --metal --root "$MXE_ROOT" --emit "$dest/tests"
"$dest/bin/mxe-host" "$dest/tests/pipelines" 2
"$dest/bin/mxe-host" "$dest/tests/metal" "$PWD/$dest/tests/demo.metallib"
```

The optional `--runtime-ref` selects only the Rust sources in
`system/mxe/runtime/src` from a local commit. The tested revision includes
the ARM64 Darwin variadic argument bridge needed when Metal reports a
missing function via `NSLog`. Omit the option on a checkout containing
the bridge. The allocator build, dependency manifests and lockfile always
come from this checkout.

For the guest, use a separate disk and an existing compatible kernel.

```sh
bash scripts/arm64/build-image.sh --mxe "$stage" --output build/arm64/mxe-metal.img
python3 -B tests/compat/mxe_native_arm64.py --metal --kernel "$KERNEL" \
  --image build/arm64/mxe-metal.img --log build/arm64/mxe-metal.serial
```

The two-thread test verifies 64 output values per pipeline. The larger
test checks AIR, MSL, rendering, buffer sharing, texture formats and
CoreVideo. It intentionally submits a malformed shader and checks the
compiler diagnostics. A successful run ends with `159 checks, 0 failures`.

## CAMetalLayer window

The same `--metal` examples build includes `metal-layer-arm64`. It presents
a 480×300 BGRA drawable through an AppKit view. A vertex shader covers
the viewport and a fragment shader draws a ringed planet and a moon.
The application checks the presented IOSurface, keeps the window visible
for eight seconds and closes it. Run the separate display test on the
same prepared image to check the compositor and save the desktop.

```sh
python3 -B tests/compat/mxe_native_arm64.py --metal-window --kernel "$KERNEL" \
  --image build/arm64/mxe-metal.img --log build/arm64/orbit.serial \
  --screenshot build/arm64/orbit.png
```

The test locates the moon in a QEMU screen capture and compares 36,424
foreground pixels with the expected colours. It allows up to 0.1% to
differ at edges. The star field and gradient are excluded. This checks
one software-rendered frame at the stock display scale.

### Compute texture formats, multiple render targets and MSAA

The `--metal` examples build includes `metal-formats-arm64`. Run it
directly with the staged host or use the opt-in guest check.

```sh
"$dest/bin/mxe-host" "$dest/tests/metal-formats-arm64"
python3 -B tests/compat/mxe_native_arm64.py --metal-formats --kernel "$KERNEL" \
  --image build/arm64/mxe-metal.img --log build/arm64/formats.serial
```

For RGBA16Float, RGBA32Float and BGR10A2Unorm (94), dispatch a mirror
and channel swap, then undo the swap in place. Compare 128 shader values
and the raw texture bytes after each dispatch. This covers `read`, `write`
and `read_write` on standalone 2D textures. If the driver only allows
RGB10A2 storage writes, MXE uses a compatible view and swaps R and B in
the shader. A second packed-format pass writes through a BGR10A2 view
of an RGB10A2 texture and verifies the bytes on the underlying texture.
The probe reports allocation of BGRA10_XR (552) separately.
MXE currently lacks the extended-range encoding for that format.

For both floating-point formats, put a linear 2D texture and a CPU-visible
buffer at the same nonzero offset in a placement heap. Write 128 pixels
through the buffer, swap channels in place through a compute shader and
check the aliased bytes, row padding and neighboring allocation. The
RGBA32Float input includes a low bit that conversion to half would lose.

The 3D color lookup table uses a separate automatic heap. Upload a 4×4×4
volume with padded rows and planes, convert it in a compute encoder, then
generate its 2×2×2 and 1×1×1 mipmaps in a blit encoder. Compare all 73
voxels with an analytic CPU reference. A second compute encoder verifies
27 trilinear samples and nine explicit mip samples at clamped coordinates
that distinguish the selected mip level from the base image.

The odd-size case generates a 5×3×7 → 2×1×3 → 1×1×1 chain in an automatic
heap for both float formats. The CPU maps each destination center into
the previous level, weights eight clamped neighbors in double precision
and rounds each generated level to the texture format. The nonlinear
input distinguishes linear filtering from averaging the entire footprint.
Check all 112 voxels and nine normalized positions at LOD 0, 0.5, 1, 1.5
and 2. Compare the base exactly. The absolute blit tolerance for generated
levels is 2⁻¹⁰ for half and 2⁻¹⁹ for float, with an additional 2⁻¹⁹ for
sampling. Check row and plane padding, guards around readback and the
shader result buffer, and the original coordinate buffer.

The partial blit case uses one encoder and three copies per float format.

1. Upload 4×3×3 voxels at (1,1,2) in a 7×5×6 texture. Buffer offset,
   row pitch and plane pitch are 64, 128 and 640 bytes.
2. Copy 3×2×2 voxels from (2,2,3) to (2,2,1) of mip 1 in a separate
   12×10×8 texture. Mip 1 has dimensions 6×5×4.
3. Read back 4×3×3 voxels at (2,1,1) from mip 1. Buffer offset, row pitch
   and plane pitch are 96, 160 and 960 bytes.

The CPU reconstructs the expected bytes from the original upload and
per-level patterns. Compare both complete buffers, including padding and
guards, the full source texture and all three destination mip levels.
Only 12 of the 36 readback voxels should change.

For both float formats, expose levels 1–2 of a 12×8×8 volume through a
6×4×4 view. A nested 3×2×2 view exposes only parent level 2. Check
relative dimensions and reject ranges outside the view. Swap red and
blue at relative level 0 of each view in turn, then regenerate mipmaps
through the outer view. Compare every visible level through all three
handles against the CPU pattern after each step. The final blit must
replace only level 2 with the filtered block centers from level 1.
Parent levels 0 and 3 must remain byte-identical throughout.

For a 16×16 RGBA32Float array and a cube, initialize all six slices
and all five mips with distinct layer, level and coordinate values.
Expose slices 1–4 and mips 1–3 as a 2D array, then slices 2–3 and mips
2–3 through its child. A final 2D view exposes slice 3 at mip 3. Reject
invalid ranges before narrowing indices, including a slice of 2³² and
a cube with seven requested faces.

Copy a 2×2 patch at (1,1) from relative slice 1, mip 1 in the outer array
to relative slice 1, mip 1 in the child. Generate mips first on the outer
array only, then for the cube case on all six faces of a separate view
of mips 1–3. After each step, compare all 30 parent subresources and
the single-slice readback to a CPU model. Sample the center of every
visible layer and mip through both arrays and the six axis directions
through the cube. Compare the entire shader buffer including unused
slots.

A separate orientation test gives the shader 18 raw directions with
distinct major axes and asymmetric minor components, repeated at
relative LODs 0 and 1 (parent mips 1 and 2, 8×8 and 4×4). The CPU selects
the face by dominant axis and projects onto signed right and down axes.
The RGBA32Float texels encode face, mip and two asymmetric functions of
x and y. Check 36 nearest and 36 bilinear results exactly, plus output
guards and the original direction buffer. All coordinates and weights
are binary fractions. No nearest tie or filter footprint touches a face
boundary. Cube arrays, depth comparison and edge filtering remain
outside these tests.

The placement test aliases a shared buffer with a 4×4×4 or 5×4×3 texture
at the same nonzero offset. The CPU writes the buffer. A compute shader
swaps channels in place and another samples the result. For each float
format the test compares 124 raw voxels, 51 interpolated colors, row
padding and both neighboring allocations. A narrow 1×4×600 allocation
checks that the driver-reported size includes padding across heap pages.

3D placement is limited to the software Vulkan path, shared storage,
RGBA16Float or RGBA32Float, one mip level, one sample and one layer.
Set the usage to shader read, shader write or both. Each dimension is
limited to 2048 and driver limits also apply. The image uses the heap's
memory directly. Vulkan must report a zero subresource offset and a
depth pitch equal to `bufferBytesPerRow × height`. The current Lavapipe
layout pads a height of three, so 4×3×2 is rejected on this backend.
Rejected allocations leave no reservation. Mip generation above uses
the automatic heap.

The reuse check places two successive 5×4×3 textures at the same offset,
with a guard allocation on either side. Each lifetime writes and reads
its own 60-voxel pattern synchronously before calling `makeAliasable`.
In MXE a placement heap continues to count the region until the last view
is released. The test checks `usedSize` at each step, the available span
after release and every byte in both guards. For comparison, an automatic
heap releases capacity immediately on `makeAliasable`. Its replacement
must remain counted when the first wrapper goes away. Neither case reads
through an old view or assumes the previous texture's contents survive.

The render check writes RGBA16Float and RGBA32Float in one pass. It checks
both targets at 1× and resolves both at 4×. The red values from sample IDs
0 through 3 in the first target average to 0.625. Selecting any one sample
would fail the byte comparison.

### Animation, resize and queue synchronization

The same `--metal` examples build includes a moving moon and a separate
resource test. On ARM64 Linux with the staged host and `MXE_ROOT` above, run

```sh
"$dest/bin/mxe-host" "$dest/tests/metal-layer-arm64" animate
"$dest/bin/mxe-host" "$dest/tests/metal-events-arm64"
```

For the stock desktop, add either or both options to the guest test.

```sh
python3 -B tests/compat/mxe_native_arm64.py --metal-motion --metal-events \
  --kernel "$KERNEL" --image build/arm64/mxe-metal.img --log build/arm64/motion.serial
```

`--metal-motion` uses CADisplayLink to submit 48 frames at 480×300 and
another 48 after resizing the same AppKit window and drawable to 384×240.
Two desktop captures at each size check the ring dimensions and the
moon's direction of travel. After a warm-up draw, the guest times the
47 intervals from the first to the last completed frame at each size
with CACurrentMediaTime. FPS includes the synchronous command buffer
wait, IOSurface readback and AppKit display. It measures this test on a
software Vulkan driver. The display link is timer-driven and the test
does not measure physical refresh or how many frames reached scanout.

`--metal-events` checks automatic heap accounting, address reuse after
`makeAliasable` and allocation failure at capacity. The placement checks
cover overlapping ranges, release accounting, a blit with nonzero offsets
and bidirectional aliasing between a linear RGBA8 texture and a buffer.

For the event check, the reader queue is submitted first.
An MTLSharedEvent from the CPU releases the writer, an MTLEvent orders
the reader after the writer, and a listener reports completion through
a shared handle. The test compares 4096 bytes after the two blits.
Two more command buffers each signal a shared event after producing data,
wait for the other event, then copy the other queue's data. Test both commit
orders, verify a following buffer cannot overtake the wait and count one
scheduled and one completion callback on a buffer split into several Vulkan
submissions. All handles are local to the same process.
See the optional probes for the separate fence and barrier comparisons.

### Profiling drawing and checking indirect APIs

Use the same image and the same CPU count for both drawing modes.

```sh
python3 -B tests/compat/mxe_native_arm64.py --metal-profile --metal-features \
  --kernel "$KERNEL" --image build/arm64/mxe-metal.img --log build/arm64/profile.serial
```

`--metal-profile` runs the full fragment shader and then a cached version
of the same scene. At each size the cached version renders the fixed
background once, blits it to every new drawable and shades just the
moon's bounding box. This is an optimization for the Orbit sample.
A scene whose background changes every frame would need another strategy.

Both profiles use the same display link and present the drawable explicitly
after command completion. The three stage averages are in milliseconds.

* Drawing includes drawable acquisition, encoding, submission and the wait.
* Readback includes the CAMetalLayer transfer into the IOSurface and the
  layer contents transaction inside `present`.
* Display measures the AppKit `display` call. The compositor runs separately.

The total interval also includes run-loop work and timer delays. Each
average covers the 47 intervals after the first frame at that resolution.
The application inspects the warm-up image and the final image at each
size outside the measurement. In cached mode it compares all visible
BGRA bytes against a full redraw at the same moon position.

`--metal-features` runs the following checks on a native ARM64 Mach-O
program. Stage the matching mxe-host and Metal framework together.

* Dispatch four threadgroups through a normal indirect buffer at a nonzero
  offset. Verify all 64 results and a guard word, first with a manually
  encoded address table and then with descriptor and reflected encoders.
* Produce ordinary indirect argument records in a compute encoder, then
  consume them from subsequent compute and render encoders without CPU
  readback. For a 3×2×2 indirect dispatch, verify all 48 invocations see
  6×4×2 threads. Check a direct 5×3×1 grid with partial groups and an
  indirect dispatch with zero groups along one axis against untouched
  guard words. A direct grid reports its requested dimensions, while an
  indirect grid uses Vulkan's group count and specialized group size.
* Render two instances, an indexed draw with a negative base vertex and
  an empty draw from three records in the same GPU-written buffer. Check
  all 256 pixels, including the strip reserved for the zero-instance draw.
* Replay compute ICBs with explicit and inherited bindings. Exercise both
  thread and threadgroup dispatch, range selection and command reset.
  Replay one inherited ICB on either side of a shared event. After the
  first 16 results become visible, update the input on the CPU and signal
  the event to release the next encoder. Verify both sets of results and
  the guard words.
* Verify all 256 pixels of a render target containing a direct draw, an
  indexed draw, an inherited draw and an untouched clear strip.
* Bind a texture and sampler table with sparse IDs to compute and fragment
  shaders. The same coordinate must return green with clamp addressing and
  red with repeat addressing.
* Combine a texture, a sampler, a scale factor and a pointer to a child
  table in a single argument buffer. Verify a GPU result and an untouched
  guard with nonzero parent, child and data offsets.
* Traverse a root, child and grandchild at offsets 64, 128 and 192 in
  the same buffer. Check 16 output values and the guard word.
* Select among three RGB textures dynamically. Reverse the texture order
  and change the table offset for the descriptor-based encoder. Verify
  all channels of the six samples and the guard in each pass.
* Follow a root pointer through a sampler table to a texture array in a
  separate buffer. Use one, two and three active elements with the same
  shader and verify the resulting colors.
* Read three levels of argument buffers at nonzero placement heap offsets
  and a texture array from another heap. Compare all 18 RGBA results and
  guards across `useResource`, `useHeap` and `useHeaps`. Heap declarations
  retain a snapshot of live, non-aliasable views. MXE resolves nested
  texture and sampler entries at encoding time. This covers a subset of
  Tier 2 patterns. The device continues to report Tier 1.
* Dispatch eight groups of 32 threads. Exchange mirrored values through
  one dynamic threadgroup allocation and build an atomic histogram in a
  second one. Check 256 atomic return values without assuming any lane
  order. Compare all 32 group counts, four device totals and both guards.
* Chain four compute encoders through argument tables targeting five
  untracked heap buffers. Alternate two fences and update the first twice.
  Compare each of the 512 outputs with a CPU recurrence and verify all
  20 guard words. On a matching host the compute and blit fence methods
  use Vulkan events within one command segment. An earlier submission
  has no local mark, so the wait uses the queue's memory barrier.
  Existing post-dispatch barriers also order these writes. Correct
  results alone cannot prove that the explicit fence was necessary.

For additional diagnostics on synchronization, heap placement and argument
tables, see the [optional probes](../../mxe/probes/README.md).
