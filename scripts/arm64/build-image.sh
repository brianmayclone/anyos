#!/usr/bin/env bash
# Build the ARM64 data disk (the kernel is loaded separately).
# scripts/arm64/build-image.sh [--all] [--release] [--reset] [--axe DIR] [--mxe DIR] [--output FILE]
set -euo pipefail
cd "$(dirname "$0")/../.."
exec python3 - "$@" <<'PY'
import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

parser = argparse.ArgumentParser(
    prog="scripts/arm64/build-image.sh",
    description="Build build/arm64/anyos.img for QEMU virt",
    epilog="Incremental updates retain extra files, including programs from a previous --all. "
           "Use --reset for a fresh disk. JOBS=1..4, IMAGE_SIZE_MIB defaults to 512.")
parser.add_argument("--all", action="store_true", help="include all ARM64 programs and app bundles")
parser.add_argument("--release", action="store_true", help="accounts of a release instead of those for development")
parser.add_argument("--reset", action="store_true", help="replace disk contents including guest changes")
parser.add_argument("--axe", type=Path, help="add the Android tree that build-axe-tree.py has built here")
parser.add_argument("--mxe", type=Path, help="include the native runtime tree built by build-mxe-guest.py")
parser.add_argument("--output", type=Path, help="write this disk instead of build/arm64/anyos.img")
args = parser.parse_args()
if args.axe and not (args.axe / "enter").is_file():
    parser.error(f"{args.axe} has no Android tree")
if args.mxe:
    for name in ("bin/mxe-check", "mxe/bin/mxe-host", "mxe/root-arm64/usr/lib/system/libmxe_quick.dylib",
                 "mxe/root-arm64/usr/lib/system/libmxe_jump.dylib", *(f"mxe/tests/case{i}.macho" for i in range(6))):
        if not (args.mxe / "System" / name).is_file():
            parser.error(f"{args.mxe} has no System/{name}. Run scripts/arm64/build-mxe-guest.py first.")
out = Path("build/arm64").resolve()
tools = out / "tools"
tools.mkdir(parents=True, exist_ok=True)
target = "aarch64-anyos-user"
cargo_dir = out / "user"
release = cargo_dir / target / "release"
jobs = int(os.getenv("JOBS", "4"))
if not 1 <= jobs <= 4:
    parser.error("JOBS must be between 1 and 4")
version = Path("VERSION").read_text().strip()
# No folder of the computer that builds belongs into the image. The last rule wins.
home = os.path.expanduser("~")
os.environ.update(RUSTFLAGS=f"-Awarnings --remap-path-prefix={home}=/home --remap-path-prefix={os.getcwd()}=/src",
                  ANYOS_VERSION=version)
build = ["cargo", "build", "--quiet", "--release", "-j", str(jobs), "--target", target+".json",
         "--target-dir", cargo_dir, "-Zbuild-std=core,alloc",
         "-Zbuild-std-features=compiler-builtins-mem"]

def run(*cmd):
    result = subprocess.run(cmd)
    if result.returncode:
        sys.exit(f"{cmd[0]} failed (exit {result.returncode})")

def newer(dest, sources):
    return not dest.exists() or any(p.stat().st_mtime_ns > dest.stat().st_mtime_ns for p in sources)

def host(name):
    src = Path("buildsystem") / name / "src"
    exe = tools / name
    if newer(exe, [*src.glob("*.c"), *src.glob("*.h")]):
        run("cc", "-std=c99", "-O2", "-D_POSIX_C_SOURCE=200809L", *sorted(src.glob("*.c")), "-o", exe)
    return exe

anyelf, anyld, mkimage, bundle = map(host, ("anyelf", "anyld", "mkimage", "mkappbundle"))
# Match the ARM64 declarations in UserPrograms.cmake. Cargo package names
# and installed file names can both differ from the ELF target name.
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--quiet", "--no-deps", "--format-version", "1"]))
packages = {t["name"]: p["name"] for p in meta["packages"] for t in p["targets"] if "bin" in t["kind"]}
programs = {"System/compositor/compositor": "compositor"}
apps = {}
small = set("play wxe wxelaunch lxe wxeui axe axelaunch amid confd textmode_console svc sh ls cat echo pwd ps sysinfo free uptime uname mkdir cp mv rm touch date reboot dmesg env kill sleep id whoami".split())
if args.mxe:
    small.add("mxe")
