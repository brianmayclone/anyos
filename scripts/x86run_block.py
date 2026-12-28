"""The parts of build_x86run.py that make the translator independent of its host.

It is linked with LLVM's C++ library, the plain functions of musl and our own
runtime into one block of ARM64 code. The block has no system calls and leaves
the registers alone that belong to the host: X18 and the thread pointer.
"""
from concurrent.futures import ThreadPoolExecutor
import io
from pathlib import Path, PurePosixPath
import re
import subprocess
import tarfile

from build_axe_lavapipe import LLVM as LLVM_SOURCE
from build_axe_tree import run

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "libs/libx86run"
LLVM = ROOT / "third_party/llvm-runtimes"
MUSL = ("musl-dev_1.2.5-3build1_arm64.deb", "https://ports.ubuntu.com/ubuntu-ports/pool/universe/m/musl/musl-dev_1.2.5-3build1_arm64.deb",
        "8436abdaef50769edf60aee735d6f191372edbdc7b8fbb0458b2dd1fc86df5cd")
ABI = """cxa_aux_runtime cxa_default_handlers cxa_demangle cxa_guard cxa_handlers cxa_noexception cxa_vector cxa_virtual
stdlib_exception stdlib_new_delete stdlib_stdexcept stdlib_typeinfo abort_message fallback_malloc private_typeinfo""".split()
CXX = """algorithm any atomic barrier bind call_once charconv chrono condition_variable condition_variable_destructor
error_category exception expected functional future hash ios ios.instantiations locale memory memory_resource mutex
mutex_destructor new_handler new_helpers optional ostream random_shuffle ryu/d2fixed ryu/d2s ryu/f2s shared_mutex
stdexcept string strstream system_error thread typeinfo valarray variant vector verbose_abort""".split()
# The parts of compiler-rt that musl and the C++ library ask for, mostly quadruple precision.
HELPERS = """addtf3 comparetf2 divtf3 extenddftf2 extendsftf2 fixtfdi fixtfsi fixunstfdi fixunstfsi floatditf floatsitf floatunditf
floatunsitf multf3 subtf3 trunctfdf2 trunctfsf2 udivmodti4 udivti3 umodti3 divti3 modti3 divmodti4 clear_cache aarch64/fp_mode""".split()
SITE = {"ABI_VERSION": 1, "ABI_NAMESPACE": "__1", "ABI_FORCE_ITANIUM": 0, "ABI_FORCE_MICROSOFT": 0, "HAS_THREADS": 1,
        "HAS_MONOTONIC_CLOCK": 1, "HAS_TERMINAL": 0, "HAS_MUSL_LIBC": 1, "HAS_THREAD_API_PTHREAD": 1, "HAS_THREAD_API_EXTERNAL": 0,
        "HAS_THREAD_API_WIN32": 0, "HAS_THREAD_API_C11": 0, "HAS_VENDOR_AVAILABILITY_ANNOTATIONS": 0, "HAS_FILESYSTEM": 1,
        "HAS_RANDOM_DEVICE": 0, "HAS_LOCALIZATION": 1, "HAS_UNICODE": 1, "HAS_WIDE_CHARACTERS": 1, "HAS_TIME_ZONE_DATABASE": 0,
        "INSTRUMENTED_WITH_ASAN": 0, "PSTL_BACKEND_STD_THREAD": "", "HARDENING_MODE_DEFAULT": 2}
# Variables per thread become calls to our runtime, which has them once.
FLAGS = ["--target=aarch64-linux-musl", "-ffixed-x18", "-femulated-tls", "-fPIC", "-fno-stack-protector", "-ffunction-sections",
         "-fdata-sections", "-fno-asynchronous-unwind-tables", "-fvisibility=hidden", "-mno-outline-atomics", "-nostdlibinc"]


def unpack_musl(package, target):
    """The headers and libc.a of a Debian package, which is an ar archive."""
    data = subprocess.run(["ar", "p", package, "data.tar.zst"], check=True, capture_output=True).stdout
    try:
        from compression.zstd import decompress
        data = decompress(data)
    except ImportError:
        data = subprocess.run(["zstd", "-dc"], input=data, check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(data)) as members:
        members.extractall(target, filter="data")


