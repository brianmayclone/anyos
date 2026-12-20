# Native anyOS drivers

Place new device and class drivers here, grouped by bus or subsystem.
Keep hardware-specific code, descriptor parsers and transport helpers together.
The kernel owns driver loading, the HAL, resource management and system calls.

* [Device Manager and class coverage](../docs/device-manager.md) lists supported paths, test evidence and known gaps.
* [USB](usb/mod.rs) contains the host controllers and class drivers. The kernel
  imports the module once so boot devices work before the filesystem is mounted.
* [PCI Ethernet](network/README.md) covers Intel and Realtek adapters and the isolated guest tests.
* [GPU](gpu) includes native device code and independently built graphics libraries.
* [External driver packages](../docs/externe-treiber.md) use the KDRV loader.

For a new built-in driver directory, register its sources in
[KernelBoot.cmake](../cmake/KernelBoot.cmake) and add a single module entry
in the kernel. Keep separately built libraries and build outputs out of the
kernel dependency list. Test the actual driver sources from tests/drivers.
