# anyOS for ARM64: alpha for QEMU

**Only for trying it out. Do not keep real data in it.** This alpha runs only in
QEMU. Do not write the image to a disk, and do not start a computer with it.

## Windows on ARM

1. Switch on "Windows Hypervisor Platform" under "Turn Windows features on or
   off", and restart. You need administrator rights for this. Nothing here does
   it for you.
2. Install [MSYS2](https://www.msys2.org), open "MSYS2 CLANGARM64" and run
   `pacman -S mingw-w64-clang-aarch64-qemu`.
3. Put all files of this alpha into one folder and open `start-windows.cmd`.

If QEMU is not in `C:\msys64\clangarm64`, set `QEMU_FOLDER` to its folder.

## Linux

Install QEMU for ARM and its firmware, on Debian and Ubuntu
`qemu-system-arm qemu-efi-aarch64`, and run `sh start-linux.sh`. On an ARM64
computer it uses KVM. On every other computer it works too, but slowly.

## Use

- Both scripts take the memory in MiB, for example `start-windows.cmd 4096`.
- Ctrl+Alt+G gives the mouse back to your computer.
- Sign in as Admin. There is no password at first.
- Choose "Shut Down" in the menu at the top left before you close the window.
- What you change stays in `anyos-arm64.img`. For a fresh start, unpack it again.

## Restrictions

- Only the machine `virt` of QEMU, no real computer.
- With KVM only on processors with a GICv3, so not on a Raspberry Pi 4.
- No network, and no updates. A new alpha is a new image.
- Windows programs only for ARM64. Those for x86 and x64 do not run yet.
- No Android apps in this image.
- Drawing is done by the processor. There is no 3D acceleration.
- Scripts in Surf run without the compiler for machine code, so heavy pages are slow.

## Problems

Please attach `anyos-arm64.log` to a report. Read it first: it can contain names
of your files.
