# USB devices for a virtual machine

A running machine can have a USB device of the computer for itself. Click the
USB symbol in the title bar of the machine and choose the device. anyOS then
asks in the menu bar whether the machine may have it. **Allow once** holds for
this device and this machine, until the device is pulled out, the machine is
turned off or you take the device back in the same menu. A restart of the guest
keeps it.

While the machine has the device, anyOS does not use it. When it comes back,
anyOS resets it and treats it as if it had just been plugged in.

## Which devices

| Device | |
|---|---|
| Drives | After you eject them. The guest uses the older of the two protocols of fast drives (no UAS). |
| Printers, serial adapters, other devices | Yes |
| Mice, tablets | Yes. Simple game controllers have [their own way](gamepad.md). |
| Keyboards, and devices with volume keys | No, or you could lock yourself out |
| The only mouse or touchpad | No, or you could not leave the picture of the machine any more |
| Hubs, network, Wi-Fi and Bluetooth adapters | No, anyOS needs them itself |
| Fingerprint and smart card readers | No, they prove who you are |
| Whatever an original Windows driver runs in anyOS | No |
| Sound devices, cameras | No. They need fixed times, which this way does not offer. The machine has [sound](audio.md) of its own. |

After **Deny** the machine cannot ask for the same device again until you plug
it in anew or turn the machine off. If a device does not answer when it comes
back, anyOS asks you to plug it in again.

While a machine has a device, the computer does not switch off the power of its
devices when it sleeps. It uses the lighter sleep, as with a drive in use.

A device goes over as a whole. If one part of it is not possible, the whole
device is not offered. Only devices at an xHCI controller are offered, which
all computers of the last ten years have. The guest needs a driver for xHCI,
as Linux, Windows 8 and later have it.

## Structure

- `bin/avm/src/vm/xhci.rs`: the controller of the guest, four ports for USB 2
  and four for USB 3 in slot 12. It only leaves requests. All addresses and
  lengths of the guest are checked against its memory.
- `bin/avm/src/vm/lending.rs`: one thread carries the requests out, in pieces
  of at most 64 KiB. If it ends in any way, the kernel takes the devices back.
- `drivers/usb/guest.rs`: decides which devices are offered, keeps the open
  questions and the lent devices, and checks every request.
- `drivers/usb/xhci/lent.rs`: transfers that nobody waits for. Each endpoint
  has buffers of its own, so the controller never reaches the memory of AVM or
  of the guest.
- `drivers/usb/xhci/renew.rs`: resets a device in its port.
- `system/compositor/audiomon`: asks the question. The kernel accepts an answer
  only from this program, as for the microphone and the camera.

The kernel handles these requests to endpoint 0 itself or refuses them: a new
address, another configuration than the first, and the test modes. When the
guest changes a setting, the kernel changes the endpoints at the controller
first. A request to endpoint 0 fails after five seconds. Other transfers may
wait for as long as the device has nothing to say, and end with the loan.

## System call 624

Only programs with the capability for virtual machines may use it. `which` is
the number of a device for 1 and the number of the loan from 2 on. Only the
thread that asked can use a loan.

| | | |
|---|---|---|
| 0 | list | Entries of 64 bytes: number (8), maker (2), product (2), class (1), state (1), port (1), 1 while the name is still being read (1), name (48). State: 0 free, 1 volume in use, 2 asked for, 3 lent, 4 refused to a running machine |
| 1 | ask | Returns the number of the loan. The question stays open for one minute. |
| 2 | state | 0 question open, 1 on its way or in a reset, 2 to 5 ready (low, full, high, super speed) |
| 3 | submit | Request of 24 bytes: endpoint (1), three free bytes, length (4), setup (8), address of the data (8). One transfer per endpoint, at most 64 KiB |
| 4 | reap | The same request with the place for the data. Returns the number of bytes |
| 5 | cancel | The third value is the endpoint. |
| 6 | reset | 2 tells when it is over. |
| 7 | return | |

Results from the end of the number range: -1 the loan is gone, -2 still
waiting, -3 the device refuses, -4 failed, -5 nothing was started.

## Tests

`cargo test -p avm --lib` covers the controller of the guest with requests that
are wrong on purpose, and the thread with a made-up device. KUnit covers the
reports of the controller and the requests that the kernel refuses. `avm test
usb` tries to use the devices of other machines, so run it while one has some.

`tests/compat/avm/session.py --usb FOLDER` starts anyOS with two drives and two
serial adapters that QEMU makes up, one of each behind a hub. Their contents
are in the folder.

On 26 December 2026 this worked with Debian 13 and anyOS itself in a virtual
machine on an AMD processor:

- 48 MiB of random data written to each drive and read back were the same,
  also in the file of the drive. The serial adapters delivered their text.
- A drive that the guest formatted appeared in anyOS after its return, and the
  file on it could be read.
- A drive that slept in the guest woke up for the next access.
- A drive was pulled out during a write, and `avm` was killed during another.
  The guest noticed the first, and after the second all devices came back.
- After **Deny** the device could not be asked for again.

Not tried: real devices, Windows guests, sleep of the computer while a machine
has a device, a device with a Windows driver, and a device with several settings of
one interface, as QEMU has none of the kinds that may be handed over.
