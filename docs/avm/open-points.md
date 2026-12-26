# Open points of AVM

[Anywhere Virtual Machine](../avm.md) · [Guest systems](guests.md)

As of 26 December 2026. Work on AVM pauses here. Everything in the other pages
was tested on an AMD processor with anyOS itself in a virtual machine.

## Serious

| What happens | Whom it affects | How bad |
|---|---|---|
| On Intel processors a machine with Windows Server stopped at once when it started ([#1114](https://github.com/brianmayclone/anyos/issues/1114)). Two likely causes have been corrected, but nobody has started a machine on Intel since. | Everybody with an Intel processor | AVM may not work there at all. The processors of a guest also take turns there, so it is slower. |
| AVM has never run on a real computer with anyOS installed directly. | Everybody | Unknown. Speed, sound and sleep can differ from the tests. |
| Windows 10, Windows 11 and Windows Server 2025 have never been installed. | Who wants to use Windows at home | Unknown. Windows Server 2022 works, with Secure Boot and the security chip too. |
| There are no snapshots, and it has not been tried what a guest does when the disk of the computer is full or the computer loses power. | Who keeps important data in a machine | Data of the guest can be lost. Keep a copy of the disk image. |

## Never tried

| What | Whom it affects | What is known |
|---|---|---|
| Real USB devices | Who hands over a drive or an adapter | It works with devices that QEMU makes up, with Debian as the guest. Copy important data from a drive first. |
| USB devices in Windows guests, and devices that a Windows driver serves in anyOS | Windows guests | The latter are not offered, which has not been seen in a run. |
| Sleep of the computer with a running machine | Laptops | The computer stays in its lighter sleep, which keeps the devices running. How a guest takes the pause is unknown. |
| Linux Mint, Arch, openSUSE, FreeBSD, ReactOS, Haiku and anyOS as guests | Their users | Nothing. |
| Several machines at once for a long time, and guests that run for days | Servers | Two machines side by side worked for short tests. |

## Works only in part

- The picture of a Windows guest does not follow the size of the window. In
  Linux guests with a desktop it does.
- 3D acceleration covers Vulkan and has been tested with Fedora 45 only. OpenGL
  is drawn by the processor.
- On a very busy computer sound had short gaps, see [sound](audio.md).
- Cameras of the computer cannot be used in a guest.
- The clipboard and dropped files need the SPICE guest tools in Windows. This
  has not been tried.
