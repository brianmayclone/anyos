#!/usr/bin/env python3
"""Get the sources of the Android system files in exactly the versions that AXE is built from.

fetch.py FOLDER             everything, about 60 GB
fetch.py --extras FOLDER    only the few parts that are not in Android's own source tree

projects.tsv lists the projects of Android with their commits, extras.tsv the other parts,
changes.patch what AXE changes, device/ its own build files. A run that was cut off goes on
where it was. Nothing of the sources is started here.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import time
import urllib.request
import xml.etree.ElementTree as ET
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
SERVER, TAG = "https://android.googlesource.com/", "refs/tags/android-14.0.0_r75"
DEVICE = "device/anyos/axe"


def rows(name):
    with (HERE / name).open() as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def download(address):
    for attempt in range(6):
        try:
            with urllib.request.urlopen(urllib.request.Request(address, headers={"User-Agent": "curl/8"}), timeout=120) as reply:
                return reply.read()
        except OSError as error:
            problem = error
            time.sleep(20 * attempt)
    raise SystemExit(f"{address}: {problem}")


def git(folder, *arguments):
    env = dict(os.environ, GIT_LFS_SKIP_SMUDGE="1", GIT_TERMINAL_PROMPT="0", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
    subprocess.run(["git", "-c", "core.hooksPath=/dev/null", "-c", "advice.detachedHead=false", "-C", folder, *arguments],
                   env=env, check=True, stdout=subprocess.DEVNULL)


def merge(source, target):
    """A project may lie inside the folder of another one."""
    target.mkdir(parents=True, exist_ok=True)
    for entry in list(source.iterdir()):
        place = target / entry.name
        if entry.is_dir() and not entry.is_symlink() and place.is_dir() and not place.is_symlink():
            merge(entry, place)
        else:
            entry.replace(place)
    source.rmdir()


def project(root, row):
    done = root / ".fetched" / row["project"].replace("/", "_")
    if done.exists() and done.read_text() == row["commit"]:
        return
    for attempt in range(5):
        work = root / ".work" / done.name
        shutil.rmtree(work, ignore_errors=True)
        work.mkdir(parents=True)
        try:
            git(work, "init", "-q")
            git(work, "remote", "add", "origin", SERVER + row["project"])
            some = row["parts"] not in ("all", "none")
            if some:
                git(work, "config", "remote.origin.promisor", "true")
                git(work, "config", "remote.origin.partialclonefilter", "blob:none")
                git(work, "sparse-checkout", "set", *row["parts"].split(","))
            git(work, "fetch", "-q", "--depth", "1", *(["--filter=blob:none"] if some else []), "origin", row["commit"])
            git(work, "checkout", "-q", "FETCH_HEAD")
            shutil.rmtree(work / ".git")
            merge(work, root / row["path"])
            done.parent.mkdir(exist_ok=True)
            done.write_text(row["commit"])
            return
        except subprocess.CalledProcessError:
            time.sleep(25 * (attempt + 1))
    raise SystemExit(f"{row['project']}: could not be fetched")


def links(root):
    """The links and copies between projects that the manifest of Android asks for."""
    import base64
    manifest = base64.b64decode(download(f"{SERVER}platform/manifest/+/{TAG}/default.xml?format=TEXT"))
    for entry in ET.fromstring(manifest).iter("project"):
        folder = root / entry.get("path", entry.get("name"))
        for link in entry:
            if link.tag not in ("linkfile", "copyfile") or not (folder / link.get("src")).exists():
                continue
            place = root / link.get("dest")
            if ".." in Path(link.get("dest")).parts:
                raise SystemExit("The manifest points outside of the sources")
            place.parent.mkdir(parents=True, exist_ok=True)
            place.unlink(missing_ok=True)
            if link.tag == "linkfile":
                place.symlink_to(os.path.relpath(folder / link.get("src"), place.parent))
            else:
                shutil.copy2(folder / link.get("src"), place)


def extras(target):
    for row in rows("extras.tsv"):
        place, part = target / row["path"], row["part"]
        if row["source"].startswith("third_party/"):  # anyOS has it already. Only the listed files are needed.
            archive = HERE.parents[1] / row["source"]
            if hashlib.sha256(archive.read_bytes()).hexdigest() != row["version"]:
                raise SystemExit(f"{row['source']}: not the expected file")
            wanted = set((HERE / "device" / row["path"] / part).read_text().split())
            with tarfile.open(archive) as files:
                for member in files:
                    name = member.name.partition("/")[2]
                    if name in wanted and member.isfile():
                        wanted.remove(name)
                        (place / name).parent.mkdir(parents=True, exist_ok=True)
                        (place / name).write_bytes(files.extractfile(member).read())
            if wanted:
                raise SystemExit(f"{row['source']} has no {', '.join(sorted(wanted))}")
            continue
        if row["source"].startswith("https://"):
            data = download(row["source"])
            if part == ".":
                if hashlib.sha256(data).hexdigest() != row["version"]:
                    raise SystemExit(f"{row['source']}: not the expected file")
                with ZipFile(io.BytesIO(data)) as archive:
                    archive.extractall(place, [n for n in archive.namelist() if not n.startswith("META-INF")])
                continue
        else:
            data, part = download(f"{SERVER}{row['source']}/+archive/{row['version']}/{part}.tar.gz"), ""
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            for member in archive:
                name = member.name
                if part:  # an archive of the whole project
                    _, _, name = name.partition("/")
                    if name == "LICENSE.txt":
                        name = "LICENSE"
                    elif name.startswith(part + "/"):
                        name = name[len(part) + 1:]
                    else:
                        continue
                if member.isfile() and ".." not in Path(name).parts and not name.startswith("/"):
                    (place / name).parent.mkdir(parents=True, exist_ok=True)
                    (place / name).write_bytes(archive.extractfile(member).read())
    # Tests, and what is only for other systems
    for folder in (*target.glob("annotation*/src/*[tT]est"), *target.glob("annotation/src/nonJvmMain"), *target.glob("audio/policy"),
                   *(p for p in (target / "clikt").iterdir() if p.is_dir() and p.name not in ("commonMain", "jvmMain"))):
        shutil.rmtree(folder)


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("folder", type=Path)
    cli.add_argument("--extras", action="store_true")
    args = cli.parse_args()
    root = args.folder.resolve()
    root.mkdir(parents=True, exist_ok=True)
    if args.extras:
        extras(root)
        shutil.copytree(HERE / "device", root, dirs_exist_ok=True)
        return
    # Outer projects first: others lie inside of them.
    todo = sorted(rows("projects.tsv"), key=lambda row: (row["path"].count("/"), row["path"]))
    with ThreadPoolExecutor(2) as pool:
        list(pool.map(lambda row: project(root, row), todo))
    links(root)
    extras(root / DEVICE)
    shutil.copytree(HERE / "device", root / DEVICE, dirs_exist_ok=True)
    changed = root / ".fetched/changes"
    if not changed.exists():
        subprocess.run(["patch", "-p1", "-s", "-d", root, "-i", HERE / "changes.patch"], check=True)
        changed.touch()


if __name__ == "__main__":
    main()
