#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build the graphics service for Vulkan drivers that are made for Windows, see docs/graphics-api.md.

build_windows_graphics_service.py OUTPUT
OUTPUT receives graphics-service.exe and the license of virglrenderer. It contains no
Vulkan driver: that one comes from the package that the user has installed.
MINGW_CC names the compiler, which may also be clang with its --target and --sysroot.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import fcntl
import os
from pathlib import Path
import shlex
import shutil
import subprocess

from build_axe_tree import keep, key, link, run
from build_graphics_service import DEFINES, SERVICE, VIRGL

ROOT = Path(__file__).resolve().parents[1]
OWN = ROOT / "drivers/gpu/service-windows"
# What the Vulkan part needs of the rest. OWN/posix.c has the calls of Linux.
SHARED = ("virgl_util.c", "virgl_resource.c", "gallium/auxiliary/util/u_hash_table.c", *(f"mesa/util/{n}.c" for n in (
    "hash_table", "os_misc", "ralloc", "u_cpu_detect", "u_debug", "u_math")))
ONLY_LINUX = ("_GNU_SOURCE", "MEMFD", "STRTOK_R", "SYS_UIO", "PTHREAD_SETAFF", "EVENTFD", "DLFCN")


def compiler():
    chosen = os.getenv("MINGW_CC")
    if chosen:
        return shlex.split(chosen)
    for name in ("x86_64-w64-mingw32-gcc-posix", "x86_64-w64-mingw32-gcc"):
        if shutil.which(name):
            return [name]
    raise SystemExit("no compiler for Windows, install gcc-mingw-w64-x86-64-posix")


def trace_submits(source):
    """Instrument the pinned renderer in the disposable build tree only."""
    queue = source / "src/venus/vkr_queue.c"
    code = queue.read_text()
    for function in ("QueueSubmit", "QueueSubmit2"):
        call = f"vk->{function}(args->queue, args->submitCount, args->pSubmits, args->fence);"
        if code.count(call) != 1:
            raise RuntimeError(f"expected a single {function} dispatch")
        code = code.replace(call, call + f"""
   if (args->ret == VK_SUCCESS && args->submitCount) {{
      extern void trace_submit(const void *);
      trace_submit((const void *)vk->{function});
   }}""")
    queue.write_text(code)
    # Each request for memory, with the time it takes and why it fails.
    memory = source / "src/venus/vkr_device_memory.c"
    code = memory.read_text()
    start = "vkr_dispatch_vkAllocateMemory(struct vn_dispatch_context *dispatch,"
    if code.count(start) != 1:
        raise RuntimeError("expected a single vkAllocateMemory")
    code = code.replace("static void\n" + start, "static void\n" + start.replace("vkr_dispatch_", "untraced_"))
    end = "static void\nvkr_dispatch_vkFreeMemory("
    if code.count(end) != 1:
        raise RuntimeError("expected a single vkFreeMemory")
    code = code.replace(end, """static void
vkr_dispatch_vkAllocateMemory(struct vn_dispatch_context *dispatch, struct vn_command_vkAllocateMemory *args)
{
   extern unsigned long long trace_clock(void);
   extern void trace_memory(unsigned long long, unsigned long long, unsigned, unsigned, int);
   const VkMemoryAllocateInfo *info = args->pAllocateInfo;
   const unsigned long long size = info->allocationSize, begun = trace_clock();
   const unsigned type = info->memoryTypeIndex;
   unsigned kinds = 0;
   for (const VkBaseInStructure *p = info->pNext; p; p = p->pNext)
      kinds |= p->sType == VK_STRUCTURE_TYPE_EXPORT_MEMORY_ALLOCATE_INFO ? 1
             : p->sType == VK_STRUCTURE_TYPE_IMPORT_MEMORY_RESOURCE_INFO_MESA ? 2
             : p->sType == VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO ? 4 : 8;
   untraced_vkAllocateMemory(dispatch, args);
   trace_memory(begun, size, type, kinds, args->ret);
}

""" + end)
    memory.write_text(code)


