# SPDX-License-Identifier: MIT
"""Compile PE32+ file helpers directly into ARM64 kernel32, not via a second DLL."""


def build(work, src, cc, run):
    def part(unit, first, after):
        # Use complete definitions, omitting the adjacent CRT, shell and
        # PE32-only dispatchers in these shared units. Fail on source drift.
        text = (src / (unit + '.c')).read_text()
        start = text.index(first)
        return text[start:text.index(after, start)]

    find = 'win32/find'
    shared = [
        part('profile', 'static unsigned directory_path(', 'EXPORT unsigned GetSystemWow64DirectoryW'),
        part(find, 'typedef struct { u32 fields[11]; u16 name', 'int WIN(PathFileExistsW,'),
        part(find, 'typedef struct {\n    u16 directory[PATH_CAP]', '#ifdef _M_IX86\nint WIN(CopyFileA,'),
        part(find, 'int WIN(CopyFileW,', '#ifndef _M_IX86\n// Return a pointer'),
        part(find, 'int WIN(MoveFileExA,', '#ifdef _M_IX86\nint WIN(MoveFileA,'),
        part(find, '// WXE currently exposes rename', 'DISPATCH_IMPORT int *_errno'),
        part('win32/clr_runtime', 'static int widen(const char *name, u16 out[260])',
             '__declspec(dllexport) int HeapValidate'),
        part('win32/legacy_kernel', 'static u32 narrow_path(', 'u32 WIN(GetFullPathNameA,'),
        part('win32/legacy_kernel', 'u32 WIN(GetCurrentDirectoryA,', 'int WIN(SetEnvironmentVariableA,'),
        part('win32/attributes_ansi', 'int WIN(GetFileAttributesExA,', 'int __stdcall WaitNamedPipeW'),
        part('win32/paths_ansi', 'u32 WIN(GetLongPathNameA,', 'int WIN(PathRemoveFileSpecA,'),
    ]
    # Keep directory enumeration in ntdll and route the other classes to
    # the existing raw file information service.
    directory = (src / 'win32/directory64.c').read_text()
    shared.append(directory[directory.index('// The same lists'):])
    (work / 'extra_files_shared.h').write_text('\n'.join(shared))
    run(*cc, '-I', work, src / 'arm64/extra_files.c', '-o', work / 'extra_files.obj')
