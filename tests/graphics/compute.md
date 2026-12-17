# Compute on x86-64 anyOS

## Device selection

`libgpu::compute::Support::query()` reads the driver's compute capabilities
through syscall 520. Each feature describes a dispatch path. A PCI ID or a
working 3D context alone gives no information about compute support.

| Flag | Operation |
|---|---|
| 1 | Native FP32 matrix-vector product |
| 2 | Native GGUF Q8_0 matrix-vector product |
| 4 | Isolated fragment program submission |
| 16 | Verified integer grid dispatch |

## Integer grid dispatch

`libgpu::compute::grid_available()` checks the flag with value 16. The native call
`gpu_compute_grid(code, groups_x, data)` invokes syscall 520 with operation
16, a program address, its length in words, a buffer address and
`groups_x << 32 | buffer_bytes`. The [LXE Vulkan driver](../../docs/lxe/vulkan.md)
uses private syscall `0x41594750` for operations 0 (query the grid flag),
8 (read the versioned adapter descriptor) and 16 (submit). The
`INFO_VIRTUAL` flag distinguishes virtual adapters from physical ones.
The PCI identity belongs to the device the anyOS driver actually sees. The kernel copies and validates the program and snapshots the
active prefix of the writable buffer before taking the GPU lock. It copies
results back only after completion.

[Grid v1](../../libs/libgpu_abi/src/grid.rs) has a three-word header with
magic `AGD1`, local width and output register index. The first two registers
hold the global index and input word. Each subsequent pair defines one
immutable register. A zero opcode loads the literal from the second word.
Otherwise the first word contains the opcode and two previous register
indices in the low three bytes. The second word must be zero. Shifts use
the low five bits of the count. Programs have at most 16 registers and
operate on at most 16 MiB. No device addresses cross the user ABI.

The [VirGL driver](../../kernel/src/drivers/gpu/virtio_gpu/grid.rs) checks
the compute limits in capset 2 and keeps one isolated context per device.
The cache key includes the address space, instruction stream and active
buffer length. Push and specialization values are uploaded as TGSI
constants. Changing a value reuses the same shader. Dispatch uses a
shader storage buffer, a memory barrier and synchronous DMA readback.
The driver evicts on mismatch, failure and owner exit. The [AMD driver](amd.md) submits the program as data to a trusted
GPU kernel on a provisioned AQL queue. Both backends verify a 64-word
result before exposing the capability. `gpuinfo --grid` tests 524,352 words
plus an untouched guard word. This exceeds the 2 MiB VirGL staging area.

## Matrix projections

A native matrix backend must implement process-owned buffer creation, upload,
destruction and `GpuDriver::compute_gemv` before advertising the corresponding
flag. The library uses byte-wide shader buffers and a checked `libgpu_abi::Gemv`
descriptor. The AMD and NVIDIA framebuffer drivers report zero compute flags until a
matching native queue is attached. They currently use the CPU decoder. Their physical hardware was not
tested in these checks.

VirGL uses flag 4 and the optional driver entries `drv_init_compute` and
`drv_upload_tensor`. The control queue uses `gpu_compute_submit` for the
whole subcontext, including automatic batch splits. A matrix remains on the
device across input vectors. FP32 uses four values per texel. Q8_0 uses
four signed values biased into BGRA8 and one R32F scale per block of 32.
The shader restores signed integers before multiplication. Activations
stay in FP32. Up to 512 columns, the driver passes the input vector as
uniforms with the draw. Each fragment completes a full matrix row. For
a 32,000 × 288 projection, eight matrix rows share one texture row.
Readback drops from 4,000 × 24 to 4,000 × 8 floats. Wider projections
use activation textures. A fragment processes the largest supported group
that divides the number of columns exactly, from 32 to 512 columns.
The CPU combines partial R32F outputs.

`Device::gemv_batch` accepts one to eight contiguous input vectors in
token order and produces one contiguous output vector for each. For
single-tile matrices with sampled inputs, each token occupies a texture
row. The shader wraps the matrix coordinate at each token boundary and
fetches the corresponding row of activations. One draw and readback
cover the entire group. Native devices, short uniform inputs and multi-tile
projections use individual GEMVs. A failure invalidates the whole output.

