# Build anyOS step by step

You need an x86-64 Linux computer with 30 GB of free space and, for the complete
system, 12 GB of memory. The first complete build takes about an hour on eight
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
   manager. It also places [CoreFS](https://github.com/corevm-team/corefs) next to
   the anyOS folder. It must end with `Ready`.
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
2. The setup script does not change an existing `../corefs`. If it warns that this
   folder is not at the tested commit, save your work there and switch:

   ```bash
   git -C ../corefs fetch
   git -C ../corefs checkout --detach COMMIT_FROM_THE_WARNING
   ```

3. `--clean` deletes the whole `build` folder, including disk images with programs
   you installed. Copy images you want to keep to another folder first. Finished
   parts of the large runtimes stay in `~/.cache/anyos` and are used again. Later
   builds do not need `--clean`.

The Rust version comes from `rust-toolchain.toml`, a system-wide nightly is not
used. The old `i686-elf` cross compiler and the Windows scripts are no longer
needed.

## If something fails

| Message or problem | What to do |
| --- | --- |
| `Stopped: the system would lack` | Run `scripts/setup_toolchain.sh --install` again. |
| A compiler is killed, or the build stops without an error | Memory ran out. Use `scripts/build.sh --jobs 2`. |
| A download fails | Connect to a network and repeat the build. It continues where it stopped. |
| The installer stops while loading in a QEMU machine without a window | QEMU 10.2.1 can miss the end of a disk read. Run it with a window, or attach the ISO as a SATA drive instead of `-cdrom`. |
| KVM is missing or not accessible | `run.sh` explains how to turn it on. Without `--kvm` the system runs, but slowly. |

## Other results

| Command | Result |
| --- | --- |
| `scripts/build.sh --iso` | UEFI image and installer, `build/anyos.iso` |
| `scripts/build.sh --all` | UEFI and BIOS images and installer |
| `scripts/build.sh --basic` | Quick build without the Android and macOS runtimes, Direct3D, AMD's graphics driver, the graphics service, the local AI model and the offline Debian base |

## What was tested

Ubuntu 26.04 and 24.04 build the complete system. The steps for an existing
checkout were tested on Ubuntu 26.04 with a checkout from June 2026. On Fedora 45 only the basic
build was tested. Arch Linux and macOS as build computers are untested. Windows is
not supported.
