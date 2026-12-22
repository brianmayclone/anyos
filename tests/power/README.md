# Notebook power sources

Click the battery icon in the menu bar for the current charge, battery
state and power adapter connection. The icon is also available on the
login screen. Settings → Power shows the same readings. A computer with
no battery slots or no installed battery has no battery icon.

The desktop warns once at 15% remaining and again at 5%, or when the
battery reports critical status. The warnings rearm at 20% and 9%
respectively. A connected dock can supply too little power. Explicit
discharge or critical status from the battery takes precedence in that
case, and the warning asks the user to check the adapter. Missing
telemetry and brief disconnects do not rearm the warnings.

## Firmware and API

A background worker reads PNP0C0A batteries and ACPI0003 adapters from
the x86 firmware namespace using uACPI. It takes ownership after pad and
USB4 discovery. The static DSDT and SSDT decoder remains a fallback when
the namespace cannot load. The EmbeddedControl handler only issues RD_EC
on an unambiguous PNP0C09 device with ports 0x62 and 0x66 and no global
lock requirement. An EC timeout aborts further EC reads in that sample.
Firmware requiring EC writes, vendor-specific transactions, a shared EC
or SMBus batteries needs further hardware support.

The worker samples every five seconds. Callers of
`anyos_std::sys::power_sources()` read a snapshot without running firmware
or waiting for the controller. After 20 seconds without a fresh snapshot,
the slot count is preserved and all measurements are marked unknown.
Charge is measured relative to the last full capacity from _BIX or _BIF.
Packs with incompatible units have no aggregate percentage.
See [ACPI power sources](https://uefi.org/specs/ACPI/6.6/10_Power_Source_and_Power_Meter_Devices.html).

SYS_SYSINFO command 12 returns 20 bytes (five little-endian u32 values)
on success, zero before the first reading or when no supported source
exists, and u32::MAX on error. Unknown fields use u32::MAX.

| Word | Meaning |
| --- | --- |
| 0 | Discovered battery slots, up to 8 |
| 1 | Present packs from _STA |
| 2 | Adapter _PSR, 0 offline or 1 online |
| 3 | _BST bits, 1 discharging, 2 charging, 4 critical |
| 4 | Capacity-weighted charge, 0 through 100 |

## Reproduce

Run from the repository root with Rust, a C compiler and ACPICA iasl.

```sh
mkdir -p build/power
rustc --edition 2021 --test tests/power/acpi.rs -o build/power/acpi
ANYOS_TEST_SSDT=build/power/static.aml build/power/acpi >build/power/acpi.log 2>&1
rustc --edition 2021 --test tests/power/ec.rs -o build/power/ec
build/power/ec >build/power/ec.log 2>&1
rustc --edition 2021 --test tests/power/alerts.rs -o build/power/alerts
build/power/alerts >build/power/alerts.log 2>&1
iasl -p build/power/control tests/power/control.asl
cc -std=gnu11 -DUACPI_REDUCED_HARDWARE -Ithird_party/uacpi/include \
  third_party/uacpi/source/*.c tests/power/control.c -o build/power/firmware
build/power/firmware build/power/control.aml >build/power/firmware.log 2>&1
iasl -p build/power/desktop tests/power/desktop.asl
```

The controller test runs slow, silent and absent controllers against a
model clock. The host control test emulates a changing EC whose battery
methods select a page with a write, and injects one read and one write
timeout. Unit and full capacity are read again after twelve samples. Check the final PASS line for recovery. No host ports are accessed.

For a desktop check add `-acpitable file=build/power/desktop.aml` to a
private QEMU snapshot with matching kernel and inputmon. Log in promptly
and click the battery icon. The synthetic battery starts at 63%, drops to
14% and 4% and then charges at 70% with the adapter connected. Check for
one banner per threshold. The static fixture instead stays at 63% and
charging. Boot without any fixture to check that no synthetic battery
appears. Actual notebook EC access requires a separate hardware run.
