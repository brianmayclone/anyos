# App Store

![App Store with search and categories](../../assets/screenshots/anyos-store-discover.png)

1. Open **App Store** from the Dock or the launcher.
2. Search, or choose **anyOS**, **Debian** (Linux), **Android** or **macOS** on the left.
3. Open the details and read what was tested.
4. Choose **Get**. When it is done, choose **Open**. The program is also in
   **Applications**.

The apps on the page **Android** cannot be installed yet in the published versions of
anyOS. [Details](../axe/README.md#published-versions)

## What the labels mean

| Label | Meaning |
| --- | --- |
| Tested | The task in the description worked in anyOS. |
| Tested, limited | Only a part was checked, or something does not work. Read the details. |
| Not tested | Nobody has recorded a test. It may not start. |

## The first Linux program

anyOS downloads the Linux environment once. The App Store asks before it does. This
needs the internet and takes longer than later installations.

## Remove a program

- Android and macOS programs: open them in the App Store and choose **Remove**.
- Linux programs, in Terminal: `lxe apt remove PACKAGE`
- Programs in **Settings → Apps**: open **Details** and choose **Uninstall**, if it is
  offered. Your documents stay.

More: [App Store guide](../app-store.md)
