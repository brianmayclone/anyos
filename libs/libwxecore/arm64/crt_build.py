# SPDX-License-Identifier: MIT
"""Select portable CRT routines from units that also contain x86 code."""
from security_build import section


def portable_crt(work, src):
    win = src / 'win32'
    runtime = (win / 'runtime.c').read_text()
    calendar = (win / 'calendar.c').read_text()
    random = (win / 'random.c').read_text()
    math = (win / 'math.c').read_text()
    files = (win / 'crt_files64.c').read_text()
    state = (win / 'process_state.h').read_text()
    parts = [
        '#include "dispatcher.h"',
        'typedef uint8_t u8;',
        'size_t strlen(const char *);',
        '#define CRT __declspec(dllexport)', 'int *_errno(void);',
        'void *malloc(size_t); void *memcpy(void *, const void *, size_t);',
        section(math, 'typedef union { double x;', '// FLT_ROUNDS'),
        section(math, 'CRT double frexp(', 'CRT float frexpf('),
        section(runtime, 'CRT int wcscmp(', 'CRT char *strcpy('),
        section(runtime, 'CRT char *_strdup(', 'CRT char *strchr('),
        section(runtime, 'CRT u16 *_wcsdup(', '// Keep the process subset'),
        'int strncmp(const char *, const char *, size_t);',
        'void GetSystemTimeAsFileTime(int64_t *);',
        section(random, 'DISPATCH_IMPORT u32 WxeRandomStrong', '#endif'),
        section(random, 'DISPATCH_IMPORT int *_errno', '#ifndef _M_IX86'),
        section(calendar, 'typedef struct {', 'int WIN(SystemTimeToFileTime'),
        section(calendar, 'static uint64_t split(', '#ifdef _M_IX86\nextern int'),
        section(calendar, '__declspec(dllexport) int64_t _time64(', '// DOS timestamps'),
        section(calendar, 'DISPATCH_IMPORT int *_errno', '#ifndef _M_IX86'),
        section(calendar, '// C locale, using the same UTC zone', '#ifdef _WIN64'),
        section(runtime, 'typedef int(__cdecl *MathHandler)', '// WXE already returns'),
        'size_t wcslen(const u16 *);',
        section(runtime, 'CRT char *strncpy(', 'CRT char *strcat('),
        section(runtime, 'CRT char *strchr(', 'CRT u16 *wcschr('),
        section(runtime, 'CRT char *strstr(', 'CRT u16 *_wcsdup('),
        section(calendar, '__declspec(dllexport) double _difftime64', '// Normalize the month'),
        section(calendar, '__declspec(dllexport) int _localtime64_s', '#include "strftime.h"'),
        section((win / 'legacy_crt.c').read_text(), 'CRT char *strncat(', 'static int member('),
        '#include "strftime.h"',
        # Reuse the narrow path conversion and stream replacement from PE32+.
        'typedef struct Stream Stream;',
        'int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);',
        'void free(void *); int _wchmod(const u16 *, int);',
        'Stream *_wfreopen(const u16 *, const u16 *, Stream *);',
        section(files, 'static int failed(', '// ---- Streams.'),
        section(files, 'CRT Stream *freopen(', '// The size has 32 bits'),
        state[state.index('size_t wcstombs('):].replace(
            'EXPORT int wcstombs_s(', 'static int convert_string('),
        (src / 'arm64/crt_io.c').read_text(),
    ]
    path = work / 'portable_crt.c'
    path.write_text('\n'.join(parts))
    return path
