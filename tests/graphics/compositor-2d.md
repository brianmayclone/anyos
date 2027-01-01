# Compositor pixel gate

Run `cargo test -p libgpu --lib --offline --target x86_64-unknown-linux-gnu device::tests`
on the host. A mock driver returns a fixed BGRA reference for the 4×2 strip
and all 32 texels after a 2× enlargement. One corrupt replica or a failed
readback must reject the device and release both texture keys.

The runtime probe checks the same pictures before enabling composition.
The compositor reads each region into private storage. A failed draw or
readback leaves that storage unpublished and the CPU paints the region in
the same frame. The mock tests exercise admission only. They do not establish
physical GPU support, display output or performance.

## Rendering checks

* `python3 tests/host_rust.py tests/compositor_pixels.rs` exercises the real
  damaged-region code with RAM scanout. Compare a failed partial paint
  against a CPU repaint with and without an opaque base.
* `VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json bash tests/graphics/vulkan_driver/run.sh`
  uses software Vulkan. It compiles the compositor shaders, samples the
  retained image before and after resize, replaces part and then all of it,
  blends over an opaque image and over the background, and checks both
  inputs of the glass shader.

The isolated native 2D plugin retains priority. When there is no such
device, the compositor starts on the CPU and probes Vulkan in a worker.
Discovery starts on the first frame and checks for a newly available service
every 500 ms while drawing. The desktop uses a verified manufacturer renderer
automatically. If the driver fails, the desktop rebuilds the frame on the
standard display. Selection requires one unambiguous target. The two-adapter model accepts one display
and one separate manufacturer renderer in either PCI order. A failed adapter,
duplicate slot, ambiguous roles or a third adapter prevents selection. The
model leaves display ownership unchanged. A lost renderer must fail the
inventory recheck before publication. No laptop hardware was tested.
After initialization the plugin must export `drv_card_v1`, return 1 and
identify the selected inventory entry (PCI address zero is valid). The
manufacturer path accepts a single matching vendor and device ID with a
verified driver even if the driver reports a different or unknown slot.
With identical cards the reported address must identify the verified card
exactly. The startup log distinguishes the reported address from the
inventory BDF. A missing export, unresolved identity or changed selection
rejects the device.
Venus is a separate model path requiring explicit `ANYOS_GL=vulkan` or
`vulkan` in `/System/etc/gl.conf`. It cannot enable physical glass effects.
If the identity check fails and Venus reports only CPU devices, the desktop
keeps drawing on the CPU. The first such rejection per process logs
`[libgpu] Venus reports only CPU devices, keeping CPU composition`.
An unknown PCI address alone cannot identify a software renderer.
On an adapter change the compositor releases the glass program before the
old device and drops the texture cache. All output still uses readback.


The third readback checks a rectangular upload. A mismatch or readback
error rejects any device sharing the same update path for full replacement.
Only a plugin with an independent full upload may continue. An explicit driver error
retires the target for the life of the compositor. A physical card with
an outstanding request for two seconds allows up to three new probes per target, spaced at
least 30 seconds apart. Each attempt requires the old worker to leave the
driver. The desktop continues on the CPU during the delay and probe.
Failed thread starts count against the same limit. A successful probe
restores rendering with the newly tested glass program when available.

## Deadline and retirement

Run `python3 tests/host_rust.py tests/graphics/compositor_deadline.rs`.
To see the individual measurements, build that file with
`rustc --edition 2021 --test tests/graphics/compositor_deadline.rs -o build/deadline`
and run `build/deadline --nocapture`. The test uses the real worker and
submission code. It substitutes a blocking device and models clock and
pointer events on the calling thread. It measures the longest gap, checks
that partial and late pixels stay private, and advances the retry clock
after teardown. For a simulated physical card it checks fresh glass pixels
after each recovery, including after an inventory gap. A fourth prolonged
stall leaves the desktop on the CPU.

| Mode | Injected event |
| --- | --- |
| 1 | Surface draw takes 450 ms, then reports success with incorrect pixels |
| 2 | Service stops after a partial write |
| 3 | Two requests consume 85 ms each on the test clock in the same frame |
| 4 | Glass draw takes 450 ms |
| 5 | Adapter disappears between frames |

