# Guest systems tested in AVM

[Control center](../avm-control-center.md) · [Applications inside AVM](everyday-apps.md)

Each row is one installation from the official medium of the vendor. A mark counts only for what was tried. AVM ran inside a QEMU machine with nested AMD-V, so times are longer than on a real computer. Intel VT-x has not been tested.

| Mark | Meaning |
|:---:|---|
| **✓** | Worked |
| **✗** | Failed |
| **?** | Not tried |

| System | Tested | Installs | Starts from disk | Network | Sound | Pointer | Restart | Power off | Notes |
|---|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|---|
| Alpine Linux 3.25.1 (virt) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ? | ? | ✓ | ✓ | `setup-disk` took less than 40 seconds. The kernel of this edition has no sound driver. |
| Debian 13.8 (netinst, text console) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ? | ✓ | ? | ✓ | Installed in about 20 minutes. German keyboard with AltGr. Downloads at 4 MB/s, see [networking](network.md#validation). |
| FreeDOS 1.4 (LiveCD, plain DOS system) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ? | ? | ? | ✓ | ✓ | The restart after partitioning returned to the installer. Turned off with `fdapm poweroff`. |

Earlier runs of Windows Server 2022 and Ubuntu Desktop used the USB network adapter that has since been replaced. They are described in the [control center](../avm-control-center.md) and will be repeated.
