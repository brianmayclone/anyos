# App Store

Open **App Store** in Applications. Discover shows two featured apps and a
selection of editorial recommendations. Search, categories, **Updates** and
**Installed** cover all available sources. Use the arrows beside the page number
to see more entries.

## Terms of use

The first time an account opens the Store, it shows its terms of use in place of
the catalog. **Accept** needs the tick, **Decline** closes the Store. Updates,
opening and removal of installed apps work without accepting. The terms stay
available under **Store > Terms of use**, in the Store settings and under
**Settings > Apps**.

The texts are in [`libs/libstoreterms/text`](../libs/libstoreterms/text), one file
per language. The German one is binding. Raise `EDITION` in
[`lib.rs`](../libs/libstoreterms/src/lib.rs) when the meaning changes: the Store
stores the accepted edition per account and asks everybody again.

## Choosing a version

The Store groups editions by [reviewed package identifiers](../apps/store/src/identity.rs).
Matching display names alone cannot join editions. A search for a known product
such as Firefox shows the product and omits add-ons and mentions in descriptions.
Use a more specific query such as Firefox Klar to find a different product.

Choose **Get** to review the highest-ranked edition. Use **Choose a version**
to select another one. The Store ranks editions by their strongest recorded
test. Only the top choice can carry the **Recommended** badge, and only if a
task was tested successfully, even with limitations. Opening a sign-in screen
alone does not qualify. Ties follow the order anyOS, Linux, Windows, Mac, Android.
An app that only started ranks below one with a tested task. An untested app
ranks above a known failure. Check the notes for limitations.

**Installed** selects an installed edition, **Updates** one with an update.
The version picker still shows the other editions. Installing or removing
one edition leaves the others in place.

### Reading the app page

The top button applies to the selected card. The chooser only appears for
multiple available editions. Known launch failures are omitted from the choices.
Select an image for a larger view. The preview can show a different release.
Screenshots load in the background on opening the page. The per-user image
cache has 16 slots of at most 3 MiB plus 64 bytes each. Offline use still
includes the [bundled descriptions and sizes](../apps/store/details.md).

An approximate download includes package dependencies and, on a fresh Linux
profile, about 61 MB of setup data. The corresponding disk estimate includes
about 198 MB of base packages. These are decimal estimates from a Bookworm
snapshot. Actual transfers depend on existing packages and caches. Disk
estimates exclude temporary space and the package cache. Missing values are
omitted. Android permissions describe the package declaration.

## Installing software

Native apps can be opened from their installed bundles. The Store uses
`apkg` to install, upgrade and remove packages it manages. **Refresh**
updates the native index and checks the configured source for LXE metadata. The
**Updates** view also checks supported Linux vendor packages, Android apps and
Mac programs from the catalog.

Linux apps show a status based on checks performed under LXE.

| Badge | Meaning |
|---|---|
| Tested | The workflow in the description has been exercised on anyOS. |
| Tested, limited | A partial check succeeded or a known limitation remains. See details before installation. |
| Not tested | No anyOS compatibility test has been recorded. The package may fail to install or run. |

1. Select **Get** or open the app details. Review the status and requirements.
2. Choose **Get** on the app page to set up any missing components automatically. The first
   Linux installation downloads about 61 MB extra with a cold cache on Bookworm.
   The Store verifies readiness again after setup and before
   running the installer. If setup fails, retry from the app details.
3. A spinning ring follows the app across lists and detail pages during
   setup and installation. The bottom bar estimates overall progress. It
   moves without a percentage while the total is unknown. Choose **Details**
   to see package output. If setup fails, the Store shows the reason and
   lets you retry.
4. Choose **Open** to start a desktop app from its installed bundle. The
   same shortcuts appear in **Applications** in Finder. `lxe apps` refreshes
   them. Packages without a unique launcher show **Details**. Command-line
   tools and entries marked `NoDisplay=true` stay out of Finder.

![App Store downloading packages for feh at 19 percent](../assets/screenshots/anyos-store-progress.png)

During initial setup, LXE checks that the Debian package list includes the
dependencies for APT. If the cached list is incomplete, the Store and LXE
Manager automatically refresh it and retry. If setup still fails, check
network access to the Debian mirror before retrying.

## Microsoft Store and WinGet

Search starts locally. A small bundled [WinGet catalog](../libs/libmsstore/winget/README.md)
is available offline. **Search Microsoft Store** sends the current search term
to Microsoft for the German market. Typing, selecting a category and opening
an app's page do not submit a search. Use the gear beside **Refresh** to
disable online searches for your account. The Store keeps up to 24 validated
online products in memory for five minutes. It does not save search terms.