Modes 4 and 5 simulate a physical target with a 300 ms glass shader probe
before publication. The desktop continues polling while the worker runs it.
Mode 4 accepts the program and exercises a later draw timeout. Mode 5 rejects
glass and still draws the surface correctly. Virtual targets skip the probe.
The first desktop frame retains the same deadline for layer upload and drawing.

The simulated driver takes another 350 ms to close in every case. The 150 ms
budget covers the combined waits for one frame. It resets at the beginning
of the next frame. The 250 ms test ceiling allows for scheduling jitter.
For a manufacturer renderer in an unlocked session, a late request leaves
the previous frame visible. The render loop polls at normal frame cadence
with no driver wait under the lock after the initial budget. No incomplete
frame is acknowledged or photographed. Mapped primary buffers get a private
staging copy before drawing. The desktop discards the late reply and rebuilds
the scene. A lock screen, permission prompt, unavailable staging buffer,
device error or two seconds without a completed frame ends the hold and
allows CPU rendering. The pause is visible and must be included in timings.
If the worker completed successfully in under two seconds and the target
still matches, it reuses the device and shader, releasing stale texture
keys before processing fresh uploads. The worker timestamps completion
so an idle desktop can collect an earlier result later. Every
`compositor: GPU fallback` or `GPU draw failed` fails a continuous GPU
run, even if the device resumes successfully. A permanently stalled worker keeps its own buffers
until process exit and prevents a second owner of the process-wide driver.
A temporary gap in the adapter inventory does not clear a recorded failure.

### Measurements on the worker model

The old synchronous surface path blocked the host caller for 800 ms with
450 ms in draw and 350 ms in teardown. The new path produced these maximum
gaps in milliseconds, in mode order 1 through 5.

| Environment | Surface | Service exit | Combined budget | Glass | Removal |
| --- | ---: | ---: | ---: | ---: | ---: |
| Host | 150 | 6 | 6 | 150 | 6 |
| anyOS 5647ae911dbe, two virtual CPUs | 150 | 6 | 24 | 151 | 8 |

The guest used the same source as a standalone program built with
`guest_probe.build_probe` with `OUT_DIR` pointing to the compositor's
generated shader directory. The thread and event calls were native anyOS
calls. Mode 3 advances the budget clock artificially, while the table uses
elapsed time. The event loop is simulated, so these are not measurements of
the hardware cursor or a physical GPU. The desktop itself used CPU drawing.

In the same guest, `libgpu::Library` loaded two builds of the Vulkan driver.
Both exported `drv_only_card_v1`. Only the build including f803a12fcc exported
`drv_card_v1`. Before device initialization that function returned zero
without changing the output. The success case with PCI address zero is a
libgpu unit test with an injected function, not a physical device result.

### Software Venus after device initialization (#3129)

On 5647ae911dbe with two vCPUs and the f803a12fcc driver, Venus exposed
one Vulkan CPU device (llvmpipe, LLVM 22.1.2). The virtual PCI adapter
1af4:1050 at slot 16 did not establish a hardware renderer. After successful
`drv_init`, the dynamically resolved `drv_card_v1` returned 0 and left
the output at 0xdead in both runs. A separate process called
`Device2d::open_vulkan_2d` with the virtual target, logged the CPU fallback
once and returned no desktop device.

The direct driver probe used one full-screen copy strip at 1024×768.
The first interval includes texture upload and resize. The next two
include full texture replacement. All include drawing and readback.
Every pixel matched the new solid color on all six frames.

| Guest load | Init and identity query (ms) | Frame 1 (ms) | Frame 2 (ms) | Frame 3 (ms) |
| --- | ---: | ---: | ---: | ---: |
| No added load | 43 | 24 | 10 | 9 |
| One extra busy thread | 23 | 17 | 12 | 10 |

Frame times exclude strip setup, pixel checks and desktop worker transfers.
These single runs do not establish the cost of switching a full desktop,
the effect of load or a successful PCI identity query on hardware.

### Visible fallback on the anyOS desktop

A separate instrumented build of bf69a7ae36 on the same guest replaced
device discovery and driver execution with two simulated targets. It forced
a one-pixel submission from the scene while the real compositor handled
damage, CPU repaint, clock updates and QEMU pointer input. The first target
replied after 450 ms. The second stopped immediately. Both took another
350 ms to close.

