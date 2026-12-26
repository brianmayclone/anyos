# USB game controllers in AVM

Start the guest and open **USB devices** in the window title bar. Choose
**Connect gamepad** for the intended device. The menu displays USB vendor
and product IDs to distinguish controllers. To give it back, open the same
menu and select **Disconnect USB gamepad**. Reopen the menu to refresh
the list after changing hardware.

Only one AVM worker can read an attached controller at a time. Attachments
belong to the running session. After a guest restart, guest exit or physical
disconnect, choose the controller again. Reconnecting on the same USB port
does not restore access automatically.

## Supported devices

- The current implementation accepts low- and full-speed USB HID joysticks
  and gamepads with one interface and a single interrupt IN endpoint.
- One unnumbered input report may contain desktop axes, a hat and buttons.
  The host keeps control of the physical USB bus and copies input into the
  virtual device on the third UHCI controller.
- Composite and vendor-specific controllers, rumble, output reports and
  feature reports are unsupported. The EHCI driver currently lacks the
  needed interrupt input operation. Controllers already in use for host
  keyboard or pointer input remain with the host.

## Test setup

Use a private anyOS test overlay with an installed Linux AVM guest. Run
`python3 tests/compat/avm/gamepad.py "$work/pad"` in the background with
`work` set to an empty private temporary directory. Add the following
options to the outer VM launcher before boot.

```sh
-device qemu-xhci,id=fixturebus \
-chardev socket,id=fixture,path="$work/pad" \
-device usb-redir,id=pad,bus=fixturebus.0,chardev=fixture
```

The synthetic controller has USB ID `cafe:0005`. It alternates one axis and
one button every 150 ms. The fixture never opens a physical input device.
Before attachment the fixture should receive no request to poll its
interrupt endpoint. Select the controller in AVM and check the guest.

```sh
grep -i -A6 cafe /proc/bus/input/devices
ls /dev/input
```

Use the listed joystick node to read events. Disconnect in AVM, check
the node disappears, reconnect and unplug the outer fixture using
`device_del pad` in the outer VM monitor. The inner guest should
remove the controller again.

## Verification

A Debian 13 desktop guest identified the synthetic device as
`HID cafe:0005` and registered both a joystick and an input event device.
Reading 144 bytes from `/dev/input/js0` showed button and axis events.
Disconnecting in AVM removed both nodes. After a second attachment,
removing the simulated USB device from the outer controller removed both
nodes again. A new connection with the same IDs stayed unassigned until
explicitly selected.

Windows Server 2022 Desktop Experience listed a two-axis, eight-button
controller with status **OK** in `joy.cpl`. The test panel showed button 1
alternating between pressed and released. Removing the fixture cleared the
controller list. Both checks used the synthetic USB endpoint. Physical
hardware still needs validation.

For the host-side parser, ownership, failed copy and reconnect checks, run

```sh
rustc --edition 2021 --test tests/compat/avm/gamepad.rs -o build/avm-gamepad-test
build/avm-gamepad-test
```
