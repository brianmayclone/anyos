# Install anyOS

Before you begin:

- **Back up your files.**
- Connect a network cable if you can.
- On a notebook, connect the charger.

## Start the installer

Insert the USB drive, switch the computer on and open its start menu. The key
differs, often it is F12, F11, F9 or Esc. Choose the USB drive.

In a virtual machine, attach the ISO file and start the machine.

## Go through the steps

![First page of the installer](../../assets/screenshots/anyos-installer-welcome.png)

1. **Welcome:** choose your language and keyboard.
2. If anyOS is already installed, choose **Upgrade anyOS** to keep accounts, files and
   settings, or **New installation**.
3. **Software licenses:** read and accept them.
4. **Where should anyOS go?** Choose the drive.
   - **Entire disk** erases everything on that drive.
   - **Free space** leaves the other partitions alone.
   - **Partition** erases that partition.
   - **Advanced…** opens Disk Utility for experts.

   ![Choosing the drive](../../assets/screenshots/anyos-install-destination.png)
5. **Local administrator:** choose a password. You need it to sign in as **root**.
6. **Check the destination.** This is the last chance to go back. Tick the box and
   start the installation.

   ![Last check before the installation](../../assets/screenshots/anyos-install-review.png)
7. When you see **anyOS is ready**, remove the USB drive or ISO file and restart.

## The first start

Sign in as **root** with your password. A short guide helps you with
Wi-Fi, drivers, the time zone and the look. Pages with **Skip** are optional.
The Wi-Fi page appears only if anyOS found a Wi-Fi adapter.

![Choosing the look in the guide](../../assets/screenshots/anyos-welcome-look.png)

Next: [First steps](First-steps.md)
