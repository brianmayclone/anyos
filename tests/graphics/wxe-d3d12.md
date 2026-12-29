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

### PE32 adapter lookup

The [PE32 Venus bridge](../../libs/libwxecore/win32/venus32.c) provides
renderer access. PE32 uses [DXVK for DXGI](../../libs/libwxecore/win32/d3d11_32.c).
Only PE32+ exposes the WXE adapter registration function. The original
Mesa patch looked it up before checking the Vulkan device type, so
even CPU devices triggered the unresolved name on PE32. The updated
patch guards just the registration block with `_WIN64`. Both builds
still publish the Vulkan device list.

For Mesa 25.1.9, the changed `vn_physical_device.c` was recompiled with
i686 MinGW and linked with the existing objects. The stripped PE32 DLL
had SHA-256 `9b50924f97afff84006e5451cd61b48d01aeba97e4f9eb87c241908b5248a8ec`.
For x86-64, MinGW preprocessing of the same translation unit produced
byte-identical output before and after the patch. The guest controls
reused the existing PE32+ DLLs.

Two fresh overlays of base `22acbee0c433` (anyOS 0.6.7900) repeated
the PE32 shader and allocation probes and the PE32+ window and explicit
adapter probes. All eight processes exited with zero. Both PE32 programs
loaded `wxe-vulkan.dll` in each guest. Neither guest logged the earlier
unresolved `WxeVenusAdapter` lookup. The PE32+ probes loaded only the
card ICD on Venus and also loaded lavapipe on standard VGA. Both adapter
probes recorded zero remaining device and adapter references. The DXGI
matching warning persisted on PE32+.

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

## Comparing DXGI and Vulkan identities

The [PE32+ inventory](windows_adapter_inventory.c) enumerates a fresh
DXGI factory and queries one System32 Vulkan ICD directly. Build with
MinGW and Vulkan headers, then run each combination in a new WXE process.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
  -I"$VULKAN_HEADERS/include" tests/graphics/windows_adapter_inventory.c -o inventory.exe
