# SPDX-License-Identifier: MIT
"""Compile PE32+ NT file queries directly against ARM64 ntdll services."""
from security_build import section

services = {"WxeListDirectory": 0x31a, "WxeQueryInformationFile": 0x10}


def build(work, src, cc, run):
    win = src / 'win32'
    directory = (win / 'directory64.c').read_text()
    files = (win / 'nt_files.h').read_text()
    objects = (win / 'nt_object.h').read_text()
    kernel = (src / 'arm64/kernel32.c').read_text()
    # ntdll cannot import kernel32. LastError lives in the thread's TEB
    # and these private services have the same signatures as their wrappers.
    teb = section(kernel, 'static unsigned char *current_teb(', 'EXPORT void SetLastError')
    directory = directory[:directory.index('#include "nt_files.h"')]
    directory = directory.replace('DISPATCH_IMPORT u32 GetLastError(void);',
                                  teb.replace('EXPORT DWORD', 'static u32').replace('DWORD', 'u32'))
    directory = directory.replace('if (pattern && pattern->length) {', '''if (pattern && pattern->length) {
        if ((pattern->length & 1) || pattern->length > pattern->capacity) return INVALID;''')
    # Completion ports live in kernel32. Don't claim a file was associated
    # with a port when no association was installed.
    setter = section(files, 'static u32 set_information(', 'DISPATCH_IMPORT int GetFileInformationByHandle')
    setter = setter.replace(section(setter, '    case 30: {', '    default:'), '')
    # A pipe has a granted access mask even though it has no disk position.
    # Reuse the shared FileAccessInformation encoder and native object query.
    query = (win / 'nt_file_query.h').read_text()
    case = 'case FILE_INTERNAL: case FILE_EA: case FILE_ACCESS:'
    if query.count(case) != 1:
        raise ValueError('Unexpected FileAccessInformation dispatch')
    query = query.replace(case, '''case FILE_ACCESS:
        if (GetFileType(file) == 3 && OBJECT_INFO(file, 4) == 7)
            return number_part(file, class, out, length, used);
        // Fall through for disk files.
    case FILE_INTERNAL: case FILE_EA:''')
    unit = work / 'nt_files.c'
    unit.write_text('\n'.join((
        directory,
        '#include "nt_status.h"',
        section(files, 'DISPATCH_IMPORT int SetFileInformationByHandle', 'uintptr_t CreateIoCompletionPort'),
        section(files, 'static u32 file_status(', 'static u32 query_attributes('),
        setter,
        files[files.index('DISPATCH_IMPORT int GetFileInformationByHandle'):],
        query,
        # Keep the PE32+ status codes for unsupported EAs and native pipes.
        section((win / 'nt_information.c').read_text(), '// Files here have no extended attributes.', '#endif'),
        '#include "child.h"',
        'typedef u16 Unit; typedef struct { u16 length, capacity; const u16 *buffer; } NtKeyString;',
        '#define copy __builtin_memcpy',
        section(objects, 'static unsigned text_result(', 'unsigned NT_API(NtQueryObject'),
        section((win / 'find.c').read_text(), 'static const u16 volume_device[]', 'u32 WIN(QueryDosDeviceW'),
        OBJECT_QUERY,
        DEVICE_CONTROL,
    )).replace('DISPATCH_IMPORT ', 'extern '))
    run(*cc, '-I', win, '-I', src / 'arm64', '-DSetEvent=WxeSetEvent',
        '-DSetFileInformationByHandle=WxeSetFileInformationByHandle',
        '-DGetFileInformationByHandle=WxeGetFileInformationByHandle',
        '-DGetFileInformationByHandleEx=WxeGetFileInformationByHandleEx',
        '-DQUERY_FILE=WxeQueryInformationFile', '-DOBJECT_INFO=WxeObjectInfo',
        '-DGetFileType=WxeGetFileType', '-DGetFinalPathNameByHandleW=WxeGetFinalPathNameByHandleW',
        '-DGetDiskFreeSpaceExW=WxeGetDiskFreeSpaceExW',
        '-DSetFilePointerEx=WxeSetFilePointerEx', unit, '-o', work / 'nt_files.obj')


