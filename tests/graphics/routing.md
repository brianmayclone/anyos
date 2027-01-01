# Render adapter routing

## Who draws

[The choice](../../drivers/gpu/routing/choice.rs) is made when a program starts to draw. It then
keeps its card until it ends.

1. A card without 3D, one that no longer answers and one whose driver crashed get no work. If no
   card is left, the processor draws.
2. The desktop stays on the card with the screen if that card has 3D.
3. The card that the user chose in Settings draws for programs. If it is gone, the next rule applies
   until it is back. The choice belongs to the user account, and a single program can have its own.
4. To save power, the graphics inside the processor come first. This is also the automatic choice while
   the computer runs from its battery.
5. Otherwise a separate card comes before one of a virtual machine or of unknown kind, and that before the
   graphics inside the processor. Between equal cards the one with the screen draws, because its
   pictures need no copy.

A crash in the driver of the second card takes only that card out of use, until the next start. The
screen and programs on the other card go on. A crash in the driver of the card with the screen still
ends all hardware graphics, and the processor draws. Programs that were using a lost card get errors
from it. They do not move.

Cards with the Windows driver of their maker follow the same rules, each with a
[service of its own](../../docs/graphics-api.md). Two real cards at once have not run yet.

Use a fresh private overlay on the current UEFI baseline with the matching kernel and
`gpuinfo` binary. The control queries are process-local. A probe does not bind the
process. An actual submission, allocation or transfer pins it until address-space
teardown. This keeps command IDs, mappings and readbacks on the same driver.
Choose a renderer before creating a graphics plugin. Changing active contexts or
choosing an unbound PCI function must fail.

[`two_renderers.py`](two_renderers.py) runs the configurations below by itself, without a card of
the host. The KUnit case `two_graphics_cards` covers what QEMU cannot: two cards with 3D, one that
stops and one that crashes.

Run `rustc --edition 2021 --crate-type rlib --crate-name libgpu_abi libs/libgpu_abi/src/lib.rs --out-dir build` and
`rustc --edition 2021 --test --extern libgpu_abi=build/liblibgpu_abi.rlib tests/graphics/routing.rs -o build/routing-test && build/routing-test`
for PCI addressing, the choice of the card in both orders, a missing or failed one, explicit pinning
and independent retirement.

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

## Activity Monitor

Open Activity Monitor → Graphics with GL Demo running. Use the chevrons to
switch the inspected GPU without changing any process's renderer. Check that
the PCI address, role, driver, values and histories all change together. Pause
sampling, change pages, return, then resume and resize to the minimum width.
`system/utilities/taskmanager/tests/desktop.py` covers the desktop controls
and eight resource pages on a single standard VGA display.

The built-in driver version is the kernel build. An unbound device has no
driver version. Driver counters use the following definitions.

| Counter | Source |
| --- | --- |
| Display memory on Bochs | Configured front and optional back page, relative to the reported DISPI VRAM capacity |
| VMware VRAM capacity | Device VRAM size register |
| VirtIO shared buffers | Guest pages reserved for scanouts, retiring frames, DMA staging, cursor and command buffers |
| VirtIO command batches | Successful 3D submission responses per second |
| VirtIO surface transfers | Successful 2D and guest 3D surface payload bytes per second, including readback |
| Firmware blit submissions | Completed hardware fills and copies while the blitter is active |

Physical engine percentages, memory-controller load and host video-memory
residency require device-specific measurements. The kernel reports unavailable
fields as `u64::MAX`. A supported idle counter can independently report zero.
Keep this distinction when adding drivers or interpreting a virtual adapter.
