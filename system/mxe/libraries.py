#!/usr/bin/env python3
"""Builds the system libraries that macOS programs load, as Mach-O files.

Usage: libraries.py LLVM_SOURCE WORK_DIRECTORY ROOT_DIRECTORY [--test SOURCE OUTPUT]

The last arguments build the C++ test program against the result.

Clang and ld64.lld are enough. The headers in `include` are our own, so no
SDK is needed."""
import hashlib
import lzma
import os
import plistlib
import re
import shutil
import struct
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.append(str(HERE.parent.parent / "tools"))
import symbols as symbol_pack
ARCH = os.environ.get("MXE_ARCH", "x86_64")
TARGET = f"{ARCH}-apple-macos11"

UNWIND = "libunwind.cpp UnwindLevel1.c UnwindLevel1-gcc-ext.c UnwindRegistersRestore.S UnwindRegistersSave.S".split()
ABI = """cxa_aux_runtime cxa_default_handlers cxa_demangle cxa_exception cxa_exception_storage cxa_guard cxa_handlers
cxa_personality cxa_vector cxa_virtual stdlib_exception stdlib_new_delete stdlib_stdexcept stdlib_typeinfo abort_message
fallback_malloc private_typeinfo""".split()
CXX = """algorithm any atomic barrier bind call_once charconv chrono condition_variable condition_variable_destructor
error_category exception expected filesystem/directory_entry filesystem/directory_iterator
filesystem/filesystem_clock filesystem/filesystem_error filesystem/int128_builtins filesystem/operations
filesystem/path fstream functional future hash ios ios.instantiations iostream locale memory memory_resource mutex
mutex_destructor new_handler new_helpers optional ostream print random random_shuffle regex ryu/d2fixed
ryu/d2s ryu/f2s shared_mutex stdexcept string strstream system_error thread typeinfo valarray variant vector
verbose_abort""".split()
OBJC = [HERE / "objc" / s for s in (f"messenger-{ARCH}.S", "runtime.mm", "arc.mm", "swift.mm")]

DISPATCH = [HERE / "dispatch" / s for s in ("queue.mm", "source.mm", "log.mm")]
OBJECTIVE = ["-fobjc-runtime=macosx-11", "-fno-objc-arc", "-fobjc-weak", "-fexceptions", "-fobjc-exceptions", "-fblocks"]

# What CMake would find out about the target.
SITE = """#pragma once
#define _LIBCPP_ABI_VERSION 1
#define _LIBCPP_ABI_NAMESPACE __1
#define _LIBCPP_ABI_FORCE_ITANIUM 0
#define _LIBCPP_ABI_FORCE_MICROSOFT 0
#define _LIBCPP_HAS_THREADS 1
#define _LIBCPP_HAS_MONOTONIC_CLOCK 1
#define _LIBCPP_HAS_TERMINAL 1
#define _LIBCPP_HAS_MUSL_LIBC 0
#define _LIBCPP_HAS_THREAD_API_PTHREAD 1
#define _LIBCPP_HAS_THREAD_API_EXTERNAL 0
#define _LIBCPP_HAS_THREAD_API_WIN32 0
#define _LIBCPP_HAS_THREAD_API_C11 0
#define _LIBCPP_HAS_VENDOR_AVAILABILITY_ANNOTATIONS 0
#define _LIBCPP_HAS_FILESYSTEM 1
#define _LIBCPP_HAS_RANDOM_DEVICE 1
#define _LIBCPP_HAS_LOCALIZATION 1
#define _LIBCPP_HAS_UNICODE 1
#define _LIBCPP_HAS_WIDE_CHARACTERS 1
#define _LIBCPP_HAS_TIME_ZONE_DATABASE 0
#define _LIBCPP_INSTRUMENTED_WITH_ASAN 0
#define _LIBCPP_PSTL_BACKEND_STD_THREAD
#define _LIBCPP_HARDENING_MODE_DEFAULT 2
"""


# Beginnings of names that programs expect in libSystem, see `part_of_system` in the host.
PARTS = ("__Unwind_", "_unw_", "__Block_", "__NSConcrete", "_dispatch_", "__dispatch_", "_os_", "__os_", "_OBJC_CLASS_$_OS_", "_OBJC_METACLASS_$_OS_")
ICU = """-DU_ATTRIBUTE_DEPRECATED= -DU_SHOW_CPLUSPLUS_API=1 -DU_SHOW_INTERNAL_API=1 -DUCHAR_TYPE=char16_t
-DAPPLE_ICU_CHANGES=1 -DU_PLATFORM_IS_DARWIN_BASED=0 -DU_TIMEZONE=timezone -DSTD_INSPIRED
-DMAC_OS_X_VERSION_MIN_REQUIRED=101500 -DU_HAVE_STRTOD_L=1 -DU_HAVE_XLOCALE_H=1 -DU_HAVE_STRING_VIEW=1
-DU_COMBINED_IMPLEMENTATION -DU_COMMON_IMPLEMENTATION -DU_I18N_IMPLEMENTATION -DU_IO_IMPLEMENTATION""".split()
# The open CoreFoundation with the classes that MXE adds. The compiler reads
# it as Objective-C, so its functions can send messages.
CF = """-x objective-c -std=gnu11 -fconstant-cfstrings -fdollars-in-identifiers -fno-common -DCF_BUILDING_CF
-DDEPLOYMENT_RUNTIME_OBJC=1 -DDEPLOYMENT_RUNTIME_SWIFT=0 -DHAVE_STRUCT_TIMESPEC -DINCLUDE_OBJC=1
-DDEPLOYMENT_ENABLE_LIBDISPATCH -D__HAS_APPLE_ICU__=1""".split()
CF_CLASSES = "object string format collections value extra place zone loop index calendar stream notify settings attributed resource messageport orderedset references filedescriptor usernotification".split()
# On macOS the files are below `Versions`, with links to them. Here they have the
# places of the links, and the loader knows both.
FRAMEWORKS = "/System/Library/Frameworks"
# Small frameworks that use others.
USES = {"CoreMedia": ("CoreVideo",), "VideoToolbox": ("CoreMedia", "CoreVideo")}
UMBRELLAS = {
    "Cocoa": ["AppKit", "Foundation", "CoreFoundation"],
    "Carbon": ["HIToolbox", "CoreServices"],
    "ApplicationServices": ["CoreGraphics", "CoreText", "ImageIO", "HIServices", "ColorSync"],
    "AVFoundation": ["AVFAudio"],
    "Kerberos": ["GSS"],
    "MetalKit": ["Metal"],
    "Quartz": ["QuickLookUI", "QuartzCore", "AppKit"],
}
# Where the identifier of a framework is not its name.
IDENTIFIERS = {"OpenGL": "opengl", "Security": "security", "IOKit": "framework.IOKit", "CoreAudio": "audio.CoreAudio", "AudioToolbox": "audio.toolbox.AudioToolbox",
               "AudioUnit": "audio.units.AudioUnit"}