# Keep private registry and UI handle tables in their owning DLLs. Object
# type, access and counts for native handles come from handles::object_info.
OBJECT_QUERY = r'''
extern uintptr_t WxeObjectInfo(uintptr_t, u32);
extern u32 WxeGetFinalPathNameByHandleW(uintptr_t, u16 *, u32, u32);
extern u32 WxeGetFileType(uintptr_t);

u32 WIN(NtQueryObject, 20)
NtQueryObject(uintptr_t h, u32 kind, void *out, u32 capacity, u32 *needed) {
    enum { BASIC, NAME, TYPE, TYPE_BYTES = 104, UNSUPPORTED = 0xc00000bbu };
    static const u16 *const names[] = {
        NULL, L"Process", L"Thread", L"Section", L"Mutant", L"Semaphore", L"Event", L"File"
    };
    if (kind > TYPE) return INVALID_CLASS;
    if (capacity && !out) return INVALID;
    // CreateProcess's primary thread handle owns a process handle.
    int first = FIRST(h);
    if (first) h = OWNER(h);
    u32 type = WxeObjectInfo(h, 4);
    if (!type) return file_status(GetLastError());
    if (first) {
        if (type != 1) return INVALID_HANDLE;
        type = 2;
    }
    if (type >= sizeof names / sizeof *names) return UNSUPPORTED;
    if (kind == TYPE) return text_result(out, capacity, needed, TYPE_BYTES, names[type]);
    if (kind == BASIC) {
        u32 info[14] = {0};
        if (needed) *needed = sizeof info;
        if (capacity != sizeof info) return MISMATCH;
        info[1] = WxeObjectInfo(h, 5);
        // Current process/thread pseudo handles have no slot to count.
        info[2] = info[3] = first || h >= UINTPTR_MAX - 1 ? 1 : WxeObjectInfo(h, 6);
        for (u32 n = 0; names[type][n]; ++n) info[10] += 2;
        info[10] += TYPE_BYTES + 2;
        copy(out, info, sizeof info);
        return 0;
    }
    if (type != 7 || WxeGetFileType(h) != 1) return UNSUPPORTED;
    // VOLUME_NAME_NONE supplies a leading backslash. Prefix the same NT
    // device as QueryDosDeviceW for WXE's single DOS drive.
    enum { PREFIX = sizeof volume_device / sizeof(u16) - 2, ROOM = 1024 };
    u16 path[PREFIX + ROOM];
    copy(path, volume_device, PREFIX * sizeof(u16));
    u32 n = WxeGetFinalPathNameByHandleW(h, path + PREFIX, ROOM, 4);
    if (!n) return file_status(GetLastError());
    if (n >= ROOM) return 0xc0000106u;
    return text_result(out, capacity, needed, sizeof(NtKeyString), path);
}
'''

# Use the same synchronous device path as kernel32!DeviceIoControl.
# There is no AFD completion queue in ARM64 ntdll.
DEVICE_CONTROL = r"""
extern int WxeDeviceIoControl(uintptr_t, u32, const void *, u32, void *, u32, u32 *, void *);
u32 WIN(NtDeviceIoControlFile, 40)
NtDeviceIoControlFile(uintptr_t file, uintptr_t event, void *apc, uintptr_t context,
                      uintptr_t *io, u32 code, const void *input, u32 length, void *out, u32 capacity) {
    if (!io) return INVALID;
    io[1] = 0;
    if (event || apc || context || code == 0x12024) return io[0] = 0xc00000bb;
    u32 done = 0;
    int ok = WxeDeviceIoControl(file, code, input, length, out, capacity, &done, NULL);
    u32 error = ok ? 0 : GetLastError();
    io[1] = done;
    switch (error) {
    case 0: return io[0] = 0;
    case 1: return io[0] = 0xc0000010;
    case 122: return io[0] = 0xc0000023;
    case 234: return io[0] = 0x80000005;
    case 4390: return io[0] = 0xc0000275;
    case 4392: return io[0] = 0xc0000278;
    default: return io[0] = file_status(error);
    }
}
"""
