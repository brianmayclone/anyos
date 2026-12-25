#!/usr/bin/env python3
"""Build the graphics service, see docs/graphics-api.md.

build_graphics_service.py OUTPUT
OUTPUT receives the program graphics-service and the licenses. It is one static
Linux program with everything in it: Venus from virglrenderer, which reads the
commands of programs, and lavapipe with LLVM, which is Vulkan on the processor.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import fcntl
import inspect
import os
from pathlib import Path
import shutil
import subprocess

from build_a64 import LLVM as RUNTIMES, MUSL, cxx_library, musl_flags
from build_axe import acquire
from build_axe_lavapipe import LLVM, MESA, tools, unpack
from build_axe_tree import keep, key, link, run
from build_mxe_mesa import CLANG, llvm

ROOT = Path(__file__).resolve().parents[1]
SERVICE = ROOT / "drivers/gpu/service"
MIMALLOC = ROOT / "third_party/mimalloc"
VIRGL = ("https://gitlab.freedesktop.org/virgl/virglrenderer.git", "1.2.0", "500b41d5c8638f9b80dd558f4044f3301c7457a4")
# What its Vulkan part needs of the rest. The OpenGL part is left out.
SHARED = ("virgl_util.c", "virgl_resource.c", *(f"mesa/util/{n}.c" for n in (
    "anon_file", "hash_table", "os_file", "os_misc", "ralloc", "u_cpu_detect", "u_debug", "u_math")))
DEFINES = """#define _GNU_SOURCE 1
#define VIRGL_RENDERER_UNSTABLE_APIS 1
#define HAVE___BUILTIN_BSWAP32 1
#define HAVE___BUILTIN_BSWAP64 1
#define HAVE___BUILTIN_CLZ 1
#define HAVE___BUILTIN_CLZLL 1
#define HAVE___BUILTIN_EXPECT 1
#define HAVE___BUILTIN_FFS 1
#define HAVE___BUILTIN_FFSLL 1
#define HAVE___BUILTIN_POPCOUNT 1
#define HAVE___BUILTIN_POPCOUNTLL 1
#define HAVE___BUILTIN_TYPES_COMPATIBLE_P 1
#define HAVE___BUILTIN_UNREACHABLE 1
#define HAVE_FUNC_ATTRIBUTE_CONST 1
#define HAVE_FUNC_ATTRIBUTE_FLATTEN 1
#define HAVE_FUNC_ATTRIBUTE_FORMAT 1
#define HAVE_FUNC_ATTRIBUTE_MALLOC 1
#define HAVE_FUNC_ATTRIBUTE_NORETURN 1
#define HAVE_FUNC_ATTRIBUTE_PACKED 1
#define HAVE_FUNC_ATTRIBUTE_PURE 1
#define HAVE_FUNC_ATTRIBUTE_UNUSED 1
#define HAVE_FUNC_ATTRIBUTE_WARN_UNUSED_RESULT 1
#define HAVE_FUNC_ATTRIBUTE_WEAK 1
#define HAVE_MEMFD_CREATE 1
#define HAVE_STRTOK_R 1
#define HAVE_TIMESPEC_GET 1
#define HAVE_SYS_UIO_H 1
#define HAVE_PTHREAD 1
#define HAVE_PTHREAD_SETAFFINITY 1
#define HAVE_EVENTFD_H 1
#define HAVE_DLFCN_H 1
#define ENABLE_VENUS 1
#define UTIL_ARCH_LITTLE_ENDIAN 1
#define UTIL_ARCH_BIG_ENDIAN 0
#define PIPE_ARCH_X86_64
"""


def venus(work, jobs, c):
    """The service itself with virglrenderer's Vulkan part, as one object whose only name is main."""
    source, out = work / "virglrenderer", work / "venus"
    address, tag, commit = VIRGL
    run("git", "-c", "advice.detachedHead=false", "clone", "-q", "--depth", "1", "--branch", tag, address, source)
    if subprocess.run(["git", "rev-parse", "HEAD"], cwd=source, check=True, capture_output=True, text=True).stdout.strip() != commit:
        raise RuntimeError(f"virglrenderer {tag} is not the pinned commit")
    run("git", "apply", SERVICE / "virglrenderer.patch", cwd=source)
    out.mkdir()
    src = source / "src"
    run("python3", src / "venus/vkr_device_object.py", "-o", out, src / "venus/vkr_device_object.json")
    (out / "config.h").write_text(DEFINES)
    version = (src / "virgl-version.h.meson").read_text()
    for part, number in zip(("MAJOR", "MINOR", "MICRO"), tag.split(".")):
        version = version.replace(f"@VIRGL_{part}_VERSION@", number)
    (out / "virgl-version.h").write_text(version)
    flags = [*c, "-std=gnu11", "-O3", "-DNDEBUG", "-fvisibility=hidden", "-fno-strict-aliasing", "-ffunction-sections",
             "-fdata-sections", "-pthread", "-w",
             "-imacros", out / "config.h", "-DHAVE_CONFIG_H=1", *(f"-I{p}" for p in (
                 out, src, src / "venus", src / "gallium/include", src / "gallium/auxiliary", src / "gallium/auxiliary/util",
                 src / "mesa", src / "mesa/compat", src / "mesa/pipe", src / "mesa/util", work / "mesa/include", src / "drm/drm-uapi"))]

    def one(file):
        run(CLANG, *flags, "-c", file, "-o", out / f"{file.stem}.o")
        return out / f"{file.stem}.o"

    with ThreadPoolExecutor(jobs) as pool:
        objects = list(pool.map(one, (*sorted((src / "venus").glob("*.c")), *(src / name for name in SHARED), SERVICE / "main.c")))
    # Mesa has functions of the same names from another version.
    run("ld", "-r", "-o", out / "joined.o", *objects)
    run("objcopy", "--keep-global-symbol=main", out / "joined.o", out / "service.o")
    shutil.copyfile(source / "COPYING", work / "virglrenderer.txt")
    return out / "service.o"