A Windows card represents a classic desktop installer. The Store skips
variants whose installation options do not match the installer type before
ranking the remaining choices. Review the publisher,
version, source, license information and download URL before choosing **Install**.
Some listings provide a link or identifier instead of the full license.
A setup program can show its own dialogs. The Store does not sign in, buy
software or agree to license terms on your behalf. Listings requiring
Microsoft Store package delivery show **Not supported yet** when there is
no installable alternative. They have no install button.

The [catalog library](../libs/libmsstore/README.md) restricts downloads to
HTTPS and 512 MiB. It reads the saved file back and verifies the entire SHA-256
digest before handing it to WXE. The percentage shows the fraction of
installer bytes downloaded when the server provides the size. Verification
and setup use a moving indicator because the installer reports no percentage.
The Store runs under your account.
Cancelling authorization does not start another installer. A successful
setup must also produce an identifiable shortcut. Opening, updating and
removal use the recorded product and installation evidence. The Store shows **Remove**
only for a supported EXE uninstall command or a verified cached MSI. The
worker checks the current installation again when removal starts. See [Windows Store checks](../tests/compat/windows_store.md).

### Windows installer checks

On 30 December 2026, a personal account on disposable copies of 0.6.9436
used the updated Store, WXE and system authorization dialog. Each successful
launch reached the first window. These checks cover no further app tasks.
Cancelling authorization returned 1223 for the EXE and 1602 for the MSI.
Neither installer restarted.

