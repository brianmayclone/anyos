# SPDX-License-Identifier: MIT
"""Share PE32+ command parsing, standard stream selection and pipe handling."""
from security_build import section


def build(work, src, cc, run):
    child = (src / 'win32/children.c').read_text()
    pipes = (src / 'win32/pipes.c').read_text()
    # Leave out the x86 job, debugging, protection and extended startup paths.
    # Their flag bits stay outside allowed, so spawn rejects those requests.
    spawn = section(child, 'static int spawn(', '#ifdef _M_IX86\n// A 32-bit program')
    import re
    spawn = re.sub(r'#ifdef _WIN64\n.*?#endif\n', '', spawn, flags=re.S)
    code = [
        section(pipes, 'typedef struct {', 'int __stdcall PostQueued'),
        section(pipes, 'int WIN(CreatePipe,', '#ifdef _M_IX86\n// ReadFile'),
        section(child, 'DISPATCH_IMPORT uintptr_t __stdcall CreateFileW', 'enum { COUNT'),
        section(child, 'static u32 unit(', '#ifdef _WIN64\nu32 ResumeThread'),
        section(child, 'static int launch(', 'static u32 priority_class('),
        section(child, 'enum {\n    NORMAL_CLASS', '#ifdef _WIN64\nstatic int protectable'),
        section(child, 'DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap', 'static int spawn('),
        spawn,
    ]
    entry = section(child, 'int WIN(CreateProcessW,', '#ifdef _M_IX86\n// The window state')
    (work / 'spawn_entry.h').write_text(entry.replace('return spawn(', 'return create(')
                                       .replace(', NULL);', ');'))
    (work / 'spawn_shared.h').write_text('\n'.join(code))
    run(*cc, '-I', work, src / 'arm64/spawn.c', '-o', work / 'spawn.obj')
