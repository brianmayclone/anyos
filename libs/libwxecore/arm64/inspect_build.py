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
    pieces = [
        names,
        section(process, "static unsigned error_mode;", "// The generated DLL has private writable data"),
        section((src / "profile.c").read_text(), "typedef int (*CtrlHandler)",
                "// Convert 100 ns performance-counter").replace("\"pause\"", "\"yield\""),
        '#define DISPATCH_IMPORT extern', '#define WIN(name, bytes) EXPORT',
        'typedef unsigned u32; typedef uint16_t u16;',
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
