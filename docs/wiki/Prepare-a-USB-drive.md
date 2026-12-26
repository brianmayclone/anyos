# Prepare a USB drive

**Everything on the USB drive is erased.** There are two ways.

## With Install-Preparation

This program for Windows, macOS and Linux downloads anyOS, adds drivers for your
computer and writes the USB drive. Use it if your Wi-Fi needs an extra driver.

1. Download it from the [releases that start with "preptool"](https://github.com/brianmayclone/anyos/releases?q=preptool).
2. Start it. It is not signed yet, so Windows and macOS show a warning.
3. Choose the version of anyOS. The newest one is selected.
4. Confirm that you may use the drivers.
5. Choose the drivers. **Details** shows single models and which were tested.

   ![Choosing the drivers in Install-Preparation](../images/install-preparation/drivers-en.png)
6. Choose the USB drive, or an ISO file for a virtual machine.

   ![Choosing the target in Install-Preparation](../images/install-preparation/target-en.png)
7. Compare the name and size of the drive, then confirm.

The drivers come straight from Microsoft's Update Catalog. Writing was tested with
virtual drives, not yet with a real USB drive. More:
[Install-Preparation](../install-preparation.md).

## With Rufus

1. Open [Rufus](https://rufus.ie/) on Windows.
2. Select your USB drive and the file **anyos-x86_64.iso**.
3. Click **Start**. If Rufus asks, choose **DD Image mode**.

Next: [Install anyOS](Install-anyOS.md)
