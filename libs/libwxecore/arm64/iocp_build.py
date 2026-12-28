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

    watch = (src / 'win32/directory_watch.h').read_text()
    # NT cancellation belongs in ntdll. The ARM64 runtime currently handles
    # directory requests here, plus the optional Winsock cancel provider.
    watch = watch[:watch.index('// The first two fields of OVERLAPPED')] + watch[watch.index('void cancel_watches('):]
    watch = watch.replace('return cancel_reads(file, op, current_thread_only);', 'return fail(50);')
    watch = watch.replace('return (cancel && cancel(file, op)) || current_thread_only ? 1 : fail(1168);',
                          'if (!cancel || current_thread_only) return fail(50);\n        return cancel(file, op) ? 1 : fail(1168);')
    # A descriptor can outlive its port. Validate the generation under the
    # watch lock so closing a port cannot strand a new request.
    watch = watch.replace('if (WxeDescriptor(file, 4, (uintptr_t)binding))',
                          'if (WxeDescriptor(file, 4, (uintptr_t)binding) || !live_port(binding[0]))')

    (work / 'iocp_shared.h').write_text(
        common + 'static DispatchHandle new_port(DispatchHandle existing) {\n' + queue +
        '#include "iocp_watch.h"\n' + read + tail)
    (work / 'iocp_watch.h').write_text(watch)
    run(*cc, '-I', work, src / 'arm64/iocp.c', '-o', work / 'iocp.obj')
