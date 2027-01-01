#!/usr/bin/env python3
"""Build OpenGL and Vulkan for macOS programs: Mesa's Zink and llvmpipe with OSMesa, and its Vulkan drivers.

build_mxe_mesa.py OUTPUT
OUTPUT receives libmesa.a, the headers of Vulkan and LLVM, and the licenses. The
library is for the static program mxe-host and contains LLVM and its own C++
library. OSMesa draws into memory of the caller and needs no window system. Zink
draws through the Vulkan driver in mxe_gl_vulkan, llvmpipe if there is no card.
Metal is built on the Vulkan drivers, see VULKAN.
"""
import argparse
import fcntl
import inspect
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys

from build_a64 import LLVM as RUNTIMES, MUSL, cxx_library, musl_flags
from build_axe import acquire
from build_axe_lavapipe import DRM, LLVM, MESA, tools, unpack
from build_axe_tree import keep, key, link, run

ROOT = Path(__file__).resolve().parents[1]
CLANG = os.getenv("MXE_CLANG", "clang")
TRIPLE = "x86_64-unknown-linux-musl"
VULKAN = ("swrast",)  # Lavapipe, on the processor


def stay_apart(path):
    """Nothing is linked here, so a library of Mesa stays an archive until the end."""
    text = path.read_text()
    if "shared_library(" not in text:
        raise RuntimeError(f"Mesa builds {path.parent.name} in another way")
    head, body = text.split("shared_library(", 1)
    body, tail = body.split("\n)\n", 1)
    only_shared = ("link_args", "vs_module_defs", "link_depends", "soversion", "version", "darwin_versions")
    kept = [line for line in body.split("\n") if line.split(":")[0].strip() not in only_shared]
    path.write_text(head + "static_library(" + "\n".join(kept) + "\n)\n" + tail)


def tells_missing_code(path):
    """Mesa leaves a value out if it has no code for an operation and crashes later. This way a message says what is missing."""
    end = "   default:\n      assert(0);\n      break;\n   }\n   return result;\n}\n"
    says = ('   default:\n      fprintf(stderr, "llvmpipe has no code for ");\n      nir_print_instr(&instr->instr, stderr);\n'
            '      fprintf(stderr, "\\n");\n      return LLVMGetUndef(get_int_bld(bld_base, true, instr->def.bit_size)->vec_type);\n'
            "   }\n   return result;\n}\n")
    text = path.read_text()
    start = text.index("\ndo_alu_action(")
    if end not in text[start:]:
        raise RuntimeError("Mesa ends do_alu_action in another way")
    path.write_text(text[:start] + text[start:].replace(end, says, 1))


def whole(out, work):
    """Vulkan's functions find each other by weak names, which do not pull anything out of an archive. So these parts become one."""
    ours, folder = re.compile(r"^(meson-generated_\.\._)?(lvp_|vk_|wsi_)"), work / "vulkan"
    folder.mkdir()
    names = subprocess.run(["ar", "t", out / "libmesa.a"], check=True, capture_output=True, text=True).stdout.split("\n")
    single = sorted({n for n in names if ours.match(n)})
    if not single or any(names.count(n) != 1 for n in single):
        raise RuntimeError("the parts of Vulkan have other names")
    run("ar", "x", "--output", folder, out / "libmesa.a", *single)
    run("ld.lld", "-r", "-o", folder / "vulkan_whole.o", *(folder / n for n in single))
    run("ar", "d", out / "libmesa.a", *single)
    run("ar", "rs", out / "libmesa.a", folder / "vulkan_whole.o", stderr=subprocess.DEVNULL)


