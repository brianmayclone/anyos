# AVM keyboard and pointer

The guest display accepts keyboard input and pointer clicks after it has focus. Use the keyboard menu in the window header to send combinations that the host desktop may handle itself, including Ctrl+Alt+Delete for Windows Server sign-in.

The virtual PS/2 keyboard and mouse remain available during startup. When a guest configures the USB HID devices on the first UHCI controller, AVM sends keyboard reports and absolute pointer positions through USB. Keyboard and pointer switch independently. Guests without active USB input continue using PS/2. Pointer acceleration inside a PS/2-only guest can cause the pointer to move away from the host cursor.

The USB devices are virtual. No physical keyboard, mouse, storage device or other peripheral is detached from the host. Exclusive forwarding of selected physical USB devices is still pending. The passive host USB inventory alone cannot grant ownership of an interface or manage removal and release.

## Guest checks

On a Windows Server 2022 Desktop Experience installation, use the keyboard menu to sign in, open PowerShell and run

```powershell
Get-PnpDevice -PresentOnly -Class USB,HIDClass,Keyboard,Mouse
```

Look for the USB HID keyboard and mouse as well as PS/2 devices. Move the pointer across the desktop and click Start in the lower left. Repeat after changing the AVM display size.

On Debian 13 Xfce, log in, click the terminal launcher in the panel and run

```sh
grep uhci /proc/interrupts
grep -E 'Name|Phys' /proc/bus/input/devices
```

The two HID input devices should appear on the two ports of the first USB controller. Check that keystrokes appear once and that motion across the entire image reaches the intended target.

The second UHCI controller supplies [USB Ethernet](network.md) and [stereo playback](audio.md). These do not replace the first controller's input devices.
