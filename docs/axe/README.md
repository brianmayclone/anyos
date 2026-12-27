# AXE · Android Extension Experience

**Alpha testing · x86-64**

## Published versions

**No Android apps can be installed in the published versions of anyOS, from 0.5.6893 on.**
This concerns the ISO images and the updates. They do not contain the Android system
files, whose licenses have to be settled first. Earlier versions could install only a few
apps.

The game Orbit is included and does not need these files. The results for all other apps
below come from images with the Android system files, which a local build contains by default.

## Play Orbit

Run `axe play` in
Terminal. Click the orange planet to score. Bring the Store forward, then
select Orbit in the Dock to return to the game. Closing the window ends
the activity and its desktop host. The game works offline without LXE,
a Google account or an Android virtual machine.

[![Orbit over the anyOS App Store](../../assets/screenshots/anyos-axe-orbit.png)](../../assets/screenshots/anyos-axe-orbit.png)

## Compatibility

| Feature | Preview 1 |
|---|---|
| Bundled Orbit APK | Tested launch, moving frames, pointer input, score changes, focus, Dock restore and clean exit |
| [Optional C++ NDK sample](../../tests/axe/README.md) | Tested red, green and blue frames and clean exit with the original sample source and AXE app glue |
| Android 14 ART and Binder | AXE runs Android bytecode and selected framework services. The Binder test exchanges messages and read-only file descriptors between two processes. |
| Aegis 3.4.3 | The signed F-Droid build opens an empty interactive vault. Session data disappears on exit. |
| [2FAS Auth 6.1.0](2fas.md) | The upstream Android release supports onboarding, manual pairing with a synthetic account and an encrypted local test profile. |
| Unciv 5.0.6 | The signed F-Droid build runs offline with software graphics. Tested language selection, Quickstart, map and tutorial. Persistent saves were not tested. |
| Feudal Tactics 1.5.5 | Tested the F-Droid tutorial, recruitment, conquest and a turn against the AI. |
| Shattered Pixel Dungeon 4.0.3 | Tested the F-Droid introduction, warrior selection, movement and picking up a book. |
| Local APK | Open a signed APK in Finder to inspect and install it for your account. Apps that consist of several APKs come as one `.apks`, `.apkm` or `.xapk` file: AXE checks that all parts have the same publisher and version and installs those for this processor. Encrypted packages and separate data files (OBB) are not supported. The separate `axe inspect FILE.apk` command reads metadata only. While it works, the window shows what it does. After the installation the app starts. Opening the same file again only starts the app. A damaged or incomplete file, an app that needs a newer Android, or missing Android support is explained in the window. |
| Sound | Apps and games play sound through the anyOS mixer. Music goes on while the window is minimized and ends when it is closed. Equalizer, bass, reverb and loudness of an app work. Apps can record. anyOS asks at every recording, and the app hears silence until you allow it. Only the main process of an app can record. |
| Camera | Apps can show the camera of the computer, take photos and record video. anyOS asks each time an app turns the camera on, and shows that it is on. Only the main process of an app can use it. |
| Video | Apps show video that Android's software decoders play. |
| Network | Apps use the network connection of anyOS and are told when it changes. |
| Several processes | Apps can run activities and services in processes of their own, as the Godot editor and Firefox do. When such a process ends, the rest of the app stays open. Processes that an app declares as isolated, and the web pages that apps embed (WebView), see neither the app's data nor its other processes and have no network. 21 apps that contain WebView showed their start screen in anyOS, not all of them open a page there. The extra process of a page takes about 50 to 60 MB of memory (measured with three apps on Linux). |
| Start | The window shows the icon of an app until it has drawn something. A start that takes longer than 12 seconds says so. |
| Preparing apps | After you install or update an app, anyOS checks and unpacks its program code once in the background, and again after an update of anyOS that changes the Android system. The app starts without repeating this work. It can be opened before that is done. The result takes little space (0.4 MB for 2FAS Auth) and goes away with the app. If it is missing, damaged or does not fit, the app starts as before. Apps installed with an earlier version are prepared after you sign in. |
| Files | When an app asks for a file, or wants to save one, the anyOS file dialog opens. The app receives only the files that you choose, not their location. It may keep access to such a file, also after a restart. When it asks for a folder, it can read, change, create and delete everything in the folder that you choose, and nothing outside of it. It may keep this access until you uninstall it. System folders cannot be chosen. |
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

