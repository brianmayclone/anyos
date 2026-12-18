# App Store

Open **App Store** in Applications. Discover shows two featured apps and a
selection of editorial recommendations. Search covers both anyOS and LXE.
To browse one source, choose **anyOS** or **Debian** in the sidebar. Use the
arrows next to the page number to see more entries.

![Discover on the anyOS desktop](../assets/screenshots/anyos-store-discover.png)

## Installing software

Native apps can be opened from their installed bundles. The Store uses
`apkg` to install, upgrade and remove packages it manages. **Refresh**
updates the native index and checks GitHub for new LXE metadata. The
**Updates** view currently covers native packages.

Linux apps show a status based on checks performed under LXE.

| Badge | Meaning |
|---|---|
| Tested | The workflow in the description has been exercised on anyOS. |
| Tested, limited | A partial check succeeded or a known limitation remains. See details before installation. |
| Experimental | No anyOS compatibility test has been recorded. The package may fail to install or run. |

1. Select **Get** or open the app details. Review the status and requirements.
2. If the Linux environment is missing, choose **Install LXE and app** or
   **Cancel**. The Store verifies readiness again after setup and before
   running the installer. If setup fails, retry from the app details.
3. Follow the progress bar at the bottom of the window. Percentages apply
   to the current phase, such as downloading or unpacking packages. When
   the total is unknown, the Store shows the phase without a percentage.
4. Once installation finishes, open desktop apps directly from
   **Applications** in Finder. `lxe apps` refreshes these shortcuts. A
   package can include several launchers or none. Command-line tools and
   desktop entries marked `NoDisplay=true` stay out of Finder.

![App Store downloading packages for feh at 19 percent](../assets/screenshots/anyos-store-progress.png)

During initial setup, LXE checks that the Debian package list includes the
dependencies for APT. If the cached list is incomplete, the Store and LXE
Manager automatically refresh it and retry. If setup still fails, check
network access to the Debian mirror before retrying.

## Finding Debian software

The local Debian index covers desktop packages from Bookworm main on amd64.
If a package is missing from this index, try its exact Debian package ID.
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
Mosaic Studio takes the Linux x86-64 executable built from the project
example. [ChatGPT and Claude](lxe/vendor-desktops.md) use the built-in
`lxe desktop-install` command. Geekbench downloads
the pinned Linux x64 archive and verifies its SHA-256 before extraction.
Installation runs no benchmarks. Running a benchmark separately can upload
results and system information to the vendor.

## Container tools

Search for **Podman** or **Docker Engine** to install the Debian packages.
These are command-line tools. The version checks for `podman`, `docker` and
`dockerd` passed. See the [container tests](https://github.com/brianmayclone/anyos/issues/349)
for the current status of image downloads and local execution.

## Catalog and release images

The app embeds [catalog.tsv](../apps/store/catalog.tsv). On launch it checks
the same file in the GitHub tag `v<ANYOS_VERSION>`. If no usable file is
available there, it tries `main`. A validated copy is cached under
`/System/etc/apkg/lxe-v<ANYOS_VERSION>.tsv`. The built-in entries remain
available offline. A shorter or older catalog cannot downgrade tested apps
to experimental. Search resolves package IDs, names and aliases, including
case variations, desktop file names and Debian architecture qualifiers.

To publish changes, edit the UTF-8 TSV before tagging the release. Preserve
the first line, `anyos-store-v1`, `bookworm` and `amd64` separated by tabs.
Each following row contains status (`tested`, `limited` or `experimental`),
package ID, display name, category, brief description and a comma-separated
list of aliases. End the file with a newline. Package IDs are restricted to
Debian name characters. Rows contain no installer commands, URLs or options.
Keep the file within 512 entries and 128 KiB.

The desktop search index and application artwork come from
[Debian AppStream](https://deb.debian.org/debian/dists/bookworm/main/dep11/).
To refresh the index, download `Components-amd64.yml.gz` there and run the
generator with PyYAML installed.

```sh
python3 apps/store/generate_debian.py Components-amd64.yml.gz > apps/store/debian.tsv
```

The Store prefers each installed bundle's `Icon.ico`. The optional Bookworm
icon archive supplies artwork for uninstalled Debian apps. Where it is
unavailable, the Store uses system icons. To seed a release image for
offline use, run one of these commands with the staged filesystem root
before packaging the image.

```sh
python3 apps/store/stage_icons.py "$STAGED_ROOT" --archive icons-64x64.tar.gz
python3 apps/store/stage_icons.py "$STAGED_ROOT"
```

The second command fetches the archive from Debian. Without preloading,
the Store requests the archive in the background on first use and caches it
after verification. This requires no extra network step during OS boot or
an ordinary build. When updating artwork, verify the upstream archive and
update the SHA-256 in both `stage_icons.py` and `src/art.rs` along with the
archive length in `src/art.rs`. The Blender feature uses the project's
[Cycles render](../assets/screenshots/anyos-blender-cycles.png).

## Checks

```sh
rustc +stable --edition 2021 --test tests/compat/store.rs -o /tmp/store-test
/tmp/store-test
```

On a clean offline desktop, verify native browsing, search for
`libreoffice-calc` and check that a tested LibreOffice entry appears.
Select Blender and cancel the LXE setup prompt. On a networked test image
with enough disk space, select `feh`, confirm setup and wait for **Installed**.
Its upstream launcher is hidden. To check a visible desktop shortcut, install
Audacity and open it directly from Applications.
