# Driver modules

This folder has two things that belong together: what a driver module sees of
the kernel, and the rules by which the kernel accepts one. Nothing here touches
hardware or calls the kernel, so all of it is tested on the build computer.

| File | What it is | Test |
| --- | --- | --- |
| [include/anyos_module.h](include/anyos_module.h) | The services a module in C may call | [module_boot.py](../../tests/drivers/module_boot.py) |
| [image.rs](image.rs) | Linker for the module file, which is untrusted | [elf_module.rs](../../tests/drivers/elf_module.rs) |
| [trial.rs](trial.rs) | List of the drivers that somebody installed for development. One that stops the computer does not load again | [trial.rs](../../tests/drivers/trial.rs) |
| [visit.rs](visit.rs) | When a visit of Remote Driver Assistance goes on after a restart, and when it is over | [visit.rs](../../tests/drivers/visit.rs) |
| [permit.rs](permit.rs) | Text of the permission that is signed for one driver, one device and one visit or computer | [permit.rs](../../tests/drivers/permit.rs) |
| [stay.rs](stay.rs) | Drivers that stay after a visit, and which of them are blocked after a crash | [stay.rs](../../tests/drivers/stay.rs) |
| `visit.modulus` | Public half of the key for these permissions | |

The kernel side is in [kernel/src/drivers/module](../../kernel/src/drivers/module).
The signer and the library of the visit include `permit.rs` from here, so both
ends of a signature follow the same text.

A change of a service in `anyos_module.h` can break drivers that stayed on a
computer. `INTERFACE` in `permit.rs` counts such changes, and its test holds the
recorded list.

See also [Remote Driver Assistance](../../docs/remote-driver-assistance.md).
