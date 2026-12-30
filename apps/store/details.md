# Offline Store details

The Store can read the tables without a network connection. The English
and German descriptions in `details-text.tsv` are written for anyOS.
Leave unknown fields empty. Do not copy upstream descriptions or include
image files in the tree. Screenshot addresses come from the source catalog,
except for Firefox ESR which uses Debian Screenshots and may show an older
release. Pictures must be fetched separately, on demand.

Use these snapshots to reproduce the tables.

* [Debian Bookworm main](https://deb.debian.org/debian/dists/bookworm/main/)
  provides `dep11/Components-amd64.yml.gz` and `binary-amd64/Packages.xz`.
  Verify the signed [InRelease](https://deb.debian.org/debian/dists/bookworm/InRelease)
  with the Debian keys in `libs/liblxecore/keys` and compare both SHA-256
  entries. AppStream supplies project facts and image paths. Use the same
  desktop component as `generate_debian.py`.
* [F-Droid](https://f-droid.org/repo/) provides `entry.jar` and `index-v2.json`.
  Verify them with `sh tests/axe/test_fdroid.sh fdroid entry.jar index-v2.json`.
  Match only the F-Droid rows and versions of `android.tsv`. The download
  is the selected APK. Permissions are manifest declarations. A trailing
  ellipsis indicates a shortened list. Installed size is unknown.

After verifying a new snapshot, update INPUTS in `generate_details.py`.
Run `python3 apps/store/generate_details.py DIRECTORY` with the three data
files in DIRECTORY (Python 3.11 and PyYAML). Run
`python3 -m unittest discover -s tests/compat -p 'test_*details*.py'`.
Check both tables into the same revision as the generator update.

Fields are separated by tabs, without a header. In order they are ID,
publisher, website, version, download bytes, installed bytes, license,
description, up to four HTTPS screenshot URLs separated by spaces,
permissions, language and an optional final `estimate` marker. A literal
`\n` in the description separates paragraphs.

Debian estimates include dependencies and helper packages once per install,
excluding the LXE package set in `scripts/lxe-bookworm-amd64.lock.json`.
The Store can add one-time setup separately. The estimate follows the LXE
selection rules for alternatives and providers, without simulating package
scripts, user changes or a live update. Installed size uses Debian's
Installed-Size in KiB. Missing plans have no total. Keep `details_sizes.py`
in sync with `liblxecore` package resolution, removal support and setup.
