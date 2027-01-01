// SPDX-License-Identifier: MIT
// Functions that Windows still has for programs written for its 16-bit
// versions: files by _lopen, WinExec and a few more. PE32 programs
// get theirs from legacy_kernel.c. OpenFile is in open_file.c.
#include "dispatcher.h"
#include <stddef.h>
#define EXPORT __declspec(dllexport)
uintptr_t CreateFileA(const char *, u32, u32, const void *, u32, u32, uintptr_t);
int ReadFile(uintptr_t, void *, u32, u32 *, void *);
int WriteFile(uintptr_t, const void *, u32, u32 *, void *);
int SetEndOfFile(uintptr_t);
u32 SetFilePointer(uintptr_t, int, int *, u32);
int CloseHandle(uintptr_t);
u32 GetLastError(void);
int GetVolumeInformationW(const u16 *, u16 *, u32, u32 *, u32 *, u32 *, u16 *, u32);
u32 GetFileType(uintptr_t);
u32 GetFinalPathNameByHandleW(uintptr_t, u16 *, u32, u32);
int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int IsBadReadPtr(const void *, size_t);
int CreateProcessA(const char *, char *, void *, void *, int, u32, void *, const char *, void *, void *);

enum { FILE_ERROR = -1, READ = 0x80000000u, WRITE = 0x40000000u, OPEN_EXISTING = 3, CREATE_ALWAYS = 2 };
// The access and share modes that the lower bits of a style select
static const u32 access_of[4] = {READ, WRITE, READ | WRITE, 0}, share_of[8] = {3, 0, 1, 2, 3, 3, 3, 3};

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

#include "file_id64.h"

// ---- Files. Their handles are numbers of 32 bits, which all of WXE's are.
static int opened(uintptr_t file) { return file == UINTPTR_MAX ? FILE_ERROR : (int)file; }
static uintptr_t handle(int file) { return (uintptr_t)(intptr_t)file; }

EXPORT int _lopen(const char *path, int mode) {
    if (!path || (mode & 3) == 3) return fail(87) - 1;
    return opened(CreateFileA(path, access_of[mode & 3], share_of[mode >> 4 & 7], NULL, OPEN_EXISTING, 0x80, 0));
}
EXPORT int _lcreat(const char *path, int attributes) {
    if (!path) return fail(87) - 1;
    const u32 kept = (u32)attributes & 7;
    return opened(CreateFileA(path, READ | WRITE, 3, NULL, CREATE_ALWAYS, kept ? kept : 0x80, 0));
}
EXPORT long _hread(int file, void *data, long bytes) {
    u32 done = 0;
    return ReadFile(handle(file), data, (u32)bytes, &done, NULL) ? (long)done : FILE_ERROR;
}
EXPORT u32 _lread(int file, void *data, u32 bytes) { return (u32)_hread(file, data, (long)bytes); }
EXPORT long _hwrite(int file, const char *data, long bytes) {
    u32 done = 0;
    if (!bytes) return SetEndOfFile(handle(file)) ? 0 : FILE_ERROR;
    return WriteFile(handle(file), data, (u32)bytes, &done, NULL) ? (long)done : FILE_ERROR;
}
EXPORT u32 _lwrite(int file, const char *data, u32 bytes) { return (u32)_hwrite(file, data, (long)bytes); }
EXPORT int _llseek(int file, int offset, int origin) {
    return (int)SetFilePointer(handle(file), offset, NULL, (u32)origin);
}
EXPORT int _lclose(int file) { return CloseHandle(handle(file)) ? 0 : FILE_ERROR; }

// ---- Volumes, programs and memory
EXPORT int GetVolumeInformationA(const char *root, char *name, u32 room, u32 *serial, u32 *longest, u32 *flags,
                                 char *system, u32 system_room) {
    u16 path[260], label[261], kind[261];
    if (root && !MultiByteToWideChar(0, 0, root, -1, path, 260)) return fail(123); // ERROR_INVALID_NAME
    if (!GetVolumeInformationW(root ? path : NULL, label, 261, serial, longest, flags, kind, 261)) return 0;
    if (name && !WideCharToMultiByte(0, 0, label, -1, name, (int)room, NULL, NULL)) return fail(234);
    if (system && !WideCharToMultiByte(0, 0, kind, -1, system, (int)system_room, NULL, NULL)) return fail(234);
    return 1;
}
// The volume that holds an open file or folder
EXPORT int GetVolumeInformationByHandleW(uintptr_t file, u16 *name, u32 room, u32 *serial, u32 *longest, u32 *flags,
                                         u16 *system, u32 system_room) {
    u16 path[1024], root[] = L"?:\\";
    const u32 type = GetFileType(file);
    if (type != 1) return type || !GetLastError() ? fail(1) : 0; // ERROR_INVALID_FUNCTION for pipes and consoles
    const u32 n = GetFinalPathNameByHandleW(file, path, 1024, 0);
    if (!n) return 0;
    if (n >= 1024 || n < 6 || path[5] != ':') return fail(1);
    root[0] = path[4]; // \\?\C:\...
    return GetVolumeInformationW(root, name, room, serial, longest, flags, system, system_room);
}
EXPORT u32 WinExec(const char *line, u32 show) {
    struct { u32 size; void *text[3]; u32 numbers[7], flags; u16 show, more; void *rest[4]; } start = {0};
    struct { uintptr_t process, thread; u32 ids[2]; } made;
    _Static_assert(sizeof start == 104 && offsetof(__typeof__(start), show) == 64, "STARTUPINFO");
    char text[1024];
    u32 n = 0;
    while (line && n < sizeof text && (text[n] = line[n])) ++n;
    if (!n || n == sizeof text) return 2; // ERROR_FILE_NOT_FOUND
    start.size = sizeof start;
    start.flags = 1; // STARTF_USESHOWWINDOW
    start.show = (u16)show;
    if (!CreateProcessA(NULL, text, NULL, NULL, 0, 0, NULL, NULL, &start, &made)) {
        const u32 error = GetLastError();
        return error && error < 32 ? error : 0;
    }
    CloseHandle(made.thread);
    CloseHandle(made.process);
    return 33; // anything above 31 is success
}
EXPORT int FreeResource(uintptr_t data) { return (void)data, 0; } // resources stay with their module
EXPORT int IsBadCodePtr(const void *code) { return IsBadReadPtr(code, 1); }
