# Updating an x86-64 test installation

Use a virtual machine and take a snapshot with the VM powered off. Keep a copy of the previous disk until the upgraded
system has booted.

## Settings

Open **Settings → Software Update**, or launch **Software Update** to go straight
to that page. Both show the build version used by About and General.
The page starts a separate process that reads
the latest public release of brianmayclone/anyos from GitHub. A missing
release, a network error and an up-to-date system have distinct messages.
The three numeric version components are compared in order. Only newer
versions are offered. The page displays the download size of the full
payload, the number of replacements and their size on disk.

Save open work. Log in as administrator to install. The installer checks
the version again and stops if the release changed after the check.
Installation continues if Settings is closed. Restart after completion.

![Settings planning the first public anyOS update](../assets/screenshots/anyos-update.png)

In the online test, Settings downloaded the plan for
[0.4.1426](https://github.com/brianmayclone/anyos/releases/tag/v0.4.1426)
from an installation running 0.4.1425. The plan listed 315 files to
replace and a 115.8 MiB download. A cold boot after installation reported
0.4.1426 and the next check found the system up to date.

The application Software Update opens this page of the settings. Packages of
a mirror are installed with `apkg`.

## What changes

The manifest covers selected files under /Applications, /Libraries and
/System plus the flat kernel. It excludes user directories, ConfD data,
configuration, LXE state, build sources under /Libraries/sources and symlinks.
The updater does not change partitions or migrate data between filesystems.

## Files that a release no longer has

The updater only adds and replaces files. The new system removes the others
after its first complete start: svc runs `sysupdate retire` before it prepares
Windows and Android programs. The desktop does not wait for it.

`/System/retired-files` names every file of a published release that the
current one does not have, with its size and SHA-256. A file goes only if all
three match, and its folder only if nothing else is in it. Changed files stay
and are named in the system log. Everything that is not in the list, such as
people's own files, is never touched. Manifests have no links, so
`bin/sysupdate/src/retired.rs` names the few links that go with their program. If the power fails, the next start
continues. A list that was worked through is not used again.

After a release, add its manifest and write the list again:

```bash
python3 scripts/retired_files.py NEW_MANIFEST OLD_MANIFEST... --without /System/axe
```

Name the manifests of all published versions, also of those for testers. The
files of Android below `/System/axe` stay out of the list until a version
brings its new Android.

`scripts/pack_update.py` stops if a file in the list is part of the system
again. Programs that got another name are handled earlier: init removes the
former bundle once the new one is complete (system/init/src/retire_code.rs).

Drives with a CoreFS partition after the system still start, but the partition
itself can no longer be opened. If the system itself is on a CoreFS partition,
do not update it: it would no longer start and needs a new installation.

The native client verifies an RSA-3072 signature on the manifest using either
embedded public key. It checks paths, sizes, architecture and per-file
SHA-256 hashes, stages changed files and reads them back before publishing.
Renames preserve backups during replacement. On failure it tries to roll
back in reverse order.

### After a power failure

The updater writes a list of all files to `/System/.sysupdate` before it makes
the first copy, and the mark `ready` once all copies are complete. `init` reads
both before anything else (libs/libupdate/src/journal.rs):

* without `ready`, it removes the copies and the download. The old release
  starts, and the update can be installed again.
* with `ready`, it exchanges the remaining files and starts the computer again.
* with `back`, an exchange had failed. It brings the old files back.

The installer does the same for the disk that it upgrades. If the power fails
while the files of the desktop are exchanged, the desktop may not start far
enough for `init`. Then start the installer and choose the upgrade.

Up to 0.5.6640, an interrupted update blocked all later ones with "Another
update is already running". Remove the folder `/System/.sysupdate` as
administrator to install the next one.

### Boot loader

An update is carried out by the release that is already installed. It stores the
new boot loader as `/System/Boot/bootx64.efi`. When the new system starts, `init`
compares it with the one on the boot volume (libs/libupdate/src/loader.rs). If
they differ, it writes a copy, reads it back and exchanges both names by writing
one sector. The former loader stays as `/boot/EFI/BOOT/bootx64.bak`. If the power
fails at any point, one of the two complete loaders is in place.

The firmware does not start the backup by itself. If a computer does not start
with the new loader, upgrade it from the installation medium.

### Kernel

The kernel is published last. A recognized anyOS EFI partition keeps
/boot/System/kernel.bak. The BIOS image uses /System/krnl64. The update
is refused if no supported kernel path exists.

The boot volume has 31 MiB, enough for two kernels. The backup from the update
before is removed before the new kernel is written. Up to 0.5.6893, this
happened afterwards, so a second update stops with "storage" once two kernels
are there. Remove the backup as administrator and start the update again:

```sh
rm /boot/System/kernel.bak
```

## Command line

The check command prints one line describing the plan. Replace VERSION
below with the three numbers printed by the command, without a leading v.

```sh
sysupdate check
sysupdate install VERSION
sysupdate windows-list                 # drivers for devices, new and newer
sysupdate windows-install 00:05.0      # find, install and start one
sysupdate install-all 00:05.0 00:06.0 VERSION  # several, the version is optional
```

`windows-list` and `install-all` leave a Wi-Fi card alone that has a driver.
Only `windows-install` for exactly this card replaces it, and then the new
driver is [on trial](windows-drivers.md#wi-fi-drivers-on-trial).

For offline use, copy the matching anyos-x86_64.manifest, anyos-x86_64.sig
and anyos-x86_64.payload into /pkg and use the same signature checks.

```sh
sysupdate check-local /pkg
sysupdate install-local /pkg VERSION
```

## Building and verification

Run [anyOS Release](https://github.com/brianmayclone/anyos/actions/workflows/build.yml)
from **Actions → Run workflow** and select the source revision. Pushes,
pull requests and tags do not start builds. The workflow pins
Rust, runs the test suite, checks the ISO boot catalog and verifies both
compressed disk images. Each run also retains a downloadable artifact.

* **draft** prepares a GitHub release with the ISO, BIOS and UEFI images,
  Store catalog, SHA256SUMS, update manifest and payload. Review and sign
  the update locally before publishing.
* **installation-media** publishes the ISO, disk images, catalog and
  checksums as a pre-release tagged `v<version>-media`. No signing key
  is required. This keeps the latest stable release available to the
  system updater.

### Version numbers

`python3 scripts/version.py` prints the version used by local builds and
GitHub. The patch number is the value in VERSION plus the count of commits
since VERSION last changed. Rebuilding the same revision keeps its version.
Use a full checkout. Source archives and shallow clones use VERSION alone.
The major and minor options in the build scripts change the first two numbers.
The last one goes on: 0.5.7588 is followed by 0.6.7589, not by 0.6.0.
Commit that change before preparing a release.

### Building a release on your own computer

```sh
scripts/release.sh /path/to/new-folder
```

The script takes the committed state and builds the installer, the update and
the store catalog into `new-folder/dist`. It needs `bwrap` (package
`bubblewrap`). The build sees the system read-only and no home folder, and it
works in `/build/anyos`. The programs therefore name neither an account nor a
private folder. At the end `scripts/check_private.py` searches all files, also
packed ones, for the home folder, the account and the name of the computer.
`scripts/check_built.py` stops when a program is older than its sources. The
output is not signed.

### Signing a draft

Download the draft assets to a clean directory and review the manifest,
payload and checksums. On the signing host, run the following command.

```sh
bash scripts/sign-update.sh /path/to/release
```

Upload the detached `anyos-x86_64.sig` and replace `SHA256SUMS` in the
draft. Verify the complete set before publication. The signing tool uses
a user-scoped systemd credential and streams the key directly to OpenSSL.
The private key stays off GitHub. The signature covers the exact manifest
bytes with RSA PKCS#1 v1.5 and SHA-256.

Older installations trust only the original public key. To migrate them
over the air, sign a transition release containing the dual-key updater
with the original key first. Reinstalling from a new image also enables
both keys. A signature made only with the new key cannot bootstrap an
older client.

The host tests validate version comparison, manifest rules, UI message
parsing and the installer target list. On Linux with KVM and OVMF, run
the following after building all three images.

```sh
python3 tests/graphics/system_update.py
python3 tests/graphics/profiles.py
```

The update test substitutes an ephemeral public key in a private copy
of the guest program. It rejects a bad signature and damaged payload,
stages a new file, replaces another file and the EFI kernel, cold boots
the copy and checks that all hashes match. The profile test provisions
isolated accounts, selects distinct portraits and verifies their pixels
after reboot.
