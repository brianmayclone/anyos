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
| Windows Server 2022 Evaluation (German, desktop experience) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Two processors, 3 and 6 GB of memory. The network card, the speakers and the pointer work without additional drivers. A restart takes about 100 seconds until the lock screen. *Shut down* in AVM turns Windows off properly. The audio service of a server has to be started first. Sound has short gaps of about 3 ms twice per second, which is a known fault in AVM. |
| Debian 13.8 (live medium with Xfce, UEFI) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Two processors, 2 GB of memory. 24 seconds of a test tone played without a gap. The security chip passed the checks of `tpm2-tools`, and what it stored was still there after a restart. With Secure Boot on, the boot file signed by Microsoft starts and Linux reports *Secure boot enabled*. A boot file that only Debian signed is refused. The system was installed with Secure Boot off, an installation with it on has not been tried. On shutdown Debian can wait up to 90 seconds for one of its own services. |
| FreeDOS 1.4 (LiveCD, plain DOS system) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ? | ? | ? | ✓ | ✓ | The restart after partitioning returned to the installer. Turned off with `fdapm poweroff`. |

An earlier run of Ubuntu Desktop used the USB network adapter that has since been replaced. It is described in the [control center](../avm-control-center.md) and will be repeated.
