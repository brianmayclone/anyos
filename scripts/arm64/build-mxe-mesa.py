#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Prepare or build the ARM64 musl Mesa archive for MXE from local sources only."""
import argparse
from contextlib import nullcontext
import hashlib
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "system/mxe")]
import libraries
from build_mxe_metal import PARTS
from build_a64 import ENDLESS, cxx_library
from build_mxe_mesa import (CLANG, CLANG_PATCH, DRM, LLVM, MESA, RUNTIMES, run,
                            stay_apart, tells_missing_code, unpack, whole)

# Ubuntu resolute/universe, pool/universe/m/musl. Meson probes also need the static C runtime.
MUSL = ("musl-dev_1.2.5-3build1_arm64.deb", 615204,
        "8436abdaef50769edf60aee735d6f191372edbdc7b8fbb0458b2dd1fc86df5cd")
TRIPLE = "aarch64-unknown-linux-musl"
TOOLS = ("bison", "m4", "flex", "glslangValidator")


def inputs(folder):
    problems = []
    for name, _, digest in (LLVM, MESA, DRM, MUSL):
        path = folder / name
        if not path.is_file():
            size = f" ({MUSL[1]} bytes)" if name == MUSL[0] else ""
            problems.append(f"missing {path}{size}, SHA256 {digest}")
            continue
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                problems.append(f"wrong SHA256 for {path}")
            else:
                print("Verified", name, flush=True)
    return problems


def host_tools(folder, work):
    """Use installed tools or unpack the local AXE build tools in the scratch directory."""
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
    if any(not shutil.which(tool) for tool in TOOLS):
        for package in sorted((folder / "deb").glob("*.deb")):
            if package.name.split("_")[0] in ("bison", "m4", "flex", "glslang-tools"):
                run("dpkg-deb", "-x", package, work / "tools")
        usr = work / "tools/usr"
        env["PATH"] = f"{usr}/bin:{env['PATH']}"
        if (usr / "share/bison").is_dir():
            env["BISON_PKGDATADIR"] = str(usr / "share/bison")
        if (usr / "bin/m4").is_file():
            env["M4"] = str(usr / "bin/m4")
    if not shutil.which("meson"):
        python = work / "python"
        python.mkdir(exist_ok=True)
        for wheel in sorted((folder / "pip").glob("*.whl")):
            if wheel.name.split("-")[0] in ("meson", "mako", "markupsafe", "packaging", "pyyaml"):
                with ZipFile(wheel) as package:
                    package.extractall(python)
        env["PYTHONPATH"] = str(python)
        meson = python / "meson"
        meson.write_text(f"#!{sys.executable}\nfrom mesonbuild.mesonmain import main\nraise SystemExit(main())\n")
        meson.chmod(0o755)
        env["PATH"] = f"{python}:{env['PATH']}"
    run(sys.executable, "-c", "import mako, yaml, packaging", env=env)
    for tool in (*TOOLS, "meson", "ninja", "cmake", "patch", "ld.lld", "ar", "pkg-config", CLANG, CLANG + "++"):
        run(tool, "--version", env=env, stdout=subprocess.DEVNULL)
    return env


def flags(work):
    config = work / "config"
    config.mkdir(exist_ok=True)
    site = libraries.SITE.replace("MUSL_LIBC 0", "MUSL_LIBC 1")
    if not (config / "__config_site").exists() or (config / "__config_site").read_text() != site:
        (config / "__config_site").write_text(site)
    shutil.copy2(RUNTIMES / "libcxx/vendor/llvm/default_assertion_handler.in", config / "__assertion_handler")
    kernel = work / "kernel"
    kernel.mkdir(exist_ok=True)
    for name in ("linux", "asm-generic", "aarch64-linux-gnu/asm"):
        path = Path("/usr/include") / name
        if not path.is_dir():
            raise SystemExit(f"missing {path}")
        if not (kernel / path.name).is_symlink():
            (kernel / path.name).symlink_to(path)
    c = [f"-ffile-prefix-map={Path.home()}=/src", f"--target={TRIPLE}", "-nostdlibinc", "-isystem", str(work / "musl/usr/include/aarch64-linux-musl"),
         "-isystem", str(kernel)]
    cpp = [ENDLESS, "-nostdinc++", "-isystem", str(config), "-isystem", str(RUNTIMES / "libcxx/include"),
           "-isystem", str(RUNTIMES / "libcxxabi/include"), *c]
    return c, cpp


