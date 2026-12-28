# Build anyOS

You need an x86-64 computer running Linux. Ubuntu 24.04 and 26.04, Fedora 45 and Arch Linux
were tested.

## Get the source

Both builds use the same checkout.

```sh
git clone https://github.com/brianmayclone/anyos.git
cd anyos
```

## The quick way

Use this build to work on the kernel or your own programs. It skips the Android
and macOS runtimes, Direct3D, the AMD graphics driver, the graphics service,
the local AI model and the offline Debian base.

```sh
bash scripts/setup_toolchain.sh --install --basic
bash scripts/build.sh --basic
bash scripts/run.sh --kvm --std --snapshot
```

## The complete system

Allow 30 GB of free space and 12 GB of memory. If you already built the basic
system, use the same checkout. Running the build without `--basic` restores
the default options. Run these commands in the `anyos` folder.

```sh
bash scripts/setup_toolchain.sh --install
bash scripts/build.sh
bash scripts/run.sh --kvm --std --snapshot
```

## Check the result

1. The first script names missing tools and asks before it installs them. It ends with
   `Ready`.
2. Look for `Build complete` and the disk image `build/anyos-uefi.img`.
   If the build prints `Note: this system lacks`, check which parts it left out.
3. QEMU starts the image. If you cannot use `/dev/kvm`, omit `--kvm` for a slower start.
   With `--snapshot`, QEMU discards changes to the system disk on exit.
   Extra disks attached with `--disk` keep their changes.

## Which build do I need?

| Command | Result |
| --- | --- |
| `scripts/build.sh --basic` | The quick way, without the large parts |
| `scripts/build.sh` | The complete system |
| `scripts/build.sh --iso` | Also creates the installer image `build/anyos.iso` |
| `scripts/build.sh --jobs 2` | Uses less memory |

After editing the sources, rerun the same build command and restart QEMU.
An incremental build can still list every program packed into the image.

See [Build anyOS step by step](../building.md) for updates, error messages and cleanup.

Continue to [Project layout](Project-layout.md).
