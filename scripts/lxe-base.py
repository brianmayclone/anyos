#!/usr/bin/env python3
"""Build a versioned Debian main overlay for a clean anyOS LXE image."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import ssl
import subprocess
import tempfile
import tarfile

ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "scripts/lxe-bookworm-amd64.lock.json"
MIRROR = "https://deb.debian.org/debian"
GUEST = "/System/var/lxe/rootfs"
SUITE = "bookworm"
ARCH = "amd64"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def seeds():
    config = (ROOT / "libs/liblxecore/src/config.rs").read_text()
    value = re.search(r'DEFAULT_BOOTSTRAP_SEED: &str =\s*"([^"]+)"', config)
    tools = re.search(r'OFFLINE_DEVELOPMENT_SEED: &str =\s*"([^"]+)"', config)
    require(value and tools, "cannot find LXE desktop and offline development seeds")
    return value[1].split(",") + tools[1].split(",")


def records(path):
    # APT may store downloaded lists compressed, irrespective of HTTP encoding.
    with subprocess.Popen(["/usr/lib/apt/apt-helper", "cat-file", path],
                          stdout=subprocess.PIPE, text=True, errors="replace") as proc:
        record = {}
        for line in proc.stdout:
            if line == "\n":
                if record:
                    yield record
                record = {}
            elif line[0].isspace():
                record[key] += "\n" + line.strip()
            else:
                key, value = line.split(":", 1)
                record[key] = value.strip()
        if record:
            yield record
        require(proc.wait() == 0, f"invalid APT list: {path.name}")


def lock_from_indexes(work):
    lists = work / "lists"
    wanted = {digest(p) for p in (work / "archives").glob("*.deb")}
    packages, sources = {}, {}
    for entry in records(next(lists.glob("*_main_binary-amd64_Packages*"))):
        sha = entry.get("SHA256")
        if sha not in wanted:
            continue
        name, version = entry["Package"], entry["Version"]
        src = entry.get("Source", name).split()
        source = src[0] + "=" + (src[1].strip("()") if len(src) == 2 else version)
        require(name not in packages and entry["Architecture"] in ("amd64", "all"), name)
        packages[name] = dict(version=version, source=source, file=entry["Filename"],
                              size=int(entry["Size"]), sha256=sha)
        wanted.remove(sha)
    require(not wanted and set(seeds()) <= packages.keys(), "incomplete Debian closure")
    required = {pkg["source"] for pkg in packages.values()}
    for entry in records(next(lists.glob("*_main_source_Sources*"))):
        ident = entry["Package"] + "=" + entry["Version"]
        if ident not in required:
            continue
        files = []
        for line in entry["Checksums-Sha256"].strip().splitlines():
            sha, size, name = line.split()
            files.append(dict(file=entry["Directory"] + "/" + name, size=int(size), sha256=sha))
        require(any(f["file"].endswith(".dsc") for f in files), ident)
        sources[ident] = sorted(files, key=lambda x: x["file"])
    require(required == sources.keys(), f"missing sources {required - sources.keys()}")
    return dict(schema=1, suite=SUITE, architecture=ARCH, component="main", seeds=seeds(),
                inrelease_sha256=digest(next(lists.glob("*_InRelease"))),
                packages=packages, sources=sources)


def resolve(args):
    # Never consult the host package status, third-party lists or preferences.
    key = args.keyring.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=args.cache) as tmp:
        work = Path(tmp)
        for directory in ("lists/partial", "archives/partial", "empty"):
            (work / directory).mkdir(parents=True)
        (work / "status").touch()
        (work / "sources.list").write_text("".join(
            f"{kind} [arch=amd64 signed-by={key}] {MIRROR} bookworm main\n"
            for kind in ("deb", "deb-src")))
        apt = ["apt-get"]
        for option, value in {
            "Dir::Etc::sourcelist": work / "sources.list",
            "Dir::Etc::sourceparts": work / "empty",
            "Dir::Etc::preferences": "-",
            "Dir::Etc::preferencesparts": work / "empty",
            "Dir::State::status": work / "status",
            "Dir::State::lists": work / "lists",
            "Dir::Cache": work,
            "Dir::Cache::archives": work / "archives",
            "APT::Architecture": ARCH,
            "Acquire::Languages": "none",
            "APT::Install-Recommends": "false",
            "APT::Update::Error-Mode": "any",
        }.items():
            apt.extend(["-o", f"{option}={value}"])
        subprocess.run(apt + ["update"], check=True)
        subprocess.run(apt + ["--download-only", "--yes", "install", *seeds()], check=True)
        lock = lock_from_indexes(work)
        for package in (work / "archives").glob("*.deb"):
            package.replace(args.cache / (digest(package) + ".deb"))
        args.lock.write_text(json.dumps(lock, indent=2, sort_keys=True) + "\n")


def verify(path, item):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size == item["size"]
            and digest(path) == item["sha256"], f"missing or invalid {item['file']}")


def download(item, target):
    if target.exists():
        verify(target, item)
        return
    remote = item["file"]
    require(remote.startswith("pool/main/") and ".." not in Path(remote).parts, remote)
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        data = Path(tmp) / "download"
        subprocess.run(["curl", "--proto", "=https", "--fail", "--location", "--retry", "3",
                        "--silent", "--show-error", "-o", data, MIRROR + "/" + remote], check=True)
        verify(data, item)
        data.replace(target)


def marker_name(name):
    return re.sub("[^A-Za-z0-9._-]", "_", name)


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x") as f:
        f.write(text)
    path.chmod(0o644)


def seed_certificates(root):
    """Materialize Debian's default trust store only for a pristine root."""
    target = root / "etc/ssl/certs/ca-certificates.crt"
    policy = root / "etc/ca-certificates.conf"
    if os.path.lexists(target) or os.path.lexists(policy):
        return
    require(target.parent.resolve(strict=True) == target.parent, "redirected CA directory")
    # Use only files owned by the verified ca-certificates archive. Never
    # import the build machine's trust store or scan user-supplied anchors.
    manifest = root / "var/lib/dpkg/info/ca-certificates.list"
    anchors = []
    for line in manifest.read_text().splitlines():
        if not re.fullmatch(r"/usr/share/ca-certificates/mozilla/[^./\\][^/\\]*[.]crt", line):
            continue
        path = root / line[1:]
        require(path.resolve(strict=True) == path and path.is_file(), line)
        cert = path.read_text(encoding="ascii").strip()
        require(cert.count("-----BEGIN CERTIFICATE-----") == 1, line)
        ssl.PEM_cert_to_DER_cert(cert)
        anchors.append(cert + "\n")
    require(anchors, "no Debian CA certificates")
    write(target, "".join(anchors))