| Event | Worker wait | Start to CPU repaint complete | Gap between captured pointer changes | Largest input / clock gap during the event |
| --- | ---: | ---: | ---: | ---: |
| Late reply | 150 ms | 152 ms | 165.5 ms | 176 / 158 ms |
| Service stop | 1 ms | 2 ms | 33 ms | 23 / 79 ms |

The host recorded 404 horizontal strips of the software cursor at 1024×768.
The median interval between distinct images was 33 ms. Captures 21–25 were
identical before the cursor jumped forward in capture 26. The stall was
visible. Captures 203 and 204 straddled the service stop and differed as usual.
Intervals use capture midpoints, not physical scanout timestamps.

The longest unchanged sequence in the whole recording lasted about 364 ms,
starting after the second teardown. Clock updates also paused while input
events continued. The guest logged concurrent filesystem writes. The cause
of that separate pause was not isolated.

### CPU-only control during writes (#3169)

On the same base and two virtual CPUs, run the standard-user desktop with
NVMe and a software cursor. Do not inject a GPU target or a driver failure.
Send absolute pointer moves every 20 ms, advancing two pixels per event
along row 350. Sample a horizontal band containing the cursor every 33 ms.
Record input processing, render lock misses and clock updates in the guest.
The clock measure is the gap between calls to update the desktop clock.

Start while AXE populates its tree. After a quiet interval, start a separate
writer on the disposable guest. Write a 64 KiB buffer to 64 temporary files
in rotation with create, truncate, write, O_SYNC and checked close for
10.5 seconds. This run completed 3,976 iterations. Include gaps crossing
the first or last write when measuring the transition.

| Interval | Longest clock gap | Longest interval between changed captures |
| --- | ---: | ---: |
| AXE installation | 238 ms | 231 ms |
| Quiet before writer | 25 ms | 55.5 ms |
| Writer startup | 220 ms | 199 ms |
| Writer completion | 433 ms | 430 ms |
| Quiet after writer | 24 ms | 35 ms |

At completion, the last frame was drawn at guest time 45072 ms. The writer
exited at 45073 ms. The next frame was drawn at 45506 ms. The management
thread measured 420 ms around an event wait requesting 16 ms. It drained
20 mouse events together, the oldest 408 ms old. The render lock failure
counter did not increase. The kernel reported an idle second CPU and a
blocked painter at its snapshot. The longest observed timer gap was 6 ms.

Capture intervals use host monotonic time. Serial receipt times can lag
guest events during heavy logging. Restricting captures to the receipt times
of the first and last motion events processed during the write loop misses
both image gaps. That window ran from 26,240 to 36,640 ms after capture
began. Captures 780–786 were 199 ms apart and preceded the window. Captures
1095–1108 were 430 ms apart and straddled its end.

The median offset between guest motion timestamps and host receipt times
in the quiet seven seconds ending one second before the writer started
serves as a baseline. Relative to that baseline, motion messages arrived
449 ms late at the median from one second into the write loop to half a
second before its end. The writer completion marker arrived 414 ms late.
About 32 KiB of serial data were still outstanding at the estimated guest
completion time. The next frame marker arrived within 1 ms of its expected
time. This is consistent with a serial backlog draining during the pause.
A kernel comparison is needed to test whether serial interrupts caused it.

The result reproduces a visible pause without GPU submission. It does not
attribute the pause to a filesystem lock or to scheduling. During the earlier
364 ms pause, input processing continued, so the two mechanisms may differ.

### CPU and write controls without screen captures (#3169)

On the same CPU desktop and baseline, send 3,500 pointer moves at 20 ms
intervals without taking screenshots. The longest interval between host
requests was 21.6 ms rounded up. Run four six-second phases in one process
with 2.5 seconds of rest after each. The CPU control spins in user space.
The writer rotates 64 files with synchronous 64 KiB writes as above.

| Phase | Writes | Longest motion gap (ms) | Longest clock gap (ms) | Median serial delay (ms) |
| --- | ---: | ---: | ---: | ---: |
| Idle before controls | 0 | 22 | 22 | 0 |
| CPU | 0 | 21 | 21 | 1.1 |
| Writer | 2450 | 39 | 39 | 1.9 |
| Writer | 2492 | 23 | 26 | 2.7 |
| CPU | 0 | 22 | 24 | 3.3 |

