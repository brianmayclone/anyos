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

The worker samples every five seconds, and every 15 seconds where a reading
takes 50 ms or longer. The kernel log then names the duration and how many
firmware interrupts (SMI) came during it. Callers of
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

## Buttons, lid and special keys

The same worker owns the event interrupt (SCI), general events and the
queries of the embedded controller ([acpi_events.h](../../drivers/platform/acpi_events.h)).
The interrupt only queues work. It recognizes the power and sleep buttons,
the lid, adapter and battery changes, ACPI video brightness keys, ThinkPad
keys (IBM0068, LEN0068, LEN0268), IdeaPad keys (VPC2004) and the keys of
Intel's interfaces INT33D5 and INT33D6
([acpi_intel_buttons.h](../../drivers/platform/acpi_intel_buttons.h)). Events
through WMI are known for Dell, HP, ASUS, Acer, MSI, Huawei, Lenovo, LG and Xiaomi
([acpi_wmi_keys.h](../../drivers/platform/acpi_wmi_keys.h), test `wmi.c`), and
devices of their own for Panasonic, Toshiba, Fujitsu and separate radio buttons
([acpi_vendor_keys.h](../../drivers/platform/acpi_vendor_keys.h), test `vendor.c`). The desktop
gets them as input type 7 and shows brightness and microphone at the top
right. If two starts in a row do not last 30 seconds, one start leaves the
events out.

Brightness comes from a native graphics driver, the PWM of Intel chipsets
with GPUs at 00:02.0, or _BCM, in this order. Panels on DisplayPort AUX
brightness are not supported yet. The special keys and the
Intel PWM have only been run against models, not on a notebook.

`keys_guest.py` takes keys of INT33D6, WMI, Panasonic and Fujitsu up to the desktop in QEMU, and
checks that the button that wakes the computer does not turn it off.

## Sleep

The computer suspends to RAM (S3) if the firmware offers it, no virtual
machine runs and every device in use is listed in
`kernel/src/drivers/suspend.rs`. The log names what stands in the way
(`[sleep] devices stay on: …`). All CPUs store their registers and stop, the
devices are stopped one by one and brought back after waking. Uptime goes on
by the time that the clock of the board counted.

Listed so far: AHCI, NVMe, xHCI with its devices, Intel HDA, Intel E1000 and
82574L, I225 and I210, I219, Realtek RTL8168 and RTL8125, virtio-net, both
Wi-Fi drivers, the I2C touchpad, the RTS522A card reader, TPM 2.0, network and
other Windows drivers except those of disks, the QEMU display, and GPU drivers
in modules that register for it. USB devices are found again after waking, and
Wi-Fi joins its network again.

AHCI, NVMe, xHCI, HDA, E1000, virtio-net, the display and a Windows network
driver have been through repeated cycles in QEMU. I219, the touchpad settings
and the TPM command have only been run against models
(`tests/drivers/i219.rs`, `i2c_sleep.rs`, `platform.rs`). The rest builds but
has not slept on any device yet. A Windows driver starts afresh after each
sleep and takes new address space for its image. With less than a quarter of
that left, the computer uses the lighter sleep until it restarts.

`sleep_soak.py --nic MODEL --load` takes another network card of QEMU and goes to
sleep in the middle of a transfer.

