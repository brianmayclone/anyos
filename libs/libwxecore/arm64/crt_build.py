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
    checked = (win / 'crt_checked.c').read_text()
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
        # Same reserved TEB offset as PE32+ after the calendar scratch space.
        section(random, '// The traditional CRT generator', '#endif').replace(
            'movq %%gs:0x30, %0', 'mov %0, x18'),
        section(calendar, 'typedef struct {', 'int WIN(SystemTimeToFileTime'),
        section(calendar, 'static uint64_t split(', '#ifdef _M_IX86\nextern int'),
        section(calendar, '__declspec(dllexport) int64_t _time64(', '// DOS timestamps'),
        section(calendar, 'DISPATCH_IMPORT int *_errno', '#ifndef _M_IX86'),
        section(calendar, '// C locale, using the same UTC zone', '#ifdef _WIN64'),
        section(runtime, 'typedef int(__cdecl *MathHandler)', '// WXE already returns'),
        'size_t wcslen(const u16 *);',
        section(runtime, 'CRT char *strncpy(', 'CRT char *strcat('),
        section(runtime, 'CRT u16 *wcscat(', 'CRT char *_strdup('),
        section(runtime, 'CRT char *strchr(', 'CRT u16 *_wcsdup('),
        section((win / 'msvcrt_names32.c').read_text(), 'CRT u16 *wcsncpy(', 'CRT const u16 *wcsrchr('),
        section(calendar, '__declspec(dllexport) double _difftime64', '#endif'),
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
        section(checked, 'size_t mbstowcs(', '// The number written'),
        section(checked, 'CRT int wcstombs_s(', 'CRT char *strtok_s(').replace(
            'CRT int wcstombs_s(', 'static int convert_string('),
        (src / 'arm64/crt_io.c').read_text(),
    ]
    path = work / 'portable_crt.c'
    path.write_text('\n'.join(parts))
    return path


def portable_stdio(work, src):
    """Apply the shared creation mask to stream and descriptor opens."""
    win = src / 'win32'
    text = (win / 'stdio.c').read_text()
    for header in ['stdio_files.h', 'stdio_more64.h', 'lowio.h']:
        text = text.replace(f'#include "{header}"', (win / header).read_text())

    def change(old, new):
        nonlocal text
        if text.count(old) != 1:
            raise ValueError(f'Unexpected PE32+ stdio layout near {old!r}')
        text = text.replace(old, new)

    mask = section((win / 'crt64.c').read_text(), 'static int creation_mask;', 'typedef struct {')
    change('static Stream *new_stream(void)', mask + '''
// All streams write through. Count live FILE objects, including the three
// predefined streams. A successful reopen transfers the temporary FILE's
// slot to the existing one. A failed reopen retires the original slot.
static int stream_count = 3;
static int masked(void) {
    return __atomic_load_n(&creation_mask, __ATOMIC_RELAXED) & 0x80;
}
static Stream *new_stream(void)''')
    change('creation, 0x80, 0);', 'creation, masked() ? 1 : 0x80, 0);')
    change('!(permissions & 0x80) ? 1', '(!(permissions & 0x80) || masked()) ? 1')
    for line in ['s->append = action == \'a\';', 's->append = *mode == \'a\';']:
        change(line, line + '\n    __atomic_add_fetch(&stream_count, 1, __ATOMIC_RELAXED);')
    change('    int ok = CloseHandle(s->fd);', '''    if (s->fd != UINTPTR_MAX)
        __atomic_sub_fetch(&stream_count, 1, __ATOMIC_RELAXED);
    int ok = CloseHandle(s->fd);''')
    change('    if (s->fd != UINTPTR_MAX) CloseHandle(s->fd);', '''    if (s->fd != UINTPTR_MAX) {
        __atomic_sub_fetch(&stream_count, 1, __ATOMIC_RELAXED);
        CloseHandle(s->fd);
    }''')
    path = work / 'portable_stdio.c'
    path.write_text(text + '''
CRT int _flushall(void) {
    fflush(NULL);
    return __atomic_load_n(&stream_count, __ATOMIC_RELAXED);
}
''')
    return path