def lavapipe(work, env, jobs, compiler, c, extra):
    """The static libraries of Mesa's Vulkan driver for the processor."""
    # Nothing is linked here, so the libraries of Mesa stay apart until the end.
    target = work / "mesa/src/gallium/targets/lavapipe/meson.build"
    text = target.read_text()
    start = text.index("libvulkan_lvp = shared_library(")
    head, body = text[:start], text[start:].split("shared_library(", 1)[1].split("\n)\n", 1)[0]
    kept = [line for line in body.split("\n") if line.split(":")[0].strip() in (
        "'vulkan_lvp',", "[ 'lavapipe_target.c' ],", "include_directories", "link_with", "link_whole", "gnu_symbol_visibility", "dependencies",
        "install")]  # installed libraries contain those they need
    if len(kept) != 8:
        raise RuntimeError("Mesa builds lavapipe in another way")
    target.write_text(head + "libvulkan_lvp = static_library(\n" + "\n".join(kept) + "\n)\n")
    # Its only card is the processor, so there are no screens and no buffers of cards.
    top = work / "mesa/meson.build"
    text = top.read_text()
    cards = "system_has_kms_drm = ["
    if text.count(cards) != 1:
        raise RuntimeError("Mesa looks for cards in another way")
    top.write_text(text.replace(cards, "system_has_kms_drm = false and ["))
    quoted = lambda values: "[" + ", ".join(f"'{v}'" for v in values) + "]"
    finder = work / "pkg-config"
    finder.write_text("#!/bin/sh\n[ \"$1\" = --version ] && echo 1.8 && exit 0\nexit 1\n")  # no library of this computer
    finder.chmod(0o755)
    cross = work / "cross.ini"
    cross.write_text(f"""[binaries]
c = '{CLANG}'
cpp = '{CLANG}++'
ar = 'ar'
strip = 'strip'
llvm-config = '{compiler}/bin/llvm-config'
pkg-config = '{finder}'
[built-in options]
c_args = {quoted([*c, '-Wno-everything', '-DDRM_FORMAT_MOD_LINEAR=0ull'])}
cpp_args = {quoted([*extra, *c, '-Wno-everything'])}
[host_machine]
system = 'linux'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
[properties]
skip_sanity_check = true
""")
    build, quiet = work / "mesa-build", dict(env=env, stdout=subprocess.DEVNULL)
    run("meson", "setup", build, work / "mesa", f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "-Db_staticpic=false",
        "--default-library=static", "-Dplatforms=", "-Dgallium-drivers=llvmpipe", "-Dvulkan-drivers=swrast", "-Dopengl=false",
        "-Dllvm=enabled", "-Dshared-llvm=disabled", "-Dcpp_rtti=false", "-Dbuild-tests=false", "-Dvideo-codecs=",
        *(f"-D{name}=disabled" for name in ("egl", "gbm", "glx", "gles1", "gles2", "shared-glapi", "zstd", "zlib", "xmlconfig", "expat",
                                            "shader-cache", "libunwind", "valgrind", "lmsensors")), **quiet)
    run("ninja", "-C", build, f"-j{jobs}", "src/gallium/targets/lavapipe/libvulkan_lvp.a", **quiet)
    return sorted(build.rglob("*.a"))


