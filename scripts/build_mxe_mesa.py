#!/usr/bin/env python3
"""Build OpenGL on the processor for macOS programs: Mesa's llvmpipe with OSMesa.

build_mxe_mesa.py OUTPUT
OUTPUT receives libmesa.a and the licenses. The library is for the static
program mxe-host and contains LLVM and its own C++ library. OSMesa draws into
memory of the caller and needs neither a window system nor a graphics card.
"""
import argparse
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

ROOT = Path(__file__).resolve().parents[1]
CLANG = os.getenv("MXE_CLANG", "clang")
TRIPLE = "x86_64-unknown-linux-musl"


def llvm(cache, jobs, work, out):
    """The libraries of LLVM that compile shaders, and an llvm-config that finds them."""
    source, build = work / "llvm", work / "llvm-build"
    unpack(acquire(cache, LLVM), source, "llvm", "cmake", "third-party")
    # A static program cannot open itself as a library. gl.rs names the functions that shaders call.
    engine = source / "llvm/lib/ExecutionEngine/ExecutionEngine.cpp"
    opens = "if (sys::DynamicLibrary::LoadLibraryPermanently(nullptr, ErrorStr))\n    return nullptr;"
    text = engine.read_text()
    if text.count(opens) != 1:
        raise RuntimeError("LLVM creates its compiler in another way")
    engine.write_text(text.replace(opens, ""))
    c, extra, _ = musl_flags(cache, work)
    text = lambda values: " ".join(str(v) for v in values)
    toolchain = work / "musl.cmake"
    toolchain.write_text("\n".join((
        "set(CMAKE_SYSTEM_NAME Linux)", "set(CMAKE_SYSTEM_PROCESSOR x86_64)", "set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)",
        f'set(CMAKE_C_COMPILER "{CLANG}")', f'set(CMAKE_CXX_COMPILER "{CLANG}++")', f'set(CMAKE_ASM_COMPILER "{CLANG}")',
        f'set(CMAKE_C_FLAGS_INIT "{text(c)}")', f'set(CMAKE_CXX_FLAGS_INIT "{text([*extra, *c])}")',
        # Programs for the target are only made because others name them. Nobody runs them.
        'set(CMAKE_CXX_LINK_EXECUTABLE "<CMAKE_COMMAND> -E touch <TARGET>")')) + "\n")
    off = ("ENABLE_ZLIB", "ENABLE_ZSTD", "ENABLE_LIBXML2", "ENABLE_LIBEDIT", "ENABLE_RTTI", "ENABLE_ASSERTIONS", "ENABLE_BACKTRACES",
           "INCLUDE_TESTS", "INCLUDE_EXAMPLES", "INCLUDE_BENCHMARKS", "INCLUDE_DOCS", "BUILD_TOOLS", "BUILD_UTILS", "TOOL_LTO_BUILD")
    run("cmake", "-S", source / "llvm", "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release", f"-DCMAKE_TOOLCHAIN_FILE={toolchain}",
        f"-DCMAKE_INSTALL_PREFIX={out}", "-DCMAKE_POSITION_INDEPENDENT_CODE=ON", "-DLLVM_TARGETS_TO_BUILD=X86", "-DLLVM_TARGET_ARCH=X86_64",
        f"-DLLVM_HOST_TRIPLE={TRIPLE}", f"-DLLVM_DEFAULT_TARGET_TRIPLE={TRIPLE}",
        "-DCROSS_TOOLCHAIN_FLAGS_NATIVE=-DCMAKE_C_COMPILER=cc;-DCMAKE_CXX_COMPILER=c++",
        *(f"-DLLVM_{name}=OFF" for name in off), stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, f"-j{jobs}", "llvm-libraries", stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, "install-llvm-libraries", "install-llvm-headers", stdout=subprocess.DEVNULL)
    # llvm-config of the target cannot run here. Mesa asks it only for this.
    (out / "bin").mkdir(exist_ok=True)
    config = out / "bin/llvm-config"
    config.write_text("""#!/bin/sh
root=$(cd "$(dirname "$0")/.." && pwd)
for a in "$@"; do case $a in
--version) echo VERSION;; --prefix) echo "$root";; --bindir) echo "$root/bin";; --includedir) echo "$root/include";;
--libdir) echo "$root/lib";; --cppflags|--cflags|--cxxflags) echo "-I$root/include";; --ldflags) echo "-L$root/lib";;
--has-rtti) echo NO;; --shared-mode) echo static;; --build-mode) echo Release;; --host-target) echo TRIPLE;;
--targets-built) echo X86;; --components) echo COMPONENTS;; --system-libs) echo;; --link-static) ;;
--libs|--libnames|--libfiles) for l in "$root"/lib/libLLVM*.a; do echo "$l"; done;;
esac; done
""".replace("VERSION", LLVM[0].split("-")[2].removesuffix(".src.tar.xz")).replace("TRIPLE", TRIPLE).replace(
        "COMPONENTS", "all all-targets analysis asmparser asmprinter binaryformat bitreader bitwriter codegen core coroutines "
        "debuginfodwarf engine executionengine instcombine instrumentation interpreter ipo irreader linker lto mc mcdisassembler "
        "mcjit native nativecodegen object option orcjit passes profiledata runtimedyld scalaropts selectiondag support target "
        "transformutils vectorize x86 x86asmparser x86codegen x86desc x86disassembler x86info")
        .replace(".src.tar.xz", ""))
    config.chmod(0o755)
    shutil.copyfile(source / "llvm/LICENSE.TXT", out / "LICENSE.TXT")


