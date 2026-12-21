# Intel HD Graphics 2D bring-up

The native path is limited to the Sandy Bridge and Ivy Bridge PCI IDs in
[blt.rs](../../drivers/gpu/intel/blt.rs). The Gen8/9 command encoder has
packet tests only. Gen8+ must use a separate execution context. Other devices
keep firmware scanout. A 2D result says nothing about OpenGL, compute, media
engines or 3D acceleration.

## Admission

The x86-64 boot handoff checks the Intel GOP owner at 00:02.0 and requires
memory decoding and bus mastering to be enabled already. It checks the
firmware DMA topology and rejects unknown or active translation. It does
not resize any BAR or program the IOMMU.

The driver requires an active linear XRGB32 plane matching the GOP surface
and stride, global translation, a pristine disabled blitter ring and inactive
render and video rings. It examines the first 64 MiB of the graphics aperture.
Three dedicated, zeroed low-memory pages back the ring, hardware status page
and scratch area. Only a run of five **zero** GGTT entries may be used, with
one entry on each side left unmapped. A valid firmware scratch mapping is
never considered free. Systems with fully populated tables fall back.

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

These tests model registers and memory. A standard VGA guest verifies the
software fallback. Neither check demonstrates real Intel acceleration.

On a matching UEFI machine, collect the PCI device ID, GOP owner, boot log
and `gpuinfo` output. The boot line ending in `2D copy/fill` requires
successful scratch readback. A line ending in `CPU rendering` means the
native path was withheld or initialization failed. A hardware result should
also verify visible redraw, moving and resizing windows, and stability
during prolonged scrolling. Keep the hardware issue open pending that test.