def probe_link(work):
    # Meson links feature probes even for an archive-only build. Keep the
    # compiler driver from selecting the host glibc startup and GCC runtime.
    lib = work / "musl/usr/lib/aarch64-linux-musl"
    return [f"--target={TRIPLE}", "-nostdlib", "-static", str(lib / "crt1.o"), f"-L{lib}", "-lc"]


def configure(work, c, cpp):
    toolchain = work / "musl.cmake"
    toolchain.write_text(f"""set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR aarch64)
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
set(CMAKE_C_COMPILER "{CLANG}")
set(CMAKE_CXX_COMPILER "{CLANG}++")
set(CMAKE_ASM_COMPILER "{CLANG}")
set(CMAKE_C_FLAGS_INIT "{' '.join(c)}")
set(CMAKE_ASM_FLAGS_INIT "{' '.join(c)}")
set(CMAKE_CXX_FLAGS_INIT "{' '.join(cpp)}")
set(CMAKE_CXX_LINK_EXECUTABLE "<CMAKE_COMMAND> -E touch <TARGET>")
""")
    link = probe_link(work) if (work / "musl").is_dir() else []
    cross = work / "cross.ini"
    cross.write_text(f"""[binaries]
c = '{CLANG}'
cpp = '{CLANG}++'
ar = 'ar'
strip = 'strip'
llvm-config = '{work}/compiler/bin/llvm-config'
pkg-config = 'pkg-config'
[built-in options]
c_args = {c + ['-Wno-everything']}
cpp_args = {cpp + ['-Wno-everything']}
c_link_args = {link}
cpp_link_args = {link}
[host_machine]
system = 'linux'
cpu_family = 'aarch64'
cpu = 'aarch64'
endian = 'little'
[properties]
skip_sanity_check = true
pkg_config_libdir = '{work}/drm-out/lib/pkgconfig'
""")
    return toolchain, cross


def smoke(work, env, toolchain, cross):
    """Exercise both configurations without linking or requiring the missing libc."""
    sample = work / "sample"
    sample.mkdir(exist_ok=True)
    code = "#if !defined(__aarch64__) || !defined(__linux__) || defined(__ANDROID__)\n#error wrong target\n#endif\n"
    for name in ("a.c", "b.cpp"):
        (sample / name).write_text(code)
    (sample / "meson.build").write_text("project('test', 'c', 'cpp')\nstatic_library('probe', 'a.c', 'b.cpp')\n")
    (sample / "CMakeLists.txt").write_text("cmake_minimum_required(VERSION 3.16)\nproject(test C CXX)\nadd_library(test STATIC a.c b.cpp)\n")
    quiet = dict(env=env, stdout=subprocess.DEVNULL)
    run("cmake", "-S", sample, "-B", work / "cm", "-G", "Ninja", f"-DCMAKE_TOOLCHAIN_FILE={toolchain}", **quiet)
    run("meson", "setup", work / "ms", sample, "--wrap-mode=nodownload", f"--cross-file={cross}", **quiet)
    for name in ("cm", "ms"):
        run("ninja", "-C", work / name, "-j2", **quiet)
    print("PASS ARM64 C and C++ static archives with CMake and Meson", flush=True)


def static_libraries(build, out, env):
    """Select the JIT and MSL libraries and check their dependency closure before compiling."""
    ninja = ["ninja", "-C", build]

    def inspect(*args):
        return subprocess.check_output([*ninja, "-t", *args], env=env, text=True)

    # The LLVM aggregate also links libRemarks.so, which needs a dynamic CRT.
    # Ask for archive outputs directly, including libLLVMRemarks.a via its users.
    llvm = ("AArch64CodeGen", "AArch64AsmParser", "AArch64Disassembler", "Passes",
            "IRReader", "BitReader", "BitWriter", "MCJIT", "OrcJIT", "ExecutionEngine")
    available = {line.partition(":")[0] for line in inspect("targets", "all").splitlines()}
    targets = [f"lib/libLLVM{name}.a" for name in llvm]
    targets += [f"lib/libclang{name}.a" for name in PARTS if f"lib/libclang{name}.a" in available]
    targets += ["install-llvm-headers", "install-clang-headers"]
    graph = inspect("graph", *targets)
    shared = re.findall(r'label="([^"]+\.so(?:\.[0-9.]+)?)"', graph)
    if shared:
        raise RuntimeError(f"shared LLVM dependencies: {shared}")
    archives = sorted(set(re.findall(r'label="(lib/lib(?:LLVM|clang)\w+\.a)"', graph)))
    if not set(targets[:-2]).issubset(archives) or "lib/libclangCodeGen.a" not in archives:
        raise RuntimeError("incomplete LLVM or Clang archive graph")
    print(f"Checked {len(archives)} static LLVM/Clang dependencies, no shared libraries", flush=True)
    run(*ninja, "-j3", *targets, env=env)
    (out / "lib").mkdir(parents=True, exist_ok=True)
    for archive in archives:
        shutil.copyfile(build / archive, out / archive)



