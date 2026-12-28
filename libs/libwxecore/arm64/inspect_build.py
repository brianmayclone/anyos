# SPDX-License-Identifier: MIT
"""Compile PE32+ module enumeration, locale and file inspection into kernel32."""
from security_build import section


def build(work, src, cc, run):
    win = src / 'win32'
    process = (src / 'process.c').read_text()
    # Module bases are pointer sized. Keep the service imports but resolve
    # the public kernel32 APIs in the same DLL.
    names = process[:process.index('#include "processor_caches.h"')]
    names = names.replace('IMPORT ', 'extern ').replace('#define extern ', '#define IMPORT ')
    names = names.replace('extern unsigned WxeProcessQuery', 'IMPORT unsigned WxeProcessQuery')
    names += process[process.index('IMPORT uintptr_t WxeObjectInfo'):].replace(
        'IMPORT unsigned GetLastError', 'extern unsigned GetLastError')
    # Programs launched outside the DOS drive can have native paths.
    names = names.replace("if (path[i] ==", "if (path[i] == '/' || path[i] ==")
    files = (win / 'file_streams.c').read_text()
    nls = (win / 'nls_search64.c').read_text()
    calendar = (win / 'clr_runtime.c').read_text()
    formats = (win / 'processors.c').read_text()
    # ARM64 does not expose x86 CPUID cache descriptors. Reuse the
    # processor-group layout with only the known core, NUMA and package rows.
    caches = (src / 'processor_caches.h').read_text()
    pieces = [
        names,
        (src / "arm64/boost.h").read_text(),
        section(process, 'IMPORT uintptr_t WxeCpuAffinity', '// anyOS exposes one flat').replace(
            'IMPORT void GetSystemInfo', 'extern void GetSystemInfo'),
        section(process, 'IMPORT unsigned CoCreateGuid', '// Win64 CRT state').replace(
            'CoCreateGuid', 'WxeCreateGuid'),
        section(caches, '// CACHE_DESCRIPTOR.', 'static inline void cache_cpuid'),
        'static unsigned processor_caches(ProcessorCache *out) { (void)out; return 0; }',
        caches[caches.index('static inline unsigned cache_width'):],
        section(process, '// anyOS exposes one flat', '// Process-local, shared'),
        section(process, "static unsigned error_mode;", "// The generated DLL has private writable data"),
        section((src / "profile.c").read_text(), "typedef int (*CtrlHandler)",
                "// Convert 100 ns performance-counter").replace("\"pause\"", "\"yield\""),
        '#define DISPATCH_IMPORT extern', '#define WIN(name, bytes) EXPORT',
        'typedef unsigned u32; typedef uint16_t u16;',
        '#define BAD 0x80070057u',
        section((win / 'wer.c').read_text(), 'static int process_known', 'u32 WIN(WerRegisterFile'),
        section((win / 'wer.c').read_text(), 'static u32 report_flags;', '// A report handle').replace(
            'static u32 report_flags;', 'static _Atomic(u32) report_flags;'),
        'extern int TerminateProcess(uintptr_t, u32);',
        section((win / 'processor64.c').read_text(), 'EXPORT void RaiseFailFastException',
                'EXPORT uintptr_t CreateNamedPipeA'),
        'extern u32 GetLogicalDrives(void);',
        section((win / 'find.c').read_text(), 'static const u16 volume_device', 'u32 WIN(QueryDosDeviceA'),
        section((win / 'children.c').read_text(), '__declspec(dllexport) int IsWow64Process(',
                '__declspec(dllexport) int GetProcessTimes('),
        files[files.index('#ifdef _M_IX86'):],
        section(nls, 'int CompareStringEx(', '// Requests belong').replace(
            'DISPATCH_IMPORT int WxeSystemTimes', 'IMPORT int WxeSystemTimes'),
        '#define fail(code) reject(code)',
        section(calendar, '// ---- Calendars and times', '// ---- Shell text helpers'),
        section(formats, 'typedef int (API *TimeFormat)', 'u32 WIN(SetThreadIdealProcessor,'),
    ]
    text = '\n'.join(pieces)
    (work / 'inspect.c').write_text(text)
    run(*cc, '-I', src, work / 'inspect.c', '-o', work / 'inspect.obj')
