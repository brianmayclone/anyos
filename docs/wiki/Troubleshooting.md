# Troubleshooting

## The computer does not start from the USB drive

- Open the start menu of the computer and choose the drive by hand.
- Turn off Secure Boot, see [What you need](What-you-need.md#on-a-real-computer).
- [Check the download](Download.md#check-the-download) and write the drive again. In
  Rufus use **DD Image mode**.

## The screen stays black or anyOS stops while it starts

1. Switch the computer off and on again.
2. Press **Esc** while the logo appears. This opens the start menu on computers
   with UEFI.
3. Choose **anyOS (No graphics acceleration)**.

If a Windows driver is the reason, anyOS leaves these drivers out once after two failed
starts. Sign in then, and install the latest [update](Updates.md) or remove the driver
in Device Manager.

If you installed a driver of your own, or kept one after a visit of Remote Driver
Assistance, choose **anyOS (Without added drivers)**.

## Try the Intel or AMD graphics driver for one start

The x86-64 edition of anyOS 0.6.7867 includes i915 and amdgpu. Both are
off by default. On a computer with UEFI, press **Esc** while the logo
appears. The menu offers each test only if the bootloader was built
with that driver in the image.

- **anyOS (Intel 3D driver test)** tries i915. Earlier builds ran the desktop
  on one Intel HD Graphics 530 without a monitor attached.
- **anyOS (AMD 3D driver test)** tries amdgpu. In a virtual machine
  running anyOS 0.5.7776, a modified test driver showed the desktop on
  a simulated Radeon. With the unmodified driver, anyOS used QEMU VGA.

The selection lasts for one start. If the screen stays black, restart
the computer and let anyOS start normally. Native anyOS programs cannot
yet use these drivers for 3D rendering.

## No Wi-Fi

See [Wi-Fi is not available](Wi-Fi-and-drivers.md#wi-fi-is-not-available).

## A program does not start

1. Look it up in the [compatibility list](../app-compatibility.md).
2. Install the latest [update](Updates.md). Then try again.
3. Large programs need memory. Open **Activity Monitor** to see how much is free.
4. If a window says that the program crashed, choose **Show Details** and note the text.

## A program records only silence

anyOS asks before a program may use the microphone or record what the computer plays. An
unanswered question goes away after 30 seconds. If you missed it or chose **Deny**, start
the recording again and choose **Allow once**.

If you denied a Windows program access to the microphone or system sound, quit the
program and reopen it before trying again. The Windows audio interface (WASAPI)
remembers the refusal for that source until the program exits.

## A program hangs

Right-click its icon in the Dock and choose **Quit**, or end it in
**Activity Monitor**.

## A website or server is refused

anyOS checks the certificate of every server. First check the date and time in
**Settings → General**. Make an exception only if you know why the certificate is wrong.
**Settings → Certificates** lists your exceptions.

## Installing a Linux program fails

Check the internet connection and the free space, then try again. This command shows
the reason:

```sh
lxe setup
```

## After an update

1. Restart once more.
2. If anyOS does not start, use **No graphics acceleration** as described above.
3. If that does not help, start the installer and choose **Upgrade anyOS**. It keeps
   accounts, files and settings.

## Where to find messages

- **Event Viewer** shows the messages of the system.
- `dmesg` in Terminal shows those of the kernel.

Still stuck? [Report the problem](Report-a-problem.md).
