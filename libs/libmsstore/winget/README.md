# Offline WinGet selection

The six entries come from [microsoft/winget-pkgs at 973e43d8](https://github.com/microsoft/winget-pkgs/tree/973e43d84bddeade054d21760577d42303015780/manifests)
on 30 December 2026. The [MIT license](LICENSE) applies to the manifest
data. Each application has its own license. No installers are bundled.

Each line in `catalog.tsv` contains 13 tab-separated fields in this order.

1. PackageIdentifier, PackageVersion
2. PackageName, Publisher, License and PackageUrl from the English locale
3. InstallerUrl, InstallerSha256 (lowercase), installer type, scope and
   explicit silent switch from one x64 installer
4. Category and short description written for anyOS

The two WiX packages use MSI files, so the installer type is `msi`.
Only the explicit `/S` for 7-Zip is retained. SumatraPDF's custom switches
are omitted. The English locale describes the catalog entry. Installer
language, file size and screenshots are unspecified.

To audit the selection, run `python3 libs/libmsstore/winget/verify.py`
with Python 3.10+ and PyYAML. It reads the pinned license and manifests
from GitHub, refuses redirects and compares the fields above. It never
fetches the installers. This check is separate from the offline build.
