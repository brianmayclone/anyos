// SPDX-License-Identifier: MIT
// Starting a program with the rights of an administrator: "runas", and any
// program that ShellExecute opens and that asks for them itself. The kernel
// puts the question on the screen and starts exactly that file with the
// account of approved installations. This process gets a handle that waits.
// Included by children.c.
#pragma once
#ifdef _M_IX86
#define WxeElevate(op, packet, mode) wxe_call(0x341, op, (u32)(uintptr_t)(packet), mode, 0)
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
    // The new process starts in another folder, so only a whole path counts.
    u16 full[512];
    u32 size = wide ? GetFullPathNameW(name, 512, full, NULL) : GetFullPathNameA((char *)name, sizeof full, (char *)full, NULL);
    if (!size || size >= 512) return shell_error(info, 2, 2);
    uint8_t *line = batch_line(full, info->parameters, wide);
    if (!line) return shell_error(info, 8, 8);
    // /c ""file" arguments" for cmd.exe, /i "file" for a package
    if (package) {
        const u32 width = wide ? 2 : 1;
        line[width] = 'i';
        for (u32 i = 0; i < size + 2; ++i)
            for (u32 b = 0; b < width; ++b) line[(3 + i) * width + b] = line[(4 + i) * width + b];
        for (u32 b = 0; b < width; ++b) line[(size + 5) * width + b] = 0;
    }
    const void *app = package ? wide ? (const void *)L"C:\\Windows\\SysWOW64\\msiexec.exe" : "C:\\Windows\\SysWOW64\\msiexec.exe"
                              : wide ? (const void *)L"C:\\Windows\\System32\\cmd.exe" : "C:\\Windows\\System32\\cmd.exe";
    int ok = elevate(info, app, line, dir, wide);
    u32 error = GetLastError();
    HeapFree(GetProcessHeap(), 0, line);
    SetLastError(error);
    return ok;
}
