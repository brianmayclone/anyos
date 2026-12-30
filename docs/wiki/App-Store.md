# App Store

1. Open **App Store** from the Dock or the launcher.
2. Search or choose a category. **Discover** shows a selection of apps.
3. Choose **Get** to see what was tested. When several versions are available,
   **Version** lets you change the recommendation before you install.
4. Choose **Install**, then **Open**. Desktop apps also appear in **Applications**.

For example, search for **Firefox**. One result offers both Firefox ESR for
Linux and Firefox for Mac when both are available. The recommendation uses
the strongest recorded test. Read the notes to see which tasks worked.

**Updates** and **Installed** show apps together across sources. When you
have more than one version installed, select the one you want to manage.

Android apps cannot be installed yet in the published versions of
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
- For Linux programs, use **Remove** where available or `lxe apt remove PACKAGE` in Terminal.
- Programs in **Settings → Apps**: open **Details** and choose **Uninstall**, if it is
  offered. Your documents stay.

More: [App Store guide](../app-store.md)
