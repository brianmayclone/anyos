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
| Alpine Linux 3.25.1 (virt) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ? | ? | ✓ | ✓ | `setup-disk` took less than 40 seconds. The kernel of this edition has no sound driver. *Shut down* in AVM needs the service `acpid` in the guest, which this installation did not start by itself. The text console fills the window. Started again from a [fast disk](disks.md#fast-disks) and with the [fast network](network.md#fast-network) on 26 December. |
| Debian 13.8 (netinst, text console) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ? | ✓ | ? | ✓ | Installed in about 20 minutes. German keyboard with AltGr. Downloads at 4 MB/s, see [networking](network.md#validation). |
| Windows Server 2022 Evaluation (German, desktop experience) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Two processors, 3 and 6 GB of memory. The network card, the speakers and the pointer work without additional drivers. A restart takes about 100 seconds until the lock screen. On 26 December 2026 it also ran with four processors: four busy programs got one each, and *Shut down* worked meanwhile. *Shut down* in AVM turns Windows off properly. The audio service of a server has to be started first. Sound plays, but not cleanly: on 26 December a tone of 15 seconds had one gap of 2.7 ms the first time and about 280 the second time, and a longer run had 1691 gaps in 72 seconds. The cause is [not settled](audio.md#validation). The [microphone](audio.md#microphone) appears without additional drivers, a recording has not been tried. A machine that was created as *Another system* starts as well. |
| Debian 13.8 (live medium with Xfce, UEFI) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Two processors, 2 GB of memory. 24 seconds of a test tone played without a gap. The security chip passed the checks of `tpm2-tools`, and what it stored was still there after a restart. With Secure Boot on, the boot file signed by Microsoft starts and Linux reports *Secure boot enabled*. A boot file that only Debian signed is refused. The system was installed with Secure Boot off, an installation with it on has not been tried. On shutdown Debian can wait up to 90 seconds for one of its own services. Started again from a [fast disk](disks.md#fast-disks) and with the [fast network](network.md#fast-network) on 26 December, without Secure Boot. |
| Fedora 45 Workstation (UEFI) | 26 December 2026, anyOS 0.5 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | Four processors, 4 GB of memory, Secure Boot on during installation and use. The installation took about 21 minutes, with anyOS itself in a virtual machine on a busy computer. Two runs of `speaker-test` of 12 seconds each had no gap. Pauses in earlier recordings came from the [test setup](audio.md#measure-gaps). The [microphone](audio.md#microphone) records without gaps. A file of 600 MB, written while all processors were busy, was intact after a restart under load. *Turn off* under load works as well. The graphical installer worked, its text mode (`anaconda --text`) ended with a Python error. The desktop follows the size of the window. |
| FreeDOS 1.4 (LiveCD, plain DOS system) | 25 December 2026, anyOS 0.5 | ✓ | ✓ | ? | ? | ? | ✓ | ✓ | The restart after partitioning returned to the installer. Turned off with `fdapm poweroff`. |

An earlier run of Ubuntu Desktop used the USB network adapter that has since been replaced. It is described in the [control center](../avm-control-center.md) and will be repeated.
