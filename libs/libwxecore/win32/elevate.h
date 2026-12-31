// SPDX-License-Identifier: MIT
// Starting a program with the rights of an administrator: "runas", and any
// program that ShellExecute opens and that asks for them itself. The kernel
// puts the question on the screen and starts exactly that file with the
// account of approved installations. This process gets a handle that waits.
// Included by children.c.
#pragma once
#ifdef _M_IX86
// The upper half of the answer is the handle of the started process.
#define WxeElevate(op, packet, mode) wxe_call_wide(0x341, op, (uintptr_t)(packet), mode, 0)
#else
DISPATCH_IMPORT uint64_t WxeElevate(u32 op, const void *packet, u32 mode);
#endif
DISPATCH_IMPORT void __stdcall Sleep(u32);
u32 __stdcall GetFullPathNameA(const char *, u32, char *, char **);
enum { NEEDS_ADMINISTRATOR = 740 };

// Nobody is asked by a process that has these rights already. Like "open" for
// anybody else, this returns when the program has started or nobody agreed.
static int ask_administrator(const void *file, const void *tail, const void *dir, int wide, u32 show) {
    uint64_t packet[3] = {(uintptr_t)file, (uintptr_t)tail, dir && unit(dir, 0, wide) ? (uintptr_t)dir : 0};
    SetLastError(0);
    u32 state = (u32)WxeElevate(1, packet, (u32)!!wide | 512 | (show & 15) << 10);
    while (state == 1) {
        Sleep(100);
        state = (u32)WxeElevate(2, NULL, 0);
    }
    return state == 2;
}
static int elevate(ShellInfo *info, const void *file, const void *tail, const void *dir, int wide) {
    Result child;
#ifdef _M_IX86
    u16 system[512];
    file = redirect_system(file, wide, system, 512);
#endif
    if (!ask_administrator(file, tail, dir, wide, (u32)info->show) ||
        !launch(file, tail, NULL, dir, NULL, NULL, &child, wide, BY_ADMINISTRATOR, NULL, NULL, 0)) {
        u32 error = GetLastError();
        return shell_error(info, error, error == 2 ? 2 : 5);
    }
    dispatch_close(child.thread);
    if (info->mask & 0x40) info->process = child.process;
    else dispatch_close(child.process);
    info->instance = 33;
    return 1;
}
static int ends(const void *name, u32 length, int wide, const char *kind) {
    return length > 4 && shell_equal(name, length - 4, wide, kind);
}
// "runas" on a program, by its path or as the name of one of the system, on a
// batch file or on a package.
static int run_as(ShellInfo *info, const void *file, const void *dir, int wide) {
    u16 name[512];
    u32 length = 0;
    for (; length < 511 && unit(file, length, wide); ++length)
        if (wide) name[length] = (u16)unit(file, length, 1);
        else ((char *)name)[length] = (char)unit(file, length, 0);
    if (length == 511) return shell_error(info, 206, 3);
    if (wide) name[length] = 0;
    else ((char *)name)[length] = 0;
    find_image(name, wide);
    for (length = 0; unit(name, length, wide);) ++length;
    if (ends(name, length, wide, ".exe") || ends(name, length, wide, ".com"))
        return elevate(info, name, info->parameters, dir, wide);
    const int package = ends(name, length, wide, ".msi");
    if (!package && !batch_file(name, wide)) return shell_error(info, 1155, 31);
    // The new process starts in another folder, so only a whole path counts. A
    // relative one begins in the folder of the call.
    u16 full[512];
    const u32 first = unit(name, 0, wide);
    if (dir && unit(dir, 0, wide) && first != '\\' && first != '/' && unit(name, 1, wide) != ':') {
        u32 n = 0;
        for (; unit(dir, n, wide) && n < 510; ++n)
            if (wide) full[n] = (u16)unit(dir, n, 1);
            else ((char *)full)[n] = (char)unit(dir, n, 0);
        if (n + length + 2 > 512) return shell_error(info, 206, 3);
        if (wide) full[n] = '\\';
        else ((char *)full)[n] = '\\';
        for (u32 i = 0; i <= length; ++i)
            if (wide) full[n + 1 + i] = name[i];
            else ((char *)full)[n + 1 + i] = ((char *)name)[i];
        for (u32 i = 0; i < 512; ++i) name[i] = full[i];
    }
    u32 size = wide ? GetFullPathNameW(name, 512, full, NULL) : GetFullPathNameA((char *)name, 512, (char *)full, NULL);
    if (!size || size >= 512) return shell_error(info, 2, 2);
    const u32 attributes = wide ? GetFileAttributesW(full) : GetFileAttributesA((char *)full);
    if (attributes == UINT32_MAX || attributes & 16) return shell_error(info, 2, 2);
    uint8_t *line = batch_line(full, info->parameters, wide);
    if (!line) return shell_error(info, 8, 8);
    // /c ""file" arguments" for cmd.exe, /i "file" arguments for a package
    if (package) {
        const u32 width = wide ? 2 : 1;
        line[width] = 'i';
        u32 n = 4;
        for (; unit(line, n, wide); ++n)
            for (u32 b = 0; b < width; ++b) line[(n - 1) * width + b] = line[n * width + b];
        for (u32 b = 0; b < width; ++b) line[(n - 2) * width + b] = 0;
    }
    const void *app = package ? wide ? (const void *)L"C:\\Windows\\SysWOW64\\msiexec.exe" : "C:\\Windows\\SysWOW64\\msiexec.exe"
                              : wide ? (const void *)L"C:\\Windows\\System32\\cmd.exe" : "C:\\Windows\\System32\\cmd.exe";
    int ok = elevate(info, app, line, dir, wide);
    u32 error = GetLastError();
    HeapFree(GetProcessHeap(), 0, line);
    SetLastError(error);
    return ok;
}