Gaps include intervals crossing a phase boundary. Serial delay uses the
ten-second idle median as reference and omits the first second and last
half second of each phase. Despite roughly 81 and 82 kB/s of serial output,
the two write completion markers arrived only 2.1 and 8.2 ms late.
Neither phase reproduced the sustained backlog. The writer stayed alive
during both rest intervals. This control measures guest processing only.
It cannot isolate the effect of capture or reproduce an immediate writer
exit after the original 10.5-second loop.

### Original writer replay without captures (#3169)

Reuse the same instrumented compositor and byte-identical writer on
5647ae911dbe. Keep the two vCPUs, NVMe overlay and 2,400 pointer requests.
Exclude monitor screenshots throughout the measurement. The longest
interval between requests in the replay was 22.17 ms. Compare guest gaps
from 100 ms before the write loop through 500 ms after completion, including
intervals crossing either boundary. Use the original seven-second reference
for serial delay in each run.

| Run | Writes | Duration (ms) | Motion / clock / frame max (ms) | Median serial delay (ms) | Completion delay (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| With captures | 3976 | 10500 | 431 / 433 / 434 | 449 | 414 |
| Without captures | 4096 | 10317 | 24 / 26 / 26 | 0.3 | 0.82 |

The replay hit the write limit before the time limit. In the interval from
100 ms before completion to 500 ms after it, all three guest gaps peaked
at 21 ms. The host received about 78 kB/s of serial data during steady
writing. The replay shows that the same writer can exit promptly without
a sustained serial backlog. One pair cannot distinguish capture overhead,
host scheduling and serial interrupt load. No visible frame intervals were
measured in the replay.

### Photographing the desktop in a disposable guest

Build the compositor with Cargo feature `desktop-proof` and package its ELF
as usual. This test feature is off by default. Use a private test account
and a fresh writable QCOW2 overlay directly over a raw base. Keep that
overlay until the guest stops (`boot.persistent_overlay = True` with
`linux_gui.boot`). Never enable the feature on an everyday desktop.

After login, Ctrl+Alt+F12 requests one redraw and saves the completed primary
desktop as `/System/var/desktop-1.png`. Subsequent requests increment the
number. Wait for the save marker before another request. The existing disk worker
encodes the private copy outside the drawing thread, even after long idle
periods. The lock screen and approval
questions cannot be photographed. A session transition cancels a pending
request. The normal screenshot permissions are unchanged.

For an automated run put `tests/graphics` on the Python path. On a freshly
logged desktop with a visible glass surface, wait for the compositor pixel
test to pass, then call `desktop_photo.prove_desktop(guest, 1, (bdf, pci), (width, height))`.
This checks the test marker in the current run log, the guest device,
the resolution and both readbacks. Collect the PNG before overlay cleanup
and check its decoded dimensions against the same display mode.

For individual captures call
`desktop_photo.request(guest, 1, expected=(bdf, pci), glass=True)` with
the expected four-digit lowercase guest slot and `vvvv:dddd` device ID.
This requires a successful surface readback and glass draw in that frame.
For a fullscreen application without glass omit `glass=True`. Omitting
`expected` allows CPU diagnostics. Preserve the marker even on failure.
After stopping QEMU, before deleting the overlay, call
`desktop_photo.collect(disk, 1, output)` with a new output path or run

```sh
python3 tests/graphics/desktop_photo.py guest.qcow2 1 desktop.png
```

The PNG includes the software cursor. With a verified Vulkan renderer,
`surface=true` requires all primary damage to be composed on that device. The
readbacks identify contributions to this frame, not the renderer used
inside a client window. Check the client independently. A guest PNG
cannot establish that the monitor displayed the image or that the
physical output was free of tearing. Keep capture outside timed runs.

### Timing and the limits of a capture

With `desktop-proof`, `DESKTOP_TIME all` counts primary frames with damage.
The `with_surface` subset counts only frames fully composed by the Vulkan
renderer. `DESKTOP_COMPOSE gpu=N cpu=M` is cumulative from the first switch.
A held frame advances neither counter. A failed first frame repainted by
the processor counts immediately. Require a positive GPU count and zero
CPU frames through the last report. Check the entire log after the run
with `desktop_photo.check_composition(log_bytes)`. The first GPU frame and
first CPU fallback emit a report even between periodic samples.
Both count milliseconds from the start of the render attempt through
submission and frame acknowledgements. A deferred attempt contributes to
the next published frame, including time spent holding the previous image.
Idle time before the attempt, deliberate pacing after publication and monitor
scanout are excluded. The 30-second reports give a count below 4 ms,
elapsed sum and maximum. The millisecond clock limits threshold precision.
The existing `GPU draw=` lines measure individual regions with cumulative
upload counts. They cannot establish a full-frame rate.

In the 1920×1080 RTX 5090 run before staging, the three logged surface
regions took 103, 14 and 47 ms. The earlier capture had 2,073,244 nonblack
pixels of 2,073,600, with glass but no surface draw in that frame. The
physical monitor was reported black. An RGB check on the compositor or
a successful card readback cannot establish visible monitor output.


### Whole primary desktop (#3105)

Run `python3 tests/host_rust.py tests/graphics/full_scene.rs tests/compositor_pixels.rs tests/graphics/compositor_timing.rs tests/graphics/compositor_deadline.rs`.
The frame fixture uses a RAM renderer with synthetic glass to isolate
ordering, opacity, clipping, strided surfaces, shadows and the cursor.
Compare against the previous blend functions with a maximum per-channel
RGB error of 3, or 5 for filtered glass. Mutating the shadow opacity key
or treating a masked backdrop as opaque breaks the comparison. A simulated
failed draw must return control to the fallback path.

The worker renders lower layers before each uncached filter. Two separable
box passes, optionally at half resolution, feed the glass program. The
full-resolution client blur radius is limited to 32 on both paths. Clients
and window decorations supply source pixels and coverage masks. The worker
blends them, the outline and pointer in stacking order. A shared client
surface needs an initial snapshot. Subsequent untransformed updates sample
only the damaged rectangle. Mesh UVs can address the full source.

The current service still requires readback to RAM between passes and for
display submission. The counters cover composition on the primary display.
They do not measure direct scanout, secondary displays or client rendering.
In a software Vulkan guest model (320×200, simulated adapter 1af4:1050)
the first run reported 240 complete Vulkan frames and 0 CPU frames after
the switch. The saved frame included the terminal, pointer and glass Dock.
This is a routing check. Physical GPU performance and complete monitor output
need a separate hardware run.

### Cost of a damaged region (#3105)

Build both the compositor and the Vulkan driver with the optional
`desktop-proof` feature. Run a 1920×1080 desktop with a windowed Vulkan
client, keeping the driver, workload and host load comparable. Record at
least two full 30-second samples after startup. Check the composition
counters for CPU frames and the log for late jobs and fallback.

* `DESKTOP_TIME with_surface` counts whole frames. In `DESKTOP_STEPS`,
  `COMPOSE_MS` includes the worker round trip and copying back into the
  desktop. `PUBLISH_MS` covers command submission and frame notification,
  excluding client acknowledgements and actual monitor scanout.
* Inside `WORK_MS`, `APPLY_MS` includes texture updates, `RESIZE_MS` covers
  surface size selection and `DRAW_MS` includes synchronous readback.
  `FILTER_MS` measures blur and glass jobs including their own readbacks.
* `VULKAN_READBACK` covers all successful reads by one driver instance.
  A read copies the current target extent, which can be a small region.
  `targets` counts new color/depth pairs, `allocations` counts readback
  buffers and `chunks` counts staging blocks. None measures physical heap
  residency. Fence waits include service delays. `renew_wait_ms` is a
  separate wait on reuse and may overlap preparation. The driver and
  compositor start their samples independently. Do not sum their times.

The 2D driver first reuses a fitting active pair, with render area,
scissor, viewport and readback limited to the requested rectangle.
The optional `drv_resize_2d_v1` entry retains at most eight inactive
color/depth pairs totaling up to 16 MiB in image spans. The active pair,
deferred destruction and free space in memory pools are outside that limit.
Reusing a pair clears its attachments and preserves layout tracking.
Older modules still use `drv_resize`. The host Vulkan tests cover alternating
sizes, eviction and a readback followed by finish over three turns.
