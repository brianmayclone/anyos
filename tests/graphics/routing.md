# Render adapter routing

Use a fresh private overlay on the current UEFI baseline with the matching kernel and
`gpuinfo` binary. The control queries are process-local. A probe does not bind the
process. An actual submission, allocation or transfer pins it until address-space
teardown. This keeps command IDs, mappings and readbacks on the same driver.
Choose a renderer before creating a graphics plugin. Changing active contexts or
choosing an unbound PCI function must fail.

Run `rustc --edition 2021 --test tests/graphics/routing.rs -o build/routing-test && build/routing-test`
for PCI addressing, automatic preference, explicit pinning and independent retirement.

## Boot checks

Start with `gpuinfo --adapters`. Adapter numbers follow PCI slot order. Use the
observed numbers in place of 0 and 1 if slot assignment differs. Run the tests
as separate processes. Check both the reported path and the mismatch count.

| Configuration | Expected result |
| --- | --- |
| Standard VGA only | One display. Software rendering remains available. |
| Single VirtIO VGA GL | One display and renderer. Both automatic and explicit `--gpu 0 --test` select VirGL. |
| Standard VGA and a second VirtIO GPU without VirGL | Only the display is selected. The second PCI function is unbound. |
| Standard VGA and a second VirtIO GPU GL | The VGA adapter owns GOP. The offscreen GPU renders without changing the framebuffer or registering a second display. |

For the last configuration, use `-vga std -device virtio-gpu-gl-pci` with the
same EGL render node and shared memory as the single VirGL test. Capture the
VGA scanout with the monitor or read the physical framebuffer logged by anyOS.
The shared RAM backing file excludes the PCI VGA aperture.

1. Run `gpuinfo --gpu 0 --test`. Check CPU rendering and zero pixel differences.
2. Run `gpuinfo --test` and `gpuinfo --gpu 1 --test`. Require VirGL isolated
   contexts, a passed 2D composition check, shader paths and zero mismatches.
3. Launch GL Demo. Confirm an animated scene on the original display. Enter
   fullscreen with Alt+Enter, compare two successive frames, then return to
   the window. Close the app and check that the desktop is still responsive.

This verifies offload through isolated guest-backed surfaces and synchronized
readback to a different display. It does not test physical hybrid notebooks,
direct scanout of foreign allocations, physical GPU removal, or live migration
of an active context. A PCI ID or a 2D blitter alone cannot provide a 3D backend.
