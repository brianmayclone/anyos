# Metal argument buffers on ARM64 MXE

MXE reports Tier 1 (`argumentBuffersSupport == 0`). Keep that value until
the remaining Tier 2 paths have independent coverage. The ARM64 Lavapipe
tests exercise a subset of Tier 2 behavior.

The `--metal-features` Mach-O test checks GPU buffer addresses and writable
outputs, sparse argument IDs, three nested tables, and dynamic selection
from a fixed texture array. It compares 18 RGBA results and guard bytes
when declaring resources individually or through one or several heaps.

| Area | Current limit |
| --- | --- |
| Layout | The CPU encoder accepts IDs 0–255. Texture and sampler lookup follows at most two pointer links through CPU-visible buffers. |
| Arrays | A shorter active prefix still needs backing storage for the declared capacity. Unbounded arrays are unverified. |
| Resources | Texture and sampler objects live in a CPU side table. GPU-written resource IDs, arbitrary byte copies of these tables and private nested tables have no equivalent lookup. |
| Residency | Heap declarations retain live, non-aliasable views at encoding time. They do not model per-stage residency, later allocations or automatic alias hazard tracking. |
| Limits | The host binding layout has 128 texture and 16 sampler slots per stage. The device reports zero for `maxArgumentBufferSamplerCount`. |

For reproduction, use the [ARM64 Metal checks](../../tests/compat/axe-arm64/README.md)
with a matching host and framework. A passing subset does not establish
Tier 2 compatibility for applications that require a larger resource set.