```

| Argument | Options |
| --- | --- |
| First | `card` for wxe-vulkan-card.dll or `cpu` for wxe-vulkan.dll |
| Second | `vk-first` for Vulkan then DXGI or `dxgi-first` for DXGI, Vulkan, then DXGI |

The first DXGI factory can already call [card_find](../../libs/libwxecore/d3d11/card.c)
and enumerate the card ICD, even in a CPU run. The "before" snapshot
precedes the explicit Vulkan query. Only `vk-first` queries that ICD
before creating a factory. A completed inventory records observations
without requiring a matching adapter.

In vkd3d-proton 3.2.0, `d3d12_find_physical_device` first compares valid
Vulkan LUIDs with the DXGI adapter LUID. If no device matches, it tries
the vendor and device IDs. If both comparisons fail with devices present,
it warns and uses the first device in that ICD. A successful window probe
alone cannot establish adapter identity.

### Venus with a CPU renderer

On anyOS 0.6.7900 (base `22acbee0c433`, Venus instance `0x404155`),
all four processes exited with zero. Both initial DXGI snapshots and
all four subsequent snapshots listed the same two logical adapters.

| DXGI index | Description | Vendor and device | Flags | LUID (high:low) |
| --- | --- | --- | --- | --- |
| 0 | anyOS WXE GPU compute | 0000:0000 | 0 | 57584500:00000002 |
| 1 | anyOS WXE software renderer | 0000:0000 | 2 (software) | 57584500:00000001 |

Each explicit Vulkan query returned one device. The card ICD reported
`Virtio-GPU Venus (llvmpipe (LLVM 22.1.2, 256 bits))`. The CPU ICD
reported `llvmpipe (LLVM 19.1.7, 256 bits)`. Both reported type 4 (CPU),
vendor and device `10005:0000` and an invalid LUID in both orders.
In the CPU runs the card DLL loaded before lavapipe with `dxgi-first`
and after it with `vk-first`. The loader trace alone cannot identify
the device queried by the program.

Neither Vulkan device matches either WXE adapter by LUID or PCI IDs.
The two Vulkan names distinguish the providers in this VM, but provide
no key shared with DXGI. The [Venus patch](../../scripts/wxe-mesa/venus.patch)
registers only integrated and discrete GPUs with WXE. These observations
give no reason to assign a physical GPU identity to the CPU renderer.

### Standard VGA

In the first VGA run on the same base, both CPU queries completed.
Both card queries exited with 3 after the loader logged the System32
card DLL. That revision grouped lookup failures together. Neither exit
establishes which lookup failed.

The revised probe reserves exit 9 for a successful lookup of
`vk_icdGetInstanceProcAddr` followed by a null return for
`vkCreateInstance`. Exit 3 still covers failure to load the DLL or
resolve the ICD entry point. The [card-only build](../../scripts/wxe-mesa/build-d3d11.sh)
uses [wxe_card](../../scripts/wxe-mesa/vn_renderer_wxe.c) to gate global
lookups. A missing wxegdi module, missing WxeVulkanCard export or negative
card result can each close this gate.

On a fresh 0.6.7900 VGA overlay the revised PE32+ probe (SHA-256
`bd8bd75a7bff177d66b501f8e5b50964fda4963ce5c4795d7c7d83bb6ce20e70`)
recorded the following results in both orders.

- The card ICD returned null for the global lookup of `vkCreateInstance`
  and the process exited with 9. There was no Vulkan enumeration or
  subsequent DXGI snapshot. The `vk-first` process never queried DXGI.
- The CPU ICD reported one llvmpipe device (LLVM 19.1.7, 256 bits),
  type 4, `10005:0000`, invalid LUID. Both processes exited with zero.
- All available DXGI snapshots showed only the WXE software renderer at
  index 0, flags 2, `0000:0000`, LUID `57584500:00000001`. Having one
  device on each side still leaves no shared identifier.

A fresh Venus overlay repeated all four combinations with this same
executable. All four exited with zero and reproduced the Venus table,
including both Vulkan device names and the two invalid LUIDs. Across
the two final overlays, six processes completed enumeration and two
returned the expected card lookup rejection on VGA. The probes did
not test physical GPUs or Steam.

## Published WXE packages on software Venus, 29 December 2026

A separate private overlay used the same base `22acbee0c433` (0.6.7900)
and the [published WXE packages](wxe-venus-wakeup.md) from `3c4ba1bc25`.
All four processes exited with zero. Reading the stopped overlay back
confirmed the staged hashes of eight DLLs, three package IDs and four
test executables. This run retained the links created by WXE.

- PE32 Direct3D 11 passed the shader and allocation tests. Each process
  reported error 126 looking for `SysWOW64/wxe-vulkan-card.dll`, then
  loaded `wxe-vulkan.dll`. The latter linked to `/System/share/wxe/vulkan_32.dll`.
  Each of three allocation rounds reached 1,600 MiB before returning
  `0x8007000e`. No unresolved `WxeVenusAdapter` was logged.
- Both PE32+ Direct3D 12 processes loaded `System32/wxe-vulkan-card.dll`,
  linked to `/System/share/wxe/vulkan_card.dll`. The loader recorded no
  System32 lavapipe fallback. The window test passed pixel and resize
  checks. The explicit adapter test reported `0000:0000`, LUID
  `57584500:00000002`, and zero remaining device and adapter references.
  Both still warned that no Vulkan physical device matched the DXGI adapter.

The Direct3D 12 DLLs after staging had these SHA-256 hashes.

| File | SHA-256 |
| --- | --- |
| d3d12.dll | `89d42642687c80158287949dd6fe064718df157eaff8d07b704f0d0cda07e178` |
| d3d12core.dll | `7969e86cc9a7a9ac9d0ed919f7c2c1f419246d241f7055196a3dfaf3d037acbe` |

## RGBA8 multisample resolve, 29 December 2026 (#2353)

Build the PE32+ probe from the repository root and place it in the guest
as `C:\t\resolve.exe`.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror tests/compat/windows_d3d12.c -o resolve.exe
```

Run `wxe setup` and then `wxe run c:/t/resolve.exe` once without arguments,
once with `2` and once with `4`. Omitting the argument selects one sample.
For multisampling the probe queries quality levels for
`DXGI_FORMAT_R8G8B8A8_UNORM`. Exit 15 indicates a failed query. Exit 21
means the query succeeded with zero levels and the probe stopped before
allocating the target. For a supported count it uses quality index zero.

| Guest on base 22acbee0c433 (0.6.7900) | Default | 2 samples | 4 samples |
| --- | --- | --- | --- |
| VGA, card DLL followed by System32/wxe-vulkan.dll | 0 | 21 | 0 |
| Software Venus, System32/wxe-vulkan-card.dll only | 0 | 21 | 0 |

Each private overlay used the same published packages from `3c4ba1bc25`
as the preceding run. Readback from both overlays confirmed the eight DLLs,
three ID files and the probe (SHA-256
`68ecab7444f139661b13016c9293597b3061e56cd85760b42070abad73d05101`).
The System32 card and fallback links pointed to `/System/share/wxe/vulkan_card.dll`
and `/System/share/wxe/vulkan.dll` respectively. All six processes reported
the DXGI adapter mismatch.

The default path copies the cleared 64 × 64 target directly. The four-sample
path calls `ResolveSubresource` into a single-sample texture first. After
the fence, both paths matched `0xff3300ff` at all 64 diagonal pixels.
This uniform clear leaves edge coverage, depth and shader rendering untested.
The probe ran without a window or Godot. The game's renderer, actual sample
count and cause of the black scene remain open.