def library(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no Mesa build for MXE")
    env = tools(work)
    unpack(acquire(cache, MESA), work / "mesa")
    compiler = keep(cache, "llvm-musl-" + key(inspect.getsource(llvm), LLVM[2], MUSL[2]), lambda w, o: llvm(cache, jobs, w, o))
    # Nothing is linked here, so the libraries of Mesa stay apart until the end.
    target = work / "mesa/src/gallium/targets/osmesa/meson.build"
    text = target.read_text()
    if "shared_library(" not in text:
        raise RuntimeError("Mesa builds OSMesa in another way")
    head, body = text.split("shared_library(", 1)
    body, tail = body.split("\n)\n", 1)
    only_shared = ("link_args", "vs_module_defs", "link_depends", "soversion", "version", "darwin_versions")
    kept = [line for line in body.split("\n") if line.split(":")[0].strip() not in only_shared]
    target.write_text(head + "static_library(" + "\n".join(kept) + "\n)\n" + tail)
    c, extra, sources = musl_flags(cache, work)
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
c_args = {quoted([*c, '-Wno-everything'])}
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
    run("meson", "setup", build, work / "mesa", f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "-Db_staticpic=true",
        "--default-library=static", "-Dplatforms=", "-Dgallium-drivers=llvmpipe", "-Dvulkan-drivers=", "-Dosmesa=true", "-Dopengl=true",
        "-Dllvm=enabled", "-Dshared-llvm=disabled", "-Dcpp_rtti=false", "-Dbuild-tests=false", "-Dvideo-codecs=",
        *(f"-D{name}=disabled" for name in ("egl", "gbm", "glx", "gles1", "gles2", "zstd", "zlib", "xmlconfig", "expat",
                                            "shader-cache", "libunwind", "valgrind", "lmsensors")), **quiet)
    run("ninja", "-C", build, f"-j{jobs}", "src/gallium/targets/osmesa/libOSMesa.a", **quiet)
    objects = cxx_library(f"{CLANG}++", [*extra, *c], sources, jobs, work)
    archives = [*sorted(build.rglob("*.a")), *sorted(compiler.glob("lib/libLLVM*.a"))]
    script = [f"CREATE {out}/libmesa.a", *(f"ADDMOD {o}" for o in objects), *(f"ADDLIB {a}" for a in archives), "SAVE", "END"]
    run("ar", "-M", input="\n".join(script) + "\n", text=True)
    licenses = out / "licenses"
    licenses.mkdir()
    shutil.copyfile(work / "mesa/docs/license.rst", licenses / "mesa.txt")
    shutil.copyfile(compiler / "LICENSE.TXT", licenses / "llvm.txt")


def name():
    """Of the cache entry: everything that decides about its content."""
    version = subprocess.run([CLANG, "--version"], check=True, capture_output=True, text=True).stdout
    return "mesa-musl-" + key(Path(__file__), version, *sorted(p for p in RUNTIMES.rglob("*") if p.is_file()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with (cache / "mesa-musl.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        kept = keep(cache, name(), lambda work, out: library(cache, args.jobs, work, out))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
