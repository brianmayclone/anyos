#!/usr/bin/env python3
"""Generate offline App Store details from pinned catalog snapshots."""
import argparse
import gzip
import hashlib
import json
import lzma
from pathlib import Path
import re
from urllib.parse import urlsplit

import yaml

import details_android
from details_sizes import sizes

HERE = Path(__file__).resolve().parent
MEDIA = "https://appstream.debian.org/media/bookworm"
# Compare refreshed indexes and verify their signatures before updating these.
INPUTS = {
    "Components-amd64.yml.gz": "dfaa966b65461cd7f5af43c182fd32ed58deb07cfcdb3f5f23f41a962b2a8c79",
    "Packages.xz": "9e0b5aabb2465b3d2e7a7fe27f9913846277833f7a2826e7767acccff5b588c5",
    "index-v2.json": "c93fdba11e2c45be8677086e3b191931b7ba567133255398bb0905796e1d6ab5",
}


def table(path):
    for line in path.read_text(encoding="utf-8").splitlines():
        yield line.split("\t")


def clean(field):
    if not isinstance(field, str):
        return ""
    return " ".join("".join(c if c.isprintable() else " " for c in field).split())


def website(value):
    if not isinstance(value, str) or clean(value) != value or re.search(r'[\s\\<>"]', value):
        return ""
    try:
        parts = urlsplit(value)
        if parts.scheme == "https" and parts.hostname and parts.username is None and parts.port in (None, 443):
            return value
    except ValueError:
        pass
    return ""


def images(component):
    for shot in component.get("Screenshots") or ():
        # The smaller DEP-11 URLs are not always published.
        path = (shot.get("source-image") or {}).get("url", "")
        if re.fullmatch(r"(?:[a-zA-Z0-9_+-][a-zA-Z0-9._+-]*/)+screenshots/[a-zA-Z0-9_-]+\.(?:png|jpg|jpeg)", path):
            yield MEDIA + "/" + path


def components(stream, ids):
    entries = yaml.load_all(stream, Loader=getattr(yaml, "CSafeLoader", yaml.SafeLoader))
    header = next(entries)
    if header["Origin"] != "debian-bookworm-main" or header["MediaBaseUrl"] != MEDIA:
        raise ValueError("Expected Debian bookworm main metadata")
    selected = {}
    for entry in entries:
        if not entry or entry.get("Type") != "desktop-application":
            continue
        key = entry.get("Package")
        if key not in ids:
            continue
        # Same tie-break as generate_debian.py, including the first match.
        title = clean(entry.get("Name", {}).get("C", key))
        stem = entry.get("ID", "").removesuffix(".desktop").rsplit(".", 1)[-1]
        named = key in (stem.lower(), title.lower().replace(" ", "-"))
        if key in selected and (selected[key][0] or not named):
            continue
        author = (entry.get("DeveloperName") or {}).get("C", "")
        link = (entry.get("Url") or {}).get("homepage", "")
        selected[key] = (named, (author, website(link), entry.get("ProjectLicense"), " ".join(images(entry))))
    # Firefox ESR is in Packages and catalog.tsv but lacks a desktop entry here.
    if "firefox-esr" in ids and "firefox-esr" not in selected:
        selected["firefox-esr"] = (True, ("Mozilla", "https://www.mozilla.org/firefox/enterprise/",
                                           "MPL-2.0", "https://screenshots.debian.net/screenshot/firefox-esr"))
    return {key: values for key, (_, values) in selected.items()}


def linux_rows(data):
    ids = {row[0] for row in table(HERE / "debian.tsv")}
    ids.update(row[1] for row in table(HERE / "catalog.tsv") if len(row) >= 5)
    lock = HERE.parents[1] / "scripts/lxe-bookworm-amd64.lock.json"
    installed = set(json.loads(lock.read_text())["packages"])
    with lzma.open(data / "Packages.xz", "rt", encoding="utf-8") as stream:
        plans = sizes(stream, ids, installed)
    with gzip.open(data / "Components-amd64.yml.gz", "rt", encoding="utf-8") as stream:
        metadata = components(stream, ids)
    for key in sorted(plans.keys() | metadata.keys()):
        author, link, license_id, pictures = metadata.get(key, ("",) * 4)
        version, download, unpacked = plans.get(key, ("",) * 3)
        yield (key, author, link, version, str(download), str(unpacked), license_id, "",
               pictures, "", "en", "estimate" if version else "")


def android_rows(data):
    versions = {row[0]: row[2] for row in table(HERE / "android.tsv") if row[-1] == "fdroid"}
    with (data / "index-v2.json").open(encoding="utf-8") as stream:
        index = json.load(stream)
    for row in details_android.rows(index, set(versions)):
        # Do not advertise one build's size or permissions for another.
        if not row[3] or row[3] != versions[row[0]]:
            continue
        yield row


def write(rows, descriptions, stream):
    for row in rows:
        key, author, link, version, download, installed, license_id, _, pictures, privacy, _, flag = map(clean, row)
        if len(privacy) > 512:
            privacy = privacy[:510].rsplit(", ", 1)[0] + " …"
        urls = list(dict.fromkeys(u for u in pictures.split() if len(u) <= 512 and website(u)))[:4]
        if not any((author, link, download, license_id, urls, privacy, key in descriptions)):
            continue
        for language, text in descriptions.get(key, {"en": ""}).items():
            fields = [key, author, website(link), version, download, installed, license_id,
                      clean(text), " ".join(urls), privacy, language]
            if flag:
                fields.append(flag)
            print(*fields, sep="\t", file=stream)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("data", type=Path)
    parser.add_argument("--out", type=Path, default=HERE)
    args = parser.parse_args()
    for name, digest in INPUTS.items():
        with (args.data / name).open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise ValueError(f"Unexpected snapshot of {name}")
    descriptions = {}
    for key, en, de in table(HERE / "details-text.tsv"):
        descriptions[key] = {"en": en, "de": de}
    for platform, source in [("linux", linux_rows), ("android", android_rows)]:
        path = args.out / f"details-{platform}.tsv"
        with path.open("w", encoding="utf-8") as stream:
            write(source(args.data), descriptions, stream)


if __name__ == "__main__":
    main()
