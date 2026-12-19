# Notebook power sources

The x86 ACPI PM driver visits checksum-validated DSDT and SSDT bodies
during boot. It recognizes PNP0C0A control-method batteries and ACPI0003
adapters. The decoder accepts literal objects, simple named references,
single-return no-argument methods and direct fields of a parent PNP0C09
embedded controller with a literal legacy I/O pair. The EC must use an
offset-zero EmbeddedControl region, unlocked byte or any-access fields
and no global lock. Only RD_EC transactions are issued. The driver
caches readings for two seconds and abandons a sample on controller
timeout. Unsupported AML methods, missing values and incompatible
capacity units do not produce an estimated charge.

This is a bounded AML subset. It does not execute arbitrary firmware
methods, issue ACPI notifications, select vendor battery modes or support
SMBus batteries. Hardware and firmware coverage still needs notebook
testing. The current RSDT path inspects the first 256 entries. Individual
tables must fit the early ACPI mapping window below 4 GiB.

## Native interface

Use `anyos_std::sys::power_sources()`. Settings → Power updates every
five seconds when a power source was discovered. Run Settings with
`--power` to open this page directly. The capacity denominator is the
last full charge reported by _BIX or _BIF. Do not infer AC status from
charging flags. See [ACPI power sources](https://uefi.org/specs/ACPI/6.6/10_Power_Source_and_Power_Meter_Devices.html).

SYS_SYSINFO command 12 returns 20 bytes (five little-endian u32 values)
on success, zero if no supported source was discovered, or u32::MAX on
error. Unknown values are u32::MAX.

| Word | Meaning |
| --- | --- |
| 0 | Discovered battery slots, up to 8 |
| 1 | Present packs from _STA |
| 2 | Adapter _PSR, 0 offline or 1 online |
| 3 | _BST bits, 1 discharging, 2 charging, 4 critical |
| 4 | Capacity-weighted charge, 0 through 100 |

## Reproduce

```sh
rustc --edition 2021 --test tests/power/acpi.rs -o build/power-test
ANYOS_TEST_SSDT=build/power.aml build/power-test >build/power-test.log 2>&1
```

The test models controller responses in memory and performs no host port
access. For the guest check, add `-acpitable file=build/power.aml` to a
private QEMU snapshot with matching kernel and Settings. Expect one pack
at 63%, charging, with the adapter connected. Boot without the injected
table to check that no synthetic battery appears. The guest check uses
literal firmware responses and does not exercise a physical EC.