On 31 December, both Visual Studio Code installers from Microsoft Store ran
directly with `wxe run` under a personal account on `d2da02ab92c6`.
In each run both setup processes returned 0. The parent failed to remove a
temporary folder (Windows error 145) and exited with code 2 (#3039). Neither run
verified Store completion or editor launch. The earlier Stable installation
reported in `1950929593` and the separate test of the direct 1.151.1 user
installer do not establish that the Store can complete either setup.

On 31 December a separate download check on a clean `d2da02ab92c6` guest
used the German Microsoft catalog and the Store library (#3050).
Both x64 files passed readback and SHA-256 verification. Disk Health
(`XPFFPQWNSF3VCW`, version unspecified) supplied a 61,374,464-byte MSI.
Code::Blocks 25.03 (`XPDM24HMT29WSS`) supplied a 423,515,872-byte EXE.
Neither installer ran in this check.

| Source | Product and version | Result in the Store |
| --- | --- | --- |
| Microsoft Store | PuTTY 0.85.0.0 | Opened the configuration window. Installation and removal each used the 64-bit System32 engine before and after authorization. Cancelling either operation returned 1602 without changing the installed state. |
| Microsoft Store | Audacity 3.7.9 | The Store matched the Audacity Team registration against the specific installer listed by MuseGroup. The installation was recognized after an offline reboot. The app crashed on launch (exit 139). A later WXE test still failed before the main window opened (#2937). |
| Microsoft Store | Audacity 4.0.2.263060742 | MSI returned 1620. On 31 December, the WXE metadata reader at `a75a2153de` reproduced the rejection on the host with the catalog-verified MSI. Its directory chain contains two sectors while the header declares three. On a clean offline guest (`d2da02ab92c6`), `wxe msi /inspect` with the directory count diagnostic (`54cc9e480e`) confirmed both counts and exited 1 before planning (#3037). |
| Microsoft Store | Visual Studio Code 1.113.0 | After the loader and networking fixes (#2950, #2955), the installer downloaded 1.151.1 in a direct WXE test. Setup created a shortcut, but the parent failed during cleanup. |
| Microsoft Store | Visual Studio Code - Insiders 1.84.0 | After the loader and networking fixes (#2950, #2955), the installer downloaded 1.152.0-insider in a direct WXE test. Setup created a shortcut, but the parent failed during cleanup. |
| Microsoft Store | OBS Studio 33.0.1 | The Store matched the Start Menu shortcut to the registered executable. The setup wizard and main window opened. Recording and streaming were not tested. |
| Microsoft Store | MuseScore 4.0.2.230651553 | On 31 December, all 32 x64 variants in the German catalog still specified the Inno Setup options `/VERYSILENT /SP-` for an MSI. The Store excluded this combination before download. No installation or launch was attempted. |
| Microsoft Store | PowerToys 0.103.3622.0 | On a clean `d2da02ab92c6` guest the Store downloaded and verified the 315,682,184-byte x64 installer (#3038). Setup initially exited with code 87 while loading its WiX theme (#3042). With Store sources from `1b4f173e25` and WXE `8533b9fa88`, setup wrote the executable under `Temp/{GUID}/.be` and looked for it under `Temp/{GUID}.be`. Registration failed with 0x80070002 and setup exited with code 2 (#3044). With the directory separator fix both paths matched, but resetting permissions on the cached installer failed with 0x80070538 (exit 1336, #3046). |
| Microsoft Store | KiTTY++ 0.85.125 | The 64-bit MSI engine completed the initial actions but rejected the package plan with 1620 (#2938). The catalog digest still matched the tested MSI on 31 December. A host test rejected its nonempty `RemoveRegistry` table (#2976). The guest log did not identify a table. |
| Microsoft Store | CrystalDiskInfo 9.9.6 | With system build 72189c53e8, setup created both Start Menu and desktop shortcuts. Earlier launches exited without a window. An experimental WXE theme build opened the window with an argument error. Help → About worked after dismissal, but the drive fields remained blank. Disk functionality is unverified (#2944). |
| Microsoft Store | PDF24 Creator 11.36.1 | On 31 December, the German product manifest contained 2,493 installer entries in 3,508,675 bytes. It exceeded the 512 KiB metadata limit. On a clean `d2da02ab92c6` guest, the updated Store skipped the listing without reporting a network outage. A subsequent PuTTY search succeeded (#3045). No installer was downloaded. |
| Microsoft Store | Arduino IDE 2.3.4.0 | On 31 December, cancelling the review on a clean `d2da02ab92c6` guest started no download. In a separate run, Store `75d51d44da` verified the 159,866,880-byte x64 MSI. System32 msiexec returned 1620 before authorization. A host test and a separate WXE guest with `msi-snapshot-trace` identified the unsupported `Extension` table. The MSI associates `.ino` files with `ArduinoIDE.ino` (#3048). |
| WinGet | 7-Zip 26.06 | Opened the file manager. After one removal prompt, the Store confirmed removal by rechecking the registration and launcher. |
| WinGet | Notepad++ 8.9.9.1 | Opened the editor. |
| WinGet | SumatraPDF 3.6.1 | Opened after WXE added support for personal shortcuts directly in the Start Menu (#2298). |
| WinGet | Inkscape 1.4.4 | MSI returned 1620 (#2928). |

## Android apps stay current

On x86-64, you can [install Android apps](axe/README.md#published-versions)
from the App Store or open a signed APK in Finder.

The local index includes about 6,000 Android apps. Search can hide unsupported apps. In the background, `/System/storekeeper` loads the signed catalogs
ten minutes after you sign in and then every six hours. If a source cannot be
reached, it tries again after two minutes, then after longer and longer pauses.
It first loads only a small signature. The large catalogs are read only if this
signature, your Android apps or anyOS changed since the last time. Opening the Store checks local profiles. **Refresh** requests a new list.

F-Droid's catalog has 80 MB. After the first time only the changes are loaded,
about 2 MB for three days. Catalogs that offer no changes are loaded whole.

Installing an app checks the signed catalog of its source only. Removing an app
needs no catalog. Both change just the row of this app in the list.

Installed Android apps are updated in the background, too:

- An update has to come from the same publisher as the installed app.
- An app that is open is not touched. It is updated the next time.
- To update apps yourself, turn off **Update Android apps automatically** in
  **Settings → Software Update**. The list still stays current.

`axe update` does the same in the Terminal. Before a release,
`apps/store/generate_android.sh` renews the list that comes with anyOS. An
installation never relies on that list, but on the signed catalog.

## Finding Debian software

The local Debian index covers desktop packages from Bookworm main on amd64.
If a package is missing from this index, try its exact Debian package ID.
For Code::Blocks IDE, the Store requests `codeblocks`. Debian installs
`codeblocks-common` as a dependency for the desktop entry and shared files.
When the Microsoft Store returns product `XPDM24HMT29WSS`, the same page
offers its Windows edition. Each edition keeps its own test results.
The publisher in the [Microsoft Store record for 25.03](https://storeedgefd.dsx.mp.microsoft.com/v9.0/packageManifests/XPDM24HMT29WSS?Market=DE)
is listed by Code::Blocks on the [project's license page](https://www.codeblocks.org/license/).
This identifies the project. It does not imply identical installer files.
The installer uses `lxe apt install -y` for ordinary Debian packages. The
package must exist in the configured repository. LXE package removal and
upgrades are outside the current Store controls.

[Firefox ESR and Thunderbird](lxe/cli.md#firefox-esr-and-thunderbird)
use the standard Debian installer.
Search for `firefox`, `firefox-esr` or `thunderbird` to see the tested
entries and their limitations. After installation, Finder and the Store
use the icons from the Debian packages.

![Discover after both Mozilla apps have been installed](../assets/screenshots/anyos-store-mozilla.png)

Some apps use a dedicated installation path. GIMP, Blender, LibreOffice and
Vulkan Tools use LXE's setup routines. Chrome and Minecraft Launcher require
the original Linux x64 `.deb` selected from a local path without spaces.
The Store requests all Debian dependencies for the selected program in one
LXE command. On first use, that command also sets up LXE. Installing the
selected local file remains a separate step with its own approval.
Mosaic Studio takes the Linux x86-64 executable built from the project
example. [Visual Studio Code, ChatGPT and Claude](lxe/vendor-desktops.md) use the built-in
`lxe desktop-install` command. Geekbench downloads
the pinned Linux x64 archive and verifies its SHA-256 before extraction.
Installation runs no benchmarks. Running a benchmark separately can upload
results and system information to the vendor.

## macOS programs

Free Mac programs in search and categories run through [MXE](mxe/README.md). [What was tried](app-compatibility.md#macos-apps)
lists what works in each of them and what does not.

**Get** on the app page downloads the program directly from its maker.
The size and the SHA-256 checksum have to match the list in the system,
and the signature is checked. A file that differs is deleted, and nothing is
installed. The program then appears in **Applications** and shows **Open**.
**Remove** deletes it, but keeps the documents and settings in the home folder.

Mac programs that you installed yourself from a disk image are shown under
**Installed** too. The Store can open and remove them, not update them.

The same works in the Terminal:

```sh
mxe catalog
mxe get vlc
```

The list is [catalog.tsv](../libs/libmxecore/catalog.tsv) of MXE and a fixed part of
the system. Nothing from the network can add a program to it, so a new version
arrives with an update of anyOS. If the maker removes a file before that, its
download fails.

To change the list, edit the file: name for `mxe get`, language (empty, or the one
for which the maker has a file of its own), title, identifier and version of the
bundle, category, `tested` or `limited`, size, SHA-256, address and description,
separated by tabs. Add only programs that were tried in a guest. Descriptions
need a German translation in `sysroot/System/translations/de.json`.

## Container tools

Search for **Podman** or **Docker Engine** to install the Debian packages.
Podman runs containers. Docker Engine does not yet.

To check installation from Store, run each command on a fresh snapshot
of a clean English desktop with network access. Each test searches for
the client, approves Linux setup and package installation, checks that
the selected Debian package was configured and runs the client's
`--version` command in Terminal. Neither check starts a daemon or
runs a container.

```sh
python3 tests/compat/store_lxe.py build/common-base/clean/anyos-uefi.img --nvme --package podman
python3 tests/compat/store_lxe.py build/common-base/clean/anyos-uefi.img --nvme --package docker
```

### Podman

```sh
lxe run /usr/bin/podman run --rm -v /tmp/data:/data docker.io/library/alpine:3.20 ls /data
```

Folders of the host (`-v`), read-only folders, named volumes, `-u` and
background containers such as nginx work. LXE writes two settings files when
it installs Podman, unless they exist:

| File | Setting | Reason |
|---|---|---|
| `/etc/containers/storage.conf` | `driver = "vfs"` | LXE has no overlayfs. Each container is a full copy of its image. |
| `/etc/containers/containers.conf` | `netns = "host"`, `cgroups = "disabled"` | There is no [network bridge](https://github.com/brianmayclone/anyos/issues/372) yet. |

**Containers share the network with anyOS.** They reach its local services,
and a port they open is open on anyOS. `-p` has no effect. Use
`--network none` for a container without network.

`podman build` and `podman exec` do not work yet. To repeat the checks, run
`tests/compat/linux_containers.py --podman`.

### Earlier checks

| Tool | Official `docker.io/library/hello-world:latest` pull | Separate start with `--pull never` |
|---|---|---|
| Podman 4.3.1 | Downloaded, unpacked and saved with the VFS storage driver. The image was still listed after reboot. | Shared memory mounts and a [private loopback network](https://github.com/brianmayclone/anyos/issues/366) work. Podman exits with 126 when the CNI plugin tries to [create the bridge `cni-podman0`](https://github.com/brianmayclone/anyos/issues/372). |
| Docker Engine 20.10.24 | Exited with 1. The daemon connected to `containerd` but rejected [LXE's reported Linux ABI 3.2](https://github.com/brianmayclone/anyos/issues/361). Docker requires at least 3.10. | Exited with 125 because the daemon was unavailable. |

To repeat the Podman check in an LXE installation with an empty image store,
run these commands in the anyOS Terminal. The pull contacts Docker Hub.
Some registry requests stalled during repeated guest tests.

```sh
lxe run /usr/bin/podman --storage-driver=vfs pull docker.io/library/hello-world
lxe run /usr/bin/podman --storage-driver=vfs images
lxe run /usr/bin/podman --storage-driver=vfs run --pull never --rm --network none docker.io/library/hello-world
lxe run /usr/bin/podman --storage-driver=vfs run --pull never --rm docker.io/library/hello-world
```

The first run uses private loopback. It printed **Hello from Docker!** and
exited with code 0 in a fresh anyOS guest using the saved image. The final
command exercises the default CNI network separately.

LXE enforces per-launch cgroup v1 [devices](https://github.com/brianmayclone/anyos/issues/384)
and [pids](https://github.com/brianmayclone/anyos/issues/467) policies.
A separate Podman run with `--network none` creates
[UTS and IPC namespaces](https://github.com/brianmayclone/anyos/issues/393).
The runtime mounts private [proc and sysfs views](https://github.com/brianmayclone/anyos/issues/429),
[devpts](https://github.com/brianmayclone/anyos/issues/430) and
[POSIX message queues](https://github.com/brianmayclone/anyos/issues/434). After [binding the hosts file](https://github.com/brianmayclone/anyos/issues/441)
and [shared memory](https://github.com/brianmayclone/anyos/issues/448), crun mounts
[read-only controller views](https://github.com/brianmayclone/anyos/issues/454).
The runtime creates six [private character devices](https://github.com/brianmayclone/anyos/issues/453)
and verifies [ownership through open descriptors](https://github.com/brianmayclone/anyos/issues/461).
It generates a seccomp profile, protects [the sysctl subtree](https://github.com/brianmayclone/anyos/issues/464)
and switches to the container root. After the [capability transition](https://github.com/brianmayclone/anyos/issues/469),
Podman [connects to conmon](https://github.com/brianmayclone/anyos/issues/476)
and starts the image.

Separate [seccomp tests](https://github.com/brianmayclone/anyos/issues/463) verify
classic BPF filter enforcement on x86-64 and i386. The implemented actions are
allow, errno, kill thread and kill process. Listener notifications and thread
synchronization are unsupported.

In a disposable diagnostic run past the version check, Docker enabled
[IPv4 forwarding](https://github.com/brianmayclone/anyos/issues/402) and
started the local API. Docker downloaded and [registered the image](https://github.com/brianmayclone/anyos/issues/408)
with exit code 0. A separate local run passed the [FIFO identity checks](https://github.com/brianmayclone/anyos/issues/411)
and [PID handoff](https://github.com/brianmayclone/anyos/issues/425). After [identifying the child’s standard input](https://github.com/brianmayclone/anyos/issues/431),
runc mounted devpts and [tmpfs below sysfs](https://github.com/brianmayclone/anyos/issues/435).
The [read-only cgroup bind](https://github.com/brianmayclone/anyos/issues/436) succeeded.
Docker mounted POSIX message queues and [private shared memory](https://github.com/brianmayclone/anyos/issues/444).
After [binding the generated configuration files](https://github.com/brianmayclone/anyos/issues/441),
runc created the six devices and completed a [multithreaded root switch](https://github.com/brianmayclone/anyos/issues/459).
After [checking the firmware path](https://github.com/brianmayclone/anyos/issues/468),
the furthest diagnostic run exited with 125 while runc tried to
[load the seccomp filter](https://github.com/brianmayclone/anyos/issues/477).
Some retries encountered an earlier [shim connection failure](https://github.com/brianmayclone/anyos/issues/465).
Docker Engine has yet to reach the greeting.

The [guest test](../tests/compat/linux_containers.py) installs both packages in a
fresh anyOS image. Add `--hello-world` to test both engines against Docker Hub.
The test requires successful pulls and the greeting from each local container.
To repeat only the successful local Podman run, use `--podman-offline` with
`--image` pointing to a guest disk containing Podman and the saved image.
Track progress in [#349](https://github.com/brianmayclone/anyos/issues/349).


## Catalog and release images

The Store reads [catalog.tsv](../apps/store/catalog.tsv) and
[debian.tsv](../apps/store/debian.tsv) from separate files in
`/System/share/store`. Run `ninja -C build store-data` to stage them for an
offline image. Neither list requires recompiling the app.

On startup and **Refresh**, the Store checks each file independently in the
background. By default it reads `apps/store/` at the matching GitHub tag
`v<ANYOS_VERSION>`, then tries `main` if a file is missing or invalid.
It keeps the last validated copies in `/System/etc/apkg/` as
`lxe-v<ANYOS_VERSION>.tsv` and `debian-v<ANYOS_VERSION>.tsv`.
An interrupted replacement can recover from the corresponding `.bak`.
A shorter or older list cannot downgrade tested entries from the image to
experimental. Search resolves package IDs, aliases, desktop file names and
Debian architecture qualifiers. Without any copies the Store still shows
native apps and adds the lists as they arrive.

### Optional static mirror

To use an HTTPS origin such as a public Cloudflare R2 custom domain,
place one base URL in `/System/etc/apkg/store-mirror.conf`, for example
`https://store.example.org/anyos`. Use a DNS hostname and an optional
path with letters, digits, dots, underscores or hyphens, at most 120
characters total. Blank lines and lines beginning with `#` are ignored.
An empty or absent file selects GitHub. An invalid configuration disables
catalog downloads. A configured mirror never falls back to GitHub.

Run `bash scripts/export-store.sh dist/store` from the repository root.
The x86 CI job also exports this directory. Copy its contents to the base
URL, preserving the `v<ANYOS_VERSION>/` directory. The client requests
`catalog.tsv` and `debian.tsv` there. `SHA256SUMS` is for publisher checks.
The client validates the TSV formats and sizes. It does not authenticate
the list against a signed manifest. The mirror supplies metadata only.
Debian package downloads still use LXE's configured repository.

### Catalog format

To publish changes, edit the UTF-8 TSV before tagging the release. Preserve
the first line, `anyos-store-v1`, `bookworm` and `amd64` separated by tabs.
Each following row contains status (`tested`, `limited` or `experimental`),
package ID, display name, category, brief description and a comma-separated
list of aliases. End the file with a newline. Package IDs are restricted to
Debian name characters. Rows contain no installer commands, URLs or options.
Keep the file within 512 entries and 128 KiB.

Every description is also in the translations for German, French and Italian. A
test names the missing ones. The list shows the first sentence, so say there what
the program is. What does not work follows after it.

The headerless `debian.tsv` has one tab-separated package ID, display name
and category per line. End it with a newline and keep it within 4,096
unique entries and 128 KiB. The desktop search index and application artwork come from
[Debian AppStream](https://deb.debian.org/debian/dists/bookworm/main/dep11/).
To refresh the index, download `Components-amd64.yml.gz` there and run the
generator with PyYAML installed.

```sh
python3 apps/store/generate_debian.py Components-amd64.yml.gz apps/store/debian-icons.tsv > apps/store/debian.tsv
```

For packages with several programs, prefer a matching desktop ID or a title
that matches the package name with spaces converted to hyphens. Next try the
title without spaces. Keep the first entry on ties. The title, icon and
details all use the same component.

### Icons

The Store shows the original icon of a program and changes nothing about it.
It takes the first of these that exists:

1. `Icon.ico` of the installed application.
2. For Android apps, the icon in the catalog of their source.
3. The icon in [vendor-icons.tsv](../apps/store/vendor-icons.tsv). Each line
   has an ID, the size, the SHA-256 and the address at the vendor.
   The IDs of macOS programs begin with `mac/`. For a Windows edition,
   `windows/` precedes the exact WinGet or Microsoft Store product ID.
   The Store only uses addresses pinned in this table. If there is no
   Windows entry, a curated cross-platform identity can supply the icon.
4. For Debian packages, the icon of Debian AppStream in 128 pixels, or in 64
   where Debian has no larger one.

Without a network the Store shows a placeholder. It asks for the missing icons
again when an adapter has a link, with a pause that grows from 3 seconds to
5 minutes. This also applies to failed downloads of Debian AppStream icon
archives. The Store retries only the missing sizes and skips completed
downloads that fail verification.

Icons are loaded when they are needed and kept in the cache of the Store.
A file with another size or SHA-256 is refused. No icon of a vendor is part of
the repository or of the image. While an icon is on its way, or if there is
none, a plain grey box stands in. Command line programs without an icon of
their own show the symbol of their category.

To compare an Android icon before and after a cold boot, run this on a
clean image with Android support and the stock English desktop.

```sh
python3 tests/compat/store_axe.py --offline-reinstall --image build/common-base/clean/anyos-uefi.img --nvme --output build/aegis-icons
```

Compare Aegis in `install-installed-detail.png` with the Dock in
`verify-cached.png`, the app menu in `verify-launcher.png` and My Applications
in `verify-finder.png`. The test captures the images for visual inspection.
On clean base `c474777bdd97` all four showed the same blue Aegis logo.

Every icon needs a SHA-256.
Prefer an address that names a version or a commit, its picture never changes.
If a vendor exchanges a picture at another address, computers that already have
the listed one keep it, and others show the grey box. This finds such changes:

```sh
python3 tests/compat/vendor_icons.py
```

Look at the new picture, then take it over with `--write`. Claude Code and Microsoft Teams (Web)
are also listed in `libs/liblxecore/src/vendor_icon.rs`, because their
packages have no icon. A test compares both places.

To seed a release image with the Debian icons for offline use, run one of these
commands with the staged filesystem root before packaging the image.

```sh
python3 apps/store/stage_icons.py "$STAGED_ROOT" --archives FOLDER
python3 apps/store/stage_icons.py "$STAGED_ROOT"
```

The first command takes `icons-64x64.tar.gz` and `icons-128x128.tar.gz` from a
folder, the second one fetches them from Debian. When updating them, change size
and SHA-256 in both `stage_icons.py` and `src/art.rs`. The Blender feature uses the project's
[Cycles render](../assets/screenshots/anyos-blender-cycles.png).

## Checks

To check Get during a gallery update, use a fresh English desktop with
Android support and an empty screenshot cache. Run each command in its
own snapshot. The test requires the gallery to change while Get is
pressed or focused. It checks that releasing the mouse or pressing Enter
starts the F-Droid signature check. It stops before installation finishes.

```sh
python3 tests/compat/store_gallery.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/gallery-mouse
python3 tests/compat/store_gallery.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/gallery-key --keyboard
```

```sh
rustc +stable --edition 2021 --crate-type rlib --crate-name libaxe -o /tmp/liblibaxe.rlib libs/libaxe/src/source.rs
rustc +stable --edition 2021 --test tests/compat/store.rs --extern libaxe=/tmp/liblibaxe.rlib -o /tmp/store-test
/tmp/store-test
rustc +stable --edition 2021 --test tests/compat/store_market.rs -o /tmp/store-market-test
/tmp/store-market-test
cargo +stable test --release --features host --target x86_64-unknown-linux-gnu --manifest-path libs/libmxecore/Cargo.toml --lib
python3 tests/compat/store_mxe.py --output build/store-mxe
python3 tests/compat/store_mxe_download.py --image build/common-base/clean/anyos-uefi.img --nvme --output build/store-office
python3 tests/compat/store_lxe.py build/common-base/clean/anyos-uefi.img --package xzoom --nvme
python3 tests/compat/store_lxe.py build/anyos-uefi.img --package code
python3 tests/compat/store_lxe.py build/common-base/clean/anyos-uefi.img --package claude-progress
python3 tests/compat/store_lxe.py build/common-base/clean/anyos-uefi.img --package local-cancel --nvme
python3 tests/compat/store_lxe.py build/common-base/clean/anyos-uefi.img --package chrome-cancel --nvme
```

The XZoom check declines the first Linux request (exit 77) and retries
directly from Get. It expects no alert or extra LXE launch between the two
attempts. After installation it selects Remove and declines that request
as well. Open must still launch XZoom and display its first window without
an intervening error alert.

The two file cancellation checks require a test account that has already
accepted the Store terms, an empty Downloads folder and
`dpkg-deb` on the host. A temporary overlay supplies a generated Debian
package with a long filename containing spaces. They decline the first LXE request, then check
that retrying opens the file picker before a second LXE invocation.
A missing approval should leave one neutral status line with the retry
action. No alert should need dismissal. Package errors still show an alert.
Add `--install-dependencies` to either command for the online test. It
approves LXE setup and Debian dependencies together, checks that the last
requested dependency was installed, then declines the separate local file
request and checks the picker again. Both variants stop before installing
Minecraft Launcher or Google Chrome.

For a separate LXE check, run
`python3 tests/compat/lxe_local_setup.py --nvme --output build/lxe-local-setup`
with a clean base and `dpkg-deb` on the host. A single approval covers LXE
setup, the generated file `/local setup probe.deb` and its declared dependency
XZoom. This terminal test checks that LXE receives the full path with spaces.
The Store also requests runtime libraries that a vendor may omit from the
package metadata.

Add `--check-package-name` to test `lxe pkg install-for <package> <file.deb>`.
The test first requests a different name, then retries the same file with
`setup-probe`. LXE compares the Debian control field `Package` with the
requested name before resolving dependencies from the file. The check
uses the bytes LXE will install. A name match cannot verify the publisher.

For the Store check, use a fresh disposable English desktop with empty
Downloads, access to Debian mirrors and Pillow on the host. Pass the built
Store and LXE binaries from the same revision. Use a new output directory
for each run.

```sh
python3 tests/compat/lxe_local_setup.py --nvme --output build/store-mismatch \
  --store-mismatch "/path/to/App Store.app/App Store" --lxe /path/to/lxe
```

This variant selects the generated `local setup probe.deb` on the Chrome
page and approves both requests. The first invocation installs the separately
requested Linux libraries. The second must report a package name mismatch
and exit 1 before installing XZoom or `setup-probe`. The test compares the
file selection button before and during the alert, then reopens the picker
without another LXE launch. It needs no Chrome installer. Use this variant
separately from `--check-package-name`.

To check two pending updates for one app, use a disposable overlay with a
fresh personal account and no personal Android catalog. Copy the Logseq row
from `apps/store/android.tsv` to `/System/share/store/android.tsv` in the
overlay and set its fifth field to `2` (update available). Add a test
`/Applications/Logseq.app/Info.conf` with these lines before booting.

```ini
name=Logseq
version=1.0
mxe_id=com.logseq.logseq
```

Open **Updates** and check for a single Logseq row. Both cards should show
**Update available**. Switch from macOS to Android and back. The download
size, description and selection should follow the card. Return to the list
and check that the row still appears once. These are simulated installation
records. Do not start an update with them. The host test also checks which
pending edition is selected when the catalog order changes.

The online tests use a fresh desktop in a disposable snapshot. The default
test covers denial and retry,
opening and reopening package details, both administrator approvals and the
first XZoom window. [Desktop magnification remains open](https://github.com/brianmayclone/anyos/issues/486).

`store_mxe.py` installs a small Mac program from search, opens it, and
removes it again. It downloads the program from its maker.

For the larger LibreOffice download, use a clean image with Store and
`mxe` built from the same catalog as the test. The English desktop must
have the macOS edition selected by default. The test checks the vendor
URL and version, verification followed by unpacking, publication of the
application bundle and the exit status of the Store's MXE child.
Add `--open-app` to click Open, allow the installed bundle to start and
record its process launch. Inspect `verify-opened.png` to see which
window appeared. Use `mxe_libreoffice.py` for the separate editing check.

On clean base `c474777bdd97`, the original catalog rejected the complete
301,958,954-byte download at verification. With Store and MXE rebuilt
from `be81d8e33e23`, the same base installed LibreOffice 26.8.4.1.
The Store marked the macOS edition as installed and offered Open.
With `--open-app`, Open displayed the LibreOffice Start Center with
Writer, Calc and Impress choices. At 1024×768 the logo overlapped the
next choice below Impress ([#3025](https://github.com/brianmayclone/anyos/issues/3025)).

On the same 1024×768 desktop, maximizing the initial 819×535 Start
Center made Draw Drawing, Math Formula and Base Database fully visible
above the logo. In a separate fresh guest, choose Draw Drawing after
maximizing, dismiss the welcome dialog with Escape, press F2, click
the page and type `anyOS Draw`. Press Escape, then Ctrl+S and accept
the default name. Draw kept the text box visible after saving and
the guest recorded an 8,879-byte write to `Untitled 1.odg`. The file
was not reopened. Math and Base were only checked visually.

To compare icons, check the installed Store detail and the Dock while
LibreOffice is running. Quit with Ctrl+Q, then search for LibreOffice
in the app menu and in Finder under Applications. All four showed the
white document with the folded corner. MXE converted the icon named by
`CFBundleIconFile` into an 8,046-byte `Icon.ico` for this release.

To repeat the separate Writer check in the same guest, choose Writer
Document, dismiss the welcome dialog with Escape and type
`Hello anyOS 2 + 2 = 4.` on the page. Press Ctrl+S and accept the
default name in Documents. Writer showed seven words and 22 characters
before and after saving. The guest logged a completed 8,615-byte write
to `Untitled 1.odt`. This run did not reopen the file or test an
existing Linux installation.

The Claude progress check uses a fresh image without a preinstalled LXE
runtime. It checks for a visible progress bar, launches Terminal from the
Dock and verifies that setup continues after the first Terminal frame.
It ends the disposable VM before installing Claude.

Use a 6 GiB or larger guest disk for the VS Code test. It starts with
**Get** in Discover, waits for LXE setup and Microsoft package verification,
then checks that **Open** starts the packaged editor. Inspect the final
screenshot to confirm the workbench is visible. The test requires the stock
English desktop at 1024 × 768 and the test image’s standard user and
administrator accounts.

On a clean offline desktop, verify native browsing, search for
`libreoffice-calc` and check that a tested LibreOffice entry appears.
Select Blender and cancel the LXE setup prompt. On a networked test image
with enough disk space, install `feh` and check its **Details** page.
Its upstream launcher is hidden. To check a visible desktop shortcut, install
Audacity and open it directly from Applications.
