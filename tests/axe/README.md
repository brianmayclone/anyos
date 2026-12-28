# AXE fixture tests

On x86-64 Linux, use a scratch directory outside the repository. The default
build needs Clang, LLD, Python 3 and the system C headers. It runs offline.

```sh
out=$(mktemp -d)
tests/axe/build.sh "$out"
python3 tests/axe/test_orbit.py "$out/orbit"
cargo test -p libaxe
```

The host test sends binary events to the statically linked Orbit fixture.
The anyOS test uses the separate activity executable and the library inside
Orbit.apk. Run `axe play`, tap the moving planet to light a score indicator,
switch focus away and back to verify pause and resume, then close the window.

## Standard x86-64 image

Linux x86-64 builds stage the Android 14 userspace automatically alongside
Orbit. This experimental compatibility layer supports only selected
profiles. It does not boot an Android OS or include third-party apps.
See [NOTICE.md](NOTICE.md) for the source and license inventory.
Use a clean build directory and disable the optional framework with
`-DANYOS_AXE_RUNTIME=OFF` for NativeActivity-only development.

Python 3.11+, debugfs, curl, clang, LLD and system C headers are required.
The first build fetches hash-pinned archives into
`$HOME/.cache/anyos/axe`. Set `ANYOS_AXE_CACHE` to change this directory.
Allow 1 GiB for downloads, 2.5 GiB temporary build space and 205 MiB
in the image. An existing JDK 21 can be selected using `JAVA_HOME`.
Otherwise the build downloads a pinned Linux x64 OpenJDK toolchain.
After populating the cache, use `ANYOS_AXE_OFFLINE=1` for a network-free
rebuild. Corrupt or incomplete input archives abort staging.

```sh
python3 tests/axe/test_release.py build/sysroot/System/axe
```

This checks the reviewed file inventory, digests and compressed notices
and rejects diagnostic packages. At boot, `axe prepare` reads only small
headers. Run `axe doctor` and `axe java` to test headers and a real ART
Java call, then install Aegis from the Store. An empty temporary vault
is expected. User data is discarded when closing the window.

The remaining sections describe private test workloads. Do not mix their
application fixtures or diagnostic executables into the release image.

## Independent C++ example