for service in Path("sysroot/System/etc/svc").iterdir():
    if service.is_file():
        small.update(re.findall(r"^exec=/System/bin/([\w.-]+)", service.read_text(), re.M))
for line in Path("cmake/UserPrograms.cmake").read_text().splitlines():
    match = re.fullmatch(r"\s*add_(rust_user_program(?:_as)?|rust_sbin_program|rust_system_program|app|app_in_folder|system_app)\(([^()]*)\)\s*(?:#.*)?", line)
    if not match:
        continue
    kind, fields = match.groups()
    name, *rest = shlex.split(fields)
    if name.startswith("$"):  # CMake function bodies
        continue
    if name in ("avm", "avmfetch", "sysupdate", "avmmanager", "lxeshell", "driverassist"):
        continue  # x86-only or opt-in CMake entries
    if kind.startswith("rust_user"):
        if args.all or name in small:
            programs["System/bin/"+name] = rest[0] if rest else name
    elif kind == "rust_system_program":
        programs["System/"+name] = name
    elif kind == "rust_sbin_program":
        if args.all:
            programs["System/sbin/"+name] = name
    elif args.all or name in ("terminal", "shell", "settings", "finder", "runner", "accounts"):
        src, display, *folder = rest
        parent = Path("System" if kind == "system_app" else "Applications")
        apps[name] = (Path(src.split("/", 1)[1]), parent.joinpath(*folder, display+".app"))
programs.update({"System/bin/true": "true_cmd", "System/bin/false": "false_cmd"})
if args.all:
    programs.update({"System/sbin/mkfs.exfat": "mkfs_exfat", "System/sbin/fsck.exfat": "fsck_exfat"})
names = sorted(set(programs.values()) | set(apps))
if set(names) - packages.keys():
    sys.exit("Missing Cargo targets: " + str(set(names) - packages.keys()))
selected = [arg for name in names for arg in ("-p", packages[name])]
print(f"Building {len(names)} workspace targets for {target}...", flush=True)
run(*build, "--locked", "--keep-going", *selected)

# A few standalone workspaces (e.g. displayd) ship without a lockfile.
def standalone_build(src):
    locked = ["--locked"] if (src / "Cargo.lock").exists() else []
    run(*build, *locked, "--manifest-path", src / "Cargo.toml")

shared = "libdb libfont libanyui libini libsvg libzip libgl libm libphysics".split()
fixed = "uisys libimage librender libcompositor".split()
for lib in shared + fixed:
    manifest = "libzip_so" if lib == "libzip" else lib
    standalone_build(Path("libs") / manifest)
standalone = {
    "System/fontd": "daemons/fontd",
    "System/displayd": "daemons/displayd",
    "System/Desktop": "daemons/desktopd",
    "System/Sessionhost": "compositor/sessionhost",
    "System/compositor/dock": "compositor/dock",
    "System/CrashDialog.app/CrashDialog": "compositor/crashdialog",
}
for path, src in standalone.items():
    standalone_build(Path("system") / src)
    programs[path] = Path(src).name

# Only stage selected executables. Incremental exFAT updates keep extra
# files already on disk. A --reset rebuild uses the new selection alone.
cache = out / "converted"
cache.mkdir(exist_ok=True)
def convert(name, mode="bin"):
    src = release / (name+".elf")
    dst = cache / (name+"."+mode)
    if newer(dst, [src, anyelf]):
        tmp = dst.with_suffix(dst.suffix+".new")
        run(anyelf, mode, src, tmp)
        tmp.replace(dst)
    return dst