def compiler(folder, work, env, toolchain):
    src, build, out = work / "llvm", work / "llvm-build", work / "compiler"
    if not src.exists():
        unpack(folder / LLVM[0], src, "llvm", "cmake", "third-party", "clang")
        run("patch", "-s", "-p1", "-d", src / "clang", "-i", CLANG_PATCH)
        engine = src / "llvm/lib/ExecutionEngine/ExecutionEngine.cpp"
        # As in build_mxe_mesa, the static host supplies symbols for shader calls.
        opens = "if (sys::DynamicLibrary::LoadLibraryPermanently(nullptr, ErrorStr))\n    return nullptr;"
        text = engine.read_text()
        if text.count(opens) != 1:
            raise RuntimeError("unexpected LLVM ExecutionEngine")
        engine.write_text(text.replace(opens, ""))
    off = ("ENABLE_ZLIB", "ENABLE_ZSTD", "ENABLE_LIBXML2", "ENABLE_LIBEDIT", "ENABLE_RTTI", "ENABLE_ASSERTIONS",
           "ENABLE_BACKTRACES", "INCLUDE_TESTS", "INCLUDE_EXAMPLES", "INCLUDE_BENCHMARKS", "INCLUDE_DOCS",
           "BUILD_TOOLS", "BUILD_UTILS", "TOOL_LTO_BUILD", "TOOL_REMARKS_SHLIB_BUILD")
    clang = ("BUILD_TOOLS", "INCLUDE_TESTS", "INCLUDE_DOCS", "ENABLE_ARCMT", "ENABLE_STATIC_ANALYZER",
             "PLUGIN_SUPPORT", "TOOL_LIBCLANG_BUILD", "TOOL_CLANG_SHLIB_BUILD", "TOOL_C_INDEX_TEST_BUILD")
    run("cmake", "-S", src / "llvm", "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
        f"-DCMAKE_TOOLCHAIN_FILE={toolchain}", f"-DCMAKE_INSTALL_PREFIX={out}", "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
        "-DLLVM_TARGETS_TO_BUILD=AArch64", "-DLLVM_TARGET_ARCH=AArch64", "-DLLVM_ENABLE_PROJECTS=clang",
        f"-DLLVM_HOST_TRIPLE={TRIPLE}", f"-DLLVM_DEFAULT_TARGET_TRIPLE={TRIPLE}",
        "-DCMAKE_DISABLE_FIND_PACKAGE_Backtrace=ON", "-DFETCHCONTENT_FULLY_DISCONNECTED=ON",
        "-DCROSS_TOOLCHAIN_FLAGS_NATIVE=-DCMAKE_C_COMPILER=cc;-DCMAKE_CXX_COMPILER=c++",
        *(f"-DLLVM_{name}=OFF" for name in off), *(f"-DCLANG_{name}=OFF" for name in clang), env=env)
    static_libraries(build, out, env)
    # Supply the archive metadata directly without building a target llvm-config.
    config = out / "bin/llvm-config"
    config.parent.mkdir(exist_ok=True)
    config.write_text("""#!/bin/sh
root=$(cd "$(dirname "$0")/.." && pwd)
for a in "$@"; do case $a in
--version) echo 19.1.7;; --prefix) echo "$root";; --bindir) echo "$root/bin";; --includedir) echo "$root/include";;
--libdir) echo "$root/lib";; --cppflags|--cflags|--cxxflags) echo "-I$root/include";; --ldflags) echo "-L$root/lib";;
--has-rtti) echo NO;; --shared-mode) echo static;; --build-mode) echo Release;; --host-target) echo aarch64-unknown-linux-musl;;
--targets-built) echo AArch64;; --system-libs|--link-static) ;;
--components) echo all all-targets engine native nativecodegen; for l in "$root"/lib/libLLVM*.a; do
    basename "$l" .a | sed 's/^libLLVM//' | tr '[:upper:]' '[:lower:]'; done;;
--libs|--libnames|--libfiles) for l in "$root"/lib/libLLVM*.a; do echo "$l"; done;;
esac; done
""")
    config.chmod(0o755)
    return out