**Use synthetic accounts only.** Open the Android section in App Store to
download a package. AXE verifies the signed F-Droid catalog and its package
metadata. The 2FAS release has a separate upstream source and signer pin.
The [2FAS test guide](2fas.md) describes the limits of local storage.

Run `axe doctor` to check the installed components. The Android userspace
is prepared at boot. Launching a supported app starts its own process.
Android framework coverage is partial.

## Play the F-Droid games

In App Store, choose **Android**, search for **Unciv** and install the
supported F-Droid release. Open it from the Store or your Applications
folder. Select English, confirm with **Pick language** and choose
**Quickstart**. Click **Close** on the welcome tutorial to meet the
leader of your civilization.

For **Feudal Tactics**, choose **Play** and the tutorial. Select your
kingdom to recruit a peasant, then tap an adjacent tile to claim it.
For **Shattered Pixel Dungeon**, choose **Enter the Dungeon**, select
the first hero and press **Warrior**. Continue into the sewers. Tap the
red book to walk over and collect it.

**Closing the window discards the game and settings for all three games.** Even an in-game
save lasts only for this session. AXE runs the Android app locally with
a single software-rendered GLES 2 surface. Multiplayer and online
downloads have not been tested. Longer games have not been tested.

## F-Droid downloads

The Store retains verified F-Droid APKs in the current user's
`~/.axe-store/fdroid-cache`. The cache holds up to 24 packages and
128 MiB. Packages above 64 MiB are not kept. Removing an app can leave
its APK cached for reinstallation. This cache contains no account data. The separate 2FAS publisher release
uses its own pinned download.

On reinstall AXE requires a signed, unexpired index and checks the file
length, SHA-256 digest, APK signer and package identity again. Refresh
fetches the signed repository entry, downloads a changed index when needed
and drops superseded APKs from the cache. Use **Refresh** while online
if the cached index expires.

Run the [Aegis desktop test](../../tests/compat/store_axe.py) with
`--offline-reinstall` to install, remove, cold boot offline, reinstall
from the cache and open an empty vault in a disposable overlay.

## How a frame reaches the desktop

For NativeActivity games the kernel starts a dedicated AXE process
from the protected system tree.
It checks the bounds and permissions of the host ELF and the stored
x86-64 shared library inside the APK. The loader shares ELF and memory
management code with LXE. AXE uses a separate syscall allowlist for
standard streams, timing, memory and process operations. The linker can
read runtime files directly under `/system/bin` and `/system/lib64`.

The host calls `ANativeActivity_onCreate`. The game draws into an
`ANativeWindow` buffer and receives input through an `AInputQueue`.
The anyOS frontend presents frames in a compositor window and forwards
input and lifecycle events. The bundled fixture is unsigned. The loader
trusts the protected system image.

For supported Java and Kotlin apps, the host renders Android views on a
software canvas. Dedicated streams carry frames, desktop input and Android
text toasts. 2FAS uses two additional private streams for its test profile.

## Build and test

The default build includes the Android 14 runtime. The
[staging script](../../scripts/build_axe.py) uses pinned source archives
and host tools. Its first run needs Internet access, Python 3.11 or newer,
curl and debugfs. Runtime files and [notices](../../tests/axe/NOTICE.md)
are inventoried in `/System/axe/SHA256SUMS`. To omit the Android framework
while keeping the native game, configure with `-DANYOS_AXE_RUNTIME=OFF`.

On an x86-64 Linux build host with Clang, LLD, Python 3 and the x86-64
system headers, the normal build generates the activity and Orbit offline.
To build just the fixture, run `sh tests/axe/build.sh "$PWD/build/axe-runtime"`.
The optional `--aosp` argument downloads Android 14 headers for a second
build against upstream declarations.

The [desktop test](../../tests/compat/axe_guest.py) uses a 1024 × 768
anyOS desktop. Use `--colors` with the optional Colors APK to check the RGB cycle before starting Orbit. The optional bootstrap check requires the separate
[bootstrap fixture](../../tests/compat/axe/bootstrap.c) installed as
`/System/axe/system/bin/bootstrap`. The command `axe run NAME` starts
a trusted test executable in that directory.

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
