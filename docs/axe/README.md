# AXE · Android Extension Experience

**Beta testing · x86-64**

## Published versions

Since 0.6.8798, anyOS on x86-64 includes [Android 14 built from source](../../scripts/android/README.md).
Install apps from the Store or open a signed APK in Finder.

In 0.6.10009, **web pages inside Android apps** (WebView) are still unavailable.
Wikipedia, AntennaPod and Joplin stay open and show a notice where the web content
would appear. See the [app list](apps.md) for the tasks tested in each app.

## Play Orbit

Orbit is a small game that comes with anyOS. Run `axe play` in Terminal and click the orange
planet. Every hit fills one of ten marks, and a miss takes one away. Orbit is an ordinary Android
app without any knowledge of anyOS, see `bin/axe/orbit`. It needs neither a network connection
nor an account.

[![Orbit over the anyOS App Store](../../assets/screenshots/anyos-axe-orbit.png)](../../assets/screenshots/anyos-axe-orbit.png)

## Compatibility

| Feature | Preview 1 |
|---|---|
| Aegis 3.4.3 | The signed F-Droid build keeps an encrypted vault with accounts, also after a restart. |
| [2FAS Auth 6.1.0](2fas.md) | Setup, adding an account by hand and its codes work. Accounts saved with the first versions of AXE are taken over. |
| Unciv 5.0.6 | The signed F-Droid build runs offline with software graphics. Tested language selection, Quickstart, map and tutorial. Persistent saves were not tested. |
| Feudal Tactics 1.5.5 | Tested the F-Droid tutorial, recruitment, conquest and a turn against the AI. |
| Shattered Pixel Dungeon 4.0.3 | Tested the F-Droid introduction, warrior selection, movement and picking up a book. |
| Local APK | Open a signed APK in Finder to inspect and install it for your account. Apps that consist of several APKs come as one `.apks`, `.apkm` or `.xapk` file: AXE checks that all parts have the same publisher and version and installs those for this processor. Encrypted packages and separate data files (OBB) are not supported. The separate `axe inspect FILE.apk` command reads metadata only. While it works, the window shows what it does. After the installation the app starts. Opening the same file again only starts the app. A damaged or incomplete file, an app that needs a newer Android, or missing Android support is explained in the window. |
| Sound | Apps and games play sound through the anyOS mixer. Music goes on while the window is minimized and ends when it is closed. Equalizer, bass, reverb and loudness of an app work. Apps can record. anyOS asks at every recording, and the app hears silence until you allow it. Only the main process of an app can record. |
| AAC | Apps play and record AAC, the sound of most videos, streams and voice messages, with FFmpeg. Recordings are always the ordinary kind, AAC-LC, also when an app asks for a kind for very low bit rates. The settings for the dynamic range have no effect. |
| Camera | Apps can show the camera of the computer, take photos and record video. anyOS asks each time an app turns the camera on, and shows that it is on. Only the main process of an app can use it. |
| Video | Apps show video that Android's software decoders play. |
| Network | Apps use the network connection of anyOS and are told when it changes. |
| Several processes | Apps can run activities and services in processes of their own, as the Godot editor and Firefox do. When such a process ends, the rest of the app stays open. Processes that an app declares as isolated see neither the app's data nor its other processes and have no network. |
| Text in web views | Descriptions, notes and licenses that an app brings itself are shown, and their links can be followed. Pictures from the network are missing, Chinese and Japanese letters appear as boxes, and on displays with a scale above 100 % the text is less sharp. |
| Web pages in apps | Not yet. This includes pages of the app with scripts. The app stays open, and a notice takes the place of the page. The app is told that the page failed. |
| Start | The window shows the icon of an app until it has drawn something. A start that takes longer than 12 seconds says so. |
| Preparing apps | After you install or update an app, anyOS checks and unpacks its program code once in the background, and again after an update of anyOS that changes the Android system. The app starts without repeating this work. It can be opened before that is done. The result takes little space (0.4 MB for 2FAS Auth) and goes away with the app. If it is missing, damaged or does not fit, the app starts as before. Apps installed with an earlier version are prepared after you sign in. |
| Files | When an app asks for a file, or wants to save one, the anyOS file dialog opens. The app receives only the files that you choose, not their location. It may keep access to such a file, also after a restart. When it asks for a folder, it can read, change, create and delete everything in the folder that you choose, and nothing outside of it. It may keep this access until you uninstall it. System folders cannot be chosen. |
| Clipboard | Ctrl+C copies text to anyOS. Press Ctrl+V in the Android window to request plain text from anyOS. Switching windows leaves the Android clipboard unchanged. The Android touch menu only sees the local copy. Images, file access and formatting are outside this text transfer. |
| Sharing | When you share files from an app, the anyOS file dialog asks where to save each of them. Shared text goes to the clipboard, and a notification says so. |
| Music, pictures and videos | An app that looks for them asks through anyOS. After you agreed, it can read your files of this kind until it ends, and never change them. |
| Notifications | Notifications of an app appear on the desktop with its name and icon. |
| Open With | The Finder offers an installed app for the kinds of files that it can show, and opens the file in it. AXE writes these kinds from the filters of the app into the line `opens=` of its `Info.conf`. Apps installed with an earlier version have to be installed again for this. |
| Share With | Select files in the Finder and choose Share With in the context menu. It lists the installed apps that take all of these files. Apps installed with an earlier version have to be installed again for this. |
| One window | An app runs once for each user. Opening it again brings its window to the front, and files go to the running app. |
| Restart | An app that restarts itself continues in the same window with what it asked for, also when it uses a second process for this. |
| [Modern apps and games](apps.md) | Which current releases start, and what was tried with them. |
| Other Android apps | The Store can list and install verified packages. Whether an app works depends on what it needs. |
| Google services | anyOS includes [microG](https://microg.org), a free replacement for a part of the Google Play services. It starts by itself when an app needs it, runs once for all apps of a user in a container of its own, and ends two minutes after the last app, unless you allowed messages. It is new here: apps can find it, send it requests and open its windows, such as its settings. Such a window belongs to microG and not to the app, which only gets the result and not what you type. Accounts are kept by microG: an app sees an account only after you chose it for this app, and never its password. The sign-in page opens, but no real account was tested. Signing in to a Google account does not work yet. Where an app shows Google Maps, it gets a map with streets, names and pins from OpenStreetMap. The map data comes from [OpenFreeMap](https://openfreemap.org), without a key or an account, and only when an app opens a map. OpenFreeMap then sees which area is shown and the Internet address of the computer. Push messages need a registration of the device at Google, without an account. So anyOS asks when an app wants messages for the first time, and nothing is sent before you allow it. **Allow** holds for all Android apps, **Don't Allow** only for the one that asked. From then on microG also runs after you sign in, so that messages arrive all the time. A closed app starts without a window for a message, can show notifications but no windows, and ends again after a few seconds. A click on such a notification opens the app. Settings > Software Update has a switch for all messages. It appears after the first question. Only a test app received messages so far. Checks whether a device is certified by Google fail, and anyOS does not try to get around them. Apps from the Google Play Store itself cannot be loaded. |

Open the Android section in App Store to download a package. AXE verifies the signed catalog and
the package before it installs it. 2FAS comes from its publisher and has an own pin, see
[2FAS Auth](2fas.md). AXE is in alpha testing: keep a copy of everything that matters, such as the
recovery codes of your accounts.

## F-Droid downloads

The Store keeps verified F-Droid packages in `~/.axe-store/fdroid-cache`, up to 24 packages and
128 MiB. Packages above 64 MiB are not kept. The packages contain no data of an account. An
installation from this folder needs a signed index that is still valid, and the length, digest,
publisher and name of the package are checked again. Use **Refresh** while online if the stored
index has expired.

## How an app runs

AXE is an ordinary program of anyOS. It starts Android's own `app_process64` in a container of
[LXE](../lxe/README.md), the environment for Linux programs. The kernel has no special way for Android:
an app is a Linux process with own user, process, mount and message spaces, and sees only the
Android system files, its package and its own data.

`libaxe.so` and `axe.jar` take the place of the Android system server. They answer the questions
of an app about packages, windows, input, sound and so on, and pass on to the desktop what anyOS
has to decide. The app draws into memory that it shares with the window of AXE.

The Android system files are in the image as packed archives in `/System/share/axe`. At the
first start of anyOS, and after an update that changes them, `lxed` runs `axe unpack`, which puts
them into `/System/var/lxe/rootfs/opt/axe`. An app that is opened earlier waits for that.

## Build and test

The system files are Android 14 (AOSP, `android-14.0.0_r75`), compiled from the free sources for
AXE. Compiling them takes hours, so a build of anyOS takes the finished part, see
[prebuilt parts](../../scripts/prebuilt.py). [scripts/android](../../scripts/android/README.md)
has everything to make it again: the list of the sources, the changes and the steps. Google's
apps, services and finished system images are not part of it. Leave Android out of an image with
`-DANYOS_AXE_RUNTIME=OFF`.

The [desktop test](../../tests/compat/axe_guest.py) plays Orbit in a guest. The other tests are in
[tests/axe](../../tests/axe/README.md).

[Track AXE development in #699](https://github.com/brianmayclone/anyos/issues/699).
[Issue #846](https://github.com/brianmayclone/anyos/issues/846) tracks
additional app coverage, Android service compatibility and storage tests.

Translation of ARM64 app code: [arm64.md](arm64.md).

## Language and time zone

An app starts in the language and the time zone of anyOS: `axe` hands both over as `AXE_LOCALE`
and `AXE_TIMEZONE`, and Android sees them as `persist.sys.locale` and `persist.sys.timezone`. The
time zone decides about the country, German in Vienna is `de-AT`. A change in Settings reaches an
app at its next start. The questions and messages of `axe` itself use the texts in
`sysroot/System/translations`.
