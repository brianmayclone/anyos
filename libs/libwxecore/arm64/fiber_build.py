# SPDX-License-Identifier: MIT
"""Use the common fiber lifecycle with ARM64 stack frames and per-fiber FLS."""


def build(work, src, cc, run):
    common = (src / 'win32/fibers.c').read_text()
    layout = common[common.index('DISPATCH_IMPORT void *malloc'):common.index('#ifdef _M_IX86\n#define TEB')]
    body = common[common.index('static void enter(void)'):]
    first = body.index('    uintptr_t *top =')
    after = body.index('    *f = (Fiber)', first)
    body = body[:first] + '''    // VirtualAlloc returns zeroed pages. Slot 11 holds LR.
    uintptr_t *top = (uintptr_t *)(stack + size) - SAVED;
    top[0] = (uintptr_t)enter;
    top[11] = (uintptr_t)first_entry;
''' + body[after:]
    # A stack created by CreateFiber has no host-thread stack owner to
    # reclaim it after conversion. Reject it before losing the TEB pointer.
    body = body.replace('    TEB(Fiber *, FIBER_DATA) = NULL;',
                        '    if (f->memory) { SetLastError(50); return 0; }\n'
                        '    TEB(Fiber *, FIBER_DATA) = NULL;')
    body = body.replace('    if (f->memory) VirtualFree', '    release_values(f);\n    if (f->memory) VirtualFree')
    (work / 'fiber_shared.h').write_text(layout + '#include "fiber_arm.h"\n' + body)
    run(*cc, '-I', work, '-I', src / 'arm64', src / 'arm64/fiber.c', '-o', work / 'fiber.obj')
