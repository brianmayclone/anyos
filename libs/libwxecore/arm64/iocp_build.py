# SPDX-License-Identifier: MIT
"""Build the common completion queue without Intel-only producers."""


def build(work, src, cc, run):
    source = (src / 'win32/completion.c').read_text()

    def part(first, after):
        start = source.index(first)
        return source[start:source.index(after, start)]

    # Keep the same slot generations, manual-reset events, packet lifetime,
    # and abandoned wait handling. ARM64 has no AFD, jobs or watch polling.
    common = part('typedef struct Packet {', '#ifndef _M_IX86\nstatic void *socket_provider')
    queue = part('    if (existing)\n        return fail(87);', '#ifndef _M_IX86\n__declspec(dllexport) int WxeSocketPacket')
    read = part('// The event is held until', 'int WIN(GetQueuedCompletionStatus,')
    for first in ('    afd_close_port(h);', '    int afd = poll_afd(h);',
                  '        // A watch may be registered', '        if (result == 258) {'):
        begin = read.index('#ifndef _M_IX86\n' + first)
        read = read[:begin] + read[read.index('#endif\n', begin) + len('#endif\n'):]
    tail = source[source.index('int WIN(GetQueuedCompletionStatus,'):]
    (work / 'iocp_shared.h').write_text(
        common + 'static DispatchHandle new_port(DispatchHandle existing) {\n' + queue + read + tail)
    run(*cc, '-I', work, src / 'arm64/iocp.c', '-o', work / 'iocp.obj')