The VirGL compute context retains up to 16 idle targets of matching
dimensions, limited to 32 MiB of logical color and depth data. Ordinary
graphics contexts keep their original resize behavior. Aligned RGBA32F
inputs up to 48 KiB travel in the same submission as the consuming draw.
Larger updates use DMA. The driver releases idle resources after destroying
the subcontext. The [command tests](virgl_commands.rs) cover the limits,
units of the texture box and reuse of the same three dimensions.

The maximum upload is 4096 × 2160 × 4 bytes. The fragment implementation
requires complete 32-element groups and a layout that fits 4096 × 4096
texels without padding. Unsupported projections fall back to CPU in
`libinfer`. The generic `Device` reports a failure to its caller.

## Decoder policy

On x86-64, SSE2 handles dense floats and SSE4.1 adds signed byte widening
for Q8_0. AVX2/FMA with F16C needs the corresponding CPUID features,
OSXSAVE and enabled XMM and YMM state in XCR0. Other CPUs use the scalar
implementation. Q8_0 performs no additional activation quantization.

With feature `gpu` in the x86-64 guest, `Backend::with_weights` retains an
immutable borrow of the GGUF data. The decoder only considers ranges within
that mapping, starting at 1,048,576 coefficients. The resident weight budget
is 512 MiB by default. An explicit GPU benchmark can use up to 2 GiB.
This limit does not indicate available VRAM. Large projections are split
into row tiles. The first call validates every output row against the SIMD path.
The tolerance is 0.00015 + 0.00002 × abs(reference). Every new matrix format
and shape gets three timed trials after a warm-up. Input transfer, dispatch,
readback and CPU reduction are included. Initial upload and compilation are
excluded. The GPU path is selected when its median TSC count is below 90%
of the CPU count. Failed checks and failed draws cause CPU recomputation.
`Model::projection_ticks()` returns the most recent pair of medians.

## Reproduce the isolated tests

Run from the repository root. Host tests use CPU code and command encoders
only. No graphics device is opened.

```sh
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
root="$PWD"
d=$(mktemp -d)
(cd /tmp && cargo test --offline --locked --release --target-dir "$d/target" \
    --manifest-path "$root/libs/libinfer/Cargo.toml" --features host,gpu --lib \
    backend:: -- --include-ignored --nocapture --test-threads=1) >"$d/infer.log" 2>&1
(cd /tmp && cargo test --offline --locked --release --target-dir "$d/target" \
    --manifest-path "$root/libs/libgpu/Cargo.toml" --lib) >"$d/gpu.log" 2>&1
rustc --edition 2021 -O --test tests/graphics/virgl_commands.rs -o "$d/commands"
"$d/commands" >"$d/commands.log" 2>&1
```

The projection microbenchmark uses 1024 rows × 2048 columns and the median
of nine groups of twelve calls. The following is one x86-64 host sample,
in microseconds per matrix-vector product.

| Kernel | FP32 | Q8_0 |
|---|---:|---:|
| Scalar | 750.0 | 615.3 |
| SSE4.1 machine | 104.2 | 246.8 |
| AVX2/FMA | 78.4 | 72.2 |

The regression tests cover all binary16 bit patterns, unaligned Q8_0
blocks, dense tails, invalid dimensions, folded texture dimensions, sampler
retention and dispatch across command buffer boundaries.

## Guest checks and sample timings

The [shared GPU test](shared_gpu.py) checks 66,518 projection outputs on
VirGL, including a 4,104 × 896 Q8_0 and a 39 × 768 FP32 projection with
groups of 3, 8 and 3 inputs. Each group uses distinct values so a stale
texture or wrong input row changes the answer. The [Qwen guest report](../../docs/ai-inferenz.md)
covers the complete decoder, cold requests and repeated calls.

Boot a fresh x86-64 anyOS image under QEMU/KVM with four vCPUs, 2 GiB and
1024 × 768. Compare standard VGA with virtio-vga-gl via SDL on Xvfb with
`LIBGL_ALWAYS_SOFTWARE=1` and `GALLIUM_DRIVER=llvmpipe`. This configuration
executes the guest shader on host CPU cores. No physical GPU is required.
Use a locally supplied stories15M Q8_0 GGUF file of 26,671,328 bytes at
`/q.gguf` in the guest.

```sh
gpuinfo --test
ai bench /q.gguf
ai bench --cpu /q.gguf
ai bench --gpu /q.gguf
```