def build(folder, work, env, cpp, toolchain, cross, out):
    if out.exists():
        raise SystemExit(f"output already exists: {out}")
    mesa, drm = work / "mesa", work / "drm"
    if not drm.exists():
        unpack(folder / DRM[0], drm)
    if not mesa.exists():
        unpack(folder / MESA[0], mesa)
        for name in ("osmesa", "lavapipe"):
            stay_apart(mesa / f"src/gallium/targets/{name}/meson.build")
        tells_missing_code(mesa / "src/gallium/auxiliary/gallivm/lp_bld_nir.c")
    llvm = compiler(folder, work, env, toolchain)
    common = ["--wrap-mode=nodownload", f"--cross-file={cross}", "--buildtype=release", "--default-library=static"]
    env["PKG_CONFIG_PATH"] = ""
    run("meson", "setup", work / "drm-build", drm, *common, f"--prefix={work}/drm-out", "--libdir=lib",
        *(f"-D{name}=disabled" for name in ("intel", "radeon", "amdgpu", "nouveau", "vmwgfx", "freedreno",
                                           "etnaviv", "vc4", "man-pages", "cairo-tests", "valgrind")),
        "-Dtests=false", env=env)
    run("ninja", "-C", work / "drm-build", "-j2", "install", env=env)
    dest = work / "mesa-build"
    run("meson", "setup", dest, mesa, *common, "-Db_ndebug=true", "-Db_staticpic=true", "-Dplatforms=",
        "-Dgallium-drivers=llvmpipe", "-Dvulkan-drivers=swrast", "-Dosmesa=true", "-Dopengl=true",
        "-Dllvm=enabled", "-Dshared-llvm=disabled", "-Dcpp_rtti=false", "-Dbuild-tests=false", "-Dvideo-codecs=",
        *(f"-D{name}=disabled" for name in ("egl", "gbm", "glx", "gles1", "gles2", "zstd", "zlib", "xmlconfig",
                                           "expat", "shader-cache", "libunwind", "valgrind", "lmsensors")), env=env)
    run("ninja", "-C", dest, "-j2", "src/gallium/targets/osmesa/libOSMesa.a",
        "src/gallium/targets/lavapipe/libvulkan_lvp.a", env=env)
    sources = [RUNTIMES / f"libcxx/src/{s}.cpp" for s in libraries.CXX]
    sources += [RUNTIMES / f"libcxxabi/src/{s}.cpp" for s in libraries.ABI]
    # The archive helper expects new scratch directories each time.
    scratch = Path(tempfile.mkdtemp(prefix="archive-", dir=work))
    objects = cxx_library(CLANG + "++", cpp, sources, 2, scratch)
    archives = [*sorted(dest.rglob("*.a")), work / "drm-out/lib/libdrm.a", *sorted(llvm.glob("lib/libLLVM*.a"))]
    result = scratch / "result"
    result.mkdir()
    lines = [f"CREATE {result}/libmesa.a", *(f"ADDMOD {o}" for o in objects), *(f"ADDLIB {a}" for a in archives), "SAVE", "END"]
    run("ar", "-M", input="\n".join(lines) + "\n", text=True)
    whole(result, scratch)
    for name in ("vulkan", "vk_video", "llvm", "llvm-c", "clang-c", "clang"):
        src = mesa if name in ("vulkan", "vk_video") else llvm
        shutil.copytree(src / "include" / name, result / "include" / name)
    (result / "clang").mkdir()
    for part in llvm.glob("lib/libclang*.a"):
        shutil.copyfile(part, result / "clang" / part.name)
    licenses = result / "licenses"
    licenses.mkdir()
    shutil.copyfile(mesa / "docs/license.rst", licenses / "mesa.txt")
    shutil.copyfile(work / "llvm/llvm/LICENSE.TXT", licenses / "llvm.txt")
    shutil.copyfile(work / "llvm/clang/LICENSE.TXT", licenses / "clang.txt")
    head = (drm / "xf86drm.c").read_text()
    (licenses / "libdrm.txt").write_text(head[head.index("/*\n * Copyright"):].split("*/", 1)[0] + "*/\n")
    shutil.copytree(result, out)