def stage_package(deb, name, item, root, database):
    # dpkg-deb only unpacks data. Do not execute package programs or scripts.
    meta = subprocess.check_output(["dpkg-deb", "-f", deb], text=True)
    fields = dict(re.findall(r"^([A-Za-z0-9-]+): (.*)$", meta, re.M))
    require(fields["Package"] == name and fields["Version"] == item["version"], name)
    paths = []
    with tempfile.TemporaryDirectory(dir=root.parent) as temp:
        unpack = Path(temp)
        subprocess.run(["dpkg-deb", "-x", deb, unpack], check=True)
        for entry in sorted(unpack.rglob("*")):
            rel = entry.relative_to(unpack)
            dest = root / rel
            require(not dest.is_symlink(), f"conflicting symlink {rel}")
            if not entry.is_symlink() and entry.is_dir():
                dest.mkdir(exist_ok=True)
                continue
            require(not dest.exists(), f"duplicate payload {rel}")
            if entry.is_symlink():
                # Keep absolute Linux links inside the staged tree on the host.
                link = os.readlink(entry)
                resolved = os.path.normpath("/" + str(rel.parent / link))
                dest.symlink_to(os.path.relpath(resolved, "/" + str(rel.parent)))
            else:
                require(entry.is_file(), f"unexpected special file {rel}")
                entry.replace(dest)
                dest.chmod(dest.stat().st_mode & 0o777)
            paths.append(str(rel))
    require(paths, f"empty package {name}")
    marker = (f"Package: {name}\nVersion: {item['version']}\nRootFS: {GUEST}\n"
              f"Filename: {item['file']}\nDepends: {fields.get('Depends', '')}\n"
              f"Pre-Depends: {fields.get('Pre-Depends', '')}\nFiles: {len(paths)}\n")
    write(database / "installed" / marker_name(GUEST) / marker_name(name),
          marker + "".join(f"Path: {path}\n" for path in paths))
    write(root / f"var/lib/dpkg/info/{name}.list", "".join(f"/{path}\n" for path in paths))
    return meta.replace("\n", "\nStatus: install ok installed\n", 1).rstrip() + "\n\n"


