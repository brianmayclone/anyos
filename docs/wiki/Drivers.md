# Drivers

A driver has full access to the computer. **Try a new one in a virtual machine first.**

| Kind | Where |
| --- | --- |
| Part of the system | [`drivers`](../../drivers) |
| Loaded later | [Drivers outside of the kernel](../externe-treiber.md) (German) |
| Made for Windows | [Windows drivers](../windows-drivers.md) |

## Begin with the example

[`pci_identity`](../../examples/drivers/pci_identity) reads the ID of a virtual PCI device
in QEMU and changes nothing. Its [guide](../../examples/drivers/pci_identity/README.md)
(German) shows how to build and test it.

anyOS Studio can create a driver project, too.

## Rules

- Do not guess registers. Use the documentation of the device or a source with a suitable
  license.
- If the start fails, leave the device as it was, without interrupts or DMA.
- Do not add firmware or drivers of others unless their license allows it.

## Record what was tested

Every change of a driver updates [`driver-compatibility.json`](../driver-compatibility.json):

```sh
python3 tests/compat/driver_catalog.py --write
python3 tests/compat/driver_catalog.py --check
```

Say honestly whether you used a model, a virtual machine or real hardware.
