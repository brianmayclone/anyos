# Intel HD Graphics 2D bring-up

The native boot handoff supports three distinct submission paths for the
integrated PCI IDs listed in [blt.rs](../../drivers/gpu/intel/blt.rs).
All require a hardware self-test before exposing 2D copy and fill. No
OpenGL, compute, media or 3D capability follows from those tests.

| Generation | Examples | Backend | Verification |
| --- | --- | --- | --- |
| Gen6/7 | Sandy Bridge, Ivy Bridge | Legacy BCS ring | Host register model |
| Gen7.5 | Haswell GT1 and GT2 | Legacy BCS ring | Host register model |
| Gen8 Core | Broadwell HD 5500 | Logical ring through ELSP | Host register model |
| Gen9 Core | Skylake HD 520, Kaby Lake HD 620 | Logical ring through ELSP | Host register model |
| Gen9.5 Core | Coffee Lake and Comet Lake UHD 630 | Logical ring through ELSP | Host register model |
| Gen11 Core | Ice Lake Iris Plus and UHD | Enhanced logical queue through ELSQ | Host register model |
| Other IDs | Atom, Xe, discrete adapters | Firmware scanout only in this path | No BCS submission |

## Admission

The x86-64 boot handoff checks the Intel GOP owner at 00:02.0 and requires
memory decoding and bus mastering to be enabled already. It checks the
firmware DMA topology and rejects unknown or active translation. It does
not resize any BAR or program the IOMMU.

The active linear XRGB32 plane must match the GOP surface and stride.
The blitter must be idle and unclaimed. The driver examines the first
64 MiB of the graphics aperture without resizing a live BAR. A valid
firmware scratch mapping is never considered free. The CPU framebuffer
must stay entirely within that range.

**Sandy Bridge, Ivy Bridge and Haswell** use three low-memory pages for the ring,
hardware status and scratch area. The 32-bit GGTT requires five consecutive
zero entries including one guard on each side.

Haswell uses the masked wake request with its own acknowledgement at
`0x130044`. The [Haswell registers manual](https://cdrdv2-public.intel.com/690873/intel-gfx-prm-osrc-hsw-commandreference-registers_0.pdf)
describes the VECS ring control, BLT mode and primary display registers.
The driver checks the live surface instead of reading PRI_SURF after a
possible command streamer flip. It rejects panning, asynchronous updates
and active VECS. Cache policy bit 11 is excluded when checking Haswell
PTEs for aliases. GT3, eDRAM and prototype devices stay on the CPU path.

**Broadwell, Gen9 Core and Ice Lake** use 64-bit GGTT entries starting at BAR0 + 8 MiB.
Seven consecutive empty entries reserve five pages and two unmapped guards.
The pages contain the ring, global status, scratch, per-process status and
register context. A private four-level page table maps only the scratch page
and validated scanout. The page tables themselves stay out of the GGTT.
The PAT is never changed. If its first entry is not coherent, the driver
writes its pages back to memory around each job. Pixels need an uncached entry
because the display does not read CPU caches; without one the driver refuses.
On Gen9 it also sets the blitter's first cache policy to uncached, as i915
does, and restores it on release. Only the logical
context contains the head and tail. The driver never submits by writing the
legacy tail register on these chips.

**Gen9 Core** rebuilds the non-render context through the final register
block and batch terminator before each submission. A pending surface flip
or a changed live address invalidates the lease. Verify that a subsequent
return to the old plane cannot reactivate it.

**Broadwell, Gen9 Core and Ice Lake** can look for private queue space in a second 64 MiB window
of GPU addresses when the first window has no room. This maps an additional
128 KiB of page-table entries through BAR0. It leaves the CPU-visible BAR2
and scanout limits unchanged. The register tests cover an occupied first
window, a free run at 72 MiB, failed extension, table exhaustion and aliases
to the driver's DMA allocation. The driver falls back if no safe run exists.

**Ice Lake** uses an enhanced submission queue. Its GT and render wake
requests precede fuse inspection. The driver requires VDBOX0 and VEBOX0
and skips VDBOX2 when disabled. It checks active peers at the Gen11 media
offsets. The copy engine must have both submission slots empty before the
driver writes its private descriptor and requests a load. An unexpected
descriptor on completion prevents reuse. The register tests cover all
twelve status positions and wrap the eleven-bit software context ID.

The single-element execution list contains a new context tag on each
submission. The driver checks the idle-to-active and matching complete
active-to-idle status records before it accepts the memory fence. A timed-out
queue, a foreign status record or lost ownership cannot be recycled.

Before enabling 2D operations the driver fills two offscreen pixels with
different patterns, reads both back, then copies the first pixel onto the
second and verifies the result. Each operation also requires a fresh
completion sequence and an idle command streamer. Uncertain DMA ownership
keeps the affected pages reserved until reboot.

## Verification

Run the host register and packet tests from the project root.

```sh
rustc --edition 2021 --test -O tests/graphics/amd.rs -o build/gpu-probe-tests
build/gpu-probe-tests intel
```

The [pointer tests](intel_cursor.rs) use a scripted display engine. They cover
colours, position, every way to share the display buffer, screens that must
stay untouched and a display that does not answer.

[intel_boot.py](../drivers/intel_boot.py) starts a guest with the emulated card
and a kernel built with `intel-boot-guest-test`. It covers visible pixels, a
refused layout, an engine that hangs or stops later, and two frozen starts.
With the values a ThinkPad P15s starts with it checks that a usual start leaves
the memory types alone and that the entry "Intel 2D acceleration test" changes
only the spare one. The model does not have caches. `kunit` covers the start
entries and that a copy left in a cache is noticed.

These tests model registers and memory. A standard VGA guest verifies the
software fallback. Neither check demonstrates real Intel acceleration.

On a matching UEFI machine, collect the PCI device ID, GOP owner, boot log
and `gpuinfo` output. The boot line ending in `2D copy/fill` requires
successful scratch readback. A line ending in `CPU rendering` means the
native path was withheld or initialization failed. A hardware result should
also verify visible redraw, moving and resizing windows, and stability
during prolonged scrolling. Keep the hardware issue open pending that test.


## Register references

The submission and status formats follow the Intel programming references
for [Broadwell, volume 6](https://cdrdv2-public.intel.com/690866/intel-gfx-prm-osrc-bdw-vol-06-command_stream_programming.pdf)
and [Skylake, volume 6](https://cdrdv2-public.intel.com/685887/intel-gfx-prm-osrc-skl-vol06-command-stream-programming.pdf).


The Gen9 tests use the published [i915 logical context layout](https://github.com/torvalds/linux/blob/v6.12/drivers/gpu/drm/i915/gt/intel_lrc.c#L141-L223)
and [GGMS sizing and GGTT geometry](https://github.com/torvalds/linux/blob/v6.12/drivers/gpu/drm/i915/gt/intel_ggtt.c#L1107-L1241).

The Ice Lake path uses the Gen11 register and context field definitions
for [engine mode and queue control](https://github.com/torvalds/linux/blob/v6.15/drivers/gpu/drm/i915/gt/intel_engine_regs.h),
[context IDs](https://github.com/torvalds/linux/blob/v6.15/drivers/gpu/drm/i915/gt/intel_lrc.h)
and [status pointers](https://github.com/torvalds/linux/blob/v6.15/drivers/gpu/drm/i915/gt/intel_lrc_reg.h).
The register responder cannot verify the electrical state of a fused
engine or the firmware's actual configuration.
