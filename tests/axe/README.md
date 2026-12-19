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