`tests/axe/build-sample.sh "$out"` downloads the AOSP 14 API headers and the
[pinned Android NDK Native Activity sample](https://github.com/android/ndk-samples/blob/abb0d8ef36a5ee1be5cebc67025678f42970c393/native-activity/app/src/main/cpp/main.cpp)
into scratch. It checks the source digest and builds the unmodified Apache-2.0
C++ source using Clang, host libstdc++ headers and AXE's single-threaded glue.
It requires curl, base64, sha256sum, g++ and clang++ in addition to the tools
above. Keep the optional output outside the source tree.

For a private anyOS test overlay, add `$out/Colors.apk` at
`/System/axe/system/app/Colors/Colors.apk` and use the matching `activity` and
`axe` builds. Run `axe sample`. The app cycles red, green and blue. Closing
the native window should return both processes with status 0.

These unsigned system fixtures are built from source for testing. The loader
accepts one native x86-64 library, the SysV symbol hash and PLT relocations.
The runtime supports one surface, one pending frame callback, a blocking
poll, and a narrow clock adapter for this C++ toolchain. Formatted error
messages and logcat are unavailable. This test does not cover an Android
framework, Bionic, ART, package signing or general APK installation.

## Android 14 Bionic probe

On x86-64 Linux, run `tests/axe/bionic.sh "$out"` in a fresh scratch
directory. This optional test needs curl, base64, sha256sum, unzip and
debugfs in addition to the base toolchain. The script checks the AOSP
runtime archive digest, extracts the original dynamic linker and shared
libraries, builds a small C executable and runs a host check.

Add the contents of `$out/system/` under `/System/axe/system/` in a
private anyOS test overlay. Run `axe linker` for the Android linker help
and `axe bionic` for the dynamic executable. Expect `AXE_BIONIC_OK pid=`
followed by a positive process ID. The probe exercises Bionic allocation,
formatting, string length, process ID, standard output and deallocation.
The minimal test image lacks the generated linker configuration and can
emit a warning before the marker.

Use `--bionic` with [the guest test](../compat/axe_guest.py) to run both
commands before the window tests. The standard image omits the private
Bionic probe. Orbit and Colors use the small AXE activity host.

## AXE Binder probe

After building the Bionic probe on x86-64 Linux, run
`tests/axe/build-binder.sh "$out"` with the same absolute scratch path.
The build needs Linux UAPI headers including `linux/android/binder.h`.
Include both additional executables in the same private overlay. Run
`axe binder` or add `--binder` to the guest test for two consecutive runs.

Two separate Bionic processes use Binder protocol 8 on `/dev/binder`.
The server receives an open read-only runtime file, checks its ELF magic
and replies with the kernel-supplied caller PID. A one-way call ends the
server. The client checks and acknowledges its death notification. Tests
also reject bad offsets, transferring stdout, double frees, duplicate
managers, writable mappings and reads from empty nonblocking endpoints.

This subset has one context manager per effective UID, handle zero only,
one pending transaction per endpoint, one active mapped parcel at a time
and up to one runtime file per parcel. It lacks general object handles,
worker pools, nested calls and the Android service manager.

## Android 14 ART and libcore probes

Run `python3 tests/axe/art.py /path/to/x86_64-34_r04.zip "$out"` after
the Bionic preparation step. This optional helper requires Python 3.11+,
the [Android SDK x86-64 API 34 revision 4 archive](https://dl.google.com/android/repository/sys-img/android/x86_64-34_r04.zip)
and roughly 2 GiB of temporary space. It checks the SDK archive against
the repository checksum, reads the ext4 image and APEX packages with
debugfs and fetches hash-pinned platform libraries from AOSP. It never
boots the Android image. Use only a private test overlay, adding the
contents of `$out/system` and `$out/linkerconfig` at the corresponding
paths under `/System/axe`. Keep the extracted runtime out of git.

Use `axe dex` to verify the DEX checksum of the Android core library and
`axe art` to load the ART launcher and print its supported flags. The
guest test accepts `--art` to perform both checks. A checksum pass tests
DEX parsing and does not verify a package signature. ART help does not
exercise Java execution, Android framework services or app launch.

The helper also builds a JNI invocation probe using the Android JNI
header and the Bionic toolchain. Run `axe java` to initialize ART with
a 48 MiB test heap in interpreter mode, the six core JARs and ICU data.
The probe looks up `java.lang.Integer`, calls `parseInt("699")`, checks for
exceptions and requires the return value 699 before printing
`AXE_JAVA_OK Integer.parseInt=699`. The process then calls `_exit`. This
tests process-group cleanup, not a graceful JNI DestroyJavaVM shutdown.
The `--art` test includes two consecutive Java runs. The minimal runtime
does not include a compiled boot image and logs its fallback to loading
DEX from the JARs directly. It still lacks the Android app framework,
activity services and a general-purpose application sandbox.

## Optional Aegis APK probe

For this optional step, provide `javac` and Android SDK `d8` on PATH.
Pass `--aegis /path/to/aegis-v3.4.3.apk` to `art.py`. The helper checks
the whole-file SHA-256 against the [official release](https://github.com/beemdevelopment/Aegis/releases/tag/v3.4.3)
before staging the APK. This pin only covers that version. It is not a
general APK signature verifier. Use the resulting files only in a private
test overlay. The guest trusts the system image.

Run `axe aegis` in the guest or add `--aegis` to the guest test. The probe
loads the Android framework and Conscrypt, checks an `android.net.Uri`
without credentials, then uses a separate `PathClassLoader` for the
original APK. It calls Aegis's `TotpInfo.getOtp(long)` with a public
[RFC 6238 test vector](https://www.rfc-editor.org/rfc/rfc6238.html#appendix-B)
at 59 seconds and checks the six-digit result in memory. It accepts no
user input and writes no secrets. Expect `AXE_AEGIS_TOTP_OK RFC6238`.

The probe creates a synthetic VaultEntry and fresh, in-memory
VaultFileCredentials. It encrypts a one-entry version 3 database using Aegis's VaultFile
API, serializes and reads it back, decrypts and compares the resulting
entry. Expect `AXE_AEGIS_VAULT_OK encrypted roundtrip`. The test uses a
fresh key and a single synthetic entry. The ciphertext passes through a
temporary file on a private RAM volume before it is read back. Its key
stays in memory. The test does not exercise password unlock, persistent
storage or export.

The probe prepares an Android main Looper and constructs the actual
AegisApplication and MainActivity classes. The JNI support in
`framework.h` provides queue polling/wakeup via private futexes, the
monotonic clock, Android logging and selected read-only SDK properties.
It supports at most 32 queues per probe process and rejects descriptor
event registration. The two `AXE_APP_CONSTRUCTOR_OK` markers confirm
constructor completion.

The same command exercises a local NDK Binder instance, checks the
create and destroy callbacks and ping, then constructs Android's
ActivityThread. Expect `AXE_BINDER_NDK_OK` and `AXE_ACTIVITY_THREAD_OK`.
The probe uses its own local holder for android.os.Binder. Its finalizer
releases the native reference. It cannot dispatch Java transactions or
coexist with libandroid_runtime's Binder JNI registration. Use
`axe binder` for the separate interprocess Binder driver test.

The resource probe uses two system libraries from that SDK. It verifies
their digests and the digest of framework-res.apk when staging. Its JNI
adapter uses private Android 14 x86_64 C++ symbols and object layouts,
so a different SDK needs a separate ABI check.

The Java ApkAssets and StringBlock implementations read Aegis's original
resource table. The test resolves the name and main layout, checks their
IDs in both directions and checks the actual strings `Aegis` and
`res/v9.xml`. It also creates a native theme and releases it through
NativeAllocationRegistry. Resources.getSystem() then loads the framework
package and applies Android's resource configuration. Expect
`AXE_RESOURCES_OK`, `AXE_SYSTEM_ASSETS_OK` and `AXE_SYSTEM_RESOURCES_OK`.

The test supports one framework package load, two Aegis loads (the
standalone table test and the application), unstyled strings and four
asset managers. It does not inflate the main layout.
The helper also stages 21 client JARs from SDK
modules for Android's SystemServiceRegistry.

The test builds LocalRegistry.java from source and loads its DEX using
Android's InMemoryDexClassLoader. An android.os.Binder endpoint exposes
a local IServiceManager. The test verifies an absent name, registers a
service through Java ServiceManager and checks binder identity on lookup.
Unsupported operations raise exceptions. The registry has a 16-service
limit and only handles local objects in this test process. It does not
publish services across processes or emulate a display server.
`AXE_SERVICE_MANAGER_OK` confirms the lookup test. `AXE_CONTEXT_OK system`
confirms that two ActivityThread.getSystemContext calls returned the same
real system context.

The separate application probe seeds ApplicationInfo from the pinned
release, gives LoadedApk the same PathClassLoader and creates an Android
ContextImpl. It calls Application.attach on AegisApplication, verifies
getApplicationContext identity and checks the title via getString.
The local ActivityManager endpoint denies Android permission requests
including STATUS_BAR_SERVICE, even when the guest runs under UID 0.
The NDK provides the Binder calling identity. Expect `AXE_APP_CONTEXT_OK`,
`AXE_APP_ATTACHED` and `AXE_APP_TITLE_OK`.

The AXE process owns a private, non-executable tmpfs with 128 nodes and
a 2 MiB data quota. Only the test package subtree is exposed. There is
no backing directory on the system disk. The last process reference
releases it. The guest test launches twice and checks for a fresh profile
each time. The local user service reports the synthetic user available
only after the encrypted profile file becomes readable. This does not
represent device authentication or a persistent Android user profile.

After the encrypted roundtrip the test invokes the original
AegisApplication.onCreate. It verifies registration of the private
screen-off receiver and the dynamic shortcut in the local Binder
services. Expect `AXE_PROFILE_OK private RAM`, `AXE_APP_ONCREATE_OK`
and `AXE_APP_RECEIVER_SHORTCUT_OK`. The test does not deliver system
broadcasts or export a launcher shortcut. The Android cache inode
attribute remains unsupported, so the framework logs a setxattr warning.

The probe then creates a dedicated Activity context and a launcher
Intent for the pinned MainActivity. It calls Android 14 Activity.attach
and verifies that Activity.getWindow returns a PhoneWindow whose
callback is the same MainActivity. Expect `AXE_ACTIVITY_CONTEXT_OK` and
`AXE_ACTIVITY_ATTACH_OK`. The local package service supplies metadata for
this package and its four services. The profile advertises no optional
device features. A read-only local settings provider leaves values unset
so framework callers can use their defaults. Theme lookups and rebasing
use the SDK resource tables. The probe applies the manifest theme via Activity.setTheme.
The local task controller verifies the calling token and records the
Android task description. A fully opaque primary color is required
for `AXE_ACTIVITY_THEME_OK`. The resource adapter resolves theme, XML and
default attributes used by the pinned layout.

The Activity's Resources.getLayout opens the binary XML for activity_main.
The local loader reads at most 256 KiB from one resource entry in the two
pinned APKs. SDK libandroidfw owns the binary XML tree and parsers. The
primitive XmlBlock queries use Android 14's CriticalNative calling
convention. This test permits up to 128 trees and 128 parsers per launch.
It checks all eight elements, including the CoordinatorLayout root, the
MaterialToolbar and the fragment, through Android's XmlResourceParser.
Expect `AXE_LAYOUT_XML_OK`. Parsing does not instantiate the views.

The Aegis option also stages the Android 14 SDK graphics and runtime
libraries listed in `hwui.sha256`. Each shared library is checked at
extraction. The set includes the SDK builds of Binder and libcutils to
match private platform symbols. Only the pinned probe uses this runtime.
No graphics driver or external Android process is required.

Bionic reads the 100 Hz process accounting rate from AT_CLKTCK. Its
linker publishes CFI shadow updates with fixed, equally sized remaps of
already resident, private, read-only anonymous pages. AXE supports 1 to 16
pages per move. The Binder fixture verifies the clock rate, a successful
move, and rejection of writable sources, resize and Binder buffer moves.
The separate Bionic exit-handler array uses MAYMOVE growth with a 64 KiB limit.
This only accepts private writable anonymous regions. Checks cover preservation of old bytes and a zero-filled tail.

`AXE_HWUI_REGISTER_OK` confirms registration of the SDK's graphics,
reference-count and input natives. `AXE_CANVAS_OK` requires all 64 pixels
of an Android software Canvas test to match the expected rectangle and
transparent border. `AXE_INPUT_EVENTS_OK` checks MotionEvent coordinates,
action, timestamp and a KeyEvent for Enter.

The fixed Android software display exposes one mode at 360 by 640
logical pixels and 160 dpi. The probe checks the values through
Activity.getDisplay and Display.getRealMetrics before reporting
`AXE_DISPLAY_OK 360x640 160dpi`. The local window service has no
navigation bar, hardware overlays or SurfaceFlinger buffer queue.

`AXE_DRAWABLE_OK` verifies that the Activity can load the release APK's
AppCompat vector test drawable, resolve its XML attributes and framework
color reference, draw it onto an Android Bitmap and read back a white
pixel and a transparent corner. These checks do not start a system
compositor or attach an Android View hierarchy to the host window.

### Optional Android window

The Aegis overlay includes six pinned SDK fonts and a restricted Latin
font configuration. Expect `AXE_FONTS_OK`, `AXE_ACTIVITY_CREATE_OK`,
`AXE_DECOR_OK` and `AXE_FRAME_OK` after Instrumentation calls the
original MainActivity.onCreate, measures its DecorView and draws it into
a 360 × 640 ARGB_8888 Bitmap. The software Canvas uses timer-based
Choreographer scheduling with hardware vsync disabled.

Use `axe aegis window` on this private overlay to display the same
content in anyUI. The kernel launches the fixed probe with two anonymous
pipes. Input arrives on FD 0 in the 12-byte format used by the native
samples. FD 3 returns one RGBA8888 image per request. Diagnostics
remain on stdout and stderr. The client centers the surface on resize
and maps pointer coordinates back to Android pixels.

Check the RFC 6238 test card and moving progress bar, switch to Terminal, restore from the shield
icon in the Dock, click the plus button and close the window. Focus and
touch dispatch report `AXE_WINDOW_EVENT_OK` when consumed. Closing calls
onPause, onStop and onDestroy before reporting `AXE_WINDOW_CLOSED`.

In window mode the application loads the encrypted synthetic database
through VaultManager.loadFrom before Instrumentation calls onStart and
onResume. Expect `AXE_WINDOW_REPOSITORY_OK`, `AXE_WINDOW_STARTED`
and `AXE_WINDOW_RESUMED`. The real application draws the account card
and computes the current code. Only use this disposable test profile.
No password enrollment, durable key, screen lock or personal secrets.

The host polls for software frames at up to 10 Hz while focused.
Each tick drains up to 128 main Looper messages through an asynchronous
marker and supplies a monotonic timeline to pending Choreographer work.
The detached DecorView has no ViewRootImpl drawing clock. This profile
requests reduced motion and ends pending RecyclerView item animations
through AndroidX. Full window attachment and the plus menu remain open.
`tests/compat/axe_guest.py --aegis-window` checks the account, moving
timer, touch dispatch, Dock restoration and clean shutdown.

`axe window-check` verifies that the kernel rejects malformed package IDs
and that the staged `/system/bin/axe-runtime` rejects unregistered IDs
before creating a VM. The kernel passes the validated package to the
fixed system launcher. Release profiles are listed in `axe-profiles`.
The launcher never uses a supplied path as a class or native library
location. Android data directories are per-process RAM volumes, with
package ID syntax checks and no cross-directory rename.

### Android text toasts

Run `axe aegis toast` or `tests/compat/axe_guest.py --aegis-toast` on
the Aegis overlay. This opt-in fixture calls Android 14
`Toast.makeText(activity, text, Toast.LENGTH_LONG).show()` inside ART.
The app profile supplies a local INotificationManager.enqueueTextToast
endpoint. It forwards one bounded text record via a third anonymous
pipe (FD 4) to the window owner, separately from pixels and log output.
The host supplies the title and sends the body via show_notification to
notifyd. Expect the Android text toast at the top right, then automatic
dismissal and clean window shutdown.

Only foreground text, up to 128 UTF-8 bytes and one pending record at a
time, is supported. There is no custom view, cancellation callback or
NotificationManager.notify. The synthetic profile still denies
POST_NOTIFICATIONS. Use only non-sensitive synthetic text. The desktop
notification service can retain history.

### Additional upstream release probes

Pass `--apps DIRECTORY` alongside `--aegis` to `art.py`. Supply any
subset of the following original release assets under the local names
shown. The helper validates each whole-file hash before staging it.
Third-party APKs stay in private scratch storage.

| Local file | Official release | Guest command |
| --- | --- | --- |
| Unciv.apk | [Unciv 5.0.6](https://f-droid.org/packages/com.unciv.app/) | `axe check-app com.unciv.app` |
| TwoFas.apk | [2FAS 6.1.0](https://github.com/twofas/2fas-android/releases/tag/6.1.0) | `axe check-app com.twofasapp` |
| FossifyCalculator.apk | [Calculator 1.4.0](https://github.com/FossifyOrg/Calculator/releases/tag/1.4.0) | `axe check-app org.fossify.math` |
| K9Mail.apk | [K-9 Mail 26.1](https://github.com/thunderbird/thunderbird-android/releases/tag/K9MAIL_26_1) | `axe check-app com.fsck.k9` |
| NewPipe.apk | [NewPipe 0.29.3](https://github.com/TeamNewPipe/NewPipe/releases/tag/v0.29.3) | `axe check-app org.schabi.newpipe` |

Each invocation creates a separate ART process and application class
loader. Expect two `AXE_APP_CONSTRUCTOR_OK` markers, then
`AXE_APP_CONSTRUCTORS_OK` and exit 0. The activity alias in Calculator
resolves to SplashActivity. These tests stop before Application.attach
and onCreate. A constructor result alone does not establish a working
UI, Google Play independence, account support or network access.

### Free app catalogs

`libs/libaxe/src/source.rs` lists the sources: F-Droid, IzzyOnDroid, Guardian
Project, KDE and Molly. All use the
[F-Droid format](https://f-droid.org/en/docs/All_our_APIs/). The certificate
that signs a catalog is pinned there. Before adding a source, compare its
certificate with the page of the project, not only with the downloaded file.

A catalog counts only with a valid signature of the pinned certificate over
entry.jar and with the digest named there. An older catalog than the stored one
is refused. An app comes from the first source that has it, but an installed app
is only updated by its own publisher. If a source cannot be reached, its last
verified catalog stays in use. Keep all test downloads outside the checkout.

Run the offline host test with a matching snapshot of one source and, if
wanted, one of its packages. It tries the keys of the other sources, changes
every byte of the signed file and checks the package with a wrong identity.

```sh
sh tests/axe/test_fdroid.sh izzy "$out/entry.jar" "$out/index-v2.json"
sh tests/axe/test_fdroid.sh fdroid "$out/entry.jar" "$out/index-v2.json" \
    com.beemdevelopment.aegis "$out/com.beemdevelopment.aegis_82.apk"
```

In an online guest run

```sh
axe catalog
axe install com.beemdevelopment.aegis
axe open com.beemdevelopment.aegis
# Close the application before removing it.
axe remove com.beemdevelopment.aegis
```

The account owns its repository under `.axe-store` in its configured home.
Root uses `/System/axe/store`. The Store reads atomically replaced catalog.tsv
and icons.tsv. Run `axe catalog-cache` to recheck cached metadata offline.
Listed are apps for Android 14 or earlier that support x86-64 or contain no
native libraries. An app installed this way runs in the general runtime and
keeps its data in the account.

The older fixed profile, used only without the general runtime:
Expect `AXE_EMPTY_VAULT_OK` and an empty Aegis window. The Store profile
uses a new encrypted RAM vault for each launch. The synthetic account
belongs to the separate `axe aegis` diagnostic. Real credentials, persistent
storage, enrollment dialogs and production authentication remain unsupported.

### F-Droid game profiles

On the clean English desktop with networking and AXE enabled, run

```sh
python3 tests/compat/store_unciv.py --image build/common-base/clean/anyos-uefi.img --output build/unciv-test
python3 tests/compat/store_unciv.py --image build/common-base/clean/anyos-uefi.img --output build/feudal-test --game feudal
python3 tests/compat/store_unciv.py --image build/common-base/clean/anyos-uefi.img --output build/shattered-test --game shattered
```

The standard user fetches Unciv 5.0.6 through App Store. The test checks
the verified APK, EGL context and first swap, image changes after input,
and activity shutdown. Inspect the screenshots for the language highlight,
main menu, Quickstart map and welcome tutorial. The test needs the pinned
release in the signed live catalog. It never bundles a game APK.

For Feudal Tactics 1.5.5 inspect the tutorial island, coin balance after
recruitment, occupied territory and next turn. For Shattered Pixel Dungeon
4.0.3 check the introduction, character selection, Warrior button, sewers
text and first playable room. The dungeon layout varies. Manually click the
red book and confirm the pickup message. Text requires both a valid
matrix product and GLES client-side vertex arrays. A frame change alone
cannot distinguish an animation from a successful click.

The CLI extracts the pinned x86-64 libgdx.so and, where required, the
FreeType library from each authenticated APK. The kernel checks and
snapshots the APK and libraries independently. After verifying the signed
catalog and APK with test_fdroid.sh, audit the corresponding release with
`python3 tests/axe/game_slots.py PACKAGE APK`.
AXE reports unavailable MediaPlayer playback synchronously so apps
can handle that exception without waiting for AudioFlinger.
Android's GLSurfaceView renders through a single software GLES 2 context in the
runtime process. The AXE renderer uses Bionic allocation, a single thread
and interpreted shaders. Games are session-only. The Android audio service
tracks player lifecycle without playback. Background network requests may
report unsupported operations. Do not rely on multiplayer or durable saves.

### Original 2FAS package

The separate [2FAS Auth 6.1.0 release](https://github.com/twofas/2fas-android/releases/tag/6.1.0)
uses an independent download URL, byte count, SHA-256 and signing certificate
pinned in AXE. The last field of its row is `upstream`. It has no icon.
Only the package install and removal paths are enabled.

```sh
# Host verification of a separately acquired original release
sh tests/axe/test_fdroid.sh --upstream "$out/TwoFas-6.1.0-41.apk"

# Guest, after axe catalog
axe install com.twofasapp
axe remove com.twofasapp
```

### Private Android data volume test

After running `tests/axe/bionic.sh` into a disposable directory, compile
the guest-only probe with matching x86-64 ABI headers. Never run this probe
on the host. Include it as `/System/axe/system/bin/bionic-probe` in a
private test overlay alongside the extracted Bionic files.

```sh
clang --target=x86_64-linux-android34 -D_GNU_SOURCE -isystem /usr/include/x86_64-linux-gnu \
  -fPIE -pie -nostdlib -ffreestanding -fno-stack-protector -fuse-ld=lld -O2 \
  -Wl,-e,_start,--dynamic-linker=/system/bin/linker64 -L"$out/system/lib64" \
  tests/axe/profile-data.c -lc -o "$out/system/bin/bionic-probe"
```

Run `axe bionic` in this guest. Expect `AXE_DATA_OK private locks shared pages noexec`.
The AXE data volume is volatile and limited to 8 MiB and 256 nodes per process.
The probe checks independent opens, atomic exclusive creation, canonical
paths, quota reporting, range locks, shared writes through separate mappings,
lifetime after unlink and rejection of executable mappings. AXE maps classic
record locks onto open-description locks. These compete on independent opens
within one process and last until that description closes.

## ARM64 translators

`scripts/build_a64.py OUT` builds the library. `arm64/check.sh` tests it,
with QEMU as the reference; its first lines name the arguments. `SEED` and
`COUNT` choose other and more random instructions. `arm64/cache.py` is part of
it and tests the file with kept translations. `arm64/compare.py` runs one
benchmark on x86-64 and ARM64, compares the times and stops at a wrong result.

## Bridge for ARM64 libraries

`bridge/guest.cpp` is built for ARM64, `bridge/host.cpp` for x86-64 Android.
The host program loads `libaxebridge.so` like ART does, then the guest
library. Run it inside an unpacked Android tree:
`host guest.so [GROUP]`. It checks variable arguments, files, callbacks,
threads, `setjmp`, rounding modes, changed code, signals and `dlopen`, and
measures both directions of a call. Entries for native callers have to lie in a loaded
library, or libraries of Android refuse to call them.

Build `guest.cpp` a second time with `-DRUNTIME` and the same file name in another
folder. It then counts as a library of Go and answers faults itself.

`bridge/program.cpp` is an ARM64 program. `axe-arm64 PROGRAM PROGRAM PROGRAM`, with
`libaxe.so` preloaded, starts it, and it starts itself through `execve`, `execv`, `execvp`,
`posix_spawn` and `posix_spawnp`. Then it forks 400 times while three threads create
and run new code at places in memory that change hands. It ends with `all ok`.

## Textures of phones

`unpack_textures.sh MESA GENERATED` lets the shaders of `runtime/venus` unpack random blocks
of ETC2, EAC and ASTC and compares every texel with Mesa's own decoders. It needs the patched
source of Mesa and its build folder, runs on the processor and ends with `PASS`.

## Display that stays on

`awake` keeps the display on like a player of films, a tap pauses it. Start QEMU with the
table [panel.asl](../power/panel.asl) and `-device isa-debugcon,iobase=0x402`, which writes `d`
when the display goes dark. Choose one minute in **Settings**, **Power**. While the app plays
in front, the display stays on. It goes dark a minute after pausing, minimizing, locking the
computer, closing the app and `killall axe`.

The key W holds a wake lock that is never given back, like a download that hangs. For this
part also load [battery.asl](../power/battery.asl), choose one minute for the display and for
sleep on battery, and build `axe` with a shorter `LONGEST_MS` in `src/session/awake.rs`, for
example three minutes. Pause, then press W: the display goes dark after a minute, the computer
sleeps one minute after the limit and not before. Without the app it sleeps after one minute.

## Windows of the shared services

`partner` is a small app that opens windows of microG and shows what comes back.
It needs no account. Build it like the other test apps and sign it: the services
refuse a package without a signature. Expected: **Settings** opens in a window of
its own, and closing that window gives `result 2 0`. **Again and again** ends
with a fourth `result 4 0` and no window left. **Not for apps** is refused.

Accounts are tested without network and only with invented names. The services
keep them in `axe-accounts.json` in their data folder, for example
`[{"name":"test@example.invalid","type":"com.google","password":"invented"}]`.
Expected: **Which accounts?** names none before the choice. After **Choose an
account** it names only the chosen one and says that it keeps its password. The
app lists the right `ACCOUNT_MANAGER`, which must not help: the log says
`bound false` or `the keeper refuses`, never `FAILED`. **Add account** opens the
sign-in page. Its **Cancel** leads back to the choice, or without any account to
`result 1 0`.

**Messages** asks for push messages, which always ends with an error without
network. What counts is the log of the services: `AXE_CREATOR
org.anyos.test.partner`. **Messages for nobody** passes a request that no app
made: `AXE_CREATOR null`, and microG refuses it. Both lines only come after the
question was answered with **Allow**.

**Choose in Android's list** opens the list that belongs to Android itself, with the same result. Without the services
it gives `result 6 0`.

The question comes once for each app. After **Don't Allow** the app gets an error,
also the next time, without a question. If you close the window instead, anyOS asks
again next time.

**Message to itself** needs a network and registers the test machine at Google with
a new device number, without an account. Use a throw-away machine. The app then
sends an empty web push to its own address. Expected on the first try: `registered`,
maybe `refused 410` for some seconds, `sent 201`, and at last
`push com.google.android.c2dm.intent.RECEIVE`.

Then open and close another app that uses the services and has a long package
description, such as 2FAS, and send a message again. It must arrive, too: answers
of more than 16 KiB between processes once got lost there, and the services hung.

For a message to the closed app, the app leaves two lines in its private file
`later.txt`: the address and the authorization, valid for one hour. Close the app and send
an empty `POST` to `https://fcm.googleapis.com/fcm/send/` and the address, with the headers
`TTL: 600`, `Urgency: high` and `Authorization`. Expected: `AXE_WAKE org.anyos.test.partner`,
a notification with the name of the app, no window, and `AXE_WAKE_ENDED` about 15
seconds later. The app also tries to open its window, which must not work. Open the app
while it still runs this way: its window appears as usual. The same after restarting
anyOS and signing in, without opening any Android app. After `axe messages off` no
message arrives, and `axe messages on` brings them back.

**Three notifications** shows three banners on top of each other. A click on one of
them brings the window to the front, and the app says `clicked` with the text of exactly
that one. Check it with the display at 100 and 200 %. Banners that run out or belong to
other programs do nothing, nor does the close sign of a banner. A click on the
notification of the closed app opens the app with `clicked It came through the
internet`, while it still runs without a window.

## Isolated processes

`isolate.cpp` builds the view of an app, starts an isolated process in it and tries to
get out: files, other processes, signals, memory, descriptors, mounts, network and the
graphics card. Build it with `g++ -std=c++20 -O2 -static tests/axe/isolate.cpp` and start it as a normal user, in
anyOS with `lxe run`. It ends with `all ok`. Systems that forbid user namespaces, such as
Ubuntu by default, cannot run it.

## Files and folders of the user

`folders/` is a small app. Package `Main.java` with its manifest and sign it with any
key. At the first start choose an empty folder: the app creates, writes, renames, reads and
deletes in it and tries to leave it. Start it again: it still has the folder, gives it
back, then saves one file and opens the same one. The window shows whether all checks passed.

## Media collection

`media/` is a small app too. Build `paths.c` as `lib/ABI/libpaths.so`, once for x86-64 and
once for ARM64, and package it with `Main.java`. It saves, finds, renames and deletes a
picture, announces a file and then looks for music of the user. With songs in the home
folder and permission given, it also reads one by address, by path and from native code, and
checks that it cannot change or delete it. The window shows `Passed`, the log ends with
`MEDIA_TEST failures=0`.

## Drag and drop

`drag/` has a red and a green field. Drag the red one onto the green one, then across it and
beside it. The green field says `Passed 1`, then `Passed 2`. The log shows the events after
`DRAG_TEST`.

`share/` shares one file without an extension, two files, or a text, and removes the files as soon as
it is active again. The dialog must suggest `letter.txt`, `first.txt` and `second.txt`, each saved file
has 3145735 bytes, and refusing the first of two files must not show a second dialog.

## Layers and shaders

`layers/` draws a recorded layer and a shader straight into its window, reads the window back
with `PixelCopy` and draws into a surface with the graphics driver. The log must end with
`LAYER_TEST_OK`. Without `Layers.java`, `screens.cpp` and `copies.cpp` the app ends at its first
picture.

## The page in front

`front/` opens a second page and closes it again. `onTopResumedActivityChanged` has to arrive in the
order of Android, also right after the start. The log must end with `FRONT_TEST_OK`. Some apps stay
empty until this message comes.

## Language and look of an app

`look/` chooses German on its first page and the dark look on the second. Both pages have to start
anew with it, also the one behind. The log ends with `LOOK_TEST_OK`. The next start must say
`LOOK_TEST_KEPT`, after which the app goes back to what the system says.

## Sound effects

`effects/` plays a quiet tone and measures the output. The equalizer has to lower it by more than
8 dB, switching it off has to bring it back, and the loudness enhancer has to raise it by about
10 dB. The log ends with `EFFECTS_TEST_OK`.

## Names of the Internet

`names.cpp` lets eight threads ask for the same name at once, 300 times. Android's C library then uses memory that
it has already given back. The replacement in `bin/axe/runtime/native/names.cpp` lets one thread ask at a time. Build
the test with the NDK and run it in the unpacked Android tree with `libaxe.so` preloaded, as its first lines
describe. It ends with `NAMES_OK`, without the library with a fault.

## Apps that behave badly

- `insist/` asks for a permission after every refusal, forever. The log says after five seconds how
  often it asked: about a dozen times is `INSIST_TEST_OK`, without the brake it is more than 40000.
- `clumsy/` closes itself and throws an error while it cleans up. It has to end with code 0 and
  without a message.
- `vpn/` asks for a VPN. The answer is no, a message says why, and the app goes on: `VPN_TEST_OK`.

## Many threads with Vulkan

`rings/` runs `tests/graphics/many_threads.c` in an app. Build `rings.c` as `lib/x86_64/librings.so`
with `square.comp.h` as in `tests/graphics/vulkan_probe/build.sh`. In anyOS with a graphics card a
program gets a limited number of command rings, and the threads beyond that share one. The log ends
with `MANY THREADS PASS`.

## Terminals

`terminal/` runs the shell of Android in a terminal: the answer, the size of the window, Ctrl+C and the
end of the shell have to be right. Expected: `TERMINAL_OK`. Build `terminal.c` as
`lib/x86_64/libterminal.so`. It runs in anyOS only, as the launcher makes the terminals.

## Questions to the services

`asks/` calls every method of every Android service that takes simple values or a listener, about 3400.
A service may refuse or know nothing, but no question may end in an exception that apps do not expect, in a wait
of more than three seconds or in the end of the process. Expected: `ASKS_TEST_OK`. `SYSTEM` in `Main.java`
lists what only programs of the system ask.

`uses/` does more than 50 things that many apps do, such as asking for contacts, encrypting with a key of the system,
drawing a PDF or opening a page of the settings. Expected: `USES_TEST_OK`. A step fails with an exception or
if it takes longer than six seconds.

## Web pages and videos

`canvas/` shows a web page that draws in six ways and reads the window back. Four of them have to appear:
`CANVAS_OK`. The other two are known gaps.

`pictures/` fills a buffer in each of the two formats of decoders and cameras with four colors and
has a shader read them through Vulkan. Before that it checks that a picture whose rows are longer than it is
wide comes without the rest: `PICTURES_OK`. `corners.comp` is built with `glslc
--target-env=vulkan1.1 -mfmt=c` into the array `corners_comp` in `corners.comp.h`.

## Downloads and certificates

`loads/` has a small web server and loads from it with `DownloadManager`: a file, a file that has moved,
to a chosen place, after an interruption, one that is missing, and one that is removed meanwhile.
Then it asks for a certificate of the device, and there is none. The log ends with `LOADS_TEST_OK`.
It needs no Internet. Two messages offer to save a copy.

## Restarts

`tests/axe/restarts` ends like an app with its own report of errors: it asks for a page in another
process and kills itself, after four seconds or when its window closes. After four seconds the
report has to appear in the same window (`report shown`) and close with it. If the window closes
earlier, the app has to end at once, without a new start.
