# MediaTek PCIe Wi-Fi firmware checks

[Network driver tracking](https://github.com/brianmayclone/anyos/issues/1898) · [Host model](../tests/drivers/mediatek/model.py)

The offline model identifies PCI network controllers of class `02:80` and
checks the layout of local firmware files. It has no kernel entry point.
The existing driver selection is unchanged. No firmware ships with the model.

| Chip | PCI vendor and device | Patch sections | Downloadable RAM regions |
| --- | --- | ---: | ---: |
| MT7921 | 14C3:7961, 14C3:0608 | 1 | 4 |
| MT7922 | 14C3:7922, 14C3:0616, 0B48:7922 | 1 | 5 |
| MT7925 | 14C3:7925, 14C3:0717 | 2 | 4 |

The PCI tables below impose no subsystem restrictions for these IDs.
The model excludes MT7920, USB and SDIO. A PCI ID selects candidate file
names only. The RAM trailer byte used to distinguish the families was
observed in the files below. The patch header alone cannot establish
the chip family. The checks cover bounds and layout, not authenticity.

## Evidence

Host only, 28 December 2026, source base `fc733ddfef`. The synthetic tests
exercise PCI selection, truncated images, incorrect families, out-of-range
sections, overlap, address overflow and non-downloadable regions. For the
second command, supply the directory from a local firmware installation.
Compressed files require zstd. The command prints hashes of uncompressed
bytes and never installs firmware.

```sh
python3 -B -m unittest discover -s tests/drivers/mediatek
python3 -B tests/drivers/mediatek/inspect_images.py /lib/firmware/mediatek
```

All four host tests passed. The table records the six files inspected
from Ubuntu `linux-firmware-mediatek 20260319.git217ca6e4-0ubuntu1.2`.
The package lists these files under `Redistributable-mediatek`. The
license in `/usr/share/doc/linux-firmware-mediatek/copyright`
limits use to MediaTek devices. No hardware was accessed.

```text
a276c06c2b772adb50b86639d33c82824ff4c21d617feb78caea74c040b873f6 WIFI_MT7961_patch_mcu_1_2_hdr.bin
b94217a951518a9c14095765f367bc5dd7698f2dc033941d6f18fc2ebd6a2ab9 WIFI_RAM_CODE_MT7961_1.bin
6d04988f5f44fc41e9404a492291a7a519b38e6aea6369b2f939cd0c70765f5a WIFI_MT7922_patch_mcu_1_1_hdr.bin
1226f5b30531b2f027897a4a499fb77c31f4a39025c98e5a9896769aaa781fda WIFI_RAM_CODE_MT7922_1.bin
089dd0252a7eb95feed55950ad0fd9e6f751a07b4cf22273de722b73fa50d49e mt7925/WIFI_MT7925_PATCH_MCU_1_1_hdr.bin
7e4ed27d1e9fe21cdefda35a22da32137b2473fada350617fb603489af19346a mt7925/WIFI_RAM_CODE_MT7925_1_1.bin
```

**Guest and hardware** remain untested. There is no result for uploading
firmware, scanning, connecting, exchanging packets, reconnecting or resume.
The model does not make these devices eligible for automatic selection.

## Source and licenses

The following Linux v6.12 files each carry `SPDX-License-Identifier: ISC`.
The model uses their PCI identifiers, firmware names and field layouts.
See the [copyright and permission notice](../tests/drivers/mediatek/LICENSE).
No Linux headers, driver implementation, mac80211 or cfg80211 were imported.

| File | Copyright | Reference | SHA-256 |
| --- | --- | --- | --- |
| [mt7921/pci.c](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/mediatek/mt76/mt7921/pci.c) | 2020 MediaTek Inc. | MT7921 and MT7922 PCI IDs | `b789bc89e25a498c80eefdc6938058b93c7e7bb9b00d0ca84bcbe5941b934584` |
| [mt7925/pci.c](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/mediatek/mt76/mt7925/pci.c) | 2023 MediaTek Inc. | MT7925 PCI IDs | `15b2ff380204415da99f015ce6d1dfe93a9b13be323426cace23758cf6cc06f8` |
| [mt792x.h](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/mediatek/mt76/mt792x.h) | 2023 MediaTek Inc. | Firmware paths | `55e7558626edafed45d6d81962b7e64dd7ce4a5296d2eb8f92ad88ba7db8fe02` |
| [mt76_connac_mcu.h](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/mediatek/mt76/mt76_connac_mcu.h) | 2020 MediaTek Inc. | Patch and RAM layouts | `2e84ab241a50c5015a330b404220280d6857ba32734e5299fa6320089a8be1b7` |
