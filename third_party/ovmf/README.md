# UEFI firmware for virtual machines

AVM starts guests with this firmware if their profile has a `uefi` line. It is
OVMF from the EDK II project, unmodified, as packaged by Ubuntu in
`ovmf` 2025.11-3ubuntu7.4.

| File | Original | Installed as | SHA-256 |
|---|---|---|---|
| `uefi-code.bin` | `OVMF_CODE_4M.fd` | `/System/firmware/avm/uefi-code.bin` | `0d362a7daf354c9b16cf6b257f6853a3e4e10b274de414060652b33d4e8f3730` |
| `uefi-vars.bin` | `OVMF_VARS_4M.fd` | `/System/firmware/avm/uefi-vars.bin` | `5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e` |

This variant has no Secure Boot. `COPYRIGHT.debian` lists the licenses of the
source package. The parts under the GPL are test scripts of the package and not
in the firmware. The source is at
<https://launchpad.net/ubuntu/+source/edk2/2025.11-3ubuntu7.4>.
