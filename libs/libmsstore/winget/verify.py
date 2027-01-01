"""Audit the local catalog against a pinned WinGet revision. Requires PyYAML."""
import csv
from pathlib import Path
import urllib.request

import yaml


REVISION = "973e43d84bddeade054d21760577d42303015780"
BASE = f"https://raw.githubusercontent.com/microsoft/winget-pkgs/{REVISION}/"
HERE = Path(__file__).parent
# WinGet ID, version, upstream type and scope of the selected x64 package.
PACKAGES = (
    ("7zip.7zip", "26.06", "exe", "machine"),
    ("Notepad++.Notepad++", "8.9.9.1", "nullsoft", "machine"),
    ("PuTTY.PuTTY", "0.85.0.0", "wix", "machine"),
    ("SumatraPDF.SumatraPDF", "3.6.1", "exe", "user"),
    ("VideoLAN.VLC", "3.0.24", "nullsoft", "machine"),
    ("Inkscape.Inkscape", "1.4.4", "wix", "machine"),
)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def read(path):
    with urllib.request.build_opener(NoRedirect).open(BASE + path, timeout=15) as result:
        return result.read().decode("utf-8-sig").replace("\r\n", "\n")


def fields(identifier, version, kind, scope):
    path = identifier[0].lower() + "/" + identifier.replace(".", "/")
    root = f"manifests/{path}/{version}/{identifier}."
    manifest = yaml.safe_load(read(root + "installer.yaml"))
    locale = yaml.safe_load(read(root + "locale.en-US.yaml"))
    for source in (manifest, locale):
        if (source["PackageIdentifier"], str(source["PackageVersion"])) != (identifier, version):
            raise ValueError(f"{root} unexpected package or version")
    [installer] = [manifest | item for item in manifest["Installers"]
                   if item["Architecture"] == "x64" and item.get("Scope", manifest.get("Scope")) == scope
                   and item.get("InstallerType", manifest.get("InstallerType")) == kind]
    url = installer["InstallerUrl"]
    if kind == "wix" and url.endswith(".msi"):
        kind = "msi"
    silent = installer.get("InstallerSwitches", {}).get("Silent", "")
    return [identifier, version, locale["PackageName"], locale["Publisher"], locale["License"],
            locale["PackageUrl"], url, installer["InstallerSha256"].lower(), kind, scope,
            silent if silent in ("/S", "/VERYSILENT", "/SP-", "/quiet", "/norestart") else ""]


def main():
    if (HERE / "LICENSE").read_text(encoding="utf-8").strip() != read("LICENSE").strip():
        raise ValueError("Upstream license differs")
    with (HERE / "catalog.tsv").open(encoding="utf-8") as file:
        for row, package in zip(csv.reader(file, delimiter="\t"), PACKAGES, strict=True):
            if len(row) != 13 or row[:-2] != fields(*package) or not all(row[-2:]):
                raise ValueError(f"Check catalog row for {package[0]}")
            print(package[0], package[1], "OK")


if __name__ == "__main__":
    main()
