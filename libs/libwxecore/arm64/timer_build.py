# SPDX-License-Identifier: MIT
"""Compile PE32+ waitable timers into kernel32. Only word waits cross ntdll."""


def build(work, src, cc, run):
    win = src / 'win32'
    text = (win / 'timer.c').read_text().replace('_M_X64', '_WIN64')
    words = (win / 'word_wait.h').read_text().replace('_M_X64', '_WIN64')
    words = words.replace('DISPATCH_IMPORT', '__attribute__((dllimport))')
    (work / 'word_wait.h').write_text(words)
    # WXE QueryPerformanceCounter uses 100 ns units. Preserve the fraction
    # of a millisecond when arming a relative (including high-res) timer.
    text = text.replace('enum { COUNT =', '''extern int QueryPerformanceCounter(uint64_t *);
static uint64_t ticks(void) {
    uint64_t now;
    return QueryPerformanceCounter(&now) ? now : GetTickCount64() * 10000;
}
enum { COUNT =''')
    text = text.replace('GetTickCount64() * 10000 -', 'ticks() -').replace(
        'return GetTickCount64() * 10000;', 'return ticks();')
    # Honor the rights granted by CreateWaitableTimerEx.
    text = text.replace('int manual, signaled,', 'u32 rights; int manual, signaled,')
    text = text.replace('int manual, const void *name)', 'int manual, const void *name, u32 rights)')
    text = text.replace('.manual = manual', '.manual = manual, .rights = rights')
    text = text.replace('create(attrs, manual, name)', 'create(attrs, manual, name, 0x1f0003)')
    for fn, right in [('SetWaitableTimerEx(DispatchHandle', 2),
                      ('CancelWaitableTimer(DispatchHandle', 2), ('wait_timer(DispatchHandle', 0x100000)]:
        start = text.index(fn)
        pos = text.index('}', text.index('t->handle != h', start)) + 1
        failure = 'SetLastError(5); return UINT32_MAX;' if right != 2 else 'return fail(5);'
        text = text[:pos] + f'\n        if (!(t->rights & {right})) {{ leave(); {failure} }}' + text[pos:]
    unit = work / 'waitable.c'
    unit.write_text(text + '\n#include "timer_arm.h"\n')
    run(*cc, '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=__attribute__((dllexport))',
        '-DWXE_dllimport=', '-I', win, '-I', src / 'arm64', unit, '-o', work / 'timer.obj')
