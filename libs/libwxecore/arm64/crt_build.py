# SPDX-License-Identifier: MIT
"""Select portable CRT routines from units that also contain x86 code."""
from security_build import section


def portable_crt(work, src):
    win = src / 'win32'
    runtime = (win / 'runtime.c').read_text()
    calendar = (win / 'calendar.c').read_text()
    random = (win / 'random.c').read_text()
    parts = [
        '#include "dispatcher.h"',
        'typedef uint8_t u8;',
        'size_t strlen(const char *);',
        'int strncmp(const char *, const char *, size_t);',
        'void GetSystemTimeAsFileTime(int64_t *);',
        section(random, 'DISPATCH_IMPORT u32 WxeRandomStrong', '#endif'),
        section(random, 'DISPATCH_IMPORT int *_errno', '#ifndef _M_IX86'),
        section(calendar, 'static uint64_t split(', '#ifdef _M_IX86\nextern int'),
        section(calendar, '__declspec(dllexport) int64_t _time64(', 'int WIN(FileTimeToSystemTime'),
        section(runtime, 'typedef int(__cdecl *MathHandler)', '// WXE already returns'),
        section(runtime, 'CRT char *strncpy(', 'CRT u16 *wcscpy('),
        section(runtime, 'CRT char *strchr(', 'CRT u16 *wcschr('),
        section(runtime, 'CRT char *strstr(', 'CRT u16 *_wcsdup('),
    ]
    path = work / 'portable_crt.c'
    path.write_text('\n'.join(parts))
    return path
