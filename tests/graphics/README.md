# Display regression checks

For the native AMD firmware path, emulated ATI RV100 BIOS boot and a
pixel comparison against standard VGA, see [AMD/ATI](amd.md).

For game controls, survival checks, shadow and reflection checks, see [Forger and GL Demo](forger.md).

For resident matrix projections and CPU fallback, see [Compute and inference](compute.md).

See [Path tracing](paths.md) for the optional driver interface, CPU fallback and guest image preview.

See [LXE GLX](../../docs/lxe/glx.md) for GPU rendering from Linux and the separate Mesa software path.

## Host

From the repository root, run these with the project Rust toolchain.

```sh
for test in compositor_damage compositor_pixels display_transfer stdlib_mem; do
    rustc --edition 2021 -O --test tests/$test.rs -o build/$test &&
        build/$test > build/$test.log 2>&1 || exit 1
done
```

The tests compare damage to reference pixels, check all four rotations
including padding, and enumerate FIFO positions across the wrap boundary.
The memory tests include unaligned accesses and overlapping moves.

`compositor_pixels` loads the production compositor with RAM framebuffers.
It compares incremental rendering against an independent full rebuild of
the same scene and checks row padding, the visible scanout page and the
back buffer. The scenarios cover translucent windows with shadows,
overlapping blur filters, movement beyond screen edges, z-order changes,
visibility, resizing and both single and double buffering. A seeded test
adds 125 mixed frames. A one-pixel update above a valid blur cache must
preserve that cache and retain its small dirty area.

The window tests check straight-alpha edge coverage, repeated partial
updates, per-button symmetry and fractional DPI. Run these from the root
after building the UEFI image. The Python checks use Pillow, KVM and QEMU
snapshots at the default 1024 × 768 resolution.

```sh
rustc --edition 2021 -O --test --extern libpixel=build/ci-tests/rust/liblibpixel.rlib tests/graphics/render_alpha.rs -o build/render_alpha
build/render_alpha
python3 tests/graphics/terminal_tabs.py
python3 tests/graphics/window_chrome.py
python3 tests/graphics/dock_switch.py
```

`window_chrome.py` searches for Settings, opens the Dock page through both
navigation paths and checks that the previous page was fully erased.
`dock_switch.py` uses the clean development profile with the first-run
invitation. It alternates between the pinned Terminal and a transient
Calculator, checks the active title bars and launch counts, then compares
the Dock pixels before launch and after Calculator closes.

## GPU contexts, readback and fullscreen

The host checks cover per-process context lifetimes, staging stripes,
bounded storage reuse, VirGL packet splitting, continuation after errors
and the compositor animation budget.

```sh
for test in gpu_surface gpu_contexts virgl_commands motion amd; do
    rustc --edition 2021 -O --test tests/graphics/$test.rs -o build/$test &&
        build/$test || exit 1
done
```

With a built UEFI disk, KVM, Pillow and QEMU, verify five Alt+Enter
round trips. The VirGL variant also needs SDL, Mesa, Xvfb and xauth.
It selects llvmpipe to exercise the virtual driver on the host CPU.

```sh
python3 tests/graphics/fullscreen.py --cycles 5
xvfb-run -a python3 tests/graphics/fullscreen.py --cycles 5 --virgl
```

The test samples the framebuffer outside the window, checks animation
while fullscreen and verifies that the desktop reappears. For VirGL it
also checks the retirement of the app context. For supported devices,
transfer costs and limitations, see [VirGL](virgl.md).

## Live display modes and DPI

After building x86-64 anyOS, run `python3 tests/graphics/display_modes.py`
from the repository root with the project nightly toolchain. The test
stages a temporary UEFI image and launches offline KVM snapshots. It uses
standard VGA with 16 and 64 MiB of VRAM and a VirtIO display without GL.
Pass `--adapter virtio` to run a single configuration.