def zink_apart(build, work):
    """Zink as one part that shows only two names: it uses the same helpers as the Vulkan drivers.
    An installed static library also gets the parts it only links with, so they leave OSMesa."""
    zink, helpers = (sorted((build / folder).glob("*.o")) for folder in ("src/gallium/drivers/zink/libzink.a.p", "src/vulkan/util/libvulkan_util.a.p"))
    osmesa, part = build / "src/gallium/targets/osmesa/libOSMesa.a", work / "zink_whole.o"
    run("ar", "d", osmesa, *(z.name for z in (*zink, *helpers)))
    run("ar", "rcs", work / "helpers.a", *helpers)  # of an archive the linker takes only what is missing
    run("ld.lld", "-r", "--force-group-allocation", "-o", part, *zink, work / "helpers.a")
    run("objcopy", "--keep-global-symbol=zink_create_screen", "--keep-global-symbol=mxe_gl_vulkan", part)
    return part


ZINK_PATCH = Path(__file__).resolve().parents[1] / "system/mxe/gl/zink.patch"
CLANG_PATCH = Path(__file__).resolve().parents[1] / "system/mxe/msl/clang.patch"


def llvm(cache, jobs, work, out):
    """The libraries of LLVM that compile shaders, those of Clang that read Metal, and an llvm-config that finds LLVM."""
    source, build = work / "llvm", work / "llvm-build"
    unpack(acquire(cache, LLVM), source, "llvm", "cmake", "third-party", "clang")
    run("patch", "-s", "-p1", "-d", source / "clang", "-i", CLANG_PATCH)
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
        "-DLLVM_ENABLE_PROJECTS=clang", *(f"-DCLANG_{name}=OFF" for name in ("BUILD_TOOLS", "INCLUDE_TESTS", "INCLUDE_DOCS", "ENABLE_ARCMT", "ENABLE_STATIC_ANALYZER", "PLUGIN_SUPPORT",
            "TOOL_LIBCLANG_BUILD", "TOOL_CLANG_SHLIB_BUILD", "TOOL_C_INDEX_TEST_BUILD")),  # shared libraries, which cannot be made this way
        f"-DLLVM_HOST_TRIPLE={TRIPLE}", f"-DLLVM_DEFAULT_TARGET_TRIPLE={TRIPLE}",
        # Fedora's headers let CMake find a backtrace() that musl does not have.
        "-DCMAKE_DISABLE_FIND_PACKAGE_Backtrace=ON",
        "-DCROSS_TOOLCHAIN_FLAGS_NATIVE=-DCMAKE_C_COMPILER=cc;-DCMAKE_CXX_COMPILER=c++",
        *(f"-DLLVM_{name}=OFF" for name in off), stdout=subprocess.DEVNULL)
    with open(work / "llvm.log", "w+") as log:
        try:
            run("ninja", "-C", build, f"-j{jobs}", "llvm-libraries", "clang-libraries", stdout=log)
        except subprocess.CalledProcessError:
            log.seek(0)
            print(log.read()[-6000:], file=sys.stderr)
            raise
    run("ninja", "-C", build, "install-llvm-libraries", "install-llvm-headers", "install-clang-libraries", "install-clang-headers", stdout=subprocess.DEVNULL)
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


def shared_llvm(cache, jobs):
    """The folder of llvm(), which the graphics service uses too. It takes longer than everything else."""
    name = "llvm-musl-" + key(inspect.getsource(llvm), CLANG_PATCH, LLVM[2], MUSL[2])
    return keep(cache, name, lambda w, o: llvm(cache, jobs, w, o), name)


