# Intel Gen9 submission and rectangle readback (#3105)

The QEMU register model uses PCI 8086:9B41, revision 02, subsystem
17AA:22B1. Run the host controls with
`python3 -B -m unittest discover -s tests/drivers -p 'intel_*_test.py'`.
The guest test is the private `tests/drivers/nt/card.py --rehearse --model intel`
probe with a test-only kernel and a locally supplied Windows driver.
Never distribute the test kernel or the driver package.

## Interface

The public Linux v5.4 i915
[GuC interface](https://raw.githubusercontent.com/torvalds/linux/v5.4/drivers/gpu/drm/i915/gt/uc/intel_guc_fwif.h),
[transport](https://raw.githubusercontent.com/torvalds/linux/v5.4/drivers/gpu/drm/i915/gt/uc/intel_guc_ct.c)
and [submission](https://raw.githubusercontent.com/torvalds/linux/v5.4/drivers/gpu/drm/i915/gt/uc/intel_guc_submission.c)
describe the shared producer and consumer roles. The observed layout differs.
On this model the stage-zero doorbell address is at byte 0x18. The process,
work queue and byte count are at 0x5a7c, 0x5a80 and 0x5a84. A doorbell
can stay enabled with an unchanged cookie. The consumer follows the
process tail, acknowledges accepted work and leaves completion to commands
in the ring. In the first submission, 0x01500803 encodes a tail of
672 bytes using bits starting at 18. The Linux shift of 20 would stop
inside a state command. PIPE_CONTROL notification follows the data write.

## Scope of the comparison

On baseline 5647ae911dbe with diagnostic kernel SHA-256 prefix 90ee0df17705,
the driver submitted four render jobs through the queue. The guest
compared 921600 RGB values after a full 1280 by 720 copy and again after
two partial updates. Both comparisons reported zero mismatches and zero
untouched pixels. With the texture and render target bindings reversed
both comparisons had 921600 untouched pixels.

The model implements the observed unscaled rectangle operation between
linear and Y-tiled surfaces using the supplied vertices, texture coordinates,
binding table and page tables. It does not interpret arbitrary shaders,
execute GuC firmware, model concurrent scheduling or prove scanout or
physical GPU operation. The guest's existing pixel comparison is unchanged.
The model reported one reset with prior state, skipped commands, the
backlight off and no copies to the visible screen. Its saved display image
had one color.

## Internal panel rehearsal

On the integrated test kernel, add the following arguments to the private
Intel rehearsal with the driver package.

```
--rehearse --model intel --machine q35 --restarts 1 --live-start LIVE_START \
    --intel-panel
```

The second order uses `live second`, supported since 815169f0c5.
For a host-only command check, include `--dry --cpu host`.
The guest run needs an integrated Intel diagnostic kernel. The shared output must select a surface,
enable eDP and the backlight and allow a frame boundary before capture.

Before each stop the model saves `panel-1.png` or `panel-2.png` from the
live plane through the GGTT. It accepts a single unscaled linear or Y-tiled
XRGB8888 primary without a cursor, overlay or offset. The second start
must program a surface again after the first stop, even if the address
is unchanged. Require both exact RGB comparisons, two successful stops
in order and a final `RESTART PASS` with exit status zero. The end-of-VM
`model.png` is separate and can already show a powered-down display.

Only synthetic host frames and simulated restart sequences have been
checked for this path. The earlier guest trace had no primary surface
write. Its reset counter has no timestamp relative to the two copies.

For new runs, read the `device reset` markers in `model.log` in order
with the `GuC copied` messages. Every device reset appears, including
initialization. The summary counts only resets with more than 20
register entries before reset. This is a heuristic. The order covers
model operations only. A rectangle completion does not timestamp a guest
readback, and an engine reset via MMIO is a separate operation.

### Ordered output references

The model harness requires one complete message per start before the
corresponding capture. The first ends in `handed over, moved by 0` and
the second in `handed over, moved by 64`. Both come from the ordered
test picture. Each reported width and height determines the size of its
own reference. The requested 1280x800 is a preference. VidPN chooses
the largest offered area within both limits or the smallest offered area
if none fits. The earlier 1280x720 copy proof is independent of that choice.

The harness writes `expected-1.png` and `expected-2.png` using
`output_pattern.py`. Each RGB pixel is the low byte of each of
`((x + moved) XOR y, y, x + moved)`. The generator reads no guest pixels.
The standalone command `python3 tests/drivers/nt/output_pattern.py NEW_DIRECTORY WIDTH HEIGHT`
uses a common size for both images. Host tests check both against the
`display.py` oracle. A single motif can only establish a display comparison.

Run `python3 tests/drivers/nt/test_card_panel.py ShiftedRestart -v`.
Synthetic 259x257 frames exercise both coordinate wraps. Three runs
use the same valid handover and stop messages. The model reads padded
rows through GGTT mappings in reverse physical order. The first negative
control selects a second surface with the original pixels. The second
stores shifted pixels but selects the first surface again. Only selecting
the shifted frame passes both comparisons. The full log must contain two
ordered sequences of draw, handover and successful stop after VM exit.
