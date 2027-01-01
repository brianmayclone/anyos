# Try a Windows graphics driver in a VM

anyOS runs the unmodified Windows driver of a graphics card, see
[Graphics packages](windows-drivers.md#graphics-packages). It starts right after it was
stored and checked. One that does not work is reset, and anyOS goes back to its standard
display. This page shows how to test a driver in a VM.

> **Warning.** This is experimental. A card can hang so that only a restart of the whole
> computer helps, and work that is not saved is lost. Use a card that your desktop does
> not need. Do not change its firmware, clocks, voltages or fans.

## 1. Build anyOS

Set up the build first, see [Build anyOS](building.md). Then:

```bash
scripts/build.sh
```

The kernel is `build/kernel/x86_64-anyos/release/anyos_kernel.elf`, the disk
`build/anyos-uefi.img`.

## 2. Rehearse without a card

You need QEMU with KVM, its tools, OVMF and FATtools, see [VMs for tests](compat-vms.md):

```bash
uv pip install --target build/common-base/python FATtools==1.1.23
```

This needs no graphics card. QEMU's virtual card takes `viogpudo.sys` from
[virtio-win](https://github.com/virtio-win/virtio-win-pkg-scripts):

```bash
python3 tests/drivers/nt/card.py --rehearse --card 0000:00:00.0 \
    --driver viogpudo.sys --disk build/anyos-uefi.img \
    --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf \
    --output build/card-rehearsal
```

The driver has to be loaded, registered and started. It has no 3D, so the lines
about the engine say `NO`. A green rehearsal proves the setup, not a real card.

## 3. Give a card to the VM

- Turn on the IOMMU in the firmware of the computer.
- Bind the card to `vfio-pci` with the means of your Linux distribution, and its sound
  device too. All devices of its IOMMU group go with it.
- Your user needs access to the group below `/dev/vfio`.

The script does none of this. It stops if the card belongs to another driver.

## 4. Run the self test

Take the driver from the package of its maker, and the place of the card from `lspci -D`:

```bash
python3 tests/drivers/nt/card.py --machine q35 --bus 01 --card 0000:01:00.0 \
    --package DRIVER_FOLDER --driver DRIVER_FOLDER/DRIVER.sys --disk build/anyos-uefi.img \
    --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf \
    --output build/card-test
```

The card copies two pictures, and every point is compared. Good is only
`picture read back right: yes`. The guest works on a copy of the disk.

- `--trace` names every call of the driver. The log gets large and the run slow.
- `--vulkan`, `--run` and `--linux-programs` let programs draw after that. They are
  described at the top of the script.
- A program that was drawn by the processor is a failure, whatever name of a card it shows.

## 5. Show the desktop on a monitor

Connect a monitor to the card. Build the helper that starts the driver:

```bash
PYTHONPATH=tests/drivers/nt:tests/graphics:tests/drivers python3 -c \
    "import live, pathlib; live.start_program(pathlib.Path('build'), 'build/buildsystem/anyelf')"
```

Then add to the command above:

```bash
    --desktop --live-start build/live_start --stay 1800 --limit 2100
```

The card is then the only one of the VM and shows the desktop for half an hour.
`--show SECONDS:LINE` starts a program on it. Several of them take turns until the end.
Look at the monitor: only that proves a picture. The log reads back memory of the card, which
can be right while the monitor stays black. The driver also has to stop at the end. With `--rehearse` you can try this without a card, see the help of the script.

## 6. If something goes wrong

Stop after the first error of a card. Restart the computer before you compare again,
because a card may keep a fault through a reset. Let nothing else run beside the test.

For a report name the card with its numbers (`lspci -nn`), the version of the driver, the
commit of anyOS and the lines with `NT display` and `NT driver` from `verify.log`. Read the
log before you share it. Never add files of the maker to a ticket or to the repository.

Write results into [hardware-tests.json](hardware-tests.json) and
[driver-compatibility.json](driver-compatibility.json). "Tested" means that a real card
has drawn and the points were compared. Say so if it was only a model.