def library(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no Mesa build for MXE")
    env = tools(work)
    unpack(acquire(cache, MESA), work / "mesa")
    run("patch", "-s", "--fuzz=0", "-p1", "-d", work / "mesa", "-i", ZINK_PATCH)
    compiler = shared_llvm(cache, jobs)
    unpack(acquire(cache, DRM), work / "drm")
    for name in ("osmesa", "lavapipe"):
        stay_apart(work / f"mesa/src/gallium/targets/{name}/meson.build")
    tells_missing_code(work / "mesa/src/gallium/auxiliary/gallivm/lp_bld_nir.c")
    c, extra, sources = musl_flags(cache, work)
    quoted = lambda values: "[" + ", ".join(f"'{v}'" for v in values) + "]"
    finder = work / "pkg-config"
    packages = work / "pkgconfig"  # only what this build made, no library of this computer
    packages.mkdir()
    finder.write_text(f"#!/bin/sh\nPKG_CONFIG_LIBDIR='{packages}' PKG_CONFIG_PATH= exec {shutil.which('pkg-config')} \"$@\"\n")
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
    run("meson", "setup", work / "drm-build", work / "drm", f"--cross-file={cross}", "--buildtype=release", "--default-library=static",
        f"--prefix={work}/drm-out", "--libdir=lib", *(f"-D{name}=disabled" for name in (
            "intel", "radeon", "amdgpu", "nouveau", "vmwgfx", "freedreno", "etnaviv", "vc4", "man-pages", "cairo-tests", "valgrind")),
        "-Dtests=false", **quiet)
    run("ninja", "-C", work / "drm-build", "install", **quiet)
    shutil.copyfile(work / "drm-out/lib/pkgconfig/libdrm.pc", packages / "libdrm.pc")
    run("meson", "setup", build, work / "mesa", f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "-Db_staticpic=true",
        "--default-library=static", "-Dplatforms=", "-Dgallium-drivers=llvmpipe,zink", f"-Dvulkan-drivers={','.join(VULKAN)}", "-Dosmesa=true", "-Dopengl=true",
        "-Dllvm=enabled", "-Dshared-llvm=disabled", "-Dcpp_rtti=false", "-Dbuild-tests=false", "-Dvideo-codecs=",
        *(f"-D{name}=disabled" for name in ("egl", "gbm", "glx", "gles1", "gles2", "zstd", "zlib", "xmlconfig", "expat",
                                            "shader-cache", "libunwind", "valgrind", "lmsensors")), **quiet)
    run("ninja", "-C", build, f"-j{jobs}", "src/gallium/targets/osmesa/libOSMesa.a", "src/gallium/targets/lavapipe/libvulkan_lvp.a", **quiet)
    objects = cxx_library(f"{CLANG}++", [*extra, *c], sources, jobs, work)
    zink = zink_apart(build, work)
    archives = [*sorted(build.rglob("*.a")), work / "drm-out/lib/libdrm.a", *sorted(compiler.glob("lib/libLLVM*.a"))]
    script = [f"CREATE {out}/libmesa.a", *(f"ADDMOD {o}" for o in (*objects, zink)), *(f"ADDLIB {a}" for a in archives), "SAVE", "END"]
    run("ar", "-M", input="\n".join(script) + "\n", text=True)
    whole(out, work)
    for name, folder in (("vulkan", work / "mesa/include"), ("vk_video", work / "mesa/include"), ("llvm", compiler / "include"), ("llvm-c", compiler / "include"), ("clang-c", compiler / "include"), ("clang", compiler / "include")):
        shutil.copytree(folder / name, out / "include" / name)
    # Only Metal needs these, so they stay apart.
    (out / "clang").mkdir()
    for part in sorted(compiler.glob("lib/libclang*.a")):
        shutil.copyfile(part, out / "clang" / part.name)
    licenses = out / "licenses"
    licenses.mkdir()
    shutil.copyfile(work / "mesa/docs/license.rst", licenses / "mesa.txt")
    shutil.copyfile(compiler / "LICENSE.TXT", licenses / "llvm.txt")
    head = (work / "drm/xf86drm.c").read_text()  # libdrm has its license in its sources
    (licenses / "libdrm.txt").write_text(head[head.index("/*\n * Copyright"):].split("*/", 1)[0] + "*/\n")


def name(shared=False):
    """Of the cache entry: everything that decides about its content. Finished parts for everyone come from one compiler."""
    version = "" if shared else subprocess.run([CLANG, "--version"], check=True, capture_output=True, text=True).stdout
    return "mesa-musl-" + key(Path(__file__), version, CLANG_PATCH, ZINK_PATCH, *sorted(p for p in RUNTIMES.rglob("*") if p.is_file()))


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
        kept = keep(cache, name(), lambda work, out: library(cache, args.jobs, work, out), name(True))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
