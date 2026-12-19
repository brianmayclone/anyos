# AXE · Android Extension Experience

**Experimental · x86-64**

## Play Orbit

Open **App Store → Discover → Orbit · AXE test** or run `axe play` in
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
| [Optional Android 14 Bionic probe](../../tests/axe/README.md#android-14-bionic-probe) | The upstream dynamic linker starts a C program using Android libc in an isolated test image. |
| Android 14 ART and Binder | The test image executes Java bytecode and exchanges Binder messages and read-only file descriptors between two processes. |
| Aegis 3.4.3 | In the private test image, the original APK reaches `Application.onCreate`. Its OTP implementation passes a public test vector and its vault round-trips an encrypted synthetic entry in RAM. |
| Local APK | **AXE · Inspect APK** or `axe inspect FILE.apk` reads metadata only. Signatures remain unverified. |
| Other Android apps | Installation, updates, Java/Kotlin activities, Android authenticators and Play services are unavailable. |

**Aegis is not ready for personal accounts.** The automated probe exercises
startup without an interactive activity. Its 2 MiB private data volume
disappears on process exit. No authenticator accounts can be retained.

The Store shows the game when the system image includes the activity host
and Orbit APK. Run `axe doctor` to check runtime components. The preview
does not include a full Android framework, so some checks will report
missing components even when Orbit runs.

## How a frame reaches the desktop

The kernel starts a dedicated AXE process from the protected system tree.
It checks the bounds and permissions of the host ELF and the stored
x86-64 shared library inside the APK. The loader shares ELF and memory
management code with LXE. AXE uses a separate syscall allowlist for
standard streams, timing, memory and process operations. The linker can
read runtime files directly under `/system/bin` and `/system/lib64`.

The host calls `ANativeActivity_onCreate`. The game draws into an
`ANativeWindow` buffer and receives input through an `AInputQueue`.
The anyOS frontend presents frames in a compositor window and forwards
input and lifecycle events. The bundled fixture is unsigned. The loader
trusts the protected system image. External APKs must remain outside
that trust boundary.

## Build and test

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
Remaining work includes interactive Android activities, broader runtime and
Binder coverage, persistent per-app storage and permissions,
signer verification and Store package management.
