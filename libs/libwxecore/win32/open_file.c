// SPDX-License-Identifier: MIT
// OpenFile, from the 16-bit versions of Windows. Packed programs and old sound
// libraries still name it among their imports.
#include "dispatcher.h"
#define IMPORT DISPATCH_IMPORT
IMPORT uintptr_t __stdcall CreateFileA(const char *, u32, u32, const void *, u32, u32, uintptr_t);
IMPORT int __stdcall CloseHandle(uintptr_t);
IMPORT int __stdcall DeleteFileA(const char *);
IMPORT int __stdcall GetFileTime(uintptr_t, void *, void *, uint64_t *);
IMPORT u32 __stdcall GetLastError(void);
IMPORT u32 __stdcall SearchPathA(const char *, const char *, const char *, u32, char *, char **);
IMPORT u32 __stdcall GetFullPathNameA(const char *, u32, char *, char **);
extern void *memcpy(void *, const void *, size_t);

enum { READ = 0x80000000u, WRITE = 0x40000000u, OPEN_EXISTING = 3, CREATE_ALWAYS = 2 };
// The access and share modes that the lower bits of a style select
static const u32 access_of[4] = {READ, WRITE, READ | WRITE, 0}, share_of[8] = {3, 0, 1, 2, 3, 3, 3, 3};

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

typedef struct { uint8_t bytes, fixed; u16 error, reserved[2]; char path[128]; } OpenedFile; // OFSTRUCT
_Static_assert(sizeof(OpenedFile) == 136, "OFSTRUCT");
enum { OF_PARSE = 0x100, OF_DELETE = 0x200, OF_VERIFY = 0x400, OF_CREATE = 0x1000, OF_EXIST = 0x4000, OF_REOPEN = 0x8000 };

// OF_PROMPT and OF_CANCEL have no effect since Windows 95. A file is found
// like a program: beside it, in the current and the system directories.
int WIN(OpenFile, 12) OpenFile(const char *name, OpenedFile *out, u32 style) {
    OpenedFile found = {.bytes = sizeof found, .fixed = 1};
    if (!out || (!name && !(style & OF_REOPEN))) return fail(87) - 1;
    if (style & OF_REOPEN) __builtin_memcpy(found.path, out->path, sizeof found.path);
    else {
        const int full = style & (OF_PARSE | OF_CREATE);
        u32 n = full ? GetFullPathNameA(name, sizeof found.path, found.path, NULL)
                     : SearchPathA(NULL, name, NULL, sizeof found.path, found.path, NULL);
        u32 error = n >= sizeof found.path ? 206 /* ERROR_FILENAME_EXCED_RANGE */ : n ? 0 : GetLastError();
        if (error) {
            found.path[0] = 0;
            found.error = (u16)error;
            *out = found;
            return fail(error) - 1;
        }
    }
    found.path[sizeof found.path - 1] = 0;
    uint64_t time = 0;
    uintptr_t file = 0;
    int done = 1;
    if (style & OF_PARSE) *out = found;
    if (style & OF_PARSE) return 0;
    if (style & OF_DELETE) done = DeleteFileA(found.path);
    else {
        file = style & OF_CREATE
                   ? CreateFileA(found.path, READ | WRITE, share_of[style >> 4 & 7], NULL, CREATE_ALWAYS, 0x80, 0)
                   : CreateFileA(found.path, access_of[style & 3], share_of[style >> 4 & 7], NULL, OPEN_EXISTING, 0x80, 0);
        done = file != UINTPTR_MAX;
    }
    if (done && file && GetFileTime(file, NULL, NULL, &time)) {
        // The time of the last change stands in the reserved fields.
        const u16 now[2] = {(u16)(time >> 24), (u16)(time >> 40)};
        if (style & OF_VERIFY && (now[0] != out->reserved[0] || now[1] != out->reserved[1])) {
            CloseHandle(file);
            return fail(2) - 1;
        }
        found.reserved[0] = now[0];
        found.reserved[1] = now[1];
    }
    if (!done) found.error = (u16)GetLastError();
    *out = found;
    if (!done) return fail(found.error) - 1;
    if (style & OF_EXIST && file) {
        CloseHandle(file);
        return 1; // it existed, the handle is of no use any more
    }
    return file ? (int)file : 1;
}