def stage(root):
    shutil.copytree("sysroot", root, symlinks=True, dirs_exist_ok=True)
    for folder in ("System/bin", "System/sbin", "System/compositor", "System/users/perm",
                   "System/CrashDialog.app", "System/etc/wifi", "Libraries", "Applications",
                   "Users/Shared/ftp", "tmp"):
        (root / folder).mkdir(parents=True, exist_ok=True)
    # Keep ARM64 inputs separate from the writable Windows prefix.
    run(sys.executable, "-B", "scripts/arm64/build-wxe-user.py", "--runtime-only",
        "--output", root / "System/Library/WXE/arm64")
    run("python3", "scripts/build_translations.py", "sysroot/System/translations",
        root / "System/translations")
    config = Path("config").resolve()
    users = config / ("release-users.conf" if args.release else "users.conf")
    if args.release or users.is_file():
        run("cmake", f"-DUSERS_CONF={users}", f"-DCONFIG_DIR={config}",
            f"-DSYSROOT_DIR={root}", "-P", "config/provision_users.cmake")
    for lib in shared:
        archive = release / ("lib"+lib+".a")
        exports = Path("libs") / lib / "exports.def"
        dst = cache / (lib+".so")
        if newer(dst, [archive, exports, anyld]):
            tmp = dst.with_suffix(".so.new")
            run(anyld, "-q", "-o", tmp, "-e", exports, archive)
            tmp.replace(dst)
        shutil.copy2(dst, root / "Libraries")
    for lib in fixed:
        shutil.copy2(convert(lib, "dlib"), root / "Libraries")
    for path, name in programs.items():
        shutil.copy2(convert(name), root / path)
    shutil.copy2("system/compositor/crashdialog/Info.conf", root / "System/CrashDialog.app")
    if args.all:
        bindir = root / "System/bin"
        shutil.copy2(bindir / "gzip", bindir / "gunzip")
        for alias, exe in {"cargo":"ccargo", "acargo":"ccargo", "rustc":"crust",
                           "anyrc":"crust", "agit":"git"}.items():
            (bindir / alias).symlink_to(exe)
        store = root / "System/share/store"
        store.mkdir(exist_ok=True, parents=True)
        for file in ("catalog.tsv", "debian.tsv", "android.tsv", "android-icons.tsv"):
            shutil.copy2(Path("apps/store") / file, store)
    if args.mxe:
        # Keep the loader, its framework tree and the Mach-O fixtures together.
        # Only the smoke runner comes from this tree. Build the CLI with anyOS.
        system = args.mxe / "System"
        shutil.copytree(system / "mxe", root / "System/mxe", dirs_exist_ok=True, symlinks=True)
        shutil.copy2(system / "bin/mxe-check", root / "System/bin")
    if args.axe:
        rootfs = root / "System/var/lxe/rootfs"
        for folder in ("proc", "tmp", "dev"):
            (rootfs / folder).mkdir(parents=True, exist_ok=True)
        shutil.copytree(args.axe, rootfs / "opt/axe", symlinks=True)
    for name, (src, folder) in apps.items():
        options = []
        if (src / "Icon.ico").is_file():
            options.extend(["-c", src / "Icon.ico"])
        for resource in ("syntax", "resources", "assets", "build.conf"):
            if (src / resource).exists():
                options.extend(["-r", src / resource])
        run(bundle, "-i", src / "Info.conf", "-e", convert(name), "--version", version,
            "-o", root / folder, "--force", *options)

image = args.output.resolve() if args.output else out / "anyos.img"
size = int(os.getenv("IMAGE_SIZE_MIB", "512"))
if size < 128:
    parser.error("IMAGE_SIZE_MIB must be at least 128")
if image.exists() and not args.reset and image.stat().st_size != size * 1024**2:
    sys.exit("Disk size differs. Set IMAGE_SIZE_MIB to match or use --reset to replace the disk.")
with tempfile.TemporaryDirectory(dir=image.parent, prefix="image-") as work:
    root = Path(work) / "sysroot"
    stage(root)
    disk = Path(work) / "anyos.img"
    if image.exists() and not args.reset:
        shutil.copyfile(image, disk)
    with (out / "mkimage.log").open("w") as log:
        result = subprocess.run([mkimage, "--arm64", "--image-size", str(size),
                                 "--sysroot", root, "--output", disk], stdout=log)
        if result.returncode or not disk.exists() or disk.stat().st_size != size * 1024**2:
            sys.exit("Image creation failed. See build/arm64/mkimage.log")
    manifest = Path(work) / "image-files.txt"
    manifest.write_text("".join(f"/{p.relative_to(root)}\n" for p in sorted(root.rglob("*"))
                                if p.is_file() or p.is_symlink()))
    disk.replace(image)
    manifest.replace(image.with_name("image-files.txt" if image.name == "anyos.img" else image.stem + "-files.txt"))
print(f"{image}: {len(shared)} shared libraries, {len(fixed)} DLIBs, "
      f"{len(programs)} programs, {len(apps)} bundles")
PY
