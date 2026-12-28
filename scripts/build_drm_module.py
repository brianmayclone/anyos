#!/usr/bin/env python3
"""Build an open Linux graphics driver as an anyOS module.

    scripts/build_drm_module.py [--driver amdgpu|i915|nouveau] [--output DIRECTORY] [--test FILE]

Needs clang, git, awk and binutils on x86-64 Linux. The driver comes from
FreeBSD's port of the Linux graphics code, the Linux functions it calls from
FreeBSD's linuxkpi, and everything below that from drivers/linuxkpi. Both
sources are fetched once at a fixed commit, see third_party/ORIGINS.md. FreeBSD
has no port of nouveau, so that comes from Linux itself, of the same version. Files
under the GPL alone are deleted after the download. If the download fails, the
script ends with status 75. The result is
DIRECTORY/<driver>.mod. Cards also need the firmware files of their maker.
"""
import argparse
import collections
import functools
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from fnmatch import fnmatch
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GLUE = ROOT / "drivers/linuxkpi"
SHARED = ROOT / "drivers/gpu/linux"
DRIVERS = {"amdgpu": ("amd/amdgpu", ROOT / "drivers/gpu/amd/linux"),
           "i915": ("i915", ROOT / "drivers/gpu/intel/linux"),
           "nouveau": (None, ROOT / "drivers/gpu/nvidia/linux")}
LINUX_COMMIT = "38fec10eb60d687e30c8c6b5420d86e8149f7557"  # 6.14
NOUVEAU = "drivers/gpu/drm/nouveau"
# Displays before 2006 and parts of the Tegra processors, see left_out.c.
NOUVEAU_LEFT_OUT = ["dispnv04/*", "nvkm/engine/device/tegra.c", "nvkm/subdev/clk/g[km]20*.c",
                    "nvkm/subdev/instmem/gk20a.c", "nvkm/subdev/ltc/gp10b.c", "nvkm/subdev/volt/g[km]20*.c"]
DRM_COMMIT = "a6dd136bda189c218af82fb446a7f3f7b1ae32ab"
SYS_COMMIT = "d87a78f451fbcda85ba97cbf7622ac4568da8055"
SYS_PATHS = """amd64/include bsm cam compat/lindebugfs compat/linuxkpi contrib/ck/include
contrib/dev/acpica/include crypto ddb dev/acpica dev/agp/*.h dev/backlight dev/clk dev/drm2 dev/evdev dev/fb
dev/fdt dev/firmware dev/iicbus dev/ofw dev/pci/*.h dev/pci/*.m dev/usb dev/vt fs i386/include isa
kern/*.m kern/kern_condvar.c kern/kern_sema.c kern/subr_*.c kern/vnode_if.src libkern net net80211
netinet netinet6 opencrypto security/audit security/mac sys teken tools ufs vm x86/include""".split()
GPL_ONLY = """drivers/gpu/drm/drm_gem_ttm_helper.c drivers/gpu/drm/drm_panel_backlight_quirks.c
drivers/gpu/drm/drm_writeback.c drivers/gpu/drm/display/drm_hdcp_helper.c
drivers/gpu/drm/amd/amdgpu/amdgpu_vkms.h drivers/gpu/drm/i915/intel_uncore_trace.c
drivers/gpu/drm/amd/include/ivsrcid/vcn/irqsrcs_vcn_5_0.h
include/drm/drm_format_helper.h include/drm/drm_gem_ttm_helper.h
include/drm/drm_gem_framebuffer_helper.h""".split()
# Files without any licence. Ours are in drivers/gpu/linux and drivers/gpu/intel/linux.
NO_LICENCE = """drivers/gpu/drm/drm_os_freebsd.c drivers/gpu/drm/drm_os_freebsd.h
drivers/gpu/drm/i915/i915_trace.h drivers/gpu/drm/i915/intel_freebsd.c
include/drm/ttm/ttm_sysctl_freebsd.h""".split()
# Beside those: screens for a Linux console, a panic screen and a console client.
LEFT_OUT = {Path(p).name for p in GPL_ONLY + NO_LICENCE} | {
    "amdgpu_vkms.c", "drm_format_helper.c", "drm_panic.c", "drm_client_setup.c", "linux_fb.c", "vt_drmfb.c",
    "intel_fbdev.c", "intel_fbdev_fb.c"}
