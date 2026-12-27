# Native ARM64 AXE inputs

The native port needs two independent sets of files. The Android userspace
provides the runtime. Each Store profile identifies a particular signed app
and the native code it can map. Neither set supplies the other. The
[ARM64 translator](arm64.md) runs on x86-64 and has a separate test suite.

## Android userspace for /System/axe

Android 14 (API 34) is the compatibility target. The following list is
derived from [the image builder](../../scripts/build_axe.py) and
[the staging code](../../tests/axe/art.py). Their pinned archives are
`x86_64-34_r04.zip` and `com.android.runtime-x86_64.apex`. Revision 4,
the partition offset and the two checksums apply to those inputs only.

| Required ARM64 input | Version and intended origin | Size in bytes | License evidence needed |
|---|---|---|---|
| AOSP system image for `arm64-v8a`, including `system.img` | Android 14, API 34, Android SDK AOSP system images. Exact archive, revision and availability unverified | Archive, image and installed subset unknown | SDK terms and each component's license. Retain the archive's `NOTICE.txt`, system `NOTICE.xml.gz` and module notices |
| ARM64 `com.android.runtime` APEX with `apex_payload.img` | AOSP `platform/prebuilts/runtime`, target tag `android-14.0.0_r1`. Exact ARM64 artifact and availability unverified | Decoded APEX and payload unknown | Component licenses for Bionic and the linker. Retain `assets/NOTICE.html.gz` |
| ARM64 AXE host programs and generated configuration | Build from the matching anyOS revision, targeting Android API 34 | Unknown until built | Record project and linked component licenses with the build |

The APEX supplies `linker64`, `libc.so`, `libdl.so`, `libdl_android.so`
and `libm.so`. The system image supplies the platform and Binder libraries,
ART, libcore and framework JARs, framework resources, ICU, time zone data,
fonts and module dependencies. AXE generates its own runtime, registry and
linker configuration. Host tools such as D8 and OpenJDK stay on the host.

Before staging, record each input's exact source, revision, byte count and
SHA-256. Check the partition layout and the architecture of each executable
and library. Inventory the installed files and keep their notices alongside
`sources.tsv` and `SHA256SUMS`. The [existing notices](../../tests/axe/NOTICE.md)
identify Apache 2.0 for much of the framework. The exact ARM64 license
inventory and redistribution status remain open. See the
[release policy](README.md#published-versions).

## Store packages supplied separately

The byte counts below identify the APKs in the existing profiles. Whether
these same releases contain every required ARM64 member is unverified.
All library names in the last column are relative to `lib/arm64-v8a/`.

| Slot | Signed release and origin | Reference APK bytes | ARM64 members to check |
|---|---|---:|---|
| 2 | [2FAS Auth 6.1.0](2fas.md), publisher release | 61,500,372 | `libandroidx.graphics.path.so`, `libdatastore_shared_counter.so`, `libsqlcipher.so` |
| 3 | Unciv 5.0.6, F-Droid | 27,662,625 | `libgdx.so` |
| 4 | Feudal Tactics 1.5.5, F-Droid | 9,855,266 | `libgdx.so`, `libgdx-freetype.so` |
| 5 | Shattered Pixel Dungeon 4.0.3, F-Droid | 30,517,605 | `libgdx.so`, `libgdx-freetype.so` |

Verify the release digest, package identity and signer first. Use the
[offline package checker](../../tests/axe/arm64/package_pins.py) on local
APK and shared library inputs. For slot 2 the reference profile maps
uncompressed, page-aligned members directly from the signed APK. Its
executable ranges use APK offsets. Slots 3–5 use separate copies extracted
from their own APKs. Each library needs its own size, hash and executable
`PT_LOAD` ranges relative to the extracted file. Equal filenames across
slots do not establish equal content.

The [2FAS fixture](../../tests/axe/slot.py), [game profiles](../../bin/axe/src/store_game.rs)
and [Intel kernel table](../../kernel/src/syscall/linux/android/package/x86_64/package.rs)
document the existing selection. ARM64 library sizes, hashes, executable
ranges and app-specific license inventories remain unverified. Keep a slot
disabled until its exact inputs have been checked. An offline inspection
alone does not authorize an app or establish redistribution rights.

## Generating candidate entries offline

After checking the signer and release, use the SHA-256 from the reviewed
release record. For an extracted library, first verify its bytes against
the member of that signed APK. Run these commands from the repository root.

```sh
python3 tests/axe/arm64/package_pins.py "$APK" --sha256 "$APK_SHA256"
python3 tests/axe/arm64/package_pins.py "$LIBRARY_SO" --sha256 "$LIBRARY_SHA256"
python3 tests/axe/arm64/test_package_pins.py
```

The output contains the file size, one SHA-256 per MiB including the
final short chunk, and executable page offsets with byte lengths. Review
each range against the allowed library list for that slot. An APK with
only compressed libraries has an empty code list. The tool writes no
kernel files. The [ARM64 table](../../kernel/src/syscall/linux/android/package/arm64.rs)
remains empty. Numbered Store paths and both GDX library names return
`EACCES` and log the missing approval. The unnumbered data slot retains
its separate read-only policy.

## Proposed signal delivery for Android only

The restricted Android dispatcher accepts signal registration, masking,
timed waits and alternate stacks. On ARM64 the Android personality still
skips normal signal delivery after a call, interrupt or fault. Interrupted
calls with an internal restart result currently return `EINTR`.

Keep the x86-64 delivery path unchanged. On ARM64, check the Android
personality separately at syscall return, IRQ return and synchronous
fault delivery. Handle `rt_sigreturn` using the saved user frame, with
the same checks for stack bounds, user PC, PSTATE and vector records
as for Linux. A separate change could opt only Android into the existing
ARM64 signal frame and return path. Preserve the AXE syscall allowlist,
file restrictions and personality on return. Test a caught fault, a pending
signal during an interrupted call, alternate-stack delivery, restored masks
and vector registers, and both settings of `SA_RESTART`. Check that a
disallowed AXE call remains disallowed inside the handler and after return.
This proposal makes no change to Linux or macOS signal handling.