The guest maximizes Terminal and requests physical modes through displayd.
It checks the output key, persisted settings, live DPI, default menu and
dock insets, and rejection of an unsupported size. The 16 MiB adapter
must keep its current mode on a 4K request. The other guests must switch
to 3840 × 2160 at 200% and return to 1024 × 768 at 100%. The harness
verifies the QEMU scanout dimensions and saves frames and serial logs
under `build/display-modes/`.

## Disposable x86-64 guest

Build a separate UEFI image. The test changes the resolution repeatedly and
the user configuration can be updated by the compositor. Use a throwaway
copy of a built sysroot, e.g. after `ninja -C build image`.

```sh
d=$(mktemp -d "$PWD/build/display-XXXXXX")
cp -a build/sysroot "$d/root"
clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I include \
    -c tests/graphics/modes.c -o "$d/modes.o"
ld.lld -T libs/stdlib/link.ld --oformat=binary "$d/modes.o" -o "$d/root/System/bin/modes"
build/buildsystem/mkimage --uefi --bootloader build/bootx64.efi \
    --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf \
    --output "$d/test.img" --image-size 4096 --sysroot "$d/root" > "$d/mkimage.log" 2>&1
vga=virtio
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 4096 -vga "$vga" \
    -drive if=pflash,readonly=on,format=raw,file=/usr/share/qemu/OVMF.fd \
    -drive if=none,id=disk0,format=raw,snapshot=on,file="$d/test.img" \
    -device ahci,id=ahci0 -device ide-hd,drive=disk0,bus=ahci0.0 -nic none \
    -serial file:"$d/$vga.log" -trace 'enable=virtio_gpu_cmd_res_*' \
    -trace file="$d/$vga.trace" -monitor stdio
```

Repeat with `vga=std` and `vga=vmware`. Enable verbose boot with V, log in,
open Terminal and run `modes`. Expect `DISPLAY_MODES_OK` after 18 requests
cycling through 800×600, 1024×768 and 1280×800, followed by a request to
restore the startup mode. Check the physical size with a QEMU monitor
`screendump`, then type `echo active` and verify the terminal still updates.
Inspect serial logs for panics, FIFO timeouts and dropped GPU connections.

## Reference observations

QEMU 10.2.1 / KVM with four vCPUs and a single display passed the mode
sequence on all three devices. Standard VGA used the software cursor,
VMware reported FIFO capabilities 0, and VirtIO used the mapped RAM buffer.
The emulated VMware adapter does not exercise GMR2 or fence IRQs.

On VirtIO at 1280×800, type `abcdefghijklmnopqrstuvwxyz0123456789` in a
640×400 Terminal at 100 ms per key. Take a screenshot, erase all 36
characters, and move the cursor. Count the rectangles logged as
`flush res 0x1` during input, summing width times height. Keep the clock
minute unchanged during the sample. This measures the advertised dirty
area, which can overlap and need not equal actual transferred bytes.

| During typing | Before | After |
| --- | ---: | ---: |
| Flush rectangles | 73 | 37 |
| Sum of areas in pixels | 17,379,840 | 8,162 |

The 640×372 client crop matched the reference pixel for pixel after
typing, erasing and mouse motion. The caret can be in either blink phase.
Idle branch entries in a 30-second GPU-STATS interval dropped from 1,987
to 256. QEMU CPU time varied across runs, so these numbers establish
reduced display work, without establishing a total CPU speedup.

## Window placement and movement in the guest

Use the default bottom dock, 100% scale, 1024×768 display and a fresh user
profile. Launch Terminal, then open Surf with Alt+R. The stock 48-pixel
icons give a 64-pixel dock bar plus a 10-pixel bottom gap. Transparent
tooltip and magnification pixels should not reduce the work area. The
25-pixel top strip and 28-pixel title bar leave 641 physical pixels of
client height. Expect a 900×641 client with its status bar at y=670..693.
A newly created client can initially report its requested 900×700 size
before receiving the resize event. The dock starts at y=694.

