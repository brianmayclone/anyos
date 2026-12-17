# Intel PCIe WLAN preflight

[Issue #23](https://github.com/brianmayclone/anyos/issues/23) tracks radio bring-up.
The kernel can identify two PCIe families and check the matching files on
the root filesystem. **Wireless connectivity remains unavailable.** No PCI
device was accessed in the host tests.

| PCI vendor and device | MAC family | RF family | Packaged file | CPU sections | Paging data |
| --- | --- | --- | --- | --- | --- |
| 8086:2723 AX200 | 0x34 | 0x10a | iwlwifi-cc-a0-77.ucode | 14 + 15 | 585728 bytes |
| 8086:2526 AC 9260 | 0x32 | 0x105 | iwlwifi-9260-th-b0-jf-b0-46.ucode | 4 + 4 | 241664 bytes |

## Boot sequence

1. Check the PCI network function, subsystem, revision, conventional
   capabilities, D0 power state and assigned non-prefetchable memory BAR.
   Skip powered-down devices. Reject known ambiguous 0x2526 subsystem
   variants. The [Intel PCI matching table](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/pcie/drv.c)
   illustrates why a device number alone is insufficient.
2. Map one cache-disabled page and read only CSR_HW_REV and CSR_HW_RF_ID.
   Both samples must be stable and match the expected pair. The
   [identity bit fields](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/iwl-csr.h)
   identify the MAC and radio types. No device register writes, bus-master
   enable, reset, NVM access, interrupt acknowledgement or MSI setup occur.
3. After mounting root, open only the selected file under
   `/System/Drivers/wifi`. Use the same bounded file reader as native video
   firmware. Check exact size and SHA-256 against the packaged revision,
   parse both CPU images, the paging signature section and contiguous
   page data. The [AC 9260](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/cfg/9000.c)
   and [AX200](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/intel/iwlwifi/cfg/22000.c)
   use separate file families. There is no fallback to another image.
4. Release the file and buffer. The boot diagnostic ends in
   `radio inactive`. The Ethernet driver retains its slot. The separate
   `wifi firmware` command checks file structure offline for all four
   images, including families outside this PCIe path.

The digest detects divergence from the files already packaged in this
tree. Vendor signature verification and board compatibility are independent
prerequisites. Updating a packaged image requires reviewing its origin,
distribution terms, API, target family and layout before updating the pin.
No firmware bytes or private hardware identifiers are recorded.

## Verification and next steps

```sh
out=$(mktemp -d)
rustc +stable --edition 2021 -O --test tests/drivers/intel_wlan.rs -o "$out/iwl"
"$out/iwl" >"$out/result.log" 2>&1
```

The tests use synthetic PCI and CSR values, the two packaged images and a
modified copy in memory. Confirm read-only identification on physical
adapters before adding hardware writes. Further work includes board and
stepping checks, radio disable handling, DMA confinement, firmware transfer,
ALIVE handling, regulatory state, association, IP traffic and recovery.
