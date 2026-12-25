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
| Debian 13.8 (netinst, text console) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ? | ✓ | ? | ✓ | Installed in about 20 minutes. German keyboard with AltGr. Downloads at 4 MB/s, see [networking](network.md#validation). |

Earlier runs of Windows Server 2022 and Ubuntu Desktop used the USB network adapter that has since been replaced. They are described in the [control center](../avm-control-center.md) and will be repeated.
