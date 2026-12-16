# Path tracing on anyOS

[![64 path samples per pixel displayed in Image Viewer](../../assets/screenshots/anyos-path-tracing.png)](../../assets/screenshots/anyos-path-tracing.png)

In an anyOS terminal, use a new file name for each preview.

```sh
gpuinfo --test
gpuinfo --paths /tmp/scene.bmp
open /tmp/scene.bmp
```

The preview combines 64 samples per pixel at 480 × 320. The image contains
a diffuse floor, a diffuse orange sphere, a mirror and a light source.
The reported time covers tracing, readback, accumulation and averaging.
It excludes driver startup, display conversion, BMP encoding and file I/O.
On the shared RTX 5090, all 64 samples went through VirGL in 26 ms in one
guest run. A separate standard VGA run used the CPU for all 64 samples
and took 246 ms. Both timings are single observations.

## Application interface

Use [libgpu::rays::paths](../../libs/libgpu/src/rays/paths.rs) for this
scene type. The camera looks along +Z with 90° vertical field of view.
The accepted geometry consists of up to four non-overlapping opaque spheres.
A path can scatter twice before the final test for the sky or an emitter.
Diffuse and mirror reflectances and emission are linear RGB in [0, 1].
The diffuse direction pair for each sample is shared across the image,
so low sample counts can show correlated noise. There is no mesh traversal
or dedicated RT instruction in this implementation. [Forger](forger.md)
uses a separate voxel intersection shader for its water and shadows.

1. Create a `Tracer` with the target width and height in a process with
   an available graphics context. Keep that context exclusive until drop.
2. Allocate one `u32` output and one `[u32; 3]` running sum per pixel.
   Pass the sums to `Accumulator::new`.
3. Call `Tracer::sample(&scene, accumulator.samples(), &mut pixels)`.
   The result identifies the backend used. Invalid input returns `None`.
   Push each successful linear ARGB8 buffer into the accumulator.
4. Call `resolve` into the output buffer and apply the display transfer
   once. Reset sums on scene or camera changes. The example uses an
   approximate gamma of 2. See [the complete client](../../bin/gpuinfo/src/preview.rs).

## Driver contract and regression

The optional [ABI](../../libs/libgpu/src/abi.rs) feature
`SHADER_PATHS_V1` requires an isolated graphics context, a working
graphics interface and an exported `drv_trace_paths_v1`. Its argument
points to 12 four-float vectors valid for the duration of the call.
The current target determines the dimensions. A zero return indicates
successful submission. The client then reads the target through the
ordinary readback entry point. The [VirGL implementation](../../drivers/gpu/virgl/src/paths.rs)
compiles one fragment program and updates only the uniforms between
samples. A failed initialization, reference probe or readback switches
the tracer to CPU sampling. Dedicated hardware RT remains unadvertised.

`gpuinfo --test` compares eight 96 × 64 samples to an independent CPU
renderer. Each channel must be within one code value. The samples must
also differ as the diffuse directions change. The shared-device run
checked 49,152 pixels with zero out-of-tolerance results. The optional
test below also requires every preview sample to use the shader, opens
the file in Image Viewer and saves the guest desktop as `paths.png`.
It runs a disposable snapshot and accepts Image Viewer's first-run
permission prompt there.

```sh
python3 tests/graphics/shared_gpu.py --host-gpu nvidia --paths
```
