# Windows graphics service and DXGI host checks

Use a 64-bit x86 host with a C11 compiler. The second test needs Vulkan
headers. Neither test loads a graphics driver or opens a device.

```sh
tests/graphics/wxe-card-model.sh
mkdir -p build
cc -std=c11 -O2 -Wall -Wextra -Werror -I "$VULKAN_HEADERS" \
    tests/graphics/windows_service_probe.c -o build/service-probe
build/service-probe
```

## Results on the graphics development branch based on 5bf21d11e2

| Check | Before | After |
| --- | --- | --- |
| Implicit DXGI adapter LUID matches display, Venus slots 7, 1, 0 registered in that order | 1 of 3 | 3 of 3 |
| EnumAdapters1 first result and EnumAdapterByLuid refer to the same adapter | unmeasured | 3 of 3 |
| Output after the renderer switches to software | 0x887a0002 | S_OK |
| Output with only software or with the card enabled | S_OK | S_OK |
| Vulkan service startup with no queue families | attempted device creation | rejected before creation |

The model publishes sparse slots because Venus skips processors when registering
graphics adapters but keeps their Vulkan indices. It keeps an adapter reference
across the next registration and checks its original LUID. The monitor model
provides one 1024 × 768 mode at 60 Hz. The factory checks exercise the DXGI
selection used before creating a Direct3D 12 device.

For 64-bit Direct3D 9 the model checks the provider decision with a simulated
DXVK factory. It verifies release of an empty factory, selection with one
adapter and no provider load on a software-only machine. Direct3D 10.1 has
a separate built-in path limited to feature level 9_1. No Direct3D 10 draw
or new backend is covered here.

The 17 Vulkan checks use a simulated first physical device. With compute,
transfer and graphics in separate families the service picks family 2. Adding
a combined graphics and compute family selects family 3. The controls include
an empty family, missing functions, failed enumeration and a device creation
error. A single CPU sets the CPU flag. An integrated GPU and a truncated
list beginning with a CPU both leave it clear. No successful test implies that a particular Windows driver can start,
create a device, present a frame or meet a frame-time target.

## Check an end-to-end Windows model log

Use the PE32+ programs from `tests/graphics/card_proof` at 76bfd05598 or
later. The older D3D12 probe did not check whether d3d12core could report
an adapter mismatch. On a private test overlay, configure the Windows
graphics service with the as_card.dll wrapper and lavapipe as real.dll in
`C:\anyos-card`. Run these programs once each, serially, with no other
graphics clients. Keep the serial output from service startup onwards.

```text
wxe run /system/bin/proof-d3d11.exe 3 2
wxe run /system/bin/proof-d3d12.exe 3 2
```

Check the output with `python3 tests/graphics/wxe_card_readback.py verify.log`.
Use `--api 11` or `--api 12` to check a single run. The checker expects
the fixed geometry and both adapter lines. Interrupted serial lines may
require a rerun. Loader messages have no process ID, so concurrent runs
cannot establish which program loaded a library.

D3D11 creates a hardware device and swap chain with the default adapter,
then obtains the adapter from the device. D3D12 passes DXGI adapter zero
to device creation at feature level 11_0. An unknown adapter after the
vkd3d check fails this comparison even when the probe prints PASS.
The two card lines repeat one description. The checks cover the render
target, window and final scene plus two compute readbacks. The model
routes Venus to a CPU driver through the service. A local Vulkan fallback
does not qualify and frame rates describe only the measured VM run.

### Paired results at 58ebe83fc0

Three fresh VGA overlays used the same clean base 5647ae911d, kernel,
WXE and rebuilt Windows service. Both PE32+ programs from 76bfd05598 ran
in order on each overlay. Rates are pictures per second over about three
seconds per program. The shared host load varied.

| Windows service input | Reported adapter | D3D11 | D3D12 |
| --- | --- | ---: | ---: |
| as_card.dll wrapping llvmpipe | Venus 10005:0000 | 579.0 | 377.1 |
| No Windows driver registered | WXE software 0000:0000 | 633.8 | 503.6 |
| llvmpipe directly, single CPU | WXE software 0000:0000 | 423.1 | 558.4 |

In the first case the service selected queue family 0. Device setup took
979 ms and 496 ms respectively. All six processes exited with zero. Each
had zero differences at 303818 points in each of three image comparisons
and 16384 in each of two compute comparisons. Both controls loaded the
card library during detection and then loaded local wxe-vulkan.dll. Only
the first case passed the service checker. These runs used no physical GPU.
