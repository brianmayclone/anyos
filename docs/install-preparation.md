# anyOS Install-Preparation

Some computers need drivers that anyOS may not ship, mostly for Wi-Fi,
Bluetooth and wired networks. *anyOS Install-Preparation* runs on Windows,
macOS and Linux. It downloads the installer of anyOS, adds these drivers and
writes the result to a USB stick or into an ISO file.

The source is in [`tools/preptool`](../tools/preptool). It is one program
without an installation and without further packages. On Linux with X11 it uses
`libxkbcommon-x11`, which common desktops already have.

Download: [releases that start with `preptool-`](https://github.com/brianmayclone/anyos/releases?q=preptool)

![Selection of the drivers](images/install-preparation/drivers-en.png)

## Steps

1. **Welcome**
2. **Version**: the newest Stable release is selected. Older ones and
   [Testing versions](releases.md#stable-and-testing) are behind a link. A Testing
   version is never selected by itself, and says that it is only for a computer
   without important data.
3. **Rights**: the user confirms to have the rights for the drivers. This does
   not settle legal questions, and the program does not claim that it does.
4. **Drivers**: first the graphics cards of this computer, each with the version and
   size of the driver that Microsoft offers. None is chosen by itself, since the stick
   can be for another computer. Versions of anyOS up to 0.7.10701 do not start such a
   driver, so they do not get one. macOS shows no cards.
   Then the others by class: Wi-Fi, Bluetooth, wired network, touchpad, storage.
   *Details* selects single models and shows which were tested with anyOS.
5. **Target**: a USB stick or an ISO file. A stick needs a second confirmation
   with its name and size.
6. **Progress**, then a clear result.

The language follows the system (German or English), and so do light and dark.

## What it keeps

Installers and driver packages stay in the cache folder of the user, so that a
second run needs only seconds. The checksum of an installer and the signature
of a driver are checked every time, also for files from the cache.

An interrupted or cancelled download continues where it stopped, also after a
new start of the program. *Older versions* removes what is no longer needed.

Before anything is loaded, the program checks that the target can be written,
that there is enough free space, and that the stick is large enough. With new
drivers the exact size is known only later, so it is checked once more before
writing.

## On anyOS

[`apps/installprep`](../apps/installprep) does the same on anyOS with a window
of the system. It creates ISO files; writing a stick follows later. Everything
is on one page: version, drivers by class, the confirmation and the place of
the file. The downloads are in `~/.cache/install-preparation`.

Everything for sticks is there except the access itself: the kernel does not
let an ordinary user write a drive yet. `KERNEL` in
`libs/libprep/src/system/stick.rs` therefore offers no stick, and the window
shows no choice.

It is not part of the system but the first application offered as a
[package](packages.md). The build puts the application into
`build/packages/Install-Preparation.app`:

```sh
anypkg-make build build/packages/Install-Preparation.app anyos.key Install-Preparation.anypkg --publisher anyOS --system 0.5
```

Both programs share `libs/libprep`: list of devices, search in the catalog,
releases, and changing an ISO. Its feature `system` has the work on anyOS,
which is also tested on the development machine:

```sh
cd libs/libprep
cargo +stable test --release --features host,system --target x86_64-unknown-linux-gnu
```

`ANYOS_PREP_OUT=<file> … --test system -- --ignored` creates a real ISO with
the newest release.

## Drivers

Packages come from the Microsoft Update Catalog, straight to the computer of
the user. anyOS does not host or pass on any of them. A package is used only if

- the signature catalog leads to Microsoft and covers every file,
- the INF names the device, and
- the loader of the kernel accepts the driver file.

These checks use the same source as anyOS itself (`libs/libinf`, `libs/libcab`,
`libs/libwindrivers`, `drivers/nt/image.rs`). The packages go to `/System/Drivers/nt/<name>/`, see
[Windows kernel drivers](windows-drivers.md#packages). The installer copies
them to the disk. A built-in driver keeps its device.

The catalog does not give every computer the same list, so two runs can choose
different versions of a driver. Each passed the checks above. `make` prints what
was chosen.

The search of the catalog does not always give the same list, so two runs may
choose different versions of a driver.

The list of devices is in `libs/libprep/src/chips.rs`. Most of these drivers were not tried
with anyOS on the real device, which the program says.

## Graphics cards

The driver of a graphics card comes from the Microsoft Update Catalog too
(`libs/libprep/src/graphics.rs`). It differs from the other packages:

- It is chosen for one card, not for a class. The search asks for the exact board
  first, as `vendor:device` and `vendor:board`, because most drivers for notebooks name
  only the boards of one maker. Without the board only drivers for every board are
  offered.
- Title, version and size are known before anything is loaded.
- An archive has up to 2 GiB. It is unpacked piece by piece to the cache, where
  one version for each card stays. Packed files (`name.dl_`) are unpacked when
  they are added. The installer grows by the size of all files, up to 3 GB.
- The INF, the driver and the list are checked when the driver is chosen, every
  other file against the same signature when it is added. One changed file ends the
  work.
- The folder is `/System/Drivers/nt/<vendor>-<device>/`, with the `install.conf` that
  System Update writes. At the first start anyOS starts the driver by itself, with the
  same rules and the same way back to the standard display as for
  [every graphics package](windows-drivers.md#graphics-packages).

An entry of the catalog does not say for which processor it is. If the first one has
no driver for the card, the next one is tried.

The driver is used after an installation. *Try anyOS without installing* does not use
[added drivers](live-system.md#limits).

`tests/compat/prepared_graphics.py` installs anyOS from such a stick in a VM without a
network and waits for the desktop on the driver at the first start. With `--base` it takes
the package to an installed system in place of the stick. Versions up to 0.7.10701 do not
start such a driver by themselves.

## How an ISO is changed

New files, changed folders and new path tables are appended. Then the
references to them change, the volume descriptor last. The boot area stays as
it was, so the file still starts from a disc and from a USB stick.

## Writing a stick

- Only removable USB drives and memory cards are offered, never the disk of
  the running system. External hard disks are not offered.
- Only the part that writes asks for administrator rights: polkit on Linux, the
  account control of Windows, the usual dialog of macOS.
- That part checks the drive again before it opens it.
- The first block is written last, so an interrupted stick does not start.
- Afterwards everything is read back and compared.
- A stick that is pulled out, in use, too small or defective has a message of
  its own.

`tests/usb_stick.py <program>` tries all of this on Linux with a virtual USB
stick, also pulling it out while it is written. It needs root and is meant for
a disposable computer.

## Keyboard and screen readers

Everything works with Tab, Space, Enter and Escape. Through
[AccessKit](https://accesskit.dev) a screen reader gets every text, choice and
button, and the progress. A new page is read out from its title on.

`tests/reader.py <program>` walks through all steps on Linux the way a screen
reader does, on a hidden screen and without a network.

## Build

```sh
cd tools/preptool
cargo +stable build --release
cargo +stable test --release
```

`.github/workflows/preptool.yml` builds and tests on all three systems. There
it also writes to a virtual drive and prepares an ISO.

Without a window, for tests:

| Command | Effect |
|---------|--------|
| `make <file> <model>… card=<card>…` | Whole job into an ISO file |
| `add <iso> <folder> <place>` | Add a folder to an ISO |
| `drives` | Drives that would be offered |
| `cards` | Graphics cards of this computer that anyOS can start a driver for |
| `graphics <cache> <card> [iso]` | What Microsoft offers for a card, `vendor:device:vendor:board@revision`, and add it to an ISO |
| `probe <cache> [model]` | Look up the package of each device |
| `pictures <folder> [scale] [dark]` | Pictures of all pages |

`ANYOS_PREP_CACHE` moves the cache, `ANYOS_PREP_LANG` sets the language.

## What was tested

| Part | State |
|------|-------|
| The work of the program for anyOS (`libs/libprep`) | Tested on Linux with a local server: resume, cancellation, damaged downloads |
| The window of the program for anyOS | Tested in a VM: selection, cancel and resume, failure without a network. In its ISO file only the expected blocks differ from the release, and the driver files are unchanged. That file was not started |
| Window, download, drivers and ISO file on Linux, Windows and macOS | Tested |
| ISO file from the public anyOS 0.5.7339 with all 30 packages, made on Linux | Tested in a VM: checksum matches, it starts from a virtual USB stick, installs to NVMe with every driver file, and the installed system starts |
| Start of such an ISO from a virtual USB stick, installation to NVMe | Tested in a VM with all 34 packages: every file arrived |
| The same with a test build of anyOS 0.5, also started as a CD | Tested in a VM with 30 packages: every file arrived unchanged, and an emulated Bluetooth radio worked at the first start without internet |
| Driver of a graphics card | Real packages for an Intel HD 530 and a GeForce RTX 2060: every file arrived in the ISO unchanged. In a VM with the card of QEMU an installed system put its desktop on the driver of such a package at the first start, without a command. With 0.7.12297 the same after an installation from a stick to an NVMe disk: kept after the answer to the question about the picture, and back to the standard display without an answer. Real cards were not tested |
| Writing a drive | Tested with virtual drives on all three systems, not yet with a real stick |
| Trouble with a stick: in use, too small, defective, pulled out | Tested on Linux with a virtual USB stick |
| Mac with an Intel processor | Tested: window, virtual drive and ISO file |
| Windows on ARM64 | The program for x86 runs there. Writing tested with virtual drives, also with parts that have no drive letter |
| Added drivers with real devices | Mostly not tested, see *Details* in the program |

## Limits

- The program is not signed, and not notarized by Apple. Windows and macOS warn
  at the first start.
- The interface for screen readers is tested automatically, but not yet with
  people who use one.
