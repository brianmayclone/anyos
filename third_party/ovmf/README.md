# UEFI firmware for virtual machines

AVM starts guests with this firmware if their profile has a `uefi` line. It is
OVMF from the EDK II project, built from the source package `edk2`
2025.11-3ubuntu7.4 of Ubuntu with its patches, `no-delay-after-dma.patch` and
the logo of AVM.

| File | Origin | SHA-256 |
|---|---|---|
| `uefi-code.bin` | `OVMF_CODE.fd` of the build below | `56589e1a4e847775f74ef73f319670c8ab637eaed1f2496035cbe584bdb6b94f` |
| `uefi-vars.bin` | `OVMF_VARS.fd` of the build below, the same as `OVMF_VARS_4M.fd` in the package `ovmf` | `5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e` |
| `uefi-vars-secure.bin` | `OVMF_VARS_4M.ms.fd` in the package `ovmf`, with the public keys of Microsoft | `d2e3a79d28c1c93286048a3e876570882dab4538d6a842ab2e0e53265cbcc983` |

They are installed in `/System/firmware/avm`. A new machine copies one of the
two files with settings. Without keys, Secure Boot is off.

`COPYRIGHT.debian` lists the licenses of the source package. The parts under
the GPL are test scripts of the package and not in the firmware. The source is
at <https://launchpad.net/ubuntu/+source/edk2/2025.11-3ubuntu7.4>.

## Loading from the disk

The firmware waits 10 ms after every transfer from an IDE disk, meant for real
electronics. Boot programs read in pieces of 32 KiB, so an initial ramdisk of
141 MB took over a minute. The patch removes the wait.

## Logo

`logo.bmp` replaces the logo of TianoCore, which the license of EDK II
(BSD-2-Clause-Patent) permits. `logo.py` draws it from the icon of AVM and the
font Inter. The firmware hands the picture on to the guest, and some systems
show it while they start.

## Secure Boot without SMM

The packages of Ubuntu combine Secure Boot with the system management mode
(SMM), which AVM does not have. This build has Secure Boot without it:

```sh
patch -p1 < no-delay-after-dma.patch
cp logo.bmp MdeModulePkg/Logo/Logo.bmp
. ./edksetup.sh
make -C BaseTools ARCH=X64
build -a X64 -t GCC -p OvmfPkg/OvmfPkgX64.dsc -b RELEASE \
  -DCC_MEASUREMENT_ENABLE=TRUE -DNETWORK_HTTP_BOOT_ENABLE=TRUE \
  -DNETWORK_IP6_ENABLE=TRUE -DNETWORK_TLS_ENABLE -DTPM2_ENABLE=TRUE \
  -DFD_SIZE_4MB -DBUILD_SHELL=FALSE \
  -DSECURE_BOOT_ENABLE=TRUE -DSMM_REQUIRE=FALSE
```

The firmware checks the signature of what it starts. But without SMM, the
kernel of a guest can write to the settings directly and so change the keys.
Secure Boot therefore protects against unsigned boot programs, not against an
attacker who already controls the kernel of the guest.
