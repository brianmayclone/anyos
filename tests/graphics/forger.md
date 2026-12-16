# Forger and GL Demo

## Host checks

Run these standalone tests from the repository root. They use the actual GLSL parser, lowering pass, software interpreter, TGSI emitter and game rules.

```sh
set -eu
d=$(mktemp -d)
for name in forger forger_visuals gpu_shaders shader_execution gl_framebuffer
do
    rustc --edition 2021 -O --test "tests/graphics/$name.rs" -o "$d/$name"
    "$d/$name" --nocapture > "$d/$name.log" 2>&1 || { cat "$d/$name.log"; exit 1; }
    cat "$d/$name.log"
done
```

## Guest checks

Build an image containing the current apps, compositor, libanyui, libphysics, libgl and matching video driver. Restart the guest after changing the image. Keep the serial output for the whole run. The GPU label means a guest graphics driver is serving OpenGL commands. VirGL can use a software host renderer such as Mesa llvmpipe. Identify both renderers when reporting results.

### Forger

```sh
/Applications/Forger.app --showcase --fps-log
```

The showcase starts a temporary world with seed 164, supplies, shadows and water reflections enabled. It never saves changes. Add `--software` to exercise the guest CPU renderer. Serial samples tagged `[forger/fps]` include elapsed time, frame count, renderer and internal resolution. Compare runs at the same camera angle after the chunks have loaded. The viewing distance adapts to frame rate.
On a CPU renderer, **Normal** uses half resolution on each axis for the scene. The HUD stays at the canvas resolution. Select **Hoch** for a native-resolution CPU comparison.

| Input | Expected result |
| --- | --- |
| Click inside the scene, then move the mouse | Capture the pointer and rotate the camera continuously across the screen edge. Arrow keys also rotate. |
| W, A, S, D | Move relative to the camera. The player stops on key release and on focus loss. |
| Space | Jump on solid ground or swim up. C descends in water. |
| G | Toggle flight in building mode. F or Space climbs, C descends. |
| E | Open the backpack and pause simulation. Press E again to resume with pointer capture. |
| 1 through 9 | Select a quick slot. In the backpack click a material to assign it to that slot. The wheel cycles through occupied slots while playing. |
| Hold left button | Strike the block under the crosshair. Look away to cancel. A completed strike adds the material to inventory. |
| Right button | Place the selected material against the targeted face. Trying to build inside the player leaves the stack unchanged. |
| Esc | Close an open backpack or release the pointer. Esc with a free pointer returns to the menu. |
| Alt+Enter | Switch to fullscreen and back. Check the crosshair and inventory hit targets after both transitions. |

In the backpack, craft one log into four planks, two stones into two bricks, three sand into glass, or two planks into a torch. A craft must consume the exact input and produce the exact output. Place the torch, then verify its narrow stem and illuminated tip. Check that the selected stack decreases by one.

Launch without `--showcase` for the persistent world test. Create a named world with **Überleben** enabled. Verify empty initial supplies, gravity, fall damage, health recovery on land and the air meter underwater. A rescue returns the player to the starting area and retains the inventory. Mine two blocks and move beyond several chunk boundaries. Return to the hole, save via Esc and reopen the same world. Check the edits, position, mode and inventory. Older saves without a mode load in building mode.

#### Water reflections

The **RT** toggle enables secondary rays in the water fragment shader.
On enable, check the serial log for `driver fragment shader` or
`CPU fragment shader`. A failed shader link or missing terrain texture
disables the toggle and leaves the plain water pass active.
The current NVIDIA, AMD and VirGL interfaces expose no callable hardware
ray-tracing pipeline. `libgpu::Adapter::capabilities().hardware_ray_tracing`
therefore remains false. Even on a host with dedicated RT units, `hw=1`
reports a guest graphics driver. Verify the host renderer independently.

The map covers eight chunks per axis. The topmost exposed block stores
its RGB and height. Submerged heights encode the clearance to the nearest
exposed column. Each reflected ray advances through open water in large
steps, then takes shorter steps near obstacles. It stops on the first
sampled hit, after 32 blocks or after ten terrain samples. The clear map
border prevents a repeating sampler from reflecting the opposite shore.
Thin corners can still be missed. The height field cannot resolve caves
or the underside of an overhang.

