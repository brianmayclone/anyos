# SPDX-License-Identifier: MIT
"""Share PE32+ command parsing, standard stream selection and pipe handling."""
from security_build import section


def build(work, src, cc, run):
    # ARM64 keeps native process handles, so only share the job table and
    # accessors that do not depend on the x64 Child cache.
    jobs = (src / 'win32/jobs.h').read_text()
    (work / 'job_shared.h').write_text('\n'.join((
        section(jobs, 'enum { JOB_COUNT', 'DISPATCH_IMPORT uint64_t WxeRestrict'),
        section(jobs, 'static Job jobs', 'DISPATCH_IMPORT int WxeTerminateChild'),
        section(jobs, 'static Job *job_lookup', 'static int enforce('),
        section(jobs, 'static uintptr_t job_again', 'int WIN(SetInformationJobObject'),
        section(jobs, 'static int terminate_members', '    poll_jobs(0);') + '    return 1; }',
    )))
    child = (src / 'win32/children.c').read_text()
    pipes = (src / 'win32/pipes.c').read_text()
    # Winsock handles live in the current process. The provider can check
    # their generation, but a child cannot inherit them as descriptors.
    pipes = pipes.replace('int token = wxe_token_flags(h, 0, 0);', """
    if ((h >> 24) == 0x4e) {
        if (!SetFileCompletionNotificationModes(h, 0)) return 0;
        *flags = 0;
        return 1;
    }
    int token = wxe_token_flags(h, 0, 0);""").replace(
        'if (wxe_token_flags(h, 1, flags) >= 0) return 1;', """
    if ((h >> 24) == 0x4e) {
        if (!SetFileCompletionNotificationModes(h, 0)) return 0;
        if (flags & 1) { SetLastError(50); return 0; }
        return 1;
    }
    if (wxe_token_flags(h, 1, flags) >= 0) return 1;""")
    # Use the shared list ABI, validation and handle-list implementation.
    # Other policies require matching loader support. Keep the shared
    # unsupported-key rejection rather than accepting unenforced requests.
    attrs = section(child, 'enum { STARTUP_MAGIC', 'static int launch(')
    attrs = attrs.replace(section(attrs, 'DISPATCH_IMPORT uint64_t WxeRestrict', 'static int used('), '')
    attrs = attrs.replace(section(attrs, '    if (key == 0x20007)', '    if (key != 0x20002)'), '')
    attrs = attrs[:attrs.rindex('#endif')]
    spawn = section(child, 'static int spawn(', '#ifdef _M_IX86\n// A 32-bit program')
    # Preserve STARTUPINFOEX validation without enabling x64-only debugging
    # or protected-process flags.
    extended = section(spawn, '    if (flags & 0x80000)', '#endif')
    import re
    spawn = re.sub(r'#ifdef _WIN64\n.*?#endif\n', '', spawn, flags=re.S)
    marker = '    const StartupAttributes *attributes = NULL;\n'
    if spawn.count(marker) != 1:
        raise ValueError('Unexpected CreateProcess startup layout')
    spawn = spawn.replace(marker, marker + '    allowed |= 0x80000;\n' + extended)
    code = [
        section(pipes, 'typedef struct {', 'int __stdcall PostQueued'),
        section(pipes, 'int WIN(CreatePipe,', '#ifdef _M_IX86\n// ReadFile'),
        section(child, 'DISPATCH_IMPORT uintptr_t __stdcall CreateFileW', 'enum { COUNT'),
        section(child, 'static u32 unit(', '#ifdef _WIN64\nu32 ResumeThread'),
        attrs,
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