def metal_host(output, runtime, mesa, work, lib, builtins, objects, unwind, clang, env):
    """Use rust-src and the same musl startup, Clang and unwinder as the probe."""
    lines = [f"CREATE {work}/libmetal.a", *(f"ADDMOD {o}" for o in objects),
             *(f"ADDLIB {p}" for p in clang), "SAVE", "END"]
    run("ar", "-M", input="\n".join(lines) + "\n", text=True, env=env)
    run("ar", "rcs", work / "libunwind.a", *unwind, env=env)
    target = "aarch64-unknown-linux-musl"
    # The Rust toolchain may only have its host std. Keep all target search
    # paths local and let lld resolve the mutually dependent static archives.
    flags = [f"--remap-path-prefix={Path.home()}=/src",
             "-Clink-self-contained=no", f"-Clinker={CLANG}", "-Ctarget-feature=+crt-static",
             "-Crelocation-model=static", "-Cstrip=debuginfo", f"-Lnative={lib}", f"-Lnative={work}"]
    flags += [f"-Clink-arg={a}" for a in ("--target=aarch64-linux-musl", "-fuse-ld=lld",
              "-nostdlib", "-static", "-Wl,--threads=3,--eh-frame-hdr", lib / "crt1.o",
              lib / "libc.a", builtins, work / "libunwind.a")]
    cargo = dict(env, MXE_MESA=str(mesa), MXE_METAL=str(work), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    run("cargo", "rustc", "-Zbuild-std=std,panic_abort", "--release", "--locked", "--offline",
        "--target", target, "--target-dir", work / "cargo", "--manifest-path",
        runtime / "Cargo.toml", "-j3", "--", "-Zcrate-attr=feature(c_variadic)", env=cargo)
    host = work / "cargo" / target / "release/mxe-host"
    if b"INTERP" in subprocess.check_output(["readelf", "-lW", host]) or b"(NEEDED)" in subprocess.check_output(["readelf", "-dW", host]):
        raise SystemExit("mxe-host requires external Linux libraries")
    output.parent.mkdir(parents=True, exist_ok=True)
    run("llvm-strip", "-o", output, host, env=env)
    print(f"Static ARM64 Metal host {output} ({output.stat().st_size} bytes)")


def test_metal(mesa, work, c, cpp, env, host, runtime):
    """Run the AXE AIR checks and a source shader with the static ARM64 musl archive."""
    source = ROOT / "system/mxe/metal"
    objects = []
    msl = source.parent / "msl"
    header = (msl / "metal_stdlib.h").read_bytes()
    (work / "metal_stdlib.inc").write_text(",".join(str(b if b < 128 else b - 256) for b in header) + ",\n")
    probe = ROOT / "tests/compat/axe-arm64/metal.cpp"
    if host:
        # Without Venus the backend falls through to the CPU Vulkan driver.
        probe = work / "lavapipe.cpp"
        probe.write_text('#include <vulkan/vulkan.h>\n'
                         'extern "C" PFN_vkVoidFunction mxe_venus_proc(VkInstance, const char *) { return nullptr; }\n')
    for path in [*sorted(source.glob("*.cpp")), *sorted(msl.glob("*.cpp")), probe]:
        obj = work / (path.name + ".o")
        run(CLANG + "++", *cpp, "-std=c++20", "-fPIC", "-O2", "-DNDEBUG", "-ffunction-sections",
            "-fdata-sections", "-fno-exceptions", "-fno-rtti", "-isystem", mesa / "include",
            "-I", source, "-I", work, "-DTEST_MSL", "-c", path, "-o", obj, env=env)
        objects.append(obj)

    # The host libgcc_eh requires glibc's _dl_find_object. Build the matching
    # native unwinder from the LLVM sources used by libmesa.a instead.
    unwind = RUNTIMES / "libunwind"
    unwinder = []
    for name in libraries.UNWIND:
        obj = work / (name + ".o")
        flags = [*cpp, "-std=c++20", "-fno-exceptions", "-fno-rtti"] if name.endswith(".cpp") else c
        run(CLANG, *flags, "-O2", "-DNDEBUG", "-funwind-tables", "-D_LIBUNWIND_IS_NATIVE_ONLY",
            "-I", unwind / "include", "-c", unwind / "src" / name, "-o", obj, env=env)
        unwinder.append(obj)

    lib = work / "musl/usr/lib/aarch64-linux-musl"
    builtins = subprocess.check_output(["gcc", "-print-libgcc-file-name"], text=True, env=env).strip()
    clang = sorted((mesa / "clang").glob("libclang*.a"))
    if host:
        return metal_host(host, runtime, mesa, work, lib, builtins, objects, unwinder, clang, env)
    exe, shader = work / "metal-test", work / "shaders.bc"
    run("llvm-as", ROOT / "tests/mxe/metal/shaders.ll", "-o", shader, env=env)
    run("ld.lld", "--threads=3", "--gc-sections", "--eh-frame-hdr", "-z", "stack-size=8388608",
        "-static", "-o", exe, lib / "crt1.o", *objects, *unwinder, *clang,
        mesa / "libmesa.a", builtins, lib / "libc.a", env=env)
    run(exe, shader, env=dict(env, LP_NUM_THREADS="2"), timeout=90)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sources", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--test-metal", type=Path, help="run the standalone AIR and MSL tests with an existing Mesa output")
    mode.add_argument("--metal-host", nargs=2, type=Path, metavar=("MESA", "HOST"),
                      help="link an ARM64 musl MXE host using an existing Mesa output")
    mode.add_argument("--output", type=Path, help="also build libmesa.a in a new directory")
    parser.add_argument("--runtime-ref", help="use runtime/src from this local Git revision with --metal-host")
    args = parser.parse_args()
    if args.runtime_ref and not args.metal_host:
        parser.error("--runtime-ref requires --metal-host")
    folder = args.sources.resolve()
    if args.metal_host or args.test_metal:
        # No Mesa sources, Meson or Python wheels are needed to relink.
        mesa, host = args.metal_host or (args.test_metal, None)
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            package = folder / MUSL[0]
            with package.open("rb") as f:
                if hashlib.file_digest(f, "sha256").hexdigest() != MUSL[2]:
                    raise SystemExit(f"wrong SHA256 for {package}")
            run("dpkg-deb", "-x", package, work / "musl")
            c, cpp = flags(work)
            runtime = ROOT / "system/mxe/runtime"
            if args.runtime_ref:
                # Match newer Darwin ABI shims while keeping this checkout's
                # allocator flags and Cargo lockfile. Leave the source tree alone.
                mirror = work / "repo"
                mirror.mkdir()
                revision = subprocess.check_output(
                    ["git", "rev-parse", "--verify", "--end-of-options", args.runtime_ref + "^{commit}"],
                    cwd=ROOT, text=True).strip()
                archive = subprocess.check_output(["git", "archive", revision, "system/mxe/runtime/src"], cwd=ROOT)
                run("tar", "-xf", "-", "-C", mirror, input=archive)
                for name in ("third_party", "libs"):
                    (mirror / name).symlink_to(ROOT / name)
                for name in ("build.rs", "Cargo.toml", "Cargo.lock"):
                    shutil.copyfile(runtime / name, mirror / "system/mxe/runtime" / name)
                runtime = mirror / "system/mxe/runtime"
                print("Using runtime/src from", revision, flush=True)
            test_metal(mesa.resolve(), work, c, cpp, dict(os.environ), host, runtime)
        return
    problems = inputs(folder)
    if problems and (args.output or len(problems) != 1 or not problems[0].startswith(f"missing {folder / MUSL[0]}")):
        raise SystemExit("\n".join(problems))
    os.environ.update(CMAKE_BUILD_PARALLEL_LEVEL="2", ANYOS_PREBUILT="0", ANYOS_AXE_OFFLINE="1",
                      CARGO_NET_OFFLINE="true", PIP_NO_INDEX="1")
    if args.output:
        stage = args.output.resolve().with_name(args.output.name + ".work")
        stage.mkdir(parents=True, exist_ok=True)
        print("Keeping intermediate files in", stage, flush=True)
    with nullcontext(stage) if args.output else tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        env = host_tools(folder, work)
        if not problems:
            run("dpkg-deb", "-x", folder / MUSL[0], work / "musl")
        c, cpp = flags(work)
        toolchain, cross = configure(work, c, cpp)
        if not (work / "smoke.ok").exists():
            smoke(work, env, toolchain, cross)
            (work / "smoke.ok").touch()
        if problems:
            raise SystemExit("\n".join(problems))
        run(CLANG + "++", *cpp, "-std=c++20", "-fsyntax-only", "-xc++", "-",
            input="#include <vector>\n#include <linux/types.h>\n", text=True)
        # Exercise the same static link used by the libdrm clock_gettime check.
        run(CLANG, *c, "-x", "c", "-", "-x", "none", *probe_link(work), "-o", work / "clock-probe",
            input="#include <time.h>\nint main(void) { struct timespec t; return clock_gettime(CLOCK_MONOTONIC, &t); }\n",
            text=True, env=env)
        if args.output:
            build(folder, work, env, cpp, toolchain, cross, args.output.resolve())


if __name__ == "__main__":
    main()