PARTS = {"drm": "drm", "ttm": "ttm", "dmabuf": "dmabuf"}
KPI = """compat devres dmi domain firmware folio hdmi hrtimer idr kmod kobject kthread lock math radix
schedule seq_buf seq_file shrinker simple_attr siphash slab tasklet timesub work xarray""".split()
KERN = """kern_condvar kern_sema subr_taskqueue subr_kobj subr_eventhandler subr_sbuf subr_scanf
subr_pctrie""".split()
LIBKERN = """bcd bsearch crc16 fnmatch jenkins_hash memcchr memchr memmem qsort qsort_r strcasecmp
strcasestr strcat strchr strchrnul strcmp strcpy strcspn strdup strlcat strlcpy strlen strncat strncmp
strncpy strndup strnlen strnstr strrchr strsep strspn strstr strtol strtoq strtoul strtouq
strvalid""".split()


def run(*command, **options):
    return subprocess.run([str(c) for c in command], check=True, **options)


def patches(folder):
    folders = {"drm-kmod": [SHARED, *(own for main, own in DRIVERS.values() if main)],
               "linux": [DRIVERS["nouveau"][1]]}.get(folder.name, [GLUE])
    return [p for own in folders for p in sorted((own / "patches").glob("*.patch"))]


def fetch(folder, url, commit, paths=None):
    state = commit + "".join("\n" + p for p in paths or [])
    if folder.name == "drm-kmod":
        state += "".join("\n" + p for p in GPL_ONLY + NO_LICENCE)
    state += "".join("\n" + p.read_text() for p in patches(folder))
    if (folder / ".complete").exists() and (folder / ".complete").read_text() == state:
        return
    folder.mkdir(parents=True, exist_ok=True)
    git = ["git", "-C", folder]
    if not (folder / ".git").exists():
        run("git", "init", "-q", folder)
    if paths:
        run(*git, "sparse-checkout", "set", "--no-cone", *paths)
    run(*git, "fetch", "-q", "--depth", "1", "--filter=blob:none", url, commit)
    run(*git, "checkout", "-q", "--force", "FETCH_HEAD")
    if folder.name == "drm-kmod":
        for path in GPL_ONLY + NO_LICENCE:
            (folder / path).unlink()
    for patch in patches(folder):
        run(*git, "apply", patch)
    (folder / ".complete").write_text(state)


def undefined(module):
    names = subprocess.run(["nm", "-u", module], capture_output=True, text=True, check=True).stdout.split()
    return [s for s in names if s != "U" and not s.startswith("ak_")]