The first benchmark picks a backend by timing each eligible shape.
The second disables GPU execution for a reference run. The third retains
the upload limits, CPU row comparison and fallback, but ignores the
speed threshold. It fails if no projection qualifies or a GPU result is
discarded. `gpu_projections` counts results consumed by the decoder,
excluding calibration. With this model, all 864 eligible projections
are Q8_0 output projections across five warmups and 31 timed completions
of 24 tokens. Smaller operations stay on the CPU.

On VirGL, `gpuinfo --test` compared two input vectors on each of three
matrices. FP32 and Q8_0 at 37 × 384 both passed 74 outputs. Folded Q8_0
at 4104 × 288 passed 8208 outputs. No output exceeded the absolute tolerance
of 0.0001. The separate [sampler probe](virgl.md) passed after changing
the lower texture binding while holding the higher one fixed. The driver
now preserves higher views when updating a lower slot.

The shared RTX 5090 regression also switches from uniform input to a
39 × 768 Q8_0 matrix with sampled input, then back to the largest
uniform variant with 41 × 512. Both input vectors passed for both
matrices, bringing the total to 8,516 checked outputs. The shared
Radeon check covered the original 8,356 outputs before this change.
See the [guest inference measurements](../../docs/ai-inferenz.md#geteilte-geforce-rtx-5090)
for the separate end-to-end text test.

The 24-token greedy completion was identical on all four boots. The CLI
reports tokens per second including prompt work. Cold time includes initial
dispatch checks after model loading.

| Display | CPU ticks | Fragment ticks | Selected vocabulary path | Cold ms | Warm runs / ms | Tokens/s |
|---|---:|---:|---|---:|---:|---:|
| Standard VGA | — | — | SSE4.1 | 29 | 9 / 265 | 815 |
| VirGL run 1 | 2,719,578 | 2,416,170 | Fragment | 102 | 10 / 272 | 882 |
| VirGL run 2 | 2,754,967 | 2,989,575 | SSE4.1 | 271 | 5 / 295 | 406 |
| VirGL run 3 | 2,754,451 | 2,979,040 | SSE4.1 | 272 | 5 / 291 | 412 |

These short VM runs demonstrate both dispatch decisions under varying load.
The TSC measurements cover just the vocabulary projection. They cannot
explain the full timing variation between boots or establish a sustained
speedup on a physical GPU.


## PCI adapters and native weights

`gpuinfo` uses `libgpu::compute::device_info()` to report kernel ABI v1,
the selected PCI function on AMD and NVIDIA, and the maximum upload and
per-process resident weight limits in bytes. Zero means no transfer or no
specified native budget. Legacy kernels still support a capability query
through `Support::query()` when they implement operation 0.
The firmware display records the PCI function that matched during probing.
This does not prove which connector the firmware chose on a multi-GPU system.

Firmware scanout now uses the same validated page list on both vendors.
NVIDIA no longer maps display registers, guesses VRAM size or enables bus
mastering during the firmware probe. Neither path attempts to dispatch
commands through a CPU-visible framebuffer.

A hardware module must implement `native::Engine` in the kernel and call
`GpuDriver::attach_compute` for the active adapter. The queue checks both PCI
ID and function including revision. Only a verified engine can advertise
the two native formats. The implementation must own its device allocation,
synchronize all device accesses before returning and reclaim the allocation
on drop. The [AMD AQL](amd.md) and [NVIDIA Blackwell](nvidia.md) paths
include device programs and command encoders. Native execution still
requires firmware startup and a live, isolated queue. VirGL tests use
the host driver's EGL context and cannot verify that initialization.

Native resources use a byte-wide shader buffer. The queue charges the full
size against a 256 MiB budget for each address space on creation and allows
up to 4096 outstanding handles per device. It accepts a single complete upload
and checks the exact layout, vector lengths and owner on dispatch. A failed
upload can be retried. Destruction or process exit releases the reservation
and the device allocation. Threads in the same address space can reuse a
handle. A different page directory cannot. The kernel never interprets these
weights as executable instructions.

Run the firmware and queue unit tests with the following commands.

```sh
rustc --edition 2021 -O --test tests/graphics/amd.rs -o build/firmware-test
build/firmware-test
```

The test engine only records ownership, transfer and dispatch events. These
checks do not measure graphics hardware performance. The [ATI guest test](amd.md)
uses QEMU's emulated RV100 and runs without a physical GPU.
