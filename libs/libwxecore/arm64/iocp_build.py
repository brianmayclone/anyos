# SPDX-License-Identifier: MIT
"""Compile the shared PE32+ completion queue and directory watches."""


def build(work, src, cc, run):
    source = (src / 'win32/completion.c').read_text()

    def part(first, after):
        start = source.index(first)
        return source[start:source.index(after, start)]

    common = part('typedef struct Packet {', '#ifndef _M_IX86\nstatic void *socket_provider')
    queue = part('    if (existing)\n        return fail(87);', '#ifndef _M_IX86\n__declspec(dllexport) int WxeSocketPacket')
    read = part('// The event is held until', 'int WIN(GetQueuedCompletionStatus,')
    # Preserve the shared 100 ms watch polling, including when a request is
    # submitted to a port that another thread is already waiting on.
    read = read.replace('afd_close_port(h);', 'cancel_watches(h);')
    read = '\n'.join(line for line in read.splitlines()
                     if not any(s in line for s in ('poll_afd(', 'poll_jobs(', 'if (afd &&'))) + '\n'
    tail = source[source.index('int WIN(GetQueuedCompletionStatus,'):]
    tail = tail.replace('    // WXE currently has no APC producers, matching WaitForSingleObjectEx.\n    (void)alertable;\n', '')
    tail = tail.replace('    if (!dequeue(h, ms, capacity, &packet))',
                        '''    if (alertable && wxe_run_apcs()) return fail(0xc0);
    if (!dequeue(h, ms, capacity, &packet))''')

    # Use the same named-pipe worker for events, ports and cancellation.
    worker = part('// Keep caller memory', '#include "directory_watch.h"') + '#endif\n'
    pipes = (src / 'win32/pipes.c').read_text()
    ansi = (src / 'win32/attributes_ansi.c').read_text()
    worker += pipes[pipes.index('typedef struct {'):pipes.index('int __stdcall PostQueued')]
    worker += pipes[pipes.index('uintptr_t WIN(CreateNamedPipeW,'):]
    worker += ansi[ansi.index('int WIN(WaitNamedPipeA,'):]
    wrappers = (src / 'win32/processor64.c').read_text()
    worker += wrappers[wrappers.index('EXPORT uintptr_t CreateNamedPipeA'):wrappers.index('// CRT helpers')].replace(
        'EXPORT uintptr_t', 'WIN(CreateNamedPipeA, 32) uintptr_t')
    (work / 'iocp_pipe.h').write_text(worker)

    watch = (src / 'win32/directory_watch.h').read_text()
    # NT cancellation belongs in ntdll. The ARM64 runtime currently handles
    # directory and named pipe requests here, plus the optional Winsock cancel provider.
    watch = watch[:watch.index('// The first two fields of OVERLAPPED')] + watch[watch.index('void cancel_watches('):]
    watch = watch.replace('return (cancel && cancel(file, op)) || current_thread_only ? 1 : fail(1168);',
                          'if (!cancel || current_thread_only) return fail(50);\n        return cancel(file, op) ? 1 : fail(1168);')
    # A descriptor can outlive its port. Validate the generation under the
    # watch lock so closing a port cannot strand a new request.
    watch = watch.replace('if (WxeDescriptor(file, 4, (uintptr_t)binding))',
                          'if (WxeDescriptor(file, 4, (uintptr_t)binding) || !live_port(binding[0]))')

    (work / 'iocp_shared.h').write_text(
        common + 'static DispatchHandle new_port(DispatchHandle existing) {\n' + queue +
        '#include "iocp_pipe.h"\n#include "iocp_watch.h"\n' + read + tail)
    (work / 'iocp_watch.h').write_text(watch)
    run(*cc, '-I', work, src / 'arm64/iocp.c', '-o', work / 'iocp.obj')

    # Pipe workers can complete during SleepEx. Retain the shared sleepers
    # and wakeup path, while reserving disk APC storage before inline I/O.
    from security_build import section
    callbacks = (src / 'win32/apc.h').read_text()
    files = (src / 'win32/async64.c').read_text()
    unit = work / 'file_ex.c'
    unit.write_text('\n'.join((
        '''#include <stdint.h>
#include <stddef.h>
typedef uint32_t u32;
typedef uintptr_t DispatchHandle;
extern void SetLastError(u32);
extern u32 GetLastError(void);
extern void Sleep(u32);
extern u32 GetCurrentThreadId(void);
extern uintptr_t GetProcessHeap(void);
extern void *HeapAlloc(uintptr_t, u32, uintptr_t);
extern int HeapFree(uintptr_t, u32, void *);
extern u32 GetFileType(uintptr_t);
typedef DispatchHandle ApcHandle;
typedef uint16_t u16;
#define DISPATCH_IMPORT __declspec(dllimport)
extern DispatchHandle CreateEventW(const void *, int, int, const u16 *);
extern int SetEvent(DispatchHandle);
extern int CloseHandle(DispatchHandle);
extern u32 WaitForSingleObject(DispatchHandle, u32);
__declspec(dllimport) int WxeReadFile(uintptr_t, void *, u32, u32 *, void *);
__declspec(dllimport) int WxeWriteFile(uintptr_t, const void *, u32, u32 *, void *);''',
        section(files, 'static int fail(', '#define CloseHandle'),
        section(callbacks, 'static uint32_t lock;', 'static int queue_apc('),
        'static int queue_apc(Apc *apc, uint32_t thread, void *proc, int io, uintptr_t a, uintptr_t b, uintptr_t c) {',
        section(callbacks, '    *apc = (Apc)', 'uint32_t WIN(QueueUserAPC,').replace(
            'if (!queue_apc(thread, routine,', '''Apc *packet = HeapAlloc(GetProcessHeap(), 0, sizeof *packet);
    if (!packet) return fail(8);
    if (!queue_apc(packet, thread, routine,'''),
        section(files, 'typedef struct {', '    // The event member'),
        '''    u32 type = GetFileType(h);
    if (type != 1) return fail(type ? 50 : 6);
    // Reserve delivery before a successful write can change the file.
    Apc *pending = HeapAlloc(GetProcessHeap(), 0, sizeof *pending);
    if (!pending) return fail(8);''',
        section(files, '    // The event member', '    return ok && queue_apc').replace(': ReadFile(', ': WxeReadFile('),
        '''    if (!ok) {
        u32 error = GetLastError();
        HeapFree(GetProcessHeap(), 0, pending);
        return fail(error);
    }
    return queue_apc(pending, GetCurrentThreadId(), routine, 1, 0, record.bytes, (uintptr_t)ov);
}''',
        files[files.index('__declspec(dllexport) int ReadFileEx'):],
    )))
    run(*cc, unit, '-o', work / 'file_ex.obj')
