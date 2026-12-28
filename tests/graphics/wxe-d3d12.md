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

## Build and test limits

The trial reused the earlier provider build. All 17 files from the
cleaned Venus patch matched the Mesa 25.1.9 build trees after the PE32
calling convention changes in [build-venus.sh](../../scripts/wxe-mesa/build-venus.sh).
Only the changed vkd3d-proton loader was recompiled and the core DLL
relinked. A clean build of all providers remains unverified.

An isolated host check with simulated library calls alternated drivers
10,000 times and held one reference per valid DLL. It also checked a
missing library, a missing export and a rejected instance entry point.
The guest runs did not measure WXE library reference counts.
