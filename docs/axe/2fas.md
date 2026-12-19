# Test 2FAS Auth on AXE

**Use synthetic accounts only.** This experimental integration runs the
[2FAS Auth 6.1.0 Android release](https://github.com/twofas/2fas-android/releases/tag/6.1.0)
on the x86-64 AXE runtime. The Store downloads it directly from the
publisher. The APK is distributed separately from the anyOS image and
the F-Droid catalog. The launcher checks the pinned release digest and
Android signer. The kernel checks the APK chunks before mapping native code.

## Try the test profile

1. Run `axe doctor` to check the installed runtime. Sign in with an ordinary
   test account and open the Android section of App Store.
2. Search for **2FAS Auth**, install the upstream package and choose **Open**.
3. Complete onboarding without enabling cloud backup. Choose **+** and
   **Enter the Secret Key manually**. Use only a public test fixture.
4. Close the window normally. Wait for the AXE process to exit before
   reopening the app. You can also run `axe open com.twofasapp` offline.

Camera pairing, Google backup, hardware-backed keys, biometric authentication
and recovery of personal accounts are outside the tested workflow.

## What survives a restart

During a session the app uses a private RAM filesystem. On normal close,
AXE waits for queued Android writes, checks two successive snapshots for
agreement and sends application files and software keys over a dedicated
pipe. The desktop host stages an AES-256-GCM encrypted profile before
replacing the previous file. Its key is held by the anyOS keyring.
The authentication data includes the user ID, package ID and APK digest.

For a standard user the profile file is `~/.axe-store/AXEStore2.dat`.
The RAM filesystem is limited to 8 MiB and 256 nodes. Caches and SQLite
shared-memory indexes are excluded. The profile format has no migration
support across APK digests or users. It offers no rollback protection.
An interrupted session can lose all changes since the last clean close.
Removing the app through the Store deletes its local profile.

## Reproduce the checks

Use a fresh 1024 × 768 English desktop with the stock German keyboard
layout, QEMU with KVM, Pillow and an Internet connection for the first
boot. Run from the repository root with a clean image containing AXE.

```sh
sh tests/axe/test_profile.sh
python3 tests/compat/store_twofas.py --image build/anyos-uefi.img \
  --output build/axe/twofas-check --cold-restart
```

The desktop test uses a disposable overlay and a public RFC 6238 fixture.
It verifies the Store launch, pairing sheet, visible token row and
authenticated restoration after reopening. The optional cold restart
boots the same overlay again without external network access and checks
the restored token row. The visual check detects rendered digits and does
not compare their value. Screenshots stay in the selected output directory.

Track compatibility work in [issue #846](https://github.com/brianmayclone/anyos/issues/846).

For offline error handling checks, supply a clean **raw** UEFI image and
the official 6.1.0 APK. Install FATtools as described in the
[compatibility VM guide](../compat-vms.md). The test verifies the APK hash
and stages a private copy in a disposable overlay. It opens an empty profile
as the guest administrator, tries a second writer, interrupts the Android
process and blocks the staging path with a directory. Each failure must
leave the previously saved profile usable.

```sh
python3 tests/compat/axe_profile_fault.py --image build/anyos-uefi.img \
  --apk TwoFas-6.1.0-41.apk --output build/axe/twofas-faults
```
