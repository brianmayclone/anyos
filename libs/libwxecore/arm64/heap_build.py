# SPDX-License-Identifier: MIT
"""Use the shared private heap's region allocator for ARM64 data and code."""


def prepare(work, src):
    source = (src / 'win32/private_heap.h').read_text()

    def replace_section(first, after, replacement=''):
        nonlocal source
        start = source.index(first)
        end = source.index(after, start)
        source = source[:start] + replacement + source[end:]

    def replace_one(before, after):
        nonlocal source
        if source.count(before) != 1:
            raise ValueError(f'Unexpected private_heap.h layout near {before!r}')
        source = source.replace(before, after)

    # The recursive kernel32 gate in heap.h also synchronizes HeapLock.
    replace_section('static u32 heaps_busy;', 'static PrivateHeap **find_heap')
    replace_section('#ifdef _M_IX86', '// The heap list is locked')
    # A private allocation must not be visible as an ordinary process block.
    # Both kinds of heap therefore use the region list. Only code heaps ask
    # VirtualAlloc for executable pages (still subject to process policy).
    replace_one('u32 flags;', 'u32 flags, locks;')
    replace_one('0x3000, 0x40); // PAGE_EXECUTE_READWRITE',
                            '0x3000, h->flags & ENABLE_EXECUTE ? 0x40 : 4);')
    replace_section('    if (h->flags & ENABLE_EXECUTE)', '\n}',
                    '    ((Chunk *)b - 1)->taken = 0;')
    replace_section('    if (!(h->flags & ENABLE_EXECUTE))', '    HeapBlock *b = code_alloc')
    replace_section('#ifndef _M_IX86', '    // Backing storage')
    replace_section('#ifndef _M_IX86', '    lock_heaps();')
    replace_one('calloc(1, sizeof *h)', 'VirtualAlloc(NULL, sizeof *h, 0x3000, 4)')
    replace_one('    if (h)\n        *link = h->next;',
                            '    if (h && h->locks) { unlock_heaps(); SetLastError(170); return 0; }\n'
                            '    if (h) *link = h->next;')
    replace_section('    for (unsigned i = 0; i < 64 &&', '    return 1;',
                    '    VirtualFree(h, 0, 0x8000);\n')
    (work / 'private_native.h').write_text(source)
