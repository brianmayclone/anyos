# App Store

1. Open **App Store** from the Dock or the launcher. The first time, read the terms of use and accept them.
2. Search or choose a category. **Discover** shows a selection of apps.
3. Choose **Get** to see what was tested. When several versions are available,
   select a card under **Choose a version** to change the selection.
4. Choose **Get** on the app page, then **Open**. Desktop apps also appear in **Applications**.

For example, search for **Firefox**. One result offers both Firefox ESR for
Linux and Firefox for Mac when both are available. The recommendation uses
the strongest recorded test. Read the notes to see which tasks worked.

Select a screenshot to enlarge it. The download and disk estimates include
the extra components needed on the first Linux installation. A screenshot
can show a different release. Read **What works on anyOS** for limitations.

**Updates** and **Installed** show apps together across sources. When you
have more than one version installed, select the one you want to manage.

On x86-64, search for an Android app and choose **Get**. Check
[Android compatibility](../app-compatibility.md#android-apps) for limitations,
including missing web content inside apps.

## Searching Microsoft Store

Type a name to search locally, including the small bundled WinGet catalog.
Choose **Search Microsoft Store** to send that search to Microsoft.
The gear beside **Refresh** lets you disable this option for your account.
The Store downloads original app icons separately as they come into view.
An icon can take a moment to appear on the first visit.

Select **Windows** if several editions are available. Review the publisher,
license and source before installing. The installer may ask for additional
steps. Apps that need Microsoft's package delivery service have no install
button. The Store supports free programs only.

For Windows apps, **Remove** appears when the Store recognizes a supported
uninstall command or can verify the original MSI package. Removal may still
require system authorization.

## What the labels mean

| Label | Meaning |
| --- | --- |
| Tested | The task in the description worked in anyOS. |
| Tested, limited | Only a part was checked, or something does not work. Read the details. |
| Started | The app opened. Further tasks have not been verified. |
| Not supported yet | The Store cannot install this edition on the current system. |
| Not tested | Nobody has recorded a test. It may not start. |

## The first Linux program

Choose **Get** on the app page as usual. The first installation downloads about 61 MB of
additional components and takes longer.

## Remove a program

- Android and macOS programs: open them in the App Store and choose **Remove**.
- For Linux programs, use **Remove** where available or `lxe apt remove PACKAGE` in Terminal.
- Programs in **Settings → Apps**: open **Details** and choose **Uninstall**, if it is
  offered. Your documents stay.

More: [App Store guide](../app-store.md)