def stored_name(name):
    """See kernel/src/syscall/linux/case_names.rs."""
    bits = "".join("01"[c.isupper()] for c in name if c.isascii() and c.isalpha())
    bits += "0" * (-len(bits) % 4)
    return name + ".~" + "".join(f"{int(bits[i:i + 4], 2):x}" for i in range(0, len(bits), 4)) + "~"


def separate_case(root):
    """The target volume folds case. Of names that differ in nothing else all
    but the first get a stored name, which the kernel hides from Linux."""
    directories = []
    for path, dirs, files in os.walk(root):
        kept = {}
        for name in sorted(dirs + files):
            if kept.setdefault(name.lower(), name) == name:
                continue
            os.rename(os.path.join(path, name), os.path.join(path, stored_name(name)))
            if name in dirs:
                dirs[dirs.index(name)] = stored_name(name)
            rel = os.path.relpath(path, root)
            if rel not in directories:
                directories.append(rel)
    if directories:
        write(root / "var/lib/lxe/case-names", "".join(f"{rel}\n" for rel in directories))


def stage(args, lock):
    output = args.output.resolve()
    require(args.command == "installer" or not output.exists(), "use a new output directory")
    for item in lock["packages"].values():
        verify(args.cache / (item["sha256"] + ".deb"), item)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        tree = Path(tmp) / "sysroot"
        if args.command == "installer":
            # Never include live accounts, caches or developer files. Native
            # bridges are already installed by the normal System copy.
            (tree / GUEST[1:]).mkdir(parents=True)
            if args.android:
                shutil.copytree(args.android, tree / GUEST[1:] / "opt/axe", symlinks=True)
        else:
            original = args.sysroot.resolve(strict=True)
            require(not tree.is_relative_to(original), "output inside sysroot")
            # Only the native LXE bridge files belong in a fresh staging tree.
            allowed = {"etc/alsa/conf.d/99-anyos.conf", "usr/local/bin/lxe-grid",
                       "usr/local/bin/lxe-user", "usr/local/lib/libasound_module_pcm_anyos.so",
                       "usr/local/bin/lxe-tray", "usr/local/bin/lxe-tray-session",
                       "usr/local/bin/lxe-secrets", "usr/local/bin/lxe-sound",
                       "usr/local/share/dbus-1/services/org.freedesktop.secrets.service",
                       "usr/local/lib/anyos.json", "usr/local/lib/libanyos_vk.so",
                       "usr/lib/x86_64-linux-gnu/libnss_lxe.so.2"}
            base = original / GUEST[1:]
            require((base / "usr/local/bin/lxe-user").is_file(), "missing LXE user launcher")
            android = base / "opt/axe"  # built by scripts/build_axe_tree.py, with links
            for path in base.parent.rglob("*"):
                if path.is_relative_to(android) and not android.is_symlink():
                    continue
                require(not path.is_symlink() and (path.is_dir() or
                        (path.is_relative_to(base) and str(path.relative_to(base)) in allowed)),
                        f"not a clean LXE sysroot: {path.name}")
            shutil.copytree(original, tree, symlinks=True)
        root = tree / GUEST[1:]
        db = root.parent / "db/bookworm"
        status = []
        for name, item in sorted(lock["packages"].items()):
            deb = args.cache / (item["sha256"] + ".deb")
            status.append(stage_package(deb, name, item, root, db))
        seed_certificates(root)
        write(root / "var/lib/dpkg/status", "".join(status))
        write(db / "bootstrap-state", f"Status: complete\nRootFS: {GUEST}\n" +
              "".join(f"Installed: {name}\n" for name in lock["seeds"]))
        for rel in ["etc/machine-id", "var/lib/dbus/machine-id", "etc/shadow", "etc/resolv.conf"]:
            require(not os.path.lexists(root / rel), f"unexpected machine state: {rel}")
        for rel in ["home", "root"]:
            require(not (root / rel).exists() or not any((root / rel).iterdir()), rel)
        manifest = tree / "System/share/lxe"
        write(manifest / "base.lock.json", args.lock.read_text())
        notices = ["Package\tVersion\tSource\tCopyright\tSHA256\n"]
        for name, item in sorted(lock["packages"].items()):
            notice = root / "usr/share/doc" / name / "copyright"
            require(notice.resolve().is_relative_to(root) and notice.is_file(),
                    f"missing notice: {name}")
            notices.append(f"{name}\t{item['version']}\t{item['source']}\t/{notice.relative_to(root)}\t{digest(notice)}\n")
        write(manifest / "notices.tsv", "".join(notices))
        if args.update_inputs:
            packages = manifest / "packages"
            packages.mkdir()
            for item in lock["packages"].values():
                archive = packages / (item["sha256"] + ".deb")
                shutil.copyfile(args.cache / archive.name, archive)
                archive.chmod(0o644)
                verify(archive, item)
        write(db / "base.sha256", digest(args.lock) + "\n")
        separate_case(root)
        if args.command == "installer":
            # ISO9660 folds case and loses symlinks. Emit a bounded USTAR
            # subset in dependency order, with all symlinks last.
            archive = Path(tmp) / "lxe.tar"
            entries = sorted(tree.rglob("*"), key=lambda p: (p.is_symlink(), str(p)))
            with tarfile.open(archive, "w", format=tarfile.USTAR_FORMAT) as tar:
                for path in entries:
                    rel = str(path.relative_to(tree))
                    if rel in ("System", "System/var", "System/share"):
                        continue
                    # Store hard links as ordinary files on both target filesystems.
                    tar.inodes.clear()
                    info = tar.gettarinfo(str(path), arcname=rel)
                    require(info.isfile() or info.isdir() or info.issym(), rel)
                    info.uid = info.gid = info.mtime = 0
                    info.uname = info.gname = ""
                    if info.isfile():
                        with path.open("rb") as data:
                            tar.addfile(info, data)
                    else:
                        tar.addfile(info)
            archive.replace(output)
        else:
            tree.rename(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["resolve", "fetch", "stage", "installer", "sources"])
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--lock", type=Path, default=LOCK)
    parser.add_argument("--keyring", type=Path,
                        default=Path("/usr/share/keyrings/debian-archive-keyring.gpg"))
    parser.add_argument("--output", type=Path)
    parser.add_argument("--sysroot", type=Path)
    parser.add_argument("--android", type=Path, help="tree of AXE for the installer archive")
    parser.add_argument("--update-inputs", action="store_true",
                        help="also stage verified .deb files for the system update packer")
    args = parser.parse_args()
    if args.update_inputs and args.command != "stage":
        parser.error("--update-inputs requires stage")
    args.cache = args.cache.resolve()
    args.cache.mkdir(parents=True, exist_ok=True)
    if args.command == "resolve":
        resolve(args)
        return
    lock = json.loads(args.lock.read_text())
    require((lock["schema"], lock["suite"], lock["component"], lock["architecture"], lock["seeds"])
            == (1, SUITE, "main", ARCH, seeds()), "incompatible LXE lock")
    if args.command == "fetch":
        for item in lock["packages"].values():
            download(item, args.cache / (item["sha256"] + ".deb"))
    elif args.command == "sources":
        for files in lock["sources"].values():
            for item in files:
                download(item, args.cache / item["file"])
    elif args.output and (args.sysroot or args.command == "installer"):
        stage(args, lock)
    else:
        parser.error("stage needs --sysroot and --output")


if __name__ == "__main__":
    main()