def program(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no graphics service")
    env = tools(work)
    unpack(acquire(cache, MESA), work / "mesa")
    run("git", "apply", "--directory=mesa", SERVICE / "mesa.patch", cwd=work, env={**env, "GIT_CEILING_DIRECTORIES": str(work.parent)})
    compiler = keep(cache, "llvm-musl-" + key(inspect.getsource(llvm), LLVM[2], MUSL[2]), lambda w, o: llvm(cache, jobs, w, o))
    c, extra, sources = musl_flags(cache, work)
    # Paths of the builder do not belong into the image.
    c = [*c, f"-ffile-prefix-map={work}=/src", f"-ffile-prefix-map={ROOT}=/src"]
    service = venus(work, jobs, c)
    archives = lavapipe(work, env, jobs, compiler, c, extra)
    shutil.copy2(join(jobs, work, service, archives, compiler, c, extra, sources), out / "graphics-service")
    licenses = out / "licenses"
    licenses.mkdir()
    shutil.copyfile(work / "mesa/docs/license.rst", licenses / "mesa.txt")
    shutil.copyfile(compiler / "LICENSE.TXT", licenses / "llvm.txt")
    shutil.copyfile(work / "virglrenderer.txt", licenses / "virglrenderer.txt")
    shutil.copyfile(MIMALLOC / "LICENSE", licenses / "mimalloc.txt")
    shutil.copyfile(work / "musl/usr/share/doc/musl-dev/copyright", licenses / "musl.txt")


def join(jobs, work, service, archives, compiler, c, extra, sources):
    """The finished program."""
    objects = cxx_library(f"{CLANG}++", [*extra, *c], sources, jobs, work)
    allocator = work / "mimalloc.o"
    run(CLANG, *c, "-c", "-O2", "-std=c11", "-DNDEBUG", "-DMI_MALLOC_OVERRIDE=1", "-DMI_LIBC_MUSL=1", "-DMI_NO_PRCTL",
        "-ftls-model=local-exec", "-fvisibility=hidden", "-w", "-I", MIMALLOC / "include", MIMALLOC / "src/static.c", "-o", allocator)
    unwinder = []
    for name in ("libunwind.cpp", "UnwindLevel1.c", "UnwindLevel1-gcc-ext.c", "UnwindRegistersRestore.S", "UnwindRegistersSave.S"):
        unwinder.append(work / f"{name}.o")
        kind = ["-std=c++17", "-fno-exceptions", "-fno-rtti", *extra] if name.endswith("cpp") else []
        run(f"{CLANG}++" if kind else CLANG, *kind, *c, "-O2", "-DNDEBUG", "-w", "-funwind-tables", "-D_LIBUNWIND_IS_NATIVE_ONLY",
            "-I", RUNTIMES / "libunwind/include", "-c", RUNTIMES / "libunwind/src" / name, "-o", unwinder[-1])
    # The C library and its start code are those that Rust brings for this target.
    libc = Path(subprocess.run(["rustup", "run", "stable", "rustc", "--print", "target-libdir", "--target", "x86_64-unknown-linux-musl"],
                               check=True, capture_output=True, text=True).stdout.strip()) / "self-contained"
    made = work / "graphics-service"
    # Threads of drivers compile shaders. The stack of the C library is too small for that.
    run("ld.lld", "-static", "--gc-sections", "--icf=safe", "-z", "stack-size=8388608", "-z", "noexecstack", "-z", "relro", "-z", "now",
        "--strip-all", "-o", made, libc / "crt1.o", libc / "crti.o", service, allocator,
        # Its tables name their functions weakly, which alone does not bring them in.
        "--whole-archive", *archives, "--no-whole-archive", "--start-group",
        *sorted(compiler.glob("lib/libLLVM*.a")), *objects, *unwinder, libc / "libc.a", builtins(), "--end-group", libc / "crtn.o")
    return made


def builtins():
    """Helper functions of the compiler."""
    return Path(subprocess.run([CLANG, "-print-libgcc-file-name", "--rtlib=libgcc"], check=True, capture_output=True, text=True).stdout.strip())


def name():
    """Of the cache entry: everything that decides about its content."""
    version = subprocess.run([CLANG, "--version"], check=True, capture_output=True, text=True).stdout
    parts = [p for folder in (RUNTIMES, SERVICE, MIMALLOC) for p in folder.rglob("*") if p.is_file()]
    return "graphics-service-" + key(Path(__file__), version, *sorted(parts))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with (cache / "graphics-service.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        kept = keep(cache, name(), lambda work, out: program(cache, args.jobs, work, out))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
