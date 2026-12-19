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
commands before the window tests. The standard image does not bundle the
AOSP runtime. Orbit and Colors still use the small AXE activity host.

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
