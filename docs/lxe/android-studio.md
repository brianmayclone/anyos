# Android Studio on LXE

This page records [compatibility testing for Android Studio](https://github.com/brianmayclone/anyos/issues/1962).
Use a private x86-64 guest. Android Studio, the SDK and the build cache
are separate downloads with their own terms. They are not included in anyOS.

## Tested build

The [official Linux archive](https://developer.android.com/studio) for
Android Studio Rabbit 3, 2026.2.3 Patch 1, contains build
`AI-262.10968.63.2623.17261753` and JetBrains Runtime
`25.0.4.1+-16960414-b635.79`. The archive was checked against SHA-256
`f2f7667e61226e0550d41f3382cd3da68774464b99146d5daa2e744bfda9cad9`.
The test machine used two virtual CPUs, 6 GiB RAM and the LXE image at
`56a54035ddea` with private kernel and X11 updates.

Extract the archive into the Linux root at `/opt/android-studio`,
preserving executable modes. The test guest installed these Debian
packages from the anyOS Terminal.

~~~sh
lxe apt install -y base-files libc-bin coreutils bash sed grep findutils debianutils unzip libstdc++6 zlib1g libasound2 ca-certificates fonts-dejavu-core fontconfig
lxe apt install -y libgtk-3-0 libxrender1 libxtst6 libxi6 libxss1 libxt6 libnss3 libgl1 libxkbcommon0 dbus-daemon libatk-bridge2.0-0
lxe ldconfig
lxe run --user /opt/android-studio/jbr/bin/java -version
lxe gui --user /opt/android-studio/bin/studio
~~~

## First launch

Start with a new Linux home and no existing Android SDK. The first
window asks whether to share IDE usage data. The test selected **Don't
send**. In the **Android Studio Setup Wizard**, choose **Standard** and
review the SDK location and requested packages. Read the license before
deciding whether to continue.

The December 2026 run requested a 2.59 GB download into
`$HOME/Android/Sdk`. The wizard confirmed installation of
Android Emulator 37.3.10, the Google Play x86-64 system image for API 37.0
revision 8, SDK Platform 37.0 revision 2, its sources, Build-Tools 36.0.0
and Platform-Tools 37.0.3. It reported the SDK was up to date and created
`Medium_Phone_API_37.0`. Starting that device remains unverified.

After **Finish**, open **New Project** and select **Phone and large
screens → Empty Activity**. With the defaults (Jetpack Compose, minimum
API 24), the IDE created and opened **My Application**. The first launch
warned that password storage would use memory because no native keychain
was available. Gradle sync and APK output require separate verification.

## Runtime checks

* The bundled JBR reports version 25.0.4.1. No replacement JDK is required
  for this test.
* AWT queries the mouse through XInput 1 before opening the first window.
  The [libXi test](../../tests/compat/linux_x11_xi2.c) now enumerates both
  legacy and XI2 devices. This resolved the crash in `getNumButtons`.
* The LXE kernel delivers caught [invalid instruction faults](kernel-extensions.md)
  to the Linux signal handler. This allows JIT runtimes to inspect the
  interrupted instruction and resume through their normal return path.
* The [Java runtime probe](../../tests/compat/java_runtime.java) confirms
  the default TLS context initializes with the original JBR files.
  Mapping native anyOS file permissions into Linux mode bits fixed the
  discrepancy between directory listings and `Files.isReadable`.
* A separate Linux home tested the Android command-line tools 24.0.
  Android CLI 1.1.17205650 installed Platform-Tools 37.0.3. Running
  `adb version` printed 1.0.41 and build 37.0.3-16887417. This test did
  not connect a phone or preconfigure the SDK used by the GUI.
