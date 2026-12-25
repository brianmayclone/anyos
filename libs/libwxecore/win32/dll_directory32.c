// SPDX-License-Identifier: MIT
// SetDllDirectory of PE32 programs. Its directory is searched after the one of
// the program and before the system. PE32+ keeps it in loader_lock.h.
#include "dll_directory32.h"
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
void __stdcall AcquireSRWLockExclusive(void *);
void __stdcall ReleaseSRWLockExclusive(void *);

enum { UNITS = 512 };
static void *lock;
static u16 directory[UNITS];
static u32 length;

int WIN(SetDllDirectoryW, 4) SetDllDirectoryW(const u16 *name) {
    u16 path[UNITS];
    u32 n = 0;
    if (name && *name) {
        n = GetFullPathNameW(name, UNITS, path, NULL);
        if (!n || n >= UNITS) {
            SetLastError(n ? 206 : 87);
            return 0;
        }
    }
    AcquireSRWLockExclusive(&lock);
    for (u32 i = 0; i < n; ++i) directory[i] = path[i];
    length = n;
    ReleaseSRWLockExclusive(&lock);
    return 1;
}
int WIN(SetDllDirectoryA, 4) SetDllDirectoryA(const char *name) {
    u16 path[UNITS];
    if (!name || !*name) return SetDllDirectoryW(NULL);
    return MultiByteToWideChar(0, 0, name, -1, path, UNITS) ? SetDllDirectoryW(path) : 0;
}
u32 WIN(GetDllDirectoryW, 8) GetDllDirectoryW(u32 cap, u16 *out) {
    AcquireSRWLockExclusive(&lock);
    u32 n = length;
    if (out && cap > n) {
        for (u32 i = 0; i < n; ++i) out[i] = directory[i];
        out[n] = 0;
    } else {
        ++n; // the space it needs
    }
    ReleaseSRWLockExclusive(&lock);
    SetLastError(0);
    return n;
}
u32 wxe_dll_directory(u16 *out, u32 cap) {
    AcquireSRWLockExclusive(&lock);
    u32 n = length && length + 1 < cap ? length : 0;
    for (u32 i = 0; i < n; ++i) out[i] = directory[i];
    ReleaseSRWLockExclusive(&lock);
    if (n && out[n - 1] != '\\') out[n++] = '\\';
    return n;
}