Click the green button at (116,39) and check the maximized 1024×641 client.
Restore at (54,39). Move the pointer to (0,0), wait for animations to
settle and save a QEMU screenshot. Drag the title bar from (510,39) to
(736,273) over Terminal and partly off-screen. Return the window along
the same path. Move the pointer back to (0,0) and take a second screenshot.
Compare the images within the same clock minute. The QEMU/KVM standard
VGA run matched all 786,432 pixels. Use QMP absolute input on vmmouse
guests, scaling coordinates into 0..32767. Relative monitor commands can
leave the absolute pointer motionless.

The dock publishes its resting edge and thickness at startup and when
settings change. Its auto-hide mode releases the reservation. Existing
manually placed windows remain movable across the dock. The reservation
applies to auto-placement, maximization and tiling on the primary display.

## CPU scrolling and many simultaneous updates

Run the optional workload from the host test binary on an otherwise idle
CPU. Each case warms up for four frames, measures another 80 frames, and
compares the result with a full repaint. The host workload times damage
insertion, compositing, scanout to a RAM framebuffer and extraction of GPU
commands. Client drawing and physical display latency are outside the timer.

```sh
build/compositor_pixels --ignored --nocapture > build/scroll.log 2>&1
```

The test uses a 1024×640 view on a 1280×800 desktop with overlapping
windows and a translucent popup. Reference results below are the median
of seven runs on one pinned Linux x86-64 CPU, alternating the two binaries
before and after the opacity check, SSE2 blending and damage compaction.
All four output hashes were identical across runs. Absolute times vary by
host. Keep the same Rust optimization level for both versions.

| Frame | Median µs before | Median µs after | p95 µs before | p95 µs after |
| --- | ---: | ---: | ---: | ---: |
| Opaque viewport | 1427 | 136 | 1977 | 183 |
| Translucent viewport | 3248 | 719 | 4022 | 877 |
| 256 interleaved bands | 3211 | 136 | 4285 | 186 |
| 640 small updates | 208 | 23 | 292 | 38 |

The bands generated one scanout rectangle covering 655,360 pixels,
down from 256 rectangles covering 1,310,720 pixels including overlap.
The alpha test compares vector and scalar blending for every source and
destination alpha combination, including unaligned starts and row tails.

For the guest workload, add this file before the mkimage step above.

```sh
clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I include \
    -c tests/graphics/scroll.c -o "$d/scroll.o"
ld.lld -T libs/stdlib/link.ld --oformat=binary "$d/scroll.o" -o "$d/root/System/bin/scroll"
```

Use standard VGA at 1024×768 with Terminal behind the test window. Run
`scroll` and watch for a line beginning with `SCROLL frames=180`. The client
waits for one compositor acknowledgement per frame, measures 90 opaque and
90 translucent frames after five warmups, then holds the last frame for
two seconds. Compare a screenshot of the first run in each fresh guest
at x=62, y=68, width=900, height=600. Later runs show the previous timing
numbers through the translucent window.

In three runs per binary under QEMU/KVM with four vCPUs and 1536 MiB RAM,
the median guest duration was 2494 ms before and 2466 ms after. No frame
took over 20 ms. The QEMU process used a median 1.11 and 0.70 CPU seconds
respectively in a fixed 3.93-second observation window from pressing Enter.
These numbers include the guest scheduler and other processes. The first
run matched on all 540,000 client pixels. The render loop paces frames, so
reduced CPU consumption may leave the observed frame rate nearly unchanged.

## WebP decoder

The differential test uses the host's libwebp to encode known pixels and
independently decode the result. It exercises VP8, VP8L, filtered and plain
alpha, odd image dimensions, incomplete inputs, undersized output buffers
and canvas mismatches. On Linux with libwebp.so.7 installed, run

```sh
rustc --edition 2021 -O --test tests/graphics/webp.rs \
    -C link-arg=-l:libwebp.so.7 -o build/webptest
build/webptest --nocapture >build/webptest.log 2>&1
```

The anyOS DLL uses the Rust decoder in `libs/libimage/src/webp/codec`.
It includes the MIT license and version of the adapted upstream code.
The host library is only linked by the differential test. The decoder
accepts still WebP up to 16 megapixels. Animated WebP is unsupported.