def program(cc, jobs, work, out, trace=None, *, video_probe=None, local_source=None):
    source, made = work / "virglrenderer", work / "made"
    address, tag, commit = VIRGL
    if local_source:
        address = Path(local_source).resolve().as_uri()
    run("git", "-c", "advice.detachedHead=false", "clone", "-q", "--depth", "1", "--branch", tag, address, source)
    if subprocess.run(["git", "rev-parse", "HEAD"], cwd=source, check=True, capture_output=True, text=True).stdout.strip() != commit:
        raise RuntimeError(f"virglrenderer {tag} is not the pinned commit")
    # The same changes as in the service for the processor.
    run("git", "apply", SERVICE / "virglrenderer.patch", cwd=source)
    made.mkdir()
    src = source / "src"
    run("python3", src / "venus/vkr_device_object.py", "-o", made, src / "venus/vkr_device_object.json")
    (made / "config.h").write_text("".join(
        line + "\n" for line in DEFINES.splitlines() if not any(word in line for word in ONLY_LINUX)))
    version = (src / "virgl-version.h.meson").read_text()
    for part, number in zip(("MAJOR", "MINOR", "MICRO"), tag.split(".")):
        version = version.replace(f"@VIRGL_{part}_VERSION@", number)
    (made / "virgl-version.h").write_text(version)
    folders = (OWN / "include", OWN, made, src, src / "venus", src / "gallium/include", src / "gallium/auxiliary",
               src / "gallium/auxiliary/util", src / "mesa", src / "mesa/compat", src / "mesa/pipe", src / "mesa/util",
               src / "drm/drm-uapi")
    flags = ["-std=gnu11", "-O2", "-DNDEBUG", "-D_WIN32_WINNT=0x0a00", "-DHAVE_CONFIG_H=1", "-imacros", made / "config.h",
             "-include", "anyos_posix.h", "-fno-strict-aliasing", "-ffunction-sections", "-fdata-sections",
             # Paths of the builder do not belong into the image.
             f"-ffile-prefix-map={work}=/src", f"-ffile-prefix-map={ROOT}=/src", *(f"-I{f}" for f in folders)]

    def one(job):
        number, file = job
        warnings = ["-Wall", "-Wextra", "-Werror", "-Wno-unknown-pragmas"] if file.parent == OWN else ["-w"]
        if file.parent == OWN:  # headers of others are not ours to correct
            warnings += [f"-isystem{f}" for f in folders[2:]]
        if video_probe and file == OWN / "main.c":
            warnings.append("-DANYOS_VIDEO_DIAGNOSTIC")
        run(*cc, *flags, *warnings, "-c", file, "-o", made / f"{number}.o")
        return made / f"{number}.o"

    files = (*sorted((src / "venus").glob("*.c")), *(src / name for name in SHARED), OWN / "posix.c", OWN / "main.c")
    if trace:
        flags.append("-DANYOS_TRACE_SUBMITS")
        trace_submits(source)
        files += (trace,)
    with ThreadPoolExecutor(jobs) as pool:
        objects = list(pool.map(one, enumerate(files)))
    if video_probe:
        objects.append(video_probe)
    run(*cc, "-static", "-s", "-Wl,--gc-sections", "-Wl,--no-insert-timestamp", "-o", out / "graphics-service.exe", *objects)
    shutil.copyfile(source / "COPYING", out / "virglrenderer.txt")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    parser.add_argument("--trace-submits", action="store_true", help="test only: report the module handling Vulkan submissions")
    args = parser.parse_args()
    trace = ROOT / "tests/compat/trace_submit.c" if args.trace_submits else None
    os.umask(0o022)
    cc = compiler()
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache = args.cache.resolve()
    version = subprocess.run([*cc, "--version"], check=True, capture_output=True, text=True).stdout
    parts = sorted(p for p in OWN.rglob("*") if p.is_file())
    if trace:
        parts.append(trace)
    name = "graphics-service-windows-" + key(Path(__file__), SERVICE / "virglrenderer.patch", DEFINES, *VIRGL, *cc, version, *parts)
    with (cache / "graphics-service-windows.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        kept = keep(cache, name, lambda work, out: program(cc, args.jobs, work, out, trace))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