A mounted USB disk prevents S3.
A second graphics card that nobody drives does not, and neither do the other
functions of that card, such as sound for its screens. In QEMU, an unknown
display with a sound device in the same slot slept and woke twice. The same
sound device in a slot of its own still prevented S3.
A display that only the firmware has set up is not enough, so notebooks
still use the lighter sleep. The exception is a display whose driver is a module
that registers with `ak_power`, such as i915. That has only been run against a
[register model](../../docs/gpu-initialisierung.md#schlaf). A computer that did not wake twice in a row uses
the lighter sleep until the next version (`/System/sleep.unfinished`).

The lighter sleep keeps memory and devices powered (S0). Applications stand
still, timers slow down to about 20 per second, the panel is dark and idle
CPUs use their deepest MWAIT state. The battery is read once a minute. Such a
notebook uses noticeably more power than one in S3. Hibernation is not
implemented.

A key, the power button or opening the lid ends both. Try S3 with
`system_wakeup` or `sendkey a` in the monitor of QEMU. `info status` shows
`suspended` in between. On ThinkPads the sleep mode in the firmware setup has
to be "Linux".

`sleep_soak.py` sleeps and wakes many times while files are written and
checked, and loads a page each time. `--light` takes the lighter sleep.
`--early` presses a key while the computer is still going to sleep.
`--between build/kernel/x86_64-anyos/release/anyos_kernel.elf` wakes it with GDB
while the firmware prepares and right before the other processors stop. The
image must hold that kernel.

The session is locked before it sleeps, unless "Password after waking" is
off in Settings → Power. The menu, Super+L and the lock key lock it too. The
sign-in program runs as the user of the session and asks for that password
(`/System/login` with the argument `lock`). The desktop draws only the
wallpaper and windows of this process, and sends input nowhere else. The
session opens only when it exits with its success code. If it crashes or is
killed, the desktop starts it again. Accounts without a password open with
Enter. Unlocking a directory account has not been run against a server.

Settings → Power selects what the power button and the lid do and when
display and computer rest. Computers without a battery never sleep by
themselves. The desktop shuts down in order at 2% on battery.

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
iasl -p build/power/events tests/power/events.asl
cc -std=gnu11 -fsanitize=address,undefined -Ithird_party/uacpi/include \
  third_party/uacpi/source/*.c tests/power/events.c -o build/power/events
build/power/events build/power/events.aml >build/power/events.log 2>&1
rustc --edition 2021 --test drivers/gpu/intel/backlight.rs -o build/power/backlight
build/power/backlight
iasl -p build/power/desktop tests/power/desktop.asl
iasl -p build/power/notebook tests/power/notebook.asl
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

`notebook.aml` adds a panel, a lid and a battery at 63%. It presses a
brightness key after 20 seconds and closes the lid after 45. The lid opens
again with the next battery reading, one minute later. Use the monitor
command `system_powerdown` for the power button and `sendkey a` to wake.

For an automated check of the notification history, use a fresh English
test session with the same `desktop.aml` table. Build [banners.rs](banners.rs)
as `alertcheck` with `tests/compat/guest_probe.py` and add it to `/System/bin`
in a private overlay. Log in before the first drop and run `alertcheck`.
Allow up to 115 seconds. After 12 consecutive readings of 70% while charging,
the probe checks the titles, messages and order of both warnings in the
session history (newest first). Expect `PASS battery history 14%, 4%, charging 70%`.
Check the actual appearance of the banners separately.

To check repeat warnings, compile `iasl -p build/power/rearm tests/power/rearm.asl`
and boot another fresh English session with `rearm.aml` in place of
`desktop.aml`. Run `alertcheck rearm` during the initial 63% plateau
(the first seven firmware samples). Allow 210 seconds. The probe checks
all eleven changes in order and expects five entries in the history.

| Charge sequence | Expected warnings |
| --- | --- |
| 15%, 19%, 14% | Low at 15% only |
| 5%, 8%, 4% | Critical at 5% only |
| 9%, 3% | Critical at 3% |
| 20%, 13%, 5% | Low at 13%, then critical at 5% |

After the adapter connects and the pack charges at 70%, look for
`PASS battery history rearmed`.

## Battery changes in a running guest

Compile the table with `iasl -p build/power/changing tests/power/changing.asl`.
Use `tests/compat/guest_probe.py` to build [changing.rs](changing.rs) as
`packcheck` and add it to `/System/bin` in a private overlay. Boot with
`-acpitable file=build/power/changing.aml` as the only added power table.
Run `packcheck` in Terminal and allow up to 115 seconds.

The table advances when the worker reads the adapter before querying the
battery. The probe checks one full cycle from any starting point. The pack
discharges at 60% and 40%, reports unknown charge, disappears with the
adapter connected, then returns charging at 50%. The slot count must stay
at one. After the initial observation, each step must include a matching
CPU monitor source from word 3 of `sysinfo(25)`. The probe reads battery
status on both sides of that query and allows time for the monitor to catch
up. Expect source 2 (battery) at steps 0–2 and source 1 (mains) at steps 3–4,
followed by `PASS battery cycle`. Desktop warnings need a separate test.

## Average power from two batteries

Run from the repository root with a fresh output directory and the shared
LXE image. Allow at least five minutes of guest time.

```sh
python3 tests/power/meter.py --build build/common-base/current --output build/power/meter-run
```

The two simulated batteries report no instantaneous power. Each sample
reduces their remaining energy by 10 and 15 mWh respectively. The test
reads the six pairs of serial measurements up to the first average. It
compares that average with the combined energy loss divided by the elapsed
time in hours, allowing 0.1% for the timestamps. The result depends on the
sampling interval and says nothing about the power drawn by a real computer.

The host test removes one of two packs in slots 0 and 7. The remaining
pack loses 500 mWh per minute. Its first average must be 30 W after five
minutes in either slot. Run `python3 tests/power/test_meter.py` to check
that duplicate timestamps and missing minute samples fail log validation.

Run the removal check separately with a fresh output directory. Allow
about eight minutes. The model holds both charges at 40 and 30 Wh and
removes the second pack after 24 adapter readings. The first average must
be zero. The test requires six single-pack readings and measures five
minute intervals from the first of them, allowing 100 ms for timestamp
skew and up to one extra logging interval. Averages after only four
minutes of single-pack readings fail even when the value is zero.

```sh
python3 tests/power/meter.py --remove --build build/common-base/current --output build/power/removal
```

Run the slot change separately. The model reports one occupied slot on
every sample. After 24 adapter readings, the 40 Wh pack disappears and
a 30 Wh pack appears in the other slot in the same sampling cycle.
Neither pack discharges. Counting packs alone would miss this change.
The test requires consecutive minute readings and a first average of
zero after five minutes on the new slot, with the same timing allowance
as the removal check.

```sh
python3 tests/power/meter.py --swap --build build/common-base/current --output build/power/swap
```

To isolate a single empty sample, run the same-slot replacement check.
After 23 status readings, `_STA` reports an empty slot once. Only a
subsequent `_BIF` call enables the 30 Wh reading. This makes the
transition visible in the minute log even though the empty sample
itself has no log entry. The replacement uses the same slot and units
as the original 40 Wh pack. The first average must be 0 mW after five
minutes on the replacement.

```sh
python3 tests/power/meter.py --empty --build build/common-base/current --output build/power/empty
```

For the unit change, one pack stays at 10 V in slot 0. Its first
`_BIF` reports energy units. The next `_BIF` switches both the capacities
and the remaining charge to current-based units. The two readings
40,000 mWh and 4,000 mAh represent the same energy at that voltage.
The first average must be 0 mA after five minutes of readings in mAh.
An earlier average in either unit fails the check.

```sh
python3 tests/power/meter.py --units --build build/common-base/current --output build/power/units
```

## Firmware tables that fail in part

[partial.asl](partial.asl) stops loading at a region in system memory.
[controller.asl](controller.asl) adds an embedded controller. Compile both
together with [notebook.asl](notebook.asl) and pass each with `-acpitable`.
The serial log must report `events on` with `controller=1` and `PS/2
keyboard set up again after ACPI`. Typing in Terminal must still work.

## Controllers that need registers

[connect.asl](connect.asl) has a `_REG` method that reads a register no table
touches while it loads. The method runs once, when the controller is connected.
Compile it alone and pass it with `-acpitable`. The machine needs its HPET
(`-M q35,hpet=on`). The serial log must report `events on: lid=open`. With
`lid=closed` the register was out of reach.

## Switching off

Before the other CPUs stop, the power worker lets the firmware prepare (`_PTS`)
and reads the sleep type from `\_S5`, wherever a table defines it. USB
controllers are halted, because some Intel computers restart when one still
runs. At the end uACPI clears the wake status, turns off all events except
wake sources, and writes the sleep type. If the firmware did not prepare
within four seconds, only the type from the DSDT is written. Without a known
type nothing is written, since another value means a different kind of sleep.
The power-off ports of emulators are used in virtual machines only.

Tested in a virtual machine. No physical computer has confirmed it yet.

## AMD boot with unavailable P-state registers

Use a private overlay on the x86-64 LXE image. On an AMD KVM host that
rejects the first P-state definition register (0xC0010064), select four
vCPUs and QEMU CPU model `host,-hypervisor,-invtsc,-tsc-deadline`.
Keep the same firmware, disk and CPU options on both runs. A host that
returns zero for unknown registers cannot demonstrate fault recovery.

1. With the original 0.6.8685 kernel, check the fault address against
   the matching ELF. The observed general protection fault occurred
   in `amd::init_pstates` before the login screen.
2. With the change, require `AMD: P-state register unavailable`,
   `AMD=true HV=false driver=0`, a parsed ACPI FADT and the login screen.
   On this CPU model the timer runs in repeating mode.
3. Run the Linux futex wait test from #2681 and `linux_short_waits drift 125`.
   Both passed in the guest. The latter compared the two guest clocks
   for 125001 ms and reported a difference of 0 microseconds.
4. Repeat with CPU model `host`. Check the normal hypervisor path
   with `HV=true driver=4` and run the short-wait tests with a one-shot timer.

The passive fallback reports a TSC reference frequency. ACPI discovery
continues. The guest test does not establish active clock control by
firmware, physical CPU frequency, or energy savings. The KUnit case
`power_msr_fault_recovery` checks the two exception sites and rejects
unrelated faults. It reads the TSC and never writes an MSR.

### What keeps the processors from resting

`sysinfo --power` measures one second and names the interrupts, the firmware
events and the threads that end idle time. `events.c` checks that each event is
counted with its source, `ec.rs` the answers of the controller, `wakeups.rs`
the record, and KUnit (`firmware_events`) an artificial storm and its line in
the log. In a virtual machine with eight CPUs and the desktop, GL Demo without a
graphics card showed its seven `gl_worker` threads with 680 to 780 starts per
second each. No physical computer has run this yet: neither a real event storm
nor a deeper idle state has been seen with it.

### CPU performance policy

Run `rustc --edition 2021 --test tests/power/policy.rs -o build/policy-test`
and `build/policy-test`. The host model covers policy transitions. KUnit
checks the layout of the Intel and AMD requests.

On HWP or CPPC hardware, record `sysinfo --power` while idle, under a
sustained load on one core and after removing the load. Repeat on battery.
The monitor uses the busiest CPU every 100 ms. Ten samples at or below 10%
select saving in balanced mode. A sample at 25% or more ends idle. Three
samples at 75% or more select performance on confirmed mains power. Five
samples at or below 50% end sustained mode. The monitor samples temperature
every tenth round. At 90 °C the balanced mode loses its extra speed under
load until a valid reading at or below 80 °C. A chosen profile stays. These are policy thresholds. Firmware
remains responsible for cooling and hardware limits.

Processors without HWP and CPPC get one of three clocks that they state
themselves: `Policy::level` in the host model, `legacy_ratios` and the AMD
state numbers in KUnit. No physical processor has run this yet.

`sysinfo --sensors` lists all temperatures and fans that can be read. A
virtual machine usually has none. `control.c` reads thermal zones of simulated
firmware: one behind the controller, a broken one, one without a sensor. It also
reads the speeds that processors state, and `listed.rs` checks which lists are
used for the first Core i generation.

Run the ACPI display test with a shared VM base and a flat kernel image.

```sh
python3 tests/power/thermal_zones.py --build build/common-base/current --nvme \
    --kernel build/kernel.bin --output build/thermal-zones
```

The test adds six synthetic thermal zones to the guest. The missing method and
two out-of-range readings leave gaps in the numbering. The three remaining
lines must show 60.0, 0.1 and 125.0 degrees Celsius in that order. This checks
the firmware interpreter through to the command output. It does not measure
the accuracy of a physical sensor.

The same guest runs `sysinfo --power`. It must report the hypervisor, no
adaptive request, no software thermal limit and an unavailable CPU temperature
even though a firmware zone reports 125.0 degrees Celsius.
A missing reading must stay unavailable. Compare responsiveness and
energy use on the same laptop before drawing conclusions about battery life.

### AMD graphics temperature in the sensor inventory

Run from the repository root with a writable build directory.

```sh
cc -std=c11 -DTEST_THERMAL_INVENTORY -c tests/drivers/amd_temperature.c -o build/edge-test.o
rustc --edition 2021 --test tests/power/thermal.rs --cfg amd_edge -C link-arg=build/edge-test.o -o build/edge-test
build/edge-test
```

The test supplies simulated sensor results for two functions on one PCI
slot. The C reporting helper calls a test substitute for the module service
that forwards the readings to the kernel inventory. A suppressed update
at 4999 ms leaves the first value intact. An invalid update at age 20 s
does not extend its lifetime. A returning card keeps its number and the
CPU reading stays independent. This exercises neither firmware nor a GPU.

### Power models under LXE

Run `python3 tests/power/test_models.py` to check the log reader. For a guest
run, use the common LXE base and a fresh output directory.

```sh
python3 tests/power/models.py --build build/common-base/lxe --nvme --output build/power-models
```

The runner compiles the three static test programs, runs them on the host
and copies those same files to one private overlay. It compares test names
in order and matches each test thread to its exit by ID. An exit line can
interrupt the summary. The runner requires a successful exit for each thread,
one passing summary per program and a successful parent exit. The output
directory keeps the host and guest logs. The overlay is temporary.
These programs use simulated sensors, clocks and firmware data. They
exercise the model code under LXE without loading a graphics driver or
changing the guest kernel.