Look across the water toward a sunlit bank and toggle RT. Inspect its
reflection after placing and removing a one-block-wide post, then turn
toward the sun. Direct glints should disappear where the bank is reflected.
The `forger_visuals` test checks all 16,384 clearance texels against a
nearest-column reference. The `shader_execution` tests run the actual
water GLSL through the software interpreter with a synthetic shoreline,
check light direction and occlusion, and count terrain reads.

#### Recorded showcase on a shared RTX 5090

The KVM guest used VirGL with a shared NVIDIA EGL context. The guest log
`build/shared-gpu-i5dcamav/guest.log` records `water reflections via driver
fragment shader` and `hw=1`. The capture report `build/diagnose/nvshow10.log`
contains the following one-second game samples during recording.

| Mode | Samples | Median FPS | Range |
| --- | ---: | ---: | ---: |
| 800×600 window | 8 | 62 | 60–62 |
| 1024×768 fullscreen | 7 | 62 | 60–62 |

The recorder sampled the shared framebuffer at 60 Hz for 15 seconds. It
captured 900 frames with 861 changes and five late samples. The game used
its 16 ms timer. These measurements do not establish display latency or
dedicated ray-tracing throughput.

### GL Demo

Enable FPS logging and record the `[gldemo/fps]` samples. Drag left to orbit and right to zoom. Verify both zoom buttons and the Boing button. Toggle RT to see floor reflections of the bouncing objects. Disable Shadow while RT remains enabled and check that reflections remain. Re-enable shadows, toggle HW off and on if available, then enter and leave fullscreen. Check for continued serial samples, valid full-frame content and responsive controls.

RT computes one analytical reflection per floor fragment in the active shader backend. It intersects the oriented cube and ellipsoids derived from the exact animated model transforms of the soft bodies. Five depth samples filter the shadows. The VirGL compiler emits nested TGSI branches around guarded operations, including texture samples and ray intersections. The shader regression checks that shrinking the horizontal axis changes a reflected hit into a miss.

## Shared ray and shader checks

Run the shader checks above and the isolated library tests from the repository root.

```sh
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
root="$PWD"
d=$(mktemp -d)
(cd /tmp && cargo test --release --locked --target-dir "$d/target" --manifest-path "$root/libs/libgpu/Cargo.toml" --lib) >"$d/libgpu.log" 2>&1
```

For the guest check, boot x86-64 anyOS with QEMU/KVM, four vCPUs, 2 GiB and 1024×768 virtio-vga-gl via SDL on Xvfb with Mesa llvmpipe. Run `gpuinfo --test`. The renderer first compares a 32×24 transformed ellipsoid against the CPU implementation and falls back on failure. The diagnostic then compares every pixel of two 96×64 renders. On this run both used `FragmentShader`, with zero mismatches in 6,144 pixels each (one RGB level of tolerance), including 316 ellipsoid hits.

With the same configuration, GL Demo logged 62 FPS in ten consecutive one-second samples after enabling RT with shadows. `/Applications/Forger.app --showcase --fps-log` logged 54–62 FPS over nine samples at 800×600. Both reported `hw=1`, which confirms guest 3D dispatch. Mesa executed the work on the host CPU. The demo has a 16 ms frame cap, so these checks establish functionality only. Physical GPU performance and dedicated ray-tracing units remain untested.

## Timing the software shader

After building the host checks above, run the optional timing comparison.

```sh
"$d/shader_execution" --ignored --nocapture > "$d/benchmark.log" 2>&1
cat "$d/benchmark.log"
```

The test evaluates one floor fragment from the real demo, with ray tracing and shadows disabled. It compares the same compiled program with and without skipping inactive branches, using seven groups of 20,000 invocations per case. One x86-64 host run measured medians of 873 and 202 ns per fragment respectively. This isolates interpreter work. Whole-frame timings also depend on the driver, geometry, texture filtering and presentation.

For a guest comparison, the four-vCPU test with the GL Demo at 520×460 and VirGL backed by llvmpipe logged 47–48 FPS through the final sequence of button presses. The same guest switched to the CPU shader and back, entered 1024×768 fullscreen, and returned to the window. The CPU-only Forger showcase with shadows and reflections reached 6 FPS at native 800×600 in one run. With a 400×300 internal scene and an 800×600 HUD it ranged from 8 to 15 FPS during a separate run. Concurrent workloads varied, so these short samples are useful for smoke checks only. The physical GPU paths need separate validation.