QUARTZ = {"IOSurface": ["surface"], "QuartzCore": ["animation", "film", "layer", "gl", "metal", "displaylink", "kinds"]}
TOOLS = {"clang": "MXE_CLANG", "ld64.lld": "MXE_LINKER", "llvm-nm": "MXE_NM"}


def run(*command):
    command = (os.environ.get(TOOLS.get(command[0], ""), command[0]), *command[1:])
    done = subprocess.run([str(c) for c in command], capture_output=True, text=True)
    if done.returncode:
        raise RuntimeError(f"{' '.join(map(str, command))}\n{done.stdout}{done.stderr}")
    return done.stdout


def write(path, text):
    """Keeps the time stamp of a file that would not change."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists() or path.read_text() != text:
        path.write_text(text)


def current(out, uses, how, line):
    """Whether an object was made with this command from files that are the same."""
    try:
        made = out.stat().st_mtime_ns
        files = uses.read_text().replace("\\\n", " ").split(": ", 1)[1].replace("\\ ", "\0").split()
        return how.read_text() == line and all(os.stat(f.replace("\0", " ")).st_mtime_ns < made for f in files)
    except (OSError, IndexError):
        return False


class Builder:
    def __init__(self, llvm, work, root):
        self.llvm, self.work, self.root = llvm, work, root
        self.icu, self.cf = llvm.parent / "icu", llvm.parent / "corefoundation"
        self.pool = ThreadPoolExecutor(min(os.cpu_count() or 1, 16))
        self.config = work / "config"
        write(self.config / "__config_site", SITE)
        write(self.config / "__assertion_handler", (llvm / "libcxx/vendor/llvm/default_assertion_handler.in").read_text())
        self.common = ["-target", TARGET, "-O2", "-fPIC", "-fvisibility-inlines-hidden", "-nostdlibinc",
                       f"-ffile-prefix-map={llvm}=llvm", f"-ffile-prefix-map={HERE}=mxe", "-DNDEBUG", "-w",
                       "-Wno-error=incompatible-pointer-types"]  # clang 23 stops at it, also in foreign code
        self.owners = {}
        self.system = ["-isystem", HERE / "include"]
        # The C++ headers wrap those of the C library and come first.
        self.cxx = ["-std=c++23", "-nostdinc++", "-isystem", self.config, "-isystem", llvm / "libcxx/include",
                    "-isystem", llvm / "libcxxabi/include", *self.system]

    def objects(self, name, sources, flags):
        folder = self.work / name
        folder.mkdir(parents=True, exist_ok=True)
        # The objects of one library lie in one folder.
        twice = {s.name for s in sources if sum(t.name == s.name for t in sources) > 1}
        owners = self.owners.setdefault(name, {})
        twice |= {s.name for s in sources if owners.setdefault(s.name, s) != s}
        if twice:
            raise SystemExit(f"error: two sources of {name} have the same name: {', '.join(sorted(twice))}")

        def compile(source):
            out, uses, how = (folder / (source.name + end) for end in (".o", ".d", ".cmd"))
            language = flags if source.suffix in (".cpp", ".mm") else [f for f in flags if f != "-std=c++23"]
            command = ["clang", *self.common, *language, "-c", source, "-o", out]
            line = "\n".join(map(str, command))
            if not current(out, uses, how, line):
                how.unlink(missing_ok=True)
                run(*command, "-MMD", "-MF", uses)
                how.write_text(line)
            return out
        # All errors are worth seeing, not only the first one.
        results = [self.pool.submit(compile, s) for s in sources]
        errors = [str(e) for e in (r.exception() for r in results) if e]
        if errors:
            raise SystemExit("\n".join(errors))
        return [r.result() for r in results]

    def link(self, install_name, objects, *arguments):
        out = self.root / install_name.lstrip("/")
        out.parent.mkdir(parents=True, exist_ok=True)
        run("ld64.lld", "-dylib", "-arch", ARCH, "-platform_version", "macos", "11.0", "11.0", "-fixup_chains",
            "-install_name", install_name, "-compatibility_version", "1.0", "-current_version", "1.0",
            *objects, *arguments, "-o", out)
        if ".framework/" in install_name:
            # Programs look for frameworks by these identifiers.
            entries = {"CFBundleIdentifier": f"com.apple.{IDENTIFIERS.get(out.name, out.name)}", "CFBundleName": out.name, "CFBundleExecutable": out.name,
                       "CFBundlePackageType": "FMWK", "CFBundleInfoDictionaryVersion": "6.0", "CFBundleVersion": "1"}
            (out.parent / "Resources").mkdir(exist_ok=True)
            (out.parent / "Resources/Info.plist").write_bytes(plistlib.dumps(entries))
        return out

    def icu_data(self):
        """An assembler file that contains the unpacked data."""
        data, source = self.work / "icudt.dat", self.work / "icudata.S"
        packed = self.icu / "icudt76l.dat.xz"
        if not data.exists() or data.stat().st_mtime_ns < packed.stat().st_mtime_ns:
            data.write_bytes(lzma.decompress(packed.read_bytes()))
            source.unlink(missing_ok=True)
        write(source, f'.section __TEXT,__const\n.globl _icudt76_dat\n.balign 16\n_icudt76_dat:\n.incbin "{data}"\n')
        return source

    def protocols(self, framework):
        """Programs look protocols up by name. The compiler keeps only those in a library that it uses itself."""
        text = "".join(p.read_text() for p in sorted((HERE / "include" / framework).glob("*.h")))
        names = sorted(set(re.findall(r"^@protocol +(\w+)\b(?!\s*[;,])", text, re.M)))
        path = self.work / f"protocols-{framework}.m"
        new = f"#import <{framework}/{framework}.h>\n__attribute__((used)) static void all(void) {{ static Protocol *volatile p; " + " ".join(f"p = @protocol({n});" for n in names) + " }\n"
        if not path.exists() or path.read_text() != new:
            path.write_text(new)
        return path

    def symbols(self):
        """An assembler file with pictures of anyOS under the names of macOS:
        a count, names of 64 bytes, then the alpha values of 32 x 32 pixels."""
        pack = (HERE.parent.parent / "sysroot/System/media/ico.pak").read_bytes()
        drawings = symbol_pack.symbols(pack)
        lines = [l.split() for l in (HERE / "appkit/symbols.txt").read_text().splitlines() if l and l[0] != "#"]
        table = struct.pack("<I", len(lines)) + b"".join(n.encode().ljust(64, b"\0") for n, _ in lines) + b"".join(
            symbol_pack.alpha(drawings[i.removesuffix("*"), i.endswith("*")], 32) for _, i in lines)
        out, source = self.work / "symbols.bin", self.work / "symbols.S"
        if not out.exists() or out.read_bytes() != table:
            out.write_bytes(table)
            source.unlink(missing_ok=True)
        write(source, f'.section __TEXT,__const\n.globl _mxe_symbols\n.private_extern _mxe_symbols\n.balign 16\n_mxe_symbols:\n.incbin "{out}"\n')
        return source

    def libsystem(self, objects, libraries=()):
        """A stub that lists what the objects need. MXE itself has the code.
        The unwinder is a part of libSystem too."""
        used = set(run("llvm-nm", "-u", "-j", *objects).split())
        own = set(run("llvm-nm", "-gU", "-j", *objects, *libraries).split())
        own = {n for n in own if not n.startswith(PARTS)}
        used = sorted(n for n in used - own - {"___dso_handle"} if n.startswith("_"))
        stub = self.work / "libSystem.tbd"
        stub.write_text("--- !tapi-tbd\ntbd-version: 4\n" f"targets: [ {ARCH}-macos ]\n"
                        "install-name: '/usr/lib/libSystem.B.dylib'\nexports:\n"
                        f"  - targets: [ {ARCH}-macos ]\n    symbols: [ " + ", ".join(f"'{n}'" for n in used) +
                        ", dyld_stub_binder ]\n...\n")
        return stub

    def build(self):
        llvm = self.llvm
        unwind = self.objects("unwind", [llvm / "libunwind/src" / s for s in UNWIND],
                              ["-std=c++23", "-fno-rtti", "-fexceptions", "-I", llvm / "libunwind/include",
                               "-nostdinc++", "-D_LIBUNWIND_IS_NATIVE_ONLY", *self.system])
        abi = self.objects("abi", [llvm / f"libcxxabi/src/{s}.cpp" for s in ABI],
                           ["-D_LIBCXXABI_BUILDING_LIBRARY", "-D_LIBCPP_BUILDING_LIBRARY",
                            "-D_LIBCPP_DISABLE_EXTERN_TEMPLATE", "-fstrict-aliasing", "-I", llvm / "libcxx/src",
                            *self.cxx, "-I", llvm / "libunwind/include"])
        cxx = self.objects("cxx", [*(llvm / f"libcxx/src/{s}.cpp" for s in CXX), HERE / "cxx/typed.cpp"],
                           ["-D_LIBCPP_BUILDING_LIBRARY", "-DLIBCXX_BUILDING_LIBCXXABI",
                            "-D_LIBCPP_REMOVE_TRANSITIVE_INCLUDES", "-I", llvm / "libcxx/src", "-I", llvm / "libc",
                            "-DLIBC_NAMESPACE=__llvm_libc_common_utils", "-faligned-allocation", *self.cxx])
        icu = self.objects("icu", sorted(s for d in ("common", "i18n") for s in (self.icu / d).glob("*.cpp")),
                           [*(f if f != "-std=c++23" else "-std=c++17" for f in self.cxx), *ICU, "-I", self.icu / "include", "-I", self.icu / "common", "-I", self.icu / "i18n"])
        icu += self.objects("icudata", [self.icu_data()], [])
        blocks = self.objects("blocks", [HERE / "objc/blocks.c"], self.system)
        objc = self.objects("objc", OBJC, [*self.cxx, *OBJECTIVE, "-I", llvm / "libunwind/include"])
        dispatch = self.objects("dispatch", DISPATCH, [*self.cxx, *OBJECTIVE])
        # `<CoreFoundation/...>` means the headers of the open version.
        frameworks = self.work / "frameworks"
        frameworks.mkdir(exist_ok=True)
        if not (frameworks / "CoreFoundation").is_symlink():
            (frameworks / "CoreFoundation").symlink_to(self.cf / "include")
        inner = self.cf / "internalInclude"
        flags = [*CF, *OBJECTIVE, *self.system, "-I", frameworks, "-I", self.cf / "include", "-I", inner,
                 "-I", self.icu / "include", "-I", HERE / "foundation", "-I", HERE / "foundation/private",
                 "-include", HERE / "foundation/private/MXEPrefix.h", "-include", inner / "CoreFoundation_Prefix.h"]
        foundation = self.objects("corefoundation", [*sorted(self.cf.glob("*.c")),
                                  *(HERE / f"foundation/{s}.m" for s in CF_CLASSES)], flags)
        foundation += self.objects("corefoundation", [HERE / f"foundation/invoke-{ARCH}.S"], [])
        party = HERE.parent.parent / "third_party"
        kit = self.objects("foundation", sorted((HERE / "foundation/kit").glob("*.m")), [*flags, "-I", party / "curl/include", "-I", HERE / "xml", "-I", party / "libxml2/include"])
        graphics = self.objects("graphics", sorted((HERE / "graphics").glob("*.c")), flags)
        imageio = self.objects("imageio", sorted((HERE / "imageio").glob("*.c")), flags)
        # CoreText has the classes of AppKit for fonts and paragraphs in it.
        plain = [*(f for f in flags if f != "-include" and not str(f).endswith(("MXEPrefix.h", "CoreFoundation_Prefix.h"))), "-DDEPLOYMENT_RUNTIME_SWIFT=0"]
        text = self.objects("text", sorted(s for e in ("c", "m") for s in (HERE / "text").glob(f"*.{e}")), plain)
        appkit = self.objects("appkit", sorted(s for e in ("c", "m") for s in (HERE / "appkit").glob(f"*.{e}")), plain)
        appkit += self.objects("appkit", [self.symbols()], [])
        kit += self.objects("foundation", [self.protocols("Foundation")], flags)
        appkit += self.objects("appkit", [self.protocols("AppKit")], plain)
        zlib = self.objects("zlib", sorted((party / "zlib").glob("*.c")), ["-DHAVE_UNISTD_H", "-DHAVE_STDARG_H", *self.system])
        flags = ["-w", "-D_FILE_OFFSET_BITS=64", *self.system]
        bzip2 = self.objects("bzip2", [party / f"bzip2/{n}.c" for n in ("blocksort", "bzlib", "compress", "crctable", "decompress", "huffman", "randtable")], flags)
        for name in ("sw_vers", "login"):
            self.program(f"/usr/bin/{name}", self.objects("programs", [HERE / f"programs/{name}.c"], self.system))
        self.program("/usr/bin/bzip2", bzip2 + self.objects("bzip2", [party / "bzip2/bzip2.c"], flags))
        ssl = party / "bearssl"
        ssl = self.objects("bearssl", sorted((ssl / "src").rglob("*.c")), ["-fvisibility=hidden", "-I", ssl / "inc", "-I", ssl / "src", *self.system])
        curl = self.objects("curl", [HERE / "curl/mxe.c", HERE / "curl/version.c", *sorted(f for f in (party / "curl/lib").rglob("*.c") if f.name != "version.c")],
                            ["-fvisibility=hidden", "-DHAVE_CONFIG_H", "-I", HERE / "curl", "-I", party / "curl/include", "-I", party / "curl/lib",
                             "-I", party / "zlib", "-I", party / "bearssl/inc", *self.system])
        terminal = self.objects("terminal", [HERE / "terminal/termcap.c"], self.system)
        opengl = self.objects("opengl", sorted((HERE / "opengl").glob("*.c")), self.system)
        xml = [HERE / "xml", party / "libxml2/include", party / "libxslt"]
        flags = ["-DHAVE_CONFIG_H", *(a for i in xml for a in ("-I", i)), "-I", party / "zlib", *self.system]
        xslt = self.objects("xslt", sorted((party / "libxslt/libxslt").glob("*.c")), flags)
        expat = self.objects("expat", [party / f"expat/lib/{n}.c" for n in ("xmlparse", "xmlrole", "xmltok", "xcs", "random_arc4random_buf")], ["-I", HERE / "xml", *flags])
        exslt = self.objects("exslt", sorted((party / "libxslt/libexslt").glob("*.c")), flags)
        xml = self.objects("xml", sorted((party / "libxml2").glob("*.c")), ["-I", party / "libxml2", *flags])
        ffi, cpu = party / "libffi", "aarch64" if ARCH == "arm64" else "x86"
        ffi = self.objects("ffi", [*(ffi / f"src/{n}.c" for n in ("closures", "prep_cif", "types", "tramp")), *sorted((ffi / f"src/{cpu}").glob("*.[cS]"))],
                           ["-I", HERE / "ffi", "-I", ffi / "include", "-I", ffi / "src", "-I", ffi / f"src/{cpu}", *self.system])
        sqlite = self.objects("sqlite", [party / "sqlite/sqlite3.c"], ["-DSQLITE_THREADSAFE=2", "-DSQLITE_ENABLE_FTS3", "-DSQLITE_ENABLE_FTS3_PARENTHESIS", "-DSQLITE_ENABLE_FTS5", "-DSQLITE_ENABLE_RTREE",
                               "-DSQLITE_ENABLE_COLUMN_METADATA", "-DSQLITE_ENABLE_SNAPSHOT", "-DSQLITE_ENABLE_PREUPDATE_HOOK", "-DSQLITE_ENABLE_SESSION", "-DSQLITE_ENABLE_MATH_FUNCTIONS", "-DSQLITE_USE_URI",
                               "-DHAVE_USLEEP=1", "-DSQLITE_ENABLE_LOCKING_STYLE=0", "-DSQLITE_TEMP_STORE=1", *self.system])
        small = {f.stem: self.objects("small", [f, *sorted((HERE / "small" / f.stem).glob("*.m"))], plain) for f in sorted((HERE / "small").glob("*.m"))}
        small["Accelerate"] += self.matrices()
        quartz = {n: self.objects("quartz", [HERE / f"quartz/{f}.m" for f in files], plain) for n, files in QUARTZ.items()}
        quartz["QuartzCore"] += self.objects("quartz", [self.protocols("QuartzCore")], plain)
        if ARCH == "arm64":
            jump = self.objects("jump", [HERE / "system/jump-arm64.S"], [])
            self.link("/usr/lib/system/libmxe_jump.dylib", jump, self.libsystem(jump))
        quick = self.objects("quick", [HERE / "system/sort.c", *([HERE / "system/quick-arm64.c"] if ARCH == "arm64" else [])], [*self.system, "-fno-builtin", "-Wno-incompatible-library-redeclaration"])
        self.link("/usr/lib/system/libmxe_quick.dylib", quick, self.libsystem(quick))
        self.codec()
        # Small libraries of the system: one source file each.
        single = {f.stem: self.objects("lib", [f], self.system) for f in sorted((HERE / "lib").glob("*.c"))}
        more = self.objects("more", [HERE / "system" / s for s in ("more.c", "files.c", "complex.c", "old.c", "swift.c", "systemlog.c", "notify.c", "rights.c", "processes.c", "xdr.c")], [*self.system, "-fno-builtin"])
        bear = party / "bearssl"
        more += self.objects("more", [HERE / "system/cryptor.c"], ["-I", bear / "inc", *self.system, "-fno-builtin"])
        more += self.objects("bearssl", [bear / "src" / f"{n}.c" for n in ("symcipher/aes_ct64", "symcipher/aes_ct64_enc", "symcipher/aes_ct64_dec", "symcipher/aes_ct64_cbcenc", "symcipher/aes_ct64_cbcdec",
                             "codec/dec32le", "codec/enc32le")], ["-I", bear / "inc", "-I", bear / "src", "-fvisibility=hidden", *self.system])
        self.link("/usr/lib/system/libsystem_more.dylib", more, self.libsystem(more))
        system = self.libsystem(unwind + abi + cxx + icu + blocks + objc + dispatch + foundation + kit + graphics + imageio + text + appkit + opengl
                                + [o for parts in single.values() for o in parts] + zlib + bzip2 + ssl + curl + terminal + xml + xslt + exslt + expat + ffi + sqlite + [o for group in (small, quartz) for part in group.values() for o in part])
        self.link("/usr/lib/system/libunwind.dylib", unwind, system)
        zlib = self.link("/usr/lib/libz.1.dylib", zlib, system)
        self.link("/usr/lib/libbz2.1.0.dylib", bzip2, system)
        self.link("/usr/lib/libbsm.0.dylib", single["bsm"], system)
        self.link("/usr/lib/libsandbox.1.dylib", single["sandbox"], system)
        self.link("/usr/lib/libcups.2.dylib", single["cups"], system)
        self.link("/usr/lib/libcompression.dylib", single["compression"], zlib, system)
        self.link("/usr/lib/libcurl.4.dylib", [*curl, *ssl], "-exported_symbol", "_curl_*", "-dead_strip", zlib, system)
        self.link("/usr/lib/libncurses.5.4.dylib", terminal, system)
        xml = self.link("/usr/lib/libxml2.2.dylib", xml, zlib, system)
        xslt = self.link("/usr/lib/libxslt.1.dylib", xslt, xml, system)
        self.link("/usr/lib/libexslt.0.dylib", exslt, xslt, xml, system)
        self.link("/usr/lib/libexpat.1.dylib", expat, system)
        self.link("/usr/lib/libsqlite3.dylib", sqlite, system)
        self.link("/usr/lib/libffi.dylib", ffi, system)
        roots = self.root / "private/etc/ssl/cert.pem"
        write(roots, (HERE.parent.parent / "apps/anysonar/resources/ca-certificates.crt").read_text())
        abi = self.link("/usr/lib/libc++abi.dylib", abi, system)
        cxx = self.link("/usr/lib/libc++.1.dylib", cxx, "-reexport_library", abi, system)
        icu = self.link("/usr/lib/libicucore.A.dylib", icu, "-dead_strip", "-syslibroot", self.root, cxx, system)
        self.link("/usr/lib/system/libsystem_blocks.dylib", blocks, system)
        objc = self.link("/usr/lib/libobjc.A.dylib", objc, "-syslibroot", self.root, cxx, system)
        dispatch = self.link("/usr/lib/system/libdispatch.dylib", dispatch, "-syslibroot", self.root, objc, cxx, system)
        core = self.link(f"{FRAMEWORKS}/CoreFoundation.framework/CoreFoundation", foundation, "-ObjC",
                         "-syslibroot", self.root, objc, dispatch, icu, cxx, system)
        graphics = self.link(f"{FRAMEWORKS}/CoreGraphics.framework/CoreGraphics", graphics, core, "-syslibroot", self.root, objc, icu, cxx, system)
        imageio = self.link(f"{FRAMEWORKS}/ImageIO.framework/ImageIO", imageio, zlib, graphics, core, "-syslibroot", self.root, objc, icu, cxx, system)
        kit = self.link(f"{FRAMEWORKS}/Foundation.framework/Foundation", kit, "-ObjC", "-reexport_library", core,
                  "-syslibroot", self.root, objc, dispatch, icu, cxx, system)
        lower = [graphics, kit, core, "-syslibroot", self.root, objc, dispatch, icu, cxx, system]
        surface = self.link(f"{FRAMEWORKS}/IOSurface.framework/IOSurface", quartz["IOSurface"], "-ObjC", *lower)
        opengl = self.link(f"{FRAMEWORKS}/OpenGL.framework/OpenGL", opengl, "-syslibroot", self.root, system)
        layers = self.link(f"{FRAMEWORKS}/QuartzCore.framework/QuartzCore", quartz["QuartzCore"], "-ObjC", surface, opengl, *lower)
        text = self.link(f"{FRAMEWORKS}/CoreText.framework/CoreText", text, "-ObjC", graphics, kit, core,
                  "-syslibroot", self.root, objc, dispatch, icu, cxx, system)
        appkit = self.link(f"{FRAMEWORKS}/AppKit.framework/AppKit", appkit, "-ObjC", "-reexport_library", text, opengl, layers, surface, imageio, graphics, kit, core,
                  "-syslibroot", self.root, objc, dispatch, icu, cxx, system)
        # Small frameworks of one file each, then those that only pass on others.
        below = [appkit, layers, surface, graphics, kit, core, "-syslibroot", self.root, objc, dispatch, icu, cxx, system]
        made = {"AppKit": appkit, "Foundation": kit, "CoreFoundation": core, "CoreGraphics": graphics, "CoreText": text, "ImageIO": imageio,
                "QuartzCore": layers, "IOSurface": surface}
        # A framework comes after those that it uses.
        for name in sorted(small, key=lambda n: (n in USES, n == "VideoToolbox", n)):
            if name in UMBRELLAS:
                continue
            made[name] = self.link(f"{FRAMEWORKS}/{name}.framework/{name}", small[name], "-ObjC", *(made[u] for u in USES.get(name, ())), *below)
        write(self.work / "empty.c", "")
        empty = self.objects("small", [self.work / "empty.c"], [])
        for name, parts in UMBRELLAS.items():
            passed = [a for p in parts for a in ("-reexport_library", made[p])]
            uses = [made["CoreMedia"]] if name == "AVFoundation" else []
            made[name] = self.link(f"{FRAMEWORKS}/{name}.framework/{name}", small.get(name, empty), *passed, *uses, *below)

        # Older programs read the version of the system from here.
        version = lambda name: re.search(name + r': &str = "(\w[\w.]+)"', (HERE / "runtime/src/sys/sysctl.rs").read_text())[1]
        product, number = version("PRODUCT"), version("BUILD")
        write(self.root / "System/Library/CoreServices/SystemVersion.plist", plistlib.dumps(
            {"ProductName": "macOS", "ProductVersion": product, "ProductUserVisibleVersion": product, "ProductBuildVersion": number}).decode())

        # Readers of TZif files do not use Foundation's ICU time zones.
        # UTC has no transitions and one local time type with offset zero.
        utc = self.root / "usr/share/zoneinfo/UTC"
        utc.parent.mkdir(parents=True, exist_ok=True)
        header = struct.pack(">4s16x6I", b"TZif", 0, 0, 0, 0, 1, 4)
        utc.write_bytes(header + struct.pack(">iBB", 0, 0, 0) + b"UTC\0")

        # Programs that others start.
        dash = party / "dash"
        parts = self.objects("dash", [*sorted(dash.glob("*.c")), *sorted((dash / "bltin").glob("*.c"))],
                             ["-w", "-include", dash / "config.h", "-DBSD=1", "-DSHELL", "-I", dash, *self.system])
        self.program("/bin/sh", parts)
        # One program is all the others; it goes by the name it is started with.
        toybox = party / "toybox"
        flags = ["-w", "-funsigned-char", "-fno-strict-aliasing", "-I", toybox, "-include", "time.h", "-include", "signal.h", *self.system]
        # Some tools have the name of a file in lib.
        parts = self.objects("toybox-lib", [toybox / "main.c", *sorted((toybox / "lib").glob("*.c"))], flags)
        parts += self.objects("toybox", sorted(toybox.glob("toys/*/*.c")), flags)
        self.program("/usr/bin/toybox", parts)
        # After all libraries, for it changes the list of what libSystem has.
        parts = self.objects("programs", [HERE / "programs/open.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", "-fconstant-cfstrings"])
        self.program("/usr/bin/open", parts, appkit, kit, core, objc)

    def matrices(self):
        """BLAS and LAPACK. The archive holds original files of CLAPACK."""
        archive, own, folder = HERE.parent.parent / "third_party/clapack/clapack-3.2.1-selected.tar.xz", HERE / "clapack", self.work / "clapack-3.2.1"
        stamp, digest = folder / "stamp", hashlib.sha256(archive.read_bytes()).hexdigest()
        if not stamp.exists() or stamp.read_text() != digest:
            shutil.rmtree(folder, ignore_errors=True)
            folder.mkdir(parents=True)
            run("tar", "xf", archive, "-C", folder, "--strip-components=1")
            stamp.write_text(digest)
        write(self.root / "usr/share/licenses/clapack/COPYING", (archive.parent / "COPYING").read_text())
        return self.objects("clapack", [own / "base.c", *sorted(folder.glob("**/*.c"))], ["-I", own, *self.system, "-O2", "-w", "-fno-math-errno"])

    def codec(self):
        """Sound in AAC by FFmpeg, whose archive libs/libvideo uses too."""
        archive = HERE.parent.parent / "third_party/ffmpeg/ffmpeg-8.1.4.tar.xz"
        folder, script, uses = self.work / "ffmpeg", HERE / "codec/build.sh", self.work / "ffmpeg/uses"
        stamp = hashlib.sha256(archive.read_bytes() + script.read_bytes()).hexdigest()
        if not uses.exists() or uses.read_text() != stamp:
            shutil.rmtree(folder, ignore_errors=True)
            folder.mkdir(parents=True)
            run("tar", "xf", archive, "-C", folder)
            run("sh", script, folder / archive.name.removesuffix(".tar.xz"), folder / "made", ARCH)
            uses.write_text(stamp)
        source, made = folder / archive.name.removesuffix(".tar.xz"), folder / "made"
        parts = [*self.objects("codec", [HERE / "codec/aac.c"], ["-I", made, "-I", source, *self.system]), made / "libavcodec/libavcodec.a", made / "libavutil/libavutil.a"]
        self.link("/usr/lib/system/libmxe_codec.dylib", parts, "-exported_symbol", "_mxe_aac_*", "-dead_strip", self.libsystem(parts))
        write(self.root / "usr/share/licenses/ffmpeg/COPYING.LGPLv2.1", (archive.parent / "COPYING.LGPLv2.1").read_text())

    def program(self, place, objects, *libraries):
        out = self.root / place.lstrip("/")
        out.parent.mkdir(parents=True, exist_ok=True)
        run("ld64.lld", "-arch", ARCH, "-platform_version", "macos", "11.0", "11.0", "-syslibroot", self.root,
            *objects, *libraries, self.libsystem(objects, list(libraries)), "-o", out)

    def test(self, source, out):
        out.mkdir(parents=True, exist_ok=True)
        lib = self.root / "usr/lib"
        cxx, abi, objc = lib / "libc++.1.dylib", lib / "libc++abi.dylib", lib / "libobjc.A.dylib"
        flags = [*self.cxx, "-fexceptions"]
        arc = [f for f in OBJECTIVE if f != "-fno-objc-arc"] + ["-fobjc-arc"]
        common = ["-arch", ARCH, "-platform_version", "macos", "11.0", "11.0", "-syslibroot", self.root]

        library, program = self.objects("test", [source / "cxx-library.cpp", source / "cxx.cpp"], flags)
        system = self.libsystem([library, program], [cxx, abi])
        run("ld64.lld", "-dylib", *common, "-install_name", "@rpath/libcxx-test.dylib", library, cxx, system,
            "-o", out / "libcxx-test.dylib")
        run("ld64.lld", *common, "-rpath", "@executable_path", program, out / "libcxx-test.dylib", cxx, system,
            "-o", out / "cxx")
        first, later = self.objects("test", [source / "first-library.cpp", source / "later-library.cpp"], flags)
        run("ld64.lld", "-dylib", *common, "-undefined", "dynamic_lookup", "-install_name", "@rpath/first-test.dylib", first, "-o", out / "first-test.dylib")
        run("ld64.lld", "-dylib", *common, "-install_name", "@rpath/later-test.dylib", out / "first-test.dylib", later, self.libsystem([later], [cxx, abi]), "-o", out / "later-test.dylib")
        for n, folder in enumerate(("", "plugin/")):
            (out / folder).mkdir(exist_ok=True)
            part = self.objects("test", [source / "twice-library.cpp"], [*flags, f"-DCOPY={n}"])
            run("ld64.lld", "-dylib", *common, "-install_name", "@rpath/twice-test.dylib", *part, self.libsystem(part, [cxx, abi]), "-o", out / f"{folder}twice-test.dylib")
        part = self.objects("test", [source / "plugin-library.cpp"], flags)
        run("ld64.lld", "-dylib", *common, "-rpath", "@loader_path/plugin", "-rpath", "@loader_path", *part, out / "plugin/twice-test.dylib", self.libsystem(part, [cxx, abi]), "-o", out / "plugin-test.dylib")
        slow = self.objects("test", [source / "slow-library.cpp"], flags)
        run("ld64.lld", "-dylib", *common, "-install_name", "@rpath/slow-test.dylib", *slow, cxx, self.libsystem(slow, [cxx, abi]), "-o", out / "slow-test.dylib")
        gone, broken = self.objects("test", [source / "gone-library.cpp", source / "broken-library.cpp"], flags)
        absent = self.work / "gone-test.dylib"
        run("ld64.lld", "-dylib", *common, "-install_name", "@rpath/gone-test.dylib", gone, self.libsystem([gone], [cxx, abi]), "-o", absent)
        run("ld64.lld", "-dylib", *common, "-install_name", "@rpath/broken-test.dylib", broken, absent, self.libsystem([broken], [cxx, abi]), "-o", out / "broken-test.dylib")
        parts = self.objects("test", [source / "objc-library.mm", source / "objc.mm"], [*flags, *arc])
        system = self.libsystem(parts, [cxx, abi, objc])
        run("ld64.lld", *common, "-ObjC", *parts, objc, cxx, system, "-o", out / "objc")
        parts = self.objects("test", [source / "dispatch.mm"], [*flags, *arc])
        system = self.libsystem(parts, [cxx, abi, objc])
        run("ld64.lld", *common, *parts, objc, cxx, system, "-o", out / "dispatch")
        core = self.root / f"{FRAMEWORKS}/Foundation.framework/Foundation".lstrip("/")
        parts = self.objects("test", [source / "foundation.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, core, objc, self.libsystem(parts, [cxx, abi, objc, core]), "-o", out / "foundation")
        graphics = self.root / f"{FRAMEWORKS}/CoreGraphics.framework/CoreGraphics".lstrip("/")
        parts = self.objects("test", [source / "graphics.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, graphics, core, objc, self.libsystem(parts, [cxx, abi, objc, core, graphics]), "-o", out / "graphics")
        text = self.root / f"{FRAMEWORKS}/CoreText.framework/CoreText".lstrip("/")
        parts = self.objects("test", [source / "text.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, text, graphics, core, objc, self.libsystem(parts, [cxx, abi, objc, core, graphics, text]), "-o", out / "text")
        parts = self.objects("test", [source / "window.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, text, graphics, core, objc, self.libsystem(parts, [cxx, abi, objc, core, graphics, text]), "-o", out / "window")
        appkit = self.root / f"{FRAMEWORKS}/AppKit.framework/AppKit".lstrip("/")
        imageio = self.root / f"{FRAMEWORKS}/ImageIO.framework/ImageIO".lstrip("/")
        layers, surface, opengl = (self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in ("QuartzCore", "IOSurface", "OpenGL"))
        services = self.root / f"{FRAMEWORKS}/ApplicationServices.framework/ApplicationServices".lstrip("/")
        for name in ("appkit", "popupfocus", "nib", "documents", "table", "image", "editor", "panel", "layout", "arrange", "shapes", "pieces", "glyphs", "textedit", "events", "layers", "surfaces", "cells", "values", "drag", "clipboard", "print", "opengl", "openglshow", "opener", "passwords"):
            extra = [services] if name in ("print", "shapes") else [self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in ("WebKit", "Carbon", "Security", "MediaAccessibility")] if name == "pieces" else [self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in {"opengl": ["CoreVideo"], "passwords": ["Security"]}.get(name, [])]
            parts = self.objects("test", [source / f"{name}.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
            run("ld64.lld", *common, *parts, appkit, *extra, opengl, layers, surface, imageio, graphics, core, objc, self.libsystem(parts, [cxx, abi, objc, core, graphics, text, imageio, layers, surface, opengl, appkit, *extra]), "-o", out / name)
        metal = self.root / f"{FRAMEWORKS}/Metal.framework/Metal".lstrip("/")
        parts = self.objects("test", [source / "metal.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        video = self.root / f"{FRAMEWORKS}/CoreVideo.framework/CoreVideo".lstrip("/")
        run("ld64.lld", *common, *parts, metal, video, core, objc, self.libsystem(parts, [cxx, abi, objc, core, metal, video]), "-o", out / "metal")
        shown = [metal, *(self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in ("QuartzCore", "IOSurface", "Foundation", "CoreFoundation", "CoreGraphics"))]
        for name in ("drawable", "exchange", "pipelines"):
            parts = self.objects("test", [source / f"{name}.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
            run("ld64.lld", *common, *parts, *shown, core, objc, self.libsystem(parts, [cxx, abi, objc, core, *shown]), "-o", out / name)
        kit = self.root / f"{FRAMEWORKS}/MetalKit.framework/MetalKit".lstrip("/")
        for name in ("metalview", "metalshow"):
            parts = self.objects("test", [source / f"{name}.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
            run("ld64.lld", *common, *parts, kit, appkit, *shown, core, objc, self.libsystem(parts, [cxx, abi, objc, core, kit, appkit, *shown]), "-o", out / name)
        sound = [self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in ("CoreAudio", "AudioToolbox")]
        accelerate = self.root / f"{FRAMEWORKS}/Accelerate.framework/Accelerate".lstrip("/")
        parts = self.objects("test", [source / "arrays.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, accelerate, core, objc, self.libsystem(parts, [cxx, abi, objc, core, accelerate]), "-o", out / "arrays")
        parts = self.objects("test", [source / "matrices.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, accelerate, core, objc, self.libsystem(parts, [cxx, abi, objc, core, accelerate]), "-o", out / "matrices")
        parts = self.objects("test", [source / "sound.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, *sound, core, objc, self.libsystem(parts, [cxx, abi, objc, core, *sound]), "-o", out / "sound")
        parts = self.objects("test", [source / "record.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        films = [self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in ("AVFoundation", "CoreMedia")]
        run("ld64.lld", *common, *parts, appkit, *sound, *films, core, objc, self.libsystem(parts, [cxx, abi, objc, core, appkit, *sound, *films]), "-o", out / "record")
        video = self.root / f"{FRAMEWORKS}/CoreVideo.framework/CoreVideo".lstrip("/")
        parts = self.objects("test", [source / "video.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings", "-Wno-multichar"])
        shared = self.root / f"{FRAMEWORKS}/IOSurface.framework/IOSurface".lstrip("/")
        run("ld64.lld", *common, *parts, video, shared, core, objc, self.libsystem(parts, [cxx, abi, objc, core, video, shared]), "-o", out / "video")
        film = [video, *(self.root / f"{FRAMEWORKS}/{n}.framework/{n}".lstrip("/") for n in ("CoreMedia", "VideoToolbox"))]
        parts = self.objects("test", [source / "film.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings", "-Wno-multichar"])
        run("ld64.lld", *common, *parts, *film, core, objc, self.libsystem(parts, [cxx, abi, objc, core, *film]), "-o", out / "film")
        parts = self.objects("test", [source / "encode.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings", "-Wno-multichar"])
        run("ld64.lld", *common, *parts, *film, core, objc, self.libsystem(parts, [cxx, abi, objc, core, *film]), "-o", out / "encode")
        for name in ("network", "remote", "service", "undo", "xmltree", "xpc"):
            parts = self.objects("test", [source / f"{name}.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
            extra = [self.root / f"{FRAMEWORKS}/SystemConfiguration.framework/SystemConfiguration".lstrip("/")] if name == "network" else []
            run("ld64.lld", *common, *parts, *extra, core, objc, self.libsystem(parts, [cxx, abi, objc, core, *extra]), "-o", out / name)
        services = self.root / f"{FRAMEWORKS}/CoreServices.framework/CoreServices".lstrip("/")
        parts = self.objects("test", [source / "watch.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings"])
        run("ld64.lld", *common, *parts, services, core, objc, self.libsystem(parts, [cxx, abi, objc, core, services]), "-o", out / "watch")
        security = self.root / f"{FRAMEWORKS}/Security.framework/Security".lstrip("/")
        media = self.root / f"{FRAMEWORKS}/CoreMedia.framework/CoreMedia".lstrip("/")
        parts = self.objects("test", [source / "places.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings", "-Wno-four-char-constants"])
        run("ld64.lld", *common, *parts, security, services, media, core, objc, self.libsystem(parts, [cxx, abi, objc, core, security, services, media]), "-o", out / "places")
        for name in ("keychain", "trust"):
            parts = self.objects("test", [source / f"{name}.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings", "-Wno-four-char-constants"])
            run("ld64.lld", *common, *parts, security, core, objc, self.libsystem(parts, [cxx, abi, objc, core, security]), "-o", out / name)
        asked = [security, services, self.root / "usr/lib/libcups.2.dylib", *(self.root / f"{FRAMEWORKS}/{n}".lstrip("/") for n in ("HIServices.framework/HIServices", "HIToolbox.framework/HIToolbox"))]
        parts = self.objects("test", [source / "refusals.m"], [*self.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", self.work / "frameworks", *arc, "-fconstant-cfstrings", "-Wno-four-char-constants", "-Wno-multichar"])
        run("ld64.lld", *common, *parts, *asked, core, objc, self.libsystem(parts, [cxx, abi, objc, core, *asked]), "-o", out / "refusals")
        party = HERE.parent.parent / "third_party"
        net = [self.root / "usr/lib/libcurl.4.dylib", self.root / "usr/lib/libz.1.dylib"]
        parts = self.objects("test", [source / "curl.c"], ["-I", party / "curl/include", "-I", party / "zlib", *self.system])
        run("ld64.lld", *common, *parts, *net, self.libsystem(parts, net), "-o", out / "curl")
        libs = [self.root / f"usr/lib/lib{n}.dylib" for n in ("xml2.2", "xslt.1", "exslt.0", "expat.1", "sqlite3", "ffi", "compression")]
        parts = self.objects("test", [source / "libs.c"], ["-I", HERE / "xml", "-I", party / "expat/lib", "-I", party / "libxml2/include", "-I", party / "libxslt", "-I", party / "sqlite",
                             "-I", HERE / "ffi", "-I", party / f"libffi/src/{'aarch64' if ARCH == 'arm64' else 'x86'}", *self.system])
        run("ld64.lld", *common, *parts, *libs, self.libsystem(parts, libs), "-o", out / "libs")
        for name in ("signals", "faults", "exceptions", "share", "fork", "confined", "more", "xdr", "langinfo", "ports", "zones", "quick", "limit", "newcode", "collate", "ownhost", "many", "swap", "lockin"):
            parts = self.objects("test", [source / f"{name}.c"], self.system)
            run("ld64.lld", *common, *parts, self.libsystem(parts, []), "-o", out / name)


if __name__ == "__main__":
    arguments = [Path(a).resolve() for a in sys.argv[1:] if a != "--test"]
    if len(arguments) not in (3, 5):
        raise SystemExit(__doc__)
    builder = Builder(*arguments[:3])
    builder.build()
    if len(arguments) == 5:
        builder.test(*arguments[3:])
