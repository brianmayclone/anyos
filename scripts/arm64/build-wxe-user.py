#!/usr/bin/env python3
"""Build standalone WXE ARM64 user fixtures with Clang/LLVM 21, without SDKs."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import sys

repo = Path(__file__).resolve().parents[2]
src = repo / 'libs/libwxecore'
arm = src / 'arm64'
sys.path.insert(0, str(arm))
import event_probe
import security_build
import spawn_build
import iocp_build
import pool_build
import timer_build
import inspect_build
import fiber_build
import crt_build
import math_build
import heap_build
import console_build
import extra_files_build
import net_build
import nt_files_build
import ole_build
import automation_build
import routes
import shell_build
from ui_build import build_ui, ui_services, build_layouts
from kernel_build import KERNEL, kernel, contracts, contract_probe

target = 'aarch64-pc-windows-msvc'
cc = ['clang', '-target', target, '-O2', '-ffreestanding', '-fno-builtin',
      '-fno-stack-protector', '-funwind-tables', '-nostdlibinc', '-c']
cxx = [*cc, '-std=c++17', '-fexceptions', '-fcxx-exceptions', '-nostdinc++']
link = ['lld-link', '/machine:arm64', '/nodefaultlib', '/timestamp:0',
        '/opt:ref,noicf', '/threads:2', '/subsystem:console']
manifest = re.findall(r'^([\w.-]+)\.dll!([^=\s]+)=(\S+)', routes.table(src), re.M)
memory = 'memcpy memmove memset memchr memcmp'
crt = memory + ''' strlen wcslen strcpy strcmp strncmp malloc calloc free realloc _msize _exit
_errno _set_errno _recalloc strtod strtof strtold wcstod wcstof atof _copysign
_wcslwr _wcsupr _stricmp _strnicmp _wcsnicmp _strlwr _strupr _wcsrev
_swab __strncnt _abs64 _byteswap_uint64 _byteswap_ulong _itoa _ultoa
bsearch qsort qsort_s isalnum isalpha isblank iscntrl isdigit isgraph islower isprint
ispunct isspace isupper iswalnum iswalpha iswdigit iswspace iswxdigit isxdigit labs
strcat strcoll strcspn strerror strnlen strpbrk strspn strxfrm tolower toupper
towlower towupper wcscoll wcscspn wcsncmp wcsnlen wcspbrk wcsspn wcsstr wcsxfrm
 wctype wmemcpy_s wmemmove_s strcpy_s strcat_s strncpy_s strncat_s
wcsncpy_s wcsncat_s _wcslwr_s _wcsupr_s _strlwr_s strerror_s'''
crt += ' ' + (arm / 'crt_exports.txt').read_text()
crt += " " + math_build.exports(src)
nt = memory + ''' RtlInitUnicodeString RtlCopyUnicodeString RtlIntegerToUnicodeString
RtlCompareUnicodeString RtlEqualUnicodeString RtlPrefixUnicodeString RtlUpcaseUnicodeChar'''
services = {name: int(route[3:], 16) for dll, name, route in manifest
            if dll == 'ntdll' and route.startswith('nt:0x')}
services.update(security_build.services)
services.update(net_build.services)
services.update(nt_files_build.services)
del services['NtQueryInformationFile']  # ntdll answers more than its service
services.update(ole_build.services)
services.update(shell_build.services)
services.update(ui_services(repo))
services.update(NtContinue=0x13, NtRaiseException=0x14, WxeVirtualQuery=0x228,
                NtClose=3, NtQueryInformationProcess=12, NtCreateFile=14,
                NtQuerySystemInformation=17, WxeRawAlloc=0x200, WxeRawFree=0x201,
                WxeRawRealloc=0x202, WxeRawSize=0x203, WxeWaitForSingleObject=0x274,
                WxeCreateThread=0x27a, WxeGetExitCodeThread=0x27c)


# Only forward calls whose register and return layouts already match.
forward = ["SetUnhandledExceptionFilter", "UnhandledExceptionFilter"]
for line in (arm / 'services.txt').read_text().splitlines():
    if not line or line.startswith('#'):
        continue
    number, name = line.split()
    if name.startswith('+'):
        name = name[1:]
        forward.append(name)
    services['Wxe' + name] = int(number, 16)


def run(*cmd):
    return subprocess.check_output(cmd, text=True)


def stubs(work):
    lines = ['.text']
    for name, number in sorted(services.items()):
        lines += ['.p2align 4', '.globl ' + name, name + ':',
                  f'mov w8, #{number}', 'svc #0', 'ret']
    for name, number in [('WxeProcessExit', 1), ('WxeThreadExit', 2)]:
        lines += ['.p2align 4', '.globl ' + name, name + ':', 'mov w1, w0',
                  f'mov x0, #-{number}', f'mov w8, #{number}', 'svc #0', 'brk #0']
    lines += ['.globl RtlGetCurrentPeb', 'RtlGetCurrentPeb:', 'ldr x0, [x18, #0x60]', 'ret']
    asm = work / 'ntdll.s'
    asm.write_text('\n'.join(lines) + '\n')
    run('clang', '-target', target, '-c', asm, '-o', work / 'ntdll.obj')


def thunks(work, unit, functions, prefix='', local=''):
    # Tail-branch through the IAT without changing LR, SP or argument registers.
    lines = ['.text']
    for name in functions:
        symbol = '__imp_' + prefix + name
        name = local + name
        lines += ['.globl ' + name, name + ':', 'adrp x16, ' + symbol,
                  'ldr x16, [x16, :lo12:' + symbol + ']', 'br x16']
    asm = work / (unit + '.s')
    asm.write_text('\n'.join(lines) + '\n')
    run('clang', '-target', target, '-c', asm, '-o', work / (unit + '.obj'))


def portable(work):
    # Same single-code-unit casing rule as libwxecore/build.rs.
    for case in ('upper', 'lower'):
        data = []
        for i in range(128, 65536):
            mapped = getattr(chr(i), case)()
            if len(mapped) == 1 and ord(mapped) != i and ord(mapped) < 65536:
                data.append(f'{{{i},{ord(mapped)}}},\n')
        (work / (case + 'case.inc')).write_text(''.join(data))
    # Keep whole functions from the PE32+ sources. Limit reachability before
    # COFF linking so unrelated GUI, filesystem and x86 helpers stay out.
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    units = []
    extra = crt_build.portable_crt(work, src)
    math_build.sources(work, src, run)
    for name in ['strings', 'aligned', 'portable_crt', 'math', 'math_hyperbolic', 'locale', 'win32/crt_multibyte64', 'arm64/crt_fs',
                 'win32/nt_string', 'win32/crt64', 'win32/crt_exec64', 'win32/msvcrt64',
                 'win32/crt_checked64', 'win32/strtod', 'arm64/crt',
                 'win32/format', 'win32/stdio', 'win32/crt_stream64',
                 'arm64/crt_printf', 'arm64/crt_start']:
        obj = work / (Path(name).name + '.bc')
        options = [] if name == 'arm64/crt' else [
            '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=', '-DWXE_dllimport=',
            '-DWXE_noreturn=__attribute__((noreturn))', '-DWXE_noinline=__attribute__((noinline))']
        if name == 'win32/crt64':
            options.append('-D_set_new_handler=legacy_set_new_handler')
            options.append('-D_umask=legacy_umask')
        if name == 'strings':
            options.append('-D_fstat64i32=wxe_disk_stat64i32')
            # Enable the shared bounded wide append also on ARM64.
            source_text = (src / 'strings.c').read_text()
            (work / 'strings.c').write_text(source_text.replace(
                '#ifdef _M_IX86\nEXPORT int wcscat_s(', '#ifdef _M_ARM64\nEXPORT int wcscat_s('))
        if name == 'win32/msvcrt64':
            options += ['-D_wutime64=wxe_legacy_wutime64', '-D___lc_codepage_func=legacy_codepage']
        source = extra if name == 'portable_crt' else src / (name + '.c')
        if name == 'strings':
            source = work / 'strings.c'
        if name in ('math', 'math_hyperbolic'):
            source = work / (name + '.c')
            options += ['-ffp-contract=off', '-fno-math-errno']
        if name == 'win32/stdio':
            source = crt_build.portable_stdio(work, src)
        run(*cc, '-emit-llvm', '-I', work, '-I', src / 'win32', '-Wno-tautological-constant-out-of-range-compare',
            *options, source, '-o', obj)
        units.append(obj)
    run('llvm-link-' + version, *units, '-o', work / 'all.bc')

    def select(group, names):
        code = work / (group + '.bc')
        run('opt-' + version, '-passes=internalize,globaldce',
            '-internalize-public-api-list=' + ','.join(names.replace(',data', '').split()), work / 'all.bc', '-o', code)
        run(*cc, code, '-o', work / (group + '.obj'))

    select('rtl', nt)
    select('ucrt', crt)
    select('vcrt', memory)


def build(work, out, runtime_only=False):
    stubs(work)
    portable(work)
    nt_files_build.build(work, src, cc, run)
    kernel(work, src, cc, run)
    security_build.build_registry(work, src, cc, run)
    extra_files_build.build(work, src, cc, run)
    spawn_build.build(work, src, cc, run)
    iocp_build.build(work, src, cc, run)
    timer_build.build(work, src, cc, run)
    pool_build.build(work, src, cc, run)
    inspect_build.build(work, src, cc, run)
    fiber_build.build(work, src, cc, run)
    heap_build.prepare(work, src)
    console_build.build(work, src, cc, run)
    run('clang', '-target', target, '-c', arm / 'context.s', '-o', work / 'context.obj')
    for name, body, unit in [('WxeProcessStart', 'wxe_process_start', 'process-start'),
                             ('WxeThreadStart', 'wxe_thread_start', 'thread-start')]:
        run('clang', '-target', target, '-DNAME=' + name, '-DBODY=' + body, '-c', arm / 'start.S',
            '-o', work / (unit + '.obj'))
    # Keep ARM64's executable-address checks at registration and dispatch.
    vectors = (src / 'win32/vectored.h').read_text()
    for before, after in [('if (!callback)', 'if (!callback || !wxe_executable((U64)callback))'),
                          ('if (callback && callback(info)', 'if (callback && wxe_executable((U64)callback) && callback(info)')]:
        if vectors.count(before) != 1:
            raise ValueError('Unexpected callback checks in vectored.h')
        vectors = vectors.replace(before, after)
    (work / 'arm_vectors.h').write_text(vectors)
    for name in ('arm64/start', 'arm64/lookup', 'arm64/unwind', 'arm64/dispatch', 'win32/nt_avl', 'win32/decimal64', 'arm64/kernel32', 'arm64/kernel_ext',
                 'arm64/process', 'arm64/sync', 'arm64/threads', 'arm64/cxxmeta', 'arm64/cxxrt', 'arm64/cxxrt_tls'):
        run(*cc, "-I", work, src / (name + '.c'), '-o', work / (Path(name).name + '.obj'))
    run(*cxx, arm / 'cxxrt_ops.cpp', '-o', work / 'cxxrt_ops.obj')
    run('clang', '-target', target, '-c', arm / 'cxxbridge.s', '-o', work / 'cxxbridge.obj')
    images = {}

    def dll(name, objects, exports='', imports=()):
        pe = work / (name + '.dll')
        run(*link, '/dll', '/noentry', f'/base:0x{0x180000000 + len(images)*0x1000000:x}',
            '/out:' + str(pe), '/implib:' + str(pe.with_suffix('.lib')),
            *(work / (obj + '.obj') for obj in objects.split()),
            *(work / (lib + '.lib') for lib in imports),
            *('/export:' + e for e in exports.split()))
        images[name] = pe

    dll('ntdll', 'ntdll nt_files version_check rtl nt_avl lookup unwind dispatch context cxxmeta start process-start',
        nt + ' RtlVerifyVersionInfo VerSetConditionMask wxe_data_image wxe_span RtlCaptureContext RtlRaiseException RtlGetCurrentPeb WxeThreadExit WxeProcessExit WxeProcessStart ' + ' '.join(sorted(services)))
    thunks(work, 'forward', forward, prefix='Wxe')
    rtl = ['RtlCaptureContext', 'RtlRestoreContext', 'RtlVirtualUnwind',
           'RtlLookupFunctionEntry', 'RtlPcToFileHeader', 'RtlUnwindEx']
    thunks(work, 'kernel_rtl', rtl, local='K_')
    dll('kernel32', 'kernel32 kernel_rtl timer security fiber console inspect pool iocp file_ex spawn extra_files kernel_ext common process sync threads forward thread-start',
        ' '.join(KERNEL + forward + [f'{f}=K_{f}' for f in rtl]), ['ntdll'])
    # Keep one process-wide set of WaitOnAddress queues and SLIST locks.
    table = run('llvm-readobj', '--coff-exports', images['kernel32'])
    functions = re.findall(r'^  Name: (\S+)', table, re.M)
    thunks(work, 'base', functions, local='Base_')
    dll('kernelbase', 'base', ' '.join(f'{f}=Base_{f}' for f in functions), ['kernel32'])
    for name in ('ucrtbase', 'msvcrt'):
        # The WXE loader resolves process data imports only for msvcrt.
        exports = ' '.join(e for e in crt.split() if not e.endswith(',data') or
                           (name == 'msvcrt' and e not in ('_environ,data', '_wenviron,data')))
        exports += ' ' + math_build.aliases(manifest, crt)
        dll(name, 'ucrt', exports, ['ntdll', 'kernel32', 'wxe_math'])
    runtime = memory + ' _CxxThrowException __CxxFrameHandler3 __CxxFrameHandler4 '
    thunks(work, 'vseh', ['__C_specific_handler'], local='V_')
    runtime += '__C_specific_handler=V___C_specific_handler '
    dll('vcruntime140', 'vseh vcrt cxxbridge cxxrt cxxrt_ops',
        runtime + (arm / 'cxxrt_exports.txt').read_text(), ['ntdll', 'kernel32', 'ucrtbase'])
    automation_build.build(work, src, cc, run, dll)
    build_ui(work, src, cc, run, thunks, dll)
    registry = [name for name in functions if name.startswith('Reg') and not name.startswith('Register')]
    security_build.build(work, src, cc, run, thunks, dll, registry)
    net_build.build(work, src, cc, run, thunks, dll)
    ole_build.build(work, src, cc, run, thunks, dll)
    shell_build.build(work, src, cc, run, thunks, dll)
    net_build.build_adapters(work, src, cc, run, dll)
    build_layouts(work, src, cc, run, dll)
    if not runtime_only:
        build_probes(work, images)
    publish(images, out, runtime_only)


def build_probes(work, images):
    tests = repo / 'tests/compat/wxe-arm64'
    contract_probe(work, run)
    probes = {'base': ['contract', 'kernelbase']}
    probes['files'] = ['ntdll', 'kernel32', 'advapi32']
    probes['fileinfo'] = probes['streams'] = ['ntdll', 'kernel32']
    probes['child'] = ['kernel32', 'ucrtbase', 'ntdll']
    probes['spawn'] = ['kernel32']
    probes["port"] = ["kernel32"]
    probes["watch"] = ["kernel32"]
    probes["term"] = ["kernel32"]
    probes["heap"] = ["kernel32"]
    probes["fiber"] = ["kernel32"]
    probes["pipe"] = ["kernel32"]
    probes["pool"] = ["kernel32"]
    probes['registry'] = ['advapi32', 'kernel32']
    probes['random'] = ['bcrypt', 'advapi32', 'kernel32']
    probes['net'] = ['ws2_32', 'iphlpapi', 'kernel32', 'ntdll']
    probes['loopback'] = ['ws2_32', 'kernel32']
    probes['gitprobe'] = ['kernel32']
    probes['gitapi'] = ['kernel32', 'ntdll', 'advapi32', 'ucrtbase']
    obj = work / 'factory.obj'
    run(*cc, tests / 'factory.c', '-o', obj)
    factory = work / 'wxe-factory.dll'
    run(*link, '/dll', '/noentry', '/base:0x1c0000000', '/out:' + str(factory), obj)
    images[factory.stem] = factory
    # Exercise the shared class table without the separate HKCR machine fixture.
    classes = (tests.parent / 'windows_class_objects.c').read_text()
    (work / 'class_probe.h').write_text(classes[:classes.index('static void classes_root(void)')])
    probes['classes'] = ['ole32', 'kernel32']
    probes['activate'] = ['ole32', 'advapi32', 'kernel32']
    math_build.probe(work, tests, run)
    probes['math'] = ['math', 'private', 'ucrtbase', 'kernel32']
    probes['crtthread'] = ['ucrtbase', 'kernel32']
    probes['variant'] = ['oleaut32', 'kernel32']
    probes['ole'] = ['ole32', 'kernel32']
    probes['combase'] = ['combase', 'kernel32']
    run('llvm-rc', '/no-preprocess', '/fo', work / 'dialog.res', tests / 'dialog.rc')
    probes['dialog'] = ['comdlg32', 'user32', 'gdi32', 'kernel32']
    probes['clipwrite'] = ['user32', 'kernel32']
    probes['clipread'] = ['user32', 'kernel32']
    probes['pickers'] = ['comdlg32', 'kernel32']
    probes['gdiplus'] = ['gdiplus', 'gdi32', 'ole32', 'kernel32']
    probes['keyboard'] = ['user32', 'kernel32']
    probes['shell'] = ['shfolder', 'shell32', 'ole32', 'kernel32']
    probes['paths'] = ['shlwapi', 'kernel32']
    probes['version'] = ['version', 'kernel32']
    for name in ('fiberseh', 'fiberescape'):
        obj = work / (name + '.obj')
        run(*cc, '-fms-extensions', '-fexceptions', *(['-DESCAPE'] if name == 'fiberescape' else []),
            tests / 'fiberseh.c', '-o', obj)
        exe = work / ('wxe-' + name + '.exe')
        run(*link, '/entry:mainCRTStartup', '/out:' + str(exe), obj,
            work / 'kernel32.lib', work / 'vcruntime140.lib')
        images[exe.stem] = exe
    # Test-only command interpreter for child_process.exec. Keep the shared
    # parser and commands. ARM64 has no ShellExecuteW fallback for START
    # on non-executables, so report the existing "not found" error there.
    cmd = (src / 'win32/cmd.c').read_text()
    fallback = '        if ((uintptr_t)ShellExecuteW(0, L"open", word, skip(p), *folder ? folder : 0, 1) <= 32)\n'
    if cmd.count(fallback) != 1:
        raise ValueError('Unexpected START fallback in cmd.c')
    (work / 'cmd.c').write_text(cmd.replace(fallback, ''))
    probes['cmd'] = ['kernel32']
    # Reuse the shared hive stress test under the probe's fresh HKCU key.
    hive = (tests.parent / 'windows_registry_hive.c').read_text()
    helpers = hive[hive.index('enum { MANY ='):hive.index('void start(void)')]
    fill = hive[hive.index('    for (U i = 0; i < BIG; ++i) big[i] ='):hive.index('    DeleteFileW(FILE);')]
    create = hive[hive.index('    H a = key(base,'):hive.index('    check_tree(a);') + len('    check_tree(a);')]
    (work / 'registry_hive_probe.h').write_text('''typedef Handle H;
typedef U32 U;
#define ALL 0xf003f
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__ + 200); } while (0)
''' + helpers + 'static void shared_tree(H base) {\n' + fill + create + '''
    CHECK(!RegCloseKey(a));
    CHECK(!RegDeleteTreeW(base, L"First"));
    U values;
    CHECK(!count(base, &values) && !values);
}
#undef ALL
#undef CHECK
''')
    for name, libs in probes.items():
        obj = work / (name + '-probe.obj')
        flags = ['-fms-extensions', '-fexceptions'] if name == 'files' else []
        source = work / 'cmd.c' if name == 'cmd' else tests / (name + '.c')
        if name in ('clipwrite', 'clipread'):
            source = tests / 'clipboard.c'
            if name == 'clipwrite':
                flags.append('-DWRITER')
        run(*cc, "-I", work, *flags, source, '-o', obj)
        exe = work / ('wxe-' + name + '.exe')
        run(*link, '/entry:mainCRTStartup', '/out:' + str(exe), obj,
            *(work / (lib + '.lib') for lib in libs),
            *([work / 'dialog.res'] if name == 'dialog' else []),
            *([shell_build.resource(work, run)] if name == 'version' else []))
        images[exe.stem] = exe
    # Shared Windows tests exit with zero.
    for name, source, libs, entry in [
        ('continue', 'continue_handler', ['kernel32'], 'start'),
        ('listing', 'handle_listing', ['kernel32'], 'start'),
        ('openopts', 'nt_open_options', ['kernel32', 'ntdll'], 'start'),
        ('duplicate', 'duplicate_close', ['kernel32'], 'start'),
        ('pipecall', 'pipe_call', ['kernel32', 'shlwapi', 'advapi32'], 'start'),
        ('keymap', 'key_map', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('filetime', 'filetime', ['kernel32'], 'mainCRTStartup'),
        ('fileidentity', 'file_identity', ['kernel32'], 'mainCRTStartup'),
        ('createfile2', 'createfile2', ['kernel32'], 'mainCRTStartup'),
        ('registryspeed', 'registry_speed', ['advapi32', 'kernel32'], 'mainCRTStartup'),
        ('pipehandle', 'pipe_handle', ['kernel32'], 'mainCRTStartup'),
        ('pipewait', 'pipe_wait', ['kernel32'], 'entry'),
        ('windowsize', 'window_size', ['kernel32', 'user32'], 'mainCRTStartup'),
        ('windowtext', 'window_text', ['kernel32', 'user32'], 'mainCRTStartup'),
        ('menu', 'menu', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('accel', 'accel', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('editlines', 'edit_lines', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('combo', 'combo', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('tabs', 'tabs', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('loopwakes', 'loop_wakes', ['user32', 'kernel32'], 'start'),
        ('timerthread', 'timer_thread', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('gdipquality', 'gdip_quality', ['gdiplus', 'gdi32', 'ole32', 'kernel32'], 'mainCRTStartup'),
        ('gdipshapes', 'gdip_shapes', ['gdiplus', 'kernel32'], 'mainCRTStartup'),
        ('gdiptext', 'gdip_text', ['gdiplus', 'gdi32', 'kernel32'], 'mainCRTStartup'),
        ('gdipwindow', 'gdip_window', ['gdiplus', 'user32', 'gdi32', 'kernel32'], 'mainCRTStartup'),
        ('hiddenpaint', 'hidden_paint', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('sysbrush', 'sysbrush', ['user32', 'gdi32', 'shlwapi', 'kernel32'], 'mainCRTStartup'),
        ('fixedtext', 'fixed_text', ['user32', 'gdi32', 'kernel32'], 'mainCRTStartup'),
        ('dibcolors', 'dib_colors', ['user32', 'gdi32', 'kernel32'], 'mainCRTStartup'),
        ('clipregion', 'clip_region', ['gdi32', 'kernel32'], 'mainCRTStartup'),
        ('measuretext', 'measure_text', ['user32', 'gdi32', 'kernel32'], 'mainCRTStartup'),
        ('focus', 'focus', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('messagerect', 'message_rect', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('messagelimit', 'message_limit', ['user32', 'kernel32'], 'mainCRTStartup'),
        ('staticwindow', 'static_window', ['kernel32', 'user32'], 'mainCRTStartup'),
    ]:
        obj = work / (name + '-probe.obj')
        run(*cc, tests.parent / ('windows_' + source + '.c'), '-o', obj)
        exe = work / ('wxe-' + name + '.exe')
        run(*link, '/entry:' + entry, '/out:' + str(exe), obj, *(work / (lib + '.lib') for lib in libs))
        images[exe.stem] = exe
    images.update(event_probe.build(work, repo / 'tests/compat', cc, link, run))
    for name, defines in [('attach', []), ('plugin', []), ('refuse', ['-DREFUSE'])]:
        obj = work / ('wxe-' + name + '.obj')
        run(*cc, '-fms-extensions', '-fexceptions', *defines, tests / 'library.c', '-o', obj)
        pe = work / ('wxe-' + name + '.dll')
        run(*link, '/dll', '/entry:DllMain', '/out:' + str(pe), '/implib:' + str(pe.with_suffix('.lib')),
            obj, work / 'kernel32.lib', work / 'ntdll.lib')
        images[pe.stem] = pe
    for test, lib in [('ntdll', 'ntdll'), ('threads', 'kernel32'), ('x18', 'kernel32'), ('seh', 'ntdll'), ('sharedpage', 'ntdll'),
                      ('console', 'msvcrt'), ('memory-order', 'kernel32'), ('process', 'kernelbase'),
                      ('stdio', 'ucrtbase'), ('libraries', 'wxe-attach'), ('refused', 'wxe-refuse'),
                      ('unaligned', 'ntdll'), ('traps', 'ntdll'), ('calls', 'ntdll'), ('translated', 'ntdll'), ('x86entry', 'ntdll'), ('context', 'ntdll'),
                      ('gdi', 'gdi32'), ('window', 'user32')]:
        obj = work / (test + '-test.obj')
        flags = ['-fms-extensions', '-fexceptions'] if test in ('seh', 'sharedpage', 'libraries', 'refused', 'unaligned', 'traps') else []
        run(*cc, *flags, repo / 'tests/compat/wxe-arm64' / (test + '.c'), '-o', obj)
        exe = work / ('wxe-' + test + '.exe')
        run(*link, '/entry:mainCRTStartup', '/out:' + str(exe), obj, work / (lib + '.lib'),
            *([work / 'kernel32.lib'] if test in ('seh', 'sharedpage', 'console', 'stdio', 'libraries', 'refused', 'unaligned', 'traps', 'context', 'gdi', 'window') else []),
            *([work / 'gdi32.lib', work / 'comctl32.lib', work / 'ntdll.lib'] if test == 'window' else []))
        images[exe.stem] = exe

    run(*cc, '-x', 'c', arm / 'cxxrt_type.h', '-o', work / 'cxxrt_type.obj')
    run('clang', '-target', target, '-c', tests / 'cxx-fh4.s', '-o', work / 'fh4.obj')
    for name in ['cxx-simple', 'cxx', 'cxx-terminate', 'cxx-runtime']:
        obj = work / (name + '.obj')
        run(*cxx, tests / (name + '.cpp'), '-o', obj)
        exe = work / ('wxe-' + name + '.exe')
        support = [work / 'cxxrt_type.obj']
        if name == 'cxx':
            support = [work / 'cxxrt_tls.obj', '/include:_tls_used', work / 'fh4.obj']
        run(*link, '/entry:mainCRTStartup', '/out:' + str(exe), obj, *support,
            work / 'vcruntime140.lib', work / 'kernel32.lib', work / 'ucrtbase.lib')
        images[exe.stem] = exe


def publish(images, out, runtime_only):
    out.mkdir(parents=True, exist_ok=True)
    available = set()
    for name, pe in images.items():
        headers = run('llvm-readobj', '--file-headers', '--coff-exports', pe)
        if 'IMAGE_FILE_MACHINE_ARM64' not in headers or 'Magic: 0x20B' not in headers:
            raise SystemExit(f'Unexpected PE architecture: {pe}')
        exports = set(re.findall(r'^  Name: (\S+)', headers, re.M))
        if pe.suffix == '.dll':
            available.update((name, e) for e in exports)
        print(pe.name, len(exports), 'exports')
        shutil.copyfile(pe, out / pe.name)
    if runtime_only:
        return
    expected = {(dll.lower(), e) for dll, e, _ in manifest}
    available.update(contracts(repo, expected, available))
    missing = [f'{dll}.dll!{e}' for dll, e in sorted(expected - available)]
    (out / 'missing.txt').write_text('\n'.join(missing) + '\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=repo / '.work/wxe-user')
    parser.add_argument('--runtime-only', action='store_true',
                        help='build only the runtime DLLs for a fresh image staging directory')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        build(Path(temp), args.output.resolve(), args.runtime_only)
