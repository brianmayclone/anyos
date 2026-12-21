# Optional PCI 16550A driver

This x86-64 KDRV 2 module drives PCI UARTs through the anyOS HAL I/O port
API. It transfers data without DMA, interrupts or a host communication API.
The exact PCI matches cover QEMU's [single](https://github.com/qemu/qemu/blob/master/hw/char/serial-pci.c)
and [multiport](https://github.com/qemu/qemu/blob/master/hw/char/serial-pci-multi.c)
adapters. These virtual devices test real data transfer through the driver's
register interface. Physical UART cards require their own PCI matches,
clock and register-layout verification and hardware tests.

| PCI ID | Adapter | /dev/charN protocol |
| --- | --- | --- |
| 1b36:0002 | pci-serial | Bytes |
| 1b36:0003 | pci-serial-2x | Two-byte records with port 0 or 1 |
| 1b36:0004 | pci-serial-4x | Two-byte records with port 0 through 3 |

## Usage

In Device Manager expand Ports, select the unbound adapter and click the
globe. Review the PCI ID before installing as administrator. Reboot if
requested, then read the HAL path from the registered device. Node numbers can change.
The module leaves the system console on its original UART.

ABI 2 provides one character node per PCI function. Each multiport record
contains a zero-based port byte followed by one data byte. Read and write
complete records. Read polls the ports in round-robin order. The fixed
format is 115200 baud, 8 data bits, no parity, one stop bit. There is no
flow control. Each call transfers up to 32 data bytes. A short transfer
or zero bytes means the caller should retry the remainder later. Read
frequently to avoid receive FIFO overruns. An invalid port or an odd
multiport write returns an I/O error.

## Build and verification

From the repository root, use the same Rust toolchain as the system build.
The standalone module includes a locked Cargo workspace. Building requires
a local Rust source tree and a host C compiler.

```sh
bash drivers/serial/pci16550/build.sh build/uart
bash scripts/driver-release.sh build 0.4.2786 build/unsigned-drivers
bash scripts/driver-release.sh check 0.4.2786 build/unsigned-drivers
```

[Release instructions](../../../docs/externe-treiber.md#treiberkatalog-veröffentlichen)
cover signing and publishing. The following commands each create a fresh
overlay. Point IMAGE to the verified raw UEFI release image. The preflight
boots the packages directly on a private overlay. The signed test installs
through the original updater. The published test downloads each package
using the guest's System Update service. Each test sends binary data in both
directions through all seven external serial endpoints.

```sh
python3 tests/drivers/pci16550.py --version 0.4.2786 --release-image "$IMAGE" --preflight --output build/uart-preflight
python3 tests/drivers/pci16550.py --version 0.4.2786 --release-image "$IMAGE" --signed-catalog "$SIGNED" --output build/uart-signed
python3 tests/drivers/pci16550.py --version 0.4.2786 --release-image "$IMAGE" --published --output build/uart-online
```


## Runtime activation

Use `--live-kernel` and `--updater` with the shared baseline to check all
seven ports immediately and again after reboot. Use `--folder` instead
of `--published` to test local system approvals, concurrent activation,
rejection of modified metadata and operation as a non-administrator.
The kernel version, updater version and catalog version must agree for
online tests. A build for 0.4.2786 reproduces the first published packages.
New bundles declare `live=1` explicitly.

```sh
python3 tests/drivers/pci16550.py --version "$VERSION" --live-kernel "$KERNEL" --updater "$UPDATER" --published --output build/live-online
python3 tests/drivers/pci16550.py --version "$VERSION" --live-kernel "$KERNEL" --updater "$UPDATER" --folder --output build/live-folder
```