class Build:
    def __init__(self, out, driver):
        self.driver = driver
        self.out, self.gen = out, out / "generated"
        self.drm, self.sys = out / "drm-kmod", out / "freebsd/sys"
        kpi = self.sys / "compat/linuxkpi"
        folders = [GLUE / "include", SHARED / "include", self.gen, self.drm / "linuxkpi/bsd/include",
                   kpi / "common/include", kpi / "dummy/include", self.drm / "include",
                   self.drm / "include/drm", self.drm / "include/uapi", self.drm / "drivers/gpu",
                   self.sys, self.sys / "contrib/ck/include"]
        self.base = """-target x86_64-unknown-freebsd15 -std=gnu17 -O2 -nostdinc -ffreestanding
            -fno-common -fwrapv -mcmodel=kernel -mno-red-zone -fno-strict-aliasing
            -fno-stack-protector -ffunction-sections -fdata-sections -ferror-limit=4 -D_KERNEL
            -DKLD_MODULE -DLINUXKPI_VERSION=61400 -DSMP
            -DCONFIG_NEED_SG_DMA_LENGTH -DCONFIG_PM -DCONFIG_PM_SLEEP""".split()  # as the drivers have them
        self.base += ["-include", str(self.gen / "opt_global.h"), "-include", "linux/compiler.h",
                      "-include", "linux/kconfig.h"]
        self.base += [f"-I{f}" for f in folders]
        self.base += [f"-ffile-prefix-map={out}=.", f"-ffile-prefix-map={ROOT}=."]
        # A new one may take the place of a header that objects were made from.
        self.own_headers = sorted(str(h) for f in (GLUE, SHARED) for h in (f / "include").rglob("*.h"))
        self.linux = out / "linux"
        self.integer = "-msoft-float -mno-mmx -mno-sse -mno-avx".split()

    def generate(self):
        """Method tables and empty option files, as FreeBSD's own build makes them."""
        self.gen.mkdir(parents=True, exist_ok=True)
        if (self.gen / ".complete").exists():
            return
        tools = self.sys / "tools"
        for folder in ("kern", "dev", "compat/linuxkpi"):
            for methods in (self.sys / folder).rglob("*_if.m"):
                for kind in ("-c", "-h"):
                    run("awk", "-f", tools / "makeobjops.awk", methods, kind, cwd=self.gen,
                        stdout=subprocess.DEVNULL)
        for kind in ("-h", "-p", "-q"):
            run("awk", "-f", tools / "vnode_if.awk", self.sys / "kern/vnode_if.src", kind, cwd=self.gen)
        for link, to in (("machine", "amd64/include"), ("x86", "x86/include")):
            if not (self.gen / link).exists():
                (self.gen / link).symlink_to(os.path.relpath(self.sys / to, self.gen))
        for name in """global ktrace printf splash teken drm vm syscons acpi ddb inet inet6 stack
                hwpmc_hooks sched kld bus""".split():
            (self.gen / f"opt_{name}.h").touch()
        (self.gen / ".complete").touch()

    def makefile(self, folder):
        """Sources and flags out of a BSD makefile, for the 64-bit PC."""
        here = self.drm / folder
        text = "\n".join(p.read_text() for p in (self.drm / "kconfig.mk", here / "Makefile"))
        values = collections.defaultdict(str, MACHINE_CPUARCH="amd64", MACHINE_ARCH="amd64")
        blocks, paths = [(True, True, True)], ""  # parent active, branch taken, active

        def expand(s):
            for _ in range(12):
                old = s
                s = re.sub(r"\$\{\.CURDIR((?::H)*)\}",
                           lambda m: str(here.parents[m[1].count(":H") - 1] if m[1] else here), s)
                s = re.sub(r"\$\{(\w+)((?::H)+)\}",
                           lambda m: str(Path(expand(values[m[1]])).parents[m[2].count(":H") - 1]), s)
                s = re.sub(r"\$\{KCONFIG:M(\w+)\}", lambda m: m[1] if m[1] in options() else "", s)
                s = s.replace("${SYSDIR}", str(self.sys))
                s = re.sub(r"\$\{(\w+)\}", lambda m: values[m[1]], s)
                if s == old:
                    break
            return s

        def options():
            return expand(values["KCONFIG"]).split()

        def condition(c):
            c = re.sub(r"(!?)\s*empty\(KCONFIG:M([\w*]+)\)",
                       lambda m: str(any(fnmatch(o, m[2]) for o in options()) == bool(m[1])), c)
            c = re.sub(r"empty\(\w+\)", "True", c)
            c = re.sub(r"\$\{MACHINE_ARCH:M(\S+?)\*?\}",
                       lambda m: "x" if "amd64".startswith(m[1]) else "''", c)
            c = re.sub(r"\$\{(\w+)\}", lambda m: repr(expand(values[m[1]])), c)
            c = c.replace('""', "''").replace("x !=", "'x' !=")
            c = re.sub(r"defined\(\w+\)", "False", c).replace("&&", " and ").replace("||", " or ")
            return bool(eval(re.sub(r"!(?!=)", " not ", c), {"__builtins__": {}}))

        for line in re.sub(r"\\\n", " ", text).splitlines():
            line = re.sub(r"(?<!\S)#.*", "", line).rstrip()
            if m := re.match(r"\.\s*(el)?if(?:(n?)def)?\b\s*(.*)", line):
                parent, taken, _ = blocks.pop() if m[1] else (blocks[-1][2], False, False)
                active = parent and not taken
                if active and m[2] is not None:
                    active = (m[3].strip("( )") in values) != bool(m[2])
                elif active:
                    active = condition(m[3])
                blocks.append((parent, taken or active, active))
            elif re.match(r"\.\s*else", line):
                parent, taken, _ = blocks.pop()
                blocks.append((parent, True, parent and not taken))
            elif re.match(r"\.\s*endif", line):
                blocks.pop()
            elif not blocks[-1][2]:
                continue
            elif m := re.match(r"\.PATH:\s*(.*)", line):
                paths += " " + expand(m[1])
            elif m := re.match(r"([\w.]+)\s*(\+|\?|:)?=\s*(.*)", line):
                values[m[1]] = f"{values[m[1]]} {m[3]}" if m[2] == "+" else m[3]
        sources = []
        for name in expand(values["SRCS"]).split():
            if name.endswith(".c") and name not in LEFT_OUT:
                sources.append(next(Path(p) / name for p in paths.split() if (Path(p) / name).exists()))
        flags = re.sub("['\"]", "", expand(values["CFLAGS"])).split()
        flags = [f for f in flags if f.startswith(("-I", "-DI915"))]
        return sources, flags + ["-DCONFIG_" + o for o in re.findall(r'\w+(?:="?[^\s]*)?', " ".join(options()))]

    def nouveau(self):
        """Sources and flags out of Linux' own makefiles."""
        here, options, sources = self.linux / NOUVEAU, {"CONFIG_X86"}, []

        def read(path):
            active = [True]
            for line in re.sub(r"\\\n", " ", path.read_text()).splitlines():
                line = line.split("#")[0].strip()
                if m := re.match(r"ifdef (\w+)", line):
                    active.append(m[1] in options)
                elif re.match(r"if|else", line):
                    sys.exit(f"{path}: {line} is not understood")
                elif line == "endif":
                    active.pop()
                elif not all(active):
                    continue
                elif m := re.match(r"include \$\(src\)/(\S+)", line):
                    read(here / m[1])
                elif m := re.match(r"[\w-]+-(?:y|\$\((\w+)\))\s*[+:]?=\s*(.*)", line):
                    if not m[1] or m[1] in options:
                        sources.extend(o[:-2] + ".c" for o in m[2].split() if o.endswith(".o"))

        read(here / "Kbuild")
        sources = [s for s in dict.fromkeys(sources) if not any(fnmatch(s, p) for p in NOUVEAU_LEFT_OUT)]
        flags = [f"-I{here / f}" for f in ("include", "include/nvkm", "nvkm", ".", "dispnv50")]
        flags += ["-include", "nouveau_system.h", "-DCONFIG_PCI", "-DCONFIG_NOUVEAU_DEBUG=5",
                  "-DCONFIG_NOUVEAU_DEBUG_DEFAULT=3", "-DCONFIG_DRM_NOUVEAU_GSP_DEFAULT=1"]
        return [here / s for s in sources], flags

    def jobs(self, glue_only):
        # clang 23 stops at pointer types that older versions accept.
        quiet, name = ["-w", "-Wno-error=incompatible-pointer-types"], '-DKBUILD_MODNAME="linuxkpi"'
        if not glue_only:
            main, own = DRIVERS[self.driver]
            for part, folder in {**PARTS, self.driver: main}.items():
                sources, flags = self.makefile(folder) if folder else self.nouveau()
                sysctl = {"drm": "dri", "i915": "i915kms"}.get(part, part)
                flags += quiet + [f'-DKBUILD_MODNAME="{part}"', f"-DLINUXKPI_PARAM_PREFIX={part}_",
                                  f"-DDRM_SYSCTL_PARAM_PREFIX=_{sysctl}"]
                if part == "drm":
                    sources += sorted(SHARED.glob("*.c"))
                if part == self.driver:
                    sources += sorted(own.glob("*.c"))
                    flags += [f"-I{own}/include", "-Wno-incompatible-function-pointer-types"]
                    # The makefile reader drops quotes. The star allows new chips too.
                    flags = [f for f in flags if "FORCE_PROBE" not in f] + ['-DCONFIG_DRM_I915_FORCE_PROBE="*"']
                    if part == "i915":
                        flags += ["-DCONFIG_MMU_NOTIFIER"]  # memory of programs, see user.c
                for s in sources:
                    # Only these files calculate with floating point.
                    fpu = "/dml" in str(s) or "_fpu" in s.name
                    yield part, s, self.base + (["-msse", "-msse2"] if fpu else self.integer) + flags
        base = self.base + self.integer
        acpi = f"-I{self.sys}/contrib/dev/acpica/include"
        for k in KPI:
            flags = [f for f in base if k != "compat" or "LINUXKPI_VERSION" not in f] + quiet + [name, acpi]
            if k != "xarray":
                flags += ["-include", "linux/list.h"]
            if k == "schedule":  # sync.c asks the kernel about signals
                flags += [f"-Dlinux_{n}=freebsd_{n}" for n in
                          ("signal_pending", "fatal_signal_pending", "signal_pending_state")]
            if k == "work":
                flags += ["-Dtaskqueue_start_threads=start_workers"]
            yield "kpi", self.sys / f"compat/linuxkpi/common/src/linux_{k}.c", flags
        for s in sorted((self.drm / "linuxkpi").rglob("*.c")):
            if s.name not in LEFT_OUT:
                yield "kpi", s, base + quiet + [name]
        for folder, names in (("kern", KERN), ("libkern", LIBKERN)):
            for k in names:
                yield "kern", self.sys / folder / f"{k}.c", base + quiet
        for k in ("bus_if", "device_if", "pci_if"):
            yield "kern", self.gen / f"{k}.c", base + quiet
        renamed = [f"-D{n}=freebsd_{n}" for n in ("printf", "vprintf", "log")]
        yield "kern", self.sys / "kern/subr_prf.c", base + quiet + renamed
        strict = ["-Wall", "-Wno-unused-parameter", "-Wno-pointer-sign", "-Wno-sign-compare", acpi,
                  "-isystem", str(ROOT / "drivers/module/include")]
        for s in sorted(GLUE.glob("*.c")):
            yield "glue", s, base + strict
        yield "glue", GLUE / "absent.S", ["-target", "x86_64-unknown-freebsd15"]

    def compile(self, job):
        """Skips objects that are newer than everything they were made from."""
        part, source, flags = job
        name = source.name  # many files of nouveau have the same
        if self.linux in source.parents:
            name = str(source.relative_to(self.linux / NOUVEAU)).replace("/", "-")
        o = self.out / "objects" / part / (name + ".o")
        o.parent.mkdir(parents=True, exist_ok=True)
        depends, made = Path(f"{o}.d"), Path(f"{o}.flags")
        wanted = "\n".join([str(source), *flags, *self.own_headers])
        if o.exists() and depends.exists() and made.exists() and made.read_text() == wanted:
            names = depends.read_text().replace("\\\n", " ").split(":", 1)[1].split()
            if all(changed(n) < o.stat().st_mtime for n in names):
                return o, None
        o.unlink(missing_ok=True)
        made.write_text(wanted)
        r = subprocess.run(["nice", "clang", *flags, "-MD", "-MF", depends, "-c", source, "-o", o],
                           capture_output=True, text=True, cwd=self.out)
        return o, r

    def check_licences(self, name, objects):
        """No file that went into the module may be under the GPL alone. The
        texts of all others have to accompany the module."""
        used = set()
        for o in objects:
            used |= set(Path(f"{o}.d").read_text().replace("\\\n", " ").split(":", 1)[1].split())
        unnamed, texts = [], collections.defaultdict(list)
        for path in sorted(used):
            text = Path(path).read_text(errors="replace")
            for notice in notices(text):
                texts[notice].append(os.path.relpath(path, self.out if self.out in Path(path).parents else ROOT))
            spdx = re.search(r"SPDX-License-Identifier:(.*)", text)
            if spdx and "GPL" in spdx[1] and not re.search("MIT|BSD", spdx[1]):
                sys.exit(f"{path} is under{spdx[1]}")
            if not spdx and not re.search("Permission is hereby granted|Redistribution and use|Permission to use, copy|[Pp]ublic domain", text):
                if re.search("GNU General Public|GPL", text):
                    sys.exit(f"{path} mentions the GPL and no other licence")
                if re.sub(r"/\*.*?\*/|\s", "", text, flags=re.S):  # many are empty
                    unnamed.append(os.path.relpath(path, self.out))
        (self.out / "without-licence.txt").write_text("\n".join(unnamed) + "\n")
        with (self.out / f"{name}.licences.txt").open("w") as out:
            out.write(f"{name}.mod contains code from the files below. {MIT}\n\n{REST}\n")
            for notice, files in sorted(texts.items(), key=lambda t: t[1]):
                out.write("\n" + "-" * 72 + "\n" + "\n".join(files) + "\n\n" + notice + "\n")
        print(f"{len(used)} source files, {len(unnamed)} without a licence text of their own")

    def link(self, name, objects):
        module = self.out / f"{name}.mod"
        run("ld", "-r", "-d", "--gc-sections", "-u", "anyos_module_init", "-e", "anyos_module_init",
            "-T", GLUE / "module.ld", "-o", module, *objects)
        run("strip", "--strip-debug", module)
        missing = undefined(module)
        # binutils 2.42 keeps the names of discarded start-up lists although
        # nothing uses them. strip refuses a name that is in use.
        lists = [s for s in missing if re.match("__(start|stop)_set_", s)]
        if lists:
            run("strip", *(f"--strip-symbol={s}" for s in lists), module)
            missing = undefined(module)
        if missing:
            sys.exit("Not defined: " + " ".join(missing))
        print(f"{module}: {module.stat().st_size >> 10} KiB")


