// SPDX-License-Identifier: MIT
// MoveFileExW for both widths. The kernel moves files at once. With
// MOVEFILE_DELAY_UNTIL_REBOOT the order goes to the registry instead, and
// services.exe carries it out at the next start of the system
// (pending_moves.c). Only an administrator can write there, as on Windows.
#include "dispatcher.h"
#include "pending_moves.h"

enum { REPLACE = 1, DELAY = 4, WRITE_THROUGH = 8, PATH_UNITS = 1024, ENTRY_UNITS = 2 * PATH_UNITS + 16 };
#define MACHINE ((uintptr_t)0x80000002u)

DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT uintptr_t __stdcall CreateMutexW(void *, int, const u16 *);
DISPATCH_IMPORT int __stdcall ReleaseMutex(uintptr_t);
DISPATCH_IMPORT long __stdcall RegCreateKeyExW(uintptr_t, const u16 *, u32, u16 *, u32, u32, void *, uintptr_t *, u32 *);
DISPATCH_IMPORT long __stdcall RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
DISPATCH_IMPORT long __stdcall RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);
DISPATCH_IMPORT long __stdcall RegCloseKey(uintptr_t);
DISPATCH_IMPORT int __stdcall CopyFileW(const u16 *, const u16 *, int);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);

#ifdef _M_IX86
static int move_now(const u16 *from, const u16 *to, u32 flags) {
    return (int)wxe_call(0x2a8, U(from), U(to), flags, 0);
}
#else
DISPATCH_IMPORT int WxeMoveFile(const u16 *, const u16 *, u32);
#define move_now WxeMoveFile
#endif

// Writes the full path as `\??\C:\...` with its end. Returns the units, or 0
// if the path is not on drive C.
static u32 full_name(const u16 *path, u16 *out) {
    u16 *name = out + 4;
    u32 n = GetFullPathNameW(path, PATH_UNITS, name, NULL);
    if (!n || n >= PATH_UNITS) return 0;
    if (name[0] == '\\' && name[1] == '\\' && name[2] == '?' && name[3] == '\\') {
        for (u32 i = 0; i <= n; ++i) out[i] = name[i];
        n -= 4;
    }
    out[0] = '\\', out[1] = '?', out[2] = '?', out[3] = '\\';
    while (n > 3 && name[n - 1] == '\\') name[--n] = 0;
#ifdef _M_IX86
    // The start of the system has 64 bits and does not know this alias.
    static const char alias[] = "c:\\windows\\sysnative";
    u32 same = 0;
    while (alias[same] && (name[same] >= 'A' && name[same] <= 'Z' ? name[same] | 0x20 : name[same]) == alias[same])
        ++same;
    if (!alias[same] && (!name[same] || name[same] == '\\')) {
        static const char target[] = "System32";
        for (u32 i = 0; target[i]; ++i) name[11 + i] = (u16)target[i];
        for (u32 i = same; i <= n; ++i) name[i - 1] = name[i];
        --n;
    }
#endif
    return pending_name(out) ? n + 5 : 0;
}

// Appends one entry. The caller holds the lock.
static u32 append(uintptr_t key, const u16 *entry, u32 units) {
    u32 type = 0, bytes = 0, error = (u32)RegQueryValueExW(key, PENDING_VALUE, NULL, &type, NULL, &bytes);
    if (error == 2) bytes = 0;
    else if (error) return error;
    if (bytes > PENDING_LIMIT) return 1450; // ERROR_NO_SYSTEM_RESOURCES
    uintptr_t heap = GetProcessHeap();
    u16 *list = HeapAlloc(heap, 0, bytes + (units + 2) * 2);
    if (!list) return 8;
    if (bytes) error = (u32)RegQueryValueExW(key, PENDING_VALUE, NULL, &type, list, &bytes);
    else error = 0;
    if (!error) {
        // Something else in this place is no list, and nobody could read it.
        u32 at = bytes && type == 7 ? pending_length(list, bytes / 2) : 0;
        for (u32 i = 0; i < units; ++i) list[at + i] = entry[i];
        list[at + units] = 0;
        bytes = (at + units + 1) * 2;
        error = bytes > PENDING_LIMIT ? 1450 : (u32)RegSetValueExW(key, PENDING_VALUE, 0, 7, list, bytes);
    }
    HeapFree(heap, 0, list);
    return error;
}

static u32 delay(const u16 *from, const u16 *to, u32 flags) {
    // MOVEFILE_COPY_ALLOWED does not go together with a delay.
    if (!from || flags & ~(u32)(REPLACE | DELAY | WRITE_THROUGH)) return 87;
    if (GetFileAttributesW(from) == ~0u) return GetLastError();
    uintptr_t heap = GetProcessHeap(), key = 0;
    u16 *entry = HeapAlloc(heap, 0, ENTRY_UNITS * 2);
    if (!entry) return 8;
    u32 error = 0, units = full_name(from, entry);
    if (!units) error = 5;
    else if (!to) entry[units++] = 0;
    else {
        if (flags & REPLACE) entry[units++] = '!';
        u32 n = full_name(to, entry + units);
        if (n) units += n;
        else error = 5;
    }
    if (!error) error = (u32)RegCreateKeyExW(MACHINE, PENDING_KEY, 0, NULL, 0, 3, NULL, &key, NULL);
    if (!error) {
        uintptr_t lock = CreateMutexW(NULL, 0, PENDING_LOCK);
        u32 got = lock ? dispatch_wait(lock, 10000) : ~0u;
        if (got == 0 || got == 0x80) { // WAIT_ABANDONED: a value is written as a whole
            error = append(key, entry, units);
            ReleaseMutex(lock);
        } else error = lock ? 1460 : GetLastError(); // ERROR_TIMEOUT
        if (lock) dispatch_close(lock);
        RegCloseKey(key);
    }
    HeapFree(heap, 0, entry);
    return error;
}

int WIN(MoveFileExW, 12) MoveFileExW(const u16 *from, const u16 *to, u32 flags) {
    if (!(flags & DELAY)) {
        const int moved = move_now(from, to, flags);
        if (moved != 2) return moved;
        // A file of the user becomes one of the approved installation. The
        // move has worked when the copy is there, as between two drives. Copying
        // over an old file would keep its owner, so that one goes first, and
        // nobody can put another in its place unnoticed.
        if ((flags & REPLACE) && !DeleteFileW(to) && GetLastError() != 2) return 0;
        if (!CopyFileW(from, to, 1)) return 0;
        DeleteFileW(from);
        return 1;
    }
    u32 error = delay(from, to, flags);
    if (error) SetLastError(error);
    return !error;
}
