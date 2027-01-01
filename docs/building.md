# Build anyOS step by step

You need an x86-64 Linux computer with 30 GB of free space and, for the complete
system, 12 GB of memory. The first complete build takes about a quarter of an hour on eight
processor cores.

## New checkout

```bash
git clone https://github.com/brianmayclone/anyos.git
cd anyos
bash scripts/setup_toolchain.sh --install
bash scripts/build.sh
bash scripts/run.sh --kvm --std --snapshot
```

1. The setup script names what is missing and asks before it uses the package
   manager. It must end with `Ready`.
2. The build must end with `Build complete`. A line that starts with `Note: this
   system lacks` names a part that could not be included.
3. The last command starts the system in QEMU and discards all changes on exit.
   Omit `--snapshot` to keep them.

## Existing checkout

Old build folders and tools are the usual reason for errors after an update.

```bash
cd anyos
git status --short
git pull --rebase
unset RUSTUP_TOOLCHAIN
bash scripts/setup_toolchain.sh --install
bash scripts/build.sh --clean
bash scripts/run.sh --kvm --std --snapshot
```

1. Commit your own changes first if `git status` lists any.
2. A `corefs` folder next to the checkout is no longer needed. The build ignores
   it.
3. `--clean` deletes the whole `build` folder, including disk images with programs
   you installed. Copy images you want to keep to another folder first. Finished
   parts of the large runtimes stay in `~/.cache/anyos` and are used again. Later
   builds do not need `--clean`.

The Rust version comes from `rust-toolchain.toml`, a system-wide nightly is not
used. The old `i686-elf` cross compiler and the Windows scripts are no longer
needed.

## Chinese and Japanese text

The build installs the unmodified [Droid Sans Fallback Full from Android
8.1.0 r7](https://github.com/aosp-mirror/platform_frameworks_base/tree/android-8.1.0_r7/data/fonts)
with its Apache 2.0 notice in `/System/fonts`. It checks the SHA-256 in
`cmake/StageCjkFont.cmake`. A matching local copy from the Debian package
`fonts-droid-fallback` avoids a download. For an offline build, pass
`-DANYOS_CJK_FONT_FILE=/path/to/DroidSansFallbackFull.ttf` or
`-DANYOS_CJK_FONT=OFF` to omit the face.

The host renderer finds the staged font in `build/sysroot/System/fonts`.
For a different build directory, set the environment variable
`ANYOS_CJK_FONT_FILE` to the verified file when running `tools/surf-host`.
The face supplies common Han characters and kana. It does not cover every
Han extension, regional variant or Korean syllable.

## If something fails

| Message or problem | What to do |
| --- | --- |
| `Stopped: the system would lack` | Run `scripts/setup_toolchain.sh --install` again. |
| A compiler is killed, or the build stops without an error | Memory ran out. Use `scripts/build.sh --jobs 2`. |
| A download fails | Connect to a network and repeat the build. It continues where it stopped. |
| The installer stops while loading in a QEMU machine without a window | QEMU 10.2.1 can miss the end of a disk read. Run it with a window, or attach the ISO as a SATA drive instead of `-cdrom`. |
| `Note: the build uses files that Git does not contain` | Add the named files with `git add`, or `git add -f` if `.gitignore` excludes them. Without them the build fails for everyone else. |
| KVM is missing or not accessible | `run.sh` explains how to turn it on. Without `--kvm` the system runs, but slowly. |

## Other results

| Command | Result |
| --- | --- |
| `scripts/build.sh --from-source` | Compiles LLVM, Mesa and Direct3D here instead of downloading finished parts |
| `scripts/build.sh --iso` | UEFI image and installer, `build/anyos.iso`. It also starts [without installation](live-system.md) |
| `scripts/build.sh --iso-only` | Only the installer, without writing the disk image again |
| `scripts/build.sh --all` | UEFI and BIOS images and installer |
| `scripts/build.sh --basic` | Quick build without the Android and macOS runtimes, Direct3D, AMD's graphics driver, the graphics service, the local AI model and the offline Debian base. Takes minutes instead of an hour. `scripts/setup_toolchain.sh --install --basic` installs its tools |
| `scripts/build.sh --ip 192.168.188.50/24 --gw 192.168.188.1 --dns 8.8.8.8` | Image with a fixed IPv4 address instead of DHCP. `run.sh` then needs no `--ip`. The next build without `--ip` returns to DHCP |

## Only the game Forger

`scripts/build_forger.sh` builds Forger from this folder as a Linux program and
starts it, without anyOS and without a virtual machine. `--build-only` does not
start it, `--test-home` leaves your own worlds in `~/.forger` alone, `--scenes`
adds the scenes for pictures and tests, such as `--showcase --volcano`. It needs
Rust, a C compiler, `pkg-config` and `libasound2-dev`, and downloads the
[connecting parts](https://github.com/brianmayclone/forger) to the folder next
to anyOS if they are missing.

## Finished graphics parts

LLVM, Mesa and the Direct3D providers take most of the time and change rarely.
GitHub compiles them from the same sources. The build downloads them from the
release `build-parts` and compares them with the checksums in
`scripts/prebuilt.tsv`. It compiles a part itself if you changed its sources, or
if the download is missing or not the expected file.

After a change of these sources, renew the parts:

1. Start the workflow "Graphics parts" on GitHub for `main`.
2. Download the list it made:
   `gh release download build-parts -p prebuilt.tsv -O build/parts.tsv --clobber`
3. Run `python3 scripts/prebuilt.py update build/parts.tsv` and commit
   `scripts/prebuilt.tsv`.

## Clean up and test

| Command | Result |
| --- | --- |
| `bash scripts/clean.sh` | Removes what the build made, including `anyos-uefi.img` with everything saved in it. Your own disks in `build` stay. |
| `bash scripts/clean.sh --all` | Deletes the whole `build` folder. Asks first. |
| `bash scripts/test.sh --kunit` | Tests of the kernel in QEMU |
| `bash scripts/test.sh --js` | Tests of the JavaScript engine |
| `bash scripts/test.sh --tc39` | Tests of the JavaScript standard, downloaded once. Not all of them pass yet. |

## What was tested

Ubuntu 26.04, Ubuntu 24.04, Fedora 45 and Arch Linux (December 2026) build the
complete system. The steps for an existing checkout were tested on Ubuntu 26.04
with a checkout from June 2026. macOS as a build computer is untested. Windows is
not supported.