MIT = """Where a file only
names the MIT licence, this text applies:

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to use,
copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the
Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions: The above copyright notice and this
permission notice shall be included in all copies or substantial portions of the
Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""


# For files without a text of their own.
REST = """Files of FreeBSD without a text of their own fall under its general licence:

Copyright (c) 1992-2025 The FreeBSD Project.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:
1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this
   list of conditions and the following disclaimer in the documentation and/or
   other materials provided with the distribution.
THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS "AS IS" AND ANY EXPRESS
OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT
SHALL THE AUTHOR OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR
BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN
ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.

drm-kmod/include/drm/drm_device.h comes from include/drm/drmP.h of Linux 4.12,
which is under the MIT licence with these copyrights:

Copyright 1999 Precision Insight, Inc., Cedar Park, Texas.
Copyright 2000 VA Linux Systems, Inc., Sunnyvale, California.
Copyright (c) 2009-2010, Code Aurora Forum. All rights reserved."""


def notices(text):
    """Comments with a copyright or the terms of a licence, without their stars."""
    lines = re.sub(r"(?m)^[ \t]*//", "//", text)
    for comment in re.findall(r"/\*.*?\*/|(?://[^\n]*\n?)+", lines, re.S):
        if re.search(r"Copyright|\(c\) \d{4}|SPDX-License|Permission is hereby|Permission to use|Redistribution and use", comment):
            body = re.sub(r"(?m)^[ \t]*(?:/\*+[-!]?|\*+/|\*(?!/)|//)?[ \t]?", "", comment)
            body = re.sub(r"\s*\*+/\s*$", "", body)
            yield "\n".join(l.rstrip() for l in body.strip().splitlines())


@functools.lru_cache(None)
def changed(path):
    try:
        return os.stat(path).st_mtime
    except OSError:
        return float("inf")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=ROOT / "build/amdgpu")
    parser.add_argument("--driver", choices=DRIVERS, default="amdgpu")
    parser.add_argument("--test", type=Path, help="Link this C file instead of the graphics driver")
    args = parser.parse_args()
    build = Build(args.output.resolve(), args.driver)
    try:
        fetch(build.drm, "https://github.com/freebsd/drm-kmod.git", DRM_COMMIT)
        fetch(build.sys.parent, "https://github.com/freebsd/freebsd-src.git", SYS_COMMIT,
              [f"/sys/{p}" for p in SYS_PATHS])
        if args.driver == "nouveau":
            fetch(build.linux, "https://github.com/torvalds/linux.git", LINUX_COMMIT, [f"/{NOUVEAU}"])
    except subprocess.CalledProcessError as error:
        if "fetch" not in error.cmd and "checkout" not in error.cmd:
            raise
        print("The driver sources could not be downloaded", file=sys.stderr)
        sys.exit(75)
    build.generate()
    jobs = list(build.jobs(args.test is not None))
    if args.test:
        jobs.append(("test", args.test.resolve(), jobs[-2][2]))
    objects, failed = [], 0
    with ThreadPoolExecutor(int(os.environ.get("JOBS") or max(1, (os.cpu_count() or 2) * 3 // 4))) as pool:
        for o, result in pool.map(build.compile, jobs):
            objects.append(o)
            if result and (result.returncode or "/linuxkpi/src" not in str(o)) and result.stderr:
                print(result.stderr[:3000], file=sys.stderr)
            failed += bool(result and result.returncode)
    if failed:
        sys.exit(f"{failed} of {len(jobs)} files failed")
    print(f"{len(jobs)} files compiled")
    name = args.test.stem if args.test else args.driver
    build.check_licences(name, objects)
    build.link(name, objects)


if __name__ == "__main__":
    main()