class Block:
    def __init__(self, work, musl, llvm, jobs):
        self.work, self.jobs = work / "block", jobs
        unpack_musl(musl, self.work / "musl")
        self.license = self.work / "musl/usr/share/doc/musl-dev/copyright"
        self.helpers = self.work / "builtins"
        inside = PurePosixPath("compiler-rt/lib/builtins")

        def wanted(member, path):
            name = PurePosixPath(*PurePosixPath(member.name).parts[1:])
            if not name.is_relative_to(inside) or not member.isfile() or name.suffix not in (".c", ".h", ".inc"):
                return None
            return tarfile.data_filter(member.replace(name=str(name.relative_to(inside))), path)

        with tarfile.open(llvm) as members:
            members.extractall(self.helpers, filter=wanted)
        self.musl = self.work / "musl/usr/lib/aarch64-linux-musl/libc.a"
        config, kernel = self.work / "config", self.work / "kernel"
        config.mkdir()
        kernel.mkdir()
        (config / "__config_site").write_text("#pragma once\n" + "".join(f"#define _LIBCPP_{k} {v}\n" for k, v in SITE.items()))
        (config / "__assertion_handler").write_text((LLVM / "libcxx/vendor/llvm/default_assertion_handler.in").read_text())
        for name, place in {"linux": "linux", "asm-generic": "asm-generic", "asm": "aarch64-linux-gnu/asm"}.items():
            (kernel / name).symlink_to(Path("/usr/include") / place)
        self.c = [*FLAGS, "-isystem", self.work / "musl/usr/include/aarch64-linux-musl", "-isystem", kernel]
        self.cxx = ["-nostdinc++", "-fno-exceptions", "-isystem", config, "-isystem", LLVM / "libcxx/include",
                    "-isystem", LLVM / "libcxxabi/include", *self.c]

    def cmake(self):
        """Settings that build the parts of FEX for the block."""
        return ["-DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY", "-DCMAKE_C_FLAGS=" + " ".join(map(str, self.c)),
                "-DCMAKE_CXX_FLAGS=" + " ".join(map(str, self.cxx))]

    def runtime(self):
        """The C++ library and our own runtime. Order matters: ours replaces parts of musl."""
        building = ["-std=c++23", "-O2", "-w", "-DNDEBUG", "-D_LIBCPP_BUILDING_LIBRARY", "-I", LLVM / "libcxx/src", *self.cxx]
        jobs = [(LLVM / f"libcxxabi/src/{name}.cpp",
                 ["-D_LIBCXXABI_BUILDING_LIBRARY", "-D_LIBCXXABI_NO_EXCEPTIONS", "-D_LIBCPP_DISABLE_EXTERN_TEMPLATE", *building]) for name in ABI]
        jobs += [(LLVM / f"libcxx/src/{name}.cpp",
                  ["-DLIBCXX_BUILDING_LIBCXXABI", "-D_LIBCPP_REMOVE_TRANSITIVE_INCLUDES", "-I", LLVM / "libc",
                   "-DLIBC_NAMESPACE=__llvm_libc_common_utils", *building]) for name in CXX]
        jobs += [(source, ["-std=gnu23", "-O2", "-Wall", "-Wextra", "-Werror", "-fno-builtin", "-I", LIB / "include", *self.c])
                 for source in sorted((LIB / "runtime").glob("*.c"))]
        jobs += [(self.helpers / f"{name}.c", ["-std=gnu11", "-O2", "-w", "-DCRT_HAS_128BIT", "-I", self.helpers, *self.c]) for name in HELPERS]

        def build(job):
            source, flags = job
            out = self.work / (source.parent.parent.name + "-" + source.parent.name + "-" + source.stem + ".o")
            run("clang++" if source.suffix == ".cpp" else "clang", *flags, "-c", source, "-o", out)
            return out

        with ThreadPoolExecutor(self.jobs) as pool:
            return list(pool.map(build, jobs))

    def link(self, objects, archives, out):
        run("ld.lld", "-m", "aarch64linux", "-pie", "--no-dynamic-linker", "-Bsymbolic", "--gc-sections", "--exclude-libs=ALL",
            "-z", "max-page-size=4096", "-z", "separate-code", "-z", "norelro", "--build-id=sha1", "-e", "x86_block", *objects, *self.runtime(),
            "--start-group", *archives, self.musl, "--end-group", "-o", out)
        self.check(out)
        # The names stay beside it, or addresses of a crash say nothing.
        run("llvm-objcopy", "--strip-debug", out, out.with_suffix(".symbols"))
        run("llvm-strip", "--strip-all", out)

    @staticmethod
    def check(block):
        code = subprocess.run(["llvm-objdump", "-d", "--no-show-raw-insn", block], check=True, capture_output=True, text=True).stdout
        found, function = set(), ""
        for line in code.splitlines():
            if match := re.match(r"[0-9a-f]+ <(.*)>:", line):
                function = match[1]
            elif re.search(r"\tsvc\t|(?i:tpidr_el0)|\b[xw]18\b", line):
                found.add(f"{function}: {line.split(':', 1)[1].strip()}")
        if found:
            raise RuntimeError("the block uses registers or calls of the system:\n" + "\n".join(sorted(found)[:40]))
