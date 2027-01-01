# Notebook input and management engines: coverage

Which driver families of Linux for touchpads, keyboards, special keys and
management engines have a counterpart in anyOS, and which do not (#3074). The
directories `drivers/input/mouse`, `drivers/input/keyboard`, `drivers/hid`,
`drivers/platform/x86` and `drivers/misc/mei` of Linux 6.18 were compared with
those of 4.4, 5.4 and 6.1. IDs, tests and limits of each driver are in the
[driver catalog](driver-compatibility.md).

"Model" means that only a model on the host or a virtual machine has been
used, not a notebook.

## Touchpads and pointing sticks

| Linux | Devices | anyOS | State |
| --- | --- | --- | --- |
| `i2c-hid`, `hid-multitouch` | Precision touchpads, PNP0C50, most notebooks since about 2016 | `kernel/src/drivers/input/i2c_hid.rs` | Works on one notebook (Lenovo LOQ 16IRH8), else model |
| `synaptics` | Synaptics PS/2 | `drivers/input/synaptics.rs` | Model, off by default |
| `elantech` | ELAN PS/2, hardware 3 and 4 | `drivers/input/elan_ps2.rs` | Model, off by default. Hardware 1 and 2 are a simple mouse |
| `alps` | ALPS PS/2, V7 and V8 | `drivers/input/alps_ps2.rs` | Model, off by default. V1 to V6 are a simple mouse, V9 is unsupported in Linux as well |
| `trackpoint` | Pointing stick without a touchpad on the same port | PS/2 mouse | Moves. Sensitivity cannot be set |
| `elan_i2c` | ELAN with its own protocol on I²C, ELAN0000 to ELAN1000 | `drivers/input/elan_i2c.rs` | Model. Devices that also name PNP0C50 use the first row |
| `psmouse-smbus`, `rmi4` | Synaptics over SMBus, functions 01, 03, 11, 12, 30 and 3A | `drivers/input/rmi4.rs` | Model, an attempt with a switch of its own, off by default. If it fails, the touchpad stays on PS/2 |
| `elan_i2c` over SMBus, `hid-rmi` | ELAN over SMBus, Synaptics with RMI4 inside HID | None | Missing. The ELAN ones also speak PS/2 |
| `cyapa`, `cypress_ps2` | Cypress, mainly Chromebooks and Dell XPS of 2012 | None | Missing |
| `focaltech`, `byd`, `sentelic`, `lifebook` | Rare PS/2 touchpads | PS/2 mouse | Simple mouse. FocalTech may need its own mode to move at all |
| `bcm5974`, `applespi`, `hid-magicmouse` | Apple | None | Missing |
| `navpoint`, `pxa930_trkball` | Only in older versions, not for PCs | None | Not needed |

The three PS/2 drivers need `ANYOS_PS2_SYNAPTICS`. It stays off until one of
them has run on a notebook, because a mistake there takes away the pointer that
works as a simple mouse today.

`ANYOS_SMBUS_TOUCHPAD` needs that switch as well. Linux goes to the SMBus only
for touchpads whose ACPI name is on a list. anyOS does not know that name yet
and tries every Synaptics touchpad that says it can do so. It asks every 8 ms
instead of waiting for the notice of the touchpad. The buttons above the
touchpad of ThinkPads from 2013 and 2014, which are part of its surface, are
not told apart.

## Keyboards and special keys

| Linux | Devices | anyOS | State |
| --- | --- | --- | --- |
| `atkbd`, `i8042` | Built-in keyboards on PS/2 | `kernel/src/drivers/input/ps2.rs` | Works on a ThinkPad P15s Gen 1, did not on a Lenovo LOQ 16IRH8 |
| `usbhid`, `hid-generic` | USB keyboards | `drivers/usb/hid.rs` | In use, but the catalog has no recorded hardware test |
| `thinkpad_acpi` | IBM0068, LEN0068, LEN0268 | `drivers/platform/acpi_events.h` | Model |
| `ideapad-laptop` | VPC2004 and WMI | The same, `acpi_wmi_keys.h` | Model |
| `intel-hid`, `intel-vbtn` | INT33D5 and successors, INT33D6 | `drivers/platform/acpi_intel_buttons.h` | Model. Tablet position not evaluated |
| `dell-wmi`, `hp-wmi`, `asus-nb-wmi`, `acer-wmi`, `msi-wmi`, `huawei-wmi` | PNP0C14 | `drivers/platform/acpi_wmi_keys.h` | Model. The key table of older Dell in SMBIOS is missing |
| `video` | Brightness keys of the display device | `drivers/platform/acpi_events.h` | Model |
| `hid-asus`, `hid-lenovo`, `hid-ite` and similar | Special keys inside the HID keyboard | None | Missing beyond the standard usages |
| `lg-laptop`, `xiaomi-wmi`, `redmi-wmi` | PNP0C14 | `drivers/platform/acpi_wmi_keys.h` | Model. Keys for the reading mode, cut and screen capture have no function |
| `toshiba_acpi` | TOS6200, TOS6207, TOS6208, TOS1900 | `drivers/platform/acpi_vendor_keys.h` | Model. Those with the WMI event 59142400 are left out, as in Linux. Models that need the Fn key to announce a key are missing |
| `fujitsu-laptop` | FUJ02E3 | The same | Model. FUJ02B1 (brightness of old models) and the key names of four old models are missing |
| `panasonic-laptop` | MAT0012, MAT0013, MAT0018, MAT0019 | The same | Model. Volume and mute only as far as the keyboard sends them |
| `wireless-hotkey`, `acer-wireless`, `asus-wireless` | HPQ6001, WSTADEF, AMDI0051, LGEX0815, 10251229, ATK4001, ATK4002 | The same | Model |
| `samsung-galaxybook` | SAM0426 to SAM0430 | None | Missing. Its keys come through the keyboard and need the control of the keyboard light and camera |
| `samsung-laptop`, `sony-laptop`, `asus-laptop`, `eeepc-*`, `dell-rbtn` | Interfaces of their own | None | Missing |
| `cros_ec_keyb` | Chromebooks | None | Missing |
| `gpio_keys`, `soc_button_array` | Buttons of tablets and 2-in-1 | None | Missing |

The key for the touchpad switches touchpads on I²C off and on, until the next
start. It works as a key of the firmware and as Ctrl+Windows+F24, which many
notebooks since Windows 10 send. A pointing stick on the same device goes on.
Touchpads on PS/2 and SMBus are not switched. Keys for the camera, keyboard
light and favourites arrive in the desktop, which does nothing with them yet.

## Pin controllers

Touchpads report through a pin on many notebooks. anyOS knows the pins of
INT34BB, INT34C5, INTC1055 and INTC1057. With other Intel controllers it asks
the touchpad at intervals. On AMD it reads the level of the pin from AMD0030,
AMDI0030 or AMDI0031 and leaves their settings to the firmware.

## Management engines

| Linux | Devices | anyOS | State |
| --- | --- | --- | --- |
| `mei-me` | Intel ME, chipsets from Haswell to Panther Lake and Wildcat Lake | `drivers/platform/comet.rs` | Model. Shows state and error code, read only |
| `mei-me` | Older chipsets, servers, second functions, touch screens on the ME | None | Missing |
| `mei-txe` | Bay Trail, Cherry Trail | None | Missing |
| `mei-gsc`, `mei-vsc` | Intel graphics cards, camera controllers | None | Missing |
| `ccp` with `psp-dev`, `tee-dev`, `platform-access` | AMD PSP | `drivers/input/amd_pad.rs` | Only the permission for a shared I²C bus. No status |

anyOS sends no messages to the Intel ME. Nothing in it needs that today: sleep,
power and input work without them. Messages would be needed for remote
management (AMT), protected video (HDCP) and touch screens behind the ME.

The AMD PSP has no status word in its PCI configuration space like the ME. Its
registers are in a memory window, which Linux shares between encryption,
firmware TPM and platform services. A status display for it is a driver of its
own and not part of this one.
