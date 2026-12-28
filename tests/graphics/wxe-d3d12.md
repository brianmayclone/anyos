# WXE Direct3D 12 driver choice (#2339, #2446)

Four x86-64 VMs ran anyOS 0.6.7900 from the same base `22acbee0c433`
on 28 December 2026. Each used four vCPUs, 4 GiB RAM and a disposable
overlay. The baseline used the supplied DLLs. The trial used the WXE
changes based on `2777e270e2` with a rebuilt vkd3d-proton 3.2.0 core
that keeps one reference per validated driver. Its installed SHA-256 was
`ea3049e6131e950b8dfe42bcb1907e378d86c472d1081628eb485fbd75ab47e8`.

## PE32+ window probe

The [probe](../compat/windows_d3d12_window.c) requests the default device
at feature level 11_0. It checks colours in the window, buffer ownership,
a resize to 128 × 64, seven presents and device release. It passed in all
four configurations. The table shows the DLLs loaded by this process.

| VM display | Baseline | Trial |
| --- | --- | --- |
| Standard VGA | lavapipe | Card DLL, then lavapipe |
| VirtIO with Venus | Card DLL, then lavapipe | Card DLL alone |

The Venus guests reported instance version `0x404155`. The trial uses
Mesa 25.1.9 for Venus and 25.0.7 for lavapipe. DXGI can load the card DLL
during [adapter discovery](../../libs/libwxecore/d3d11/card.c), so its
presence alone does not identify the renderer. The trial on Venus
presented frames without loading lavapipe. All four configurations
reported that vkd3d-proton could not match the DXGI adapter. It then
selected the first Vulkan device. The host Vulkan ICD was set to lavapipe. Mesa EGL warned that it
could not force software rendering for an explicitly selected device.
These tests establish neither physical GPU operation nor game performance.

Each VM also ran the window probe beside a [failing card DLL](windows_d3d11_card.c).
On standard VGA the trial loaded this local DLL and then lavapipe.
On Venus the trial loaded the System32 card DLL instead. That run does
not demonstrate fallback from a failing card.

A fifth, separate Venus VM used the failing DLL as the system card
provider in its private overlay. Build the fixture from
`windows_d3d11_card.c` with `-DBROKEN_CARD -shared` and stage it as
`/System/share/wxe/vulkan_card.dll` before `wxe setup` in a fresh guest.
The loader recorded the small test DLL in System32 (image size
`0x1f000`), then loaded lavapipe. The window probe passed and the
capability query still returned 160/160/160 bytes. This checks fallback
while Venus is advertised. The DXGI warning remained.

## Regression checks

Each of the four comparison VMs ran eight commands with successful exit status and probe output.
Besides the two window runs, these covered the [Direct3D 11 adapter
probe](windows_d3d11_card.c) with and without the nearby DLL, the
[shader probe](windows_d3d11_shaders.c) in both widths, the
[PE32 allocation limit](windows_d3d11_limits.c) and the
[PE32+ capability query](windows_card_query.c).

The card-only, unrestricted and repeated card-only queries returned
0/256/0 bytes with VGA and 160/160/160 with Venus. Both PE32 programs
loaded the 32-bit Vulkan DLL and logged an unresolved `WxeVenusAdapter`
on both builds. They passed their Direct3D 11 checks. There was no
PE32 Direct3D 12 test.

## Explicit DXGI adapter lifetime

The [PE32+ adapter probe](windows_d3d12_adapter.c) holds the first
adapter from a fresh DXGI factory, releases the factory and passes that
adapter to `D3D12CreateDevice` at feature level 11_0. It then releases the
device and adapter. In WXE the factory does not own adapter references.
Both final releases should therefore return zero. Run each case in a
new process because the first device fixes the process-wide driver choice.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
  tests/graphics/windows_d3d12_adapter.c -o adapter.exe
```

With the failing system card DLL described above, the first trial
(`03832b7e81`) created a device on lavapipe and passed the window test.
The adapter probe exited with 4. The device had zero references left
and the adapter had two. Both unsuccessful card attempts acquired an
adapter reference and returned on Vulkan instance failure before
reaching `out_release_adapter`. The WXE path now uses that existing
cleanup label on instance failure.

With the same adapter probe and failing system DLL on the same VM base,
the corrected core returned zero for both releases. The probe exited
with 0. The independent window and capability probes also passed.
The installed core had SHA-256
`c8fad0e1b6efcd3f42fbf1401cc84f5c2c041bf4df638eb22a78fe55de0421bc`.

Two further 0.6.7900 VMs ran the corrected core with the normal card
DLL. The explicit adapter, window and capability probes passed on both
Venus and standard VGA. The two Direct3D 12 processes loaded only the
card ICD on Venus and also loaded lavapipe on VGA. The VGA log retained
the adapter probe's PASS marker and exit status, but not the numeric
reference line. The probe requires both counts to be zero before PASS.

The DXGI matching warning was unchanged. Venus publishes a guest LUID
for integrated and discrete GPUs. The CPU model exposes neither type,
so the logical WXE adapter has no matching physical GPU identity.

## Build and test limits

The trial reused the earlier provider build. All 17 files from the
cleaned Venus patch matched the Mesa 25.1.9 build trees after the PE32
calling convention changes in [build-venus.sh](../../scripts/wxe-mesa/build-venus.sh).
The initial runs recompiled only the changed vkd3d-proton loader and
relinked the core DLL.

## Clean Direct3D 12 rebuild

For the follow-up, a private copy of the unpacked vkd3d-proton 3.2.0
sources had the patch from `2777e270e2` reversed and the one from
`150016be9e` applied, both with zero fuzz. Meson 1.6.1 and MinGW built
132 object files in a new build directory. The tests reused the existing
Mesa and Direct3D 11 providers. The installed PE32+ files had these hashes.

| DLL | SHA-256 |
| --- | --- |
| d3d12.dll | `4ccac67b0fc0993786ef3aaa1fed40cc0a99660718c2a500f265d549b6f12a6c` |
| d3d12core.dll | `cf801b35d0153bf69cda38ab60bbca108f6c44de0553789900e31f76d570f3a0` |

Three fresh anyOS 0.6.7900 overlays on `22acbee0c433` each ran the
adapter, window and capability probes in separate processes. All nine
exited with zero. Each adapter log recorded zero remaining device and
adapter references, including the VGA run. Both Direct3D 12 processes
still reported the DXGI matching warning in every VM.

| VM display | DLLs loaded by each Direct3D 12 probe | Capability query (card / any / card) |
| --- | --- | --- |
| Venus | Card DLL alone | 160 / 160 / 160 |
| Venus with failing system card DLL | Card DLL, then lavapipe | 160 / 160 / 160 |
| Standard VGA | Card DLL, then lavapipe | 0 / 256 / 0 |

## Library references

An isolated host check with simulated library calls alternated drivers
10,000 times and held one reference per valid DLL. It also checked a
missing library, a missing export and a rejected instance entry point.
The guest runs did not measure WXE library reference counts.
