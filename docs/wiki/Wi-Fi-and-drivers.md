# Wi-Fi and drivers

## Connect to Wi-Fi

1. Click the network symbol in the menu bar, or open **Settings → Network**.
2. Choose your network and enter its password.

The guide at the first start shows the same list:

![Choosing a Wi-Fi network at the first start](../../assets/screenshots/anyos-welcome-wifi.png)

anyOS connects to open networks and to networks with WPA2 and a password. WPA3 alone
does not work yet. If your router allows it, choose "WPA2/WPA3".

In Terminal:

```sh
wifi scan
wifi connect "Network name" "password"
wifi status
```

## Wi-Fi is not available

Your adapter needs a driver that anyOS may not include, for example many from Intel.

**With a network cable or a phone connected by USB**, if anyOS recognizes it:

1. Open **Settings → Software Update**.
2. anyOS looks for new versions and for drivers of your devices.
3. Install the driver and agree with your password. It starts right away.

**Without any connection:** use another computer and
[Install-Preparation](Prepare-a-USB-drive.md#with-install-preparation), which adds the
driver to the installer.

## See all devices

Open **Applications → Device Manager**. A yellow mark means that a device has no
driver, a red cross that its driver failed.

![Device Manager](../../assets/screenshots/anyos-device-manager.png)

Select a device to see its **Search ID**. Look it up in the
[driver list](../driver-compatibility.md). More:
[Device Manager](../device-manager.md) · [Windows drivers in anyOS](../windows-drivers.md).

## A device does not work

[Report it](Report-a-problem.md) with its Search ID. A developer can then give you a ticket
number for the app **Remote Driver Assistance**. After you agree with your password, the
computer signs out and sends its list of devices and its system messages, encrypted, over
the internet. You can stop it at any time with **End**.

In the stable versions the developer can only read this information and cannot try any
drivers. Without a ticket the app does nothing.

## Printers

Open **Settings → Devices → Printers** as administrator. See
[Printing](../printing.md).
