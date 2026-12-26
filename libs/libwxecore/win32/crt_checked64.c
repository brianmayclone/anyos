// SPDX-License-Identifier: MIT
// C runtime of PE32+: functions with checked buffers, folders and characters.
#include "calls64.h"
int *_errno(void);

DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT u32 GetCurrentDirectoryW(u32, u16 *);
DISPATCH_IMPORT u32 GetLogicalDrives(void);
DISPATCH_IMPORT void GetSystemTimeAsFileTime(uint64_t *);
float strtof(const char *, char **);
size_t mbstowcs(u16 *, const char *, size_t);
char *getenv(const char *);
u16 *_wgetenv(const u16 *);
int _access(const char *, int);
int _waccess(const u16 *, int);
int _wchdir(const u16 *);
int _wrmdir(const u16 *);
int _wcsicmp(const u16 *, const u16 *);
int GetStringTypeW(u32, const u16 *, int, u16 *);
__declspec(noreturn) void terminate(void);

EXPORT float _strtof_l(const char *s, char **end, void *locale) {
    (void)locale;
    return strtof(s, end);
}
EXPORT int mbstowcs_s(size_t *done, u16 *out, size_t size, const char *s, size_t count) {
    if (done) *done = 0;
    if (out && size) *out = 0;
    if (!s || (!out && size) || (out && !size)) return *_errno() = 22;
    size_t n = mbstowcs(NULL, s, 0);
    if (n == SIZE_MAX) return *_errno();
    int cut = 0;
    if (out) {
        if (n > count) n = count;
        if (n >= size) {
            if (count != SIZE_MAX) return *_errno() = 34;
            n = size - 1;
            cut = 1;
        }
        n = mbstowcs(out, s, n);
        if (n == SIZE_MAX) {
            *out = 0;
            return *_errno();
        }
        out[n] = 0;
    }
    if (done) *done = n + 1;
    return cut ? 80 : 0; // STRUNCATE
}
EXPORT int getenv_s(size_t *need, char *out, size_t size, const char *name) {
    if (out && size) *out = 0;
    if (!need || !name || (!out && size)) return *_errno() = 22;
    *need = 0;
    const char *value = getenv(name);
    if (!value) return 0;
    size_t n = 0;
    while (value[n++]) {}
    *need = n;
    if (!size) return 0;
    if (n > size) return *_errno() = 34;
    for (size_t i = 0; i < n; ++i) out[i] = value[i];
    return 0;
}
EXPORT int _wgetenv_s(size_t *need, u16 *out, size_t size, const u16 *name) {
    if (out && size) *out = 0;
    if (!need || !name || (!out && size)) return *_errno() = 22;
    *need = 0;
    const u16 *value = _wgetenv(name);
    if (!value) return 0;
    size_t n = 0;
    while (value[n++]) {}
    *need = n;
    if (!size) return 0;
    if (n > size) return *_errno() = 34;
    for (size_t i = 0; i < n; ++i) out[i] = value[i];
    return 0;
}
EXPORT int _set_errno(int value) { return *_errno() = value, 0; }
EXPORT int _access_s(const char *path, int mode) {
    return !path || (mode & ~6) ? (*_errno() = 22) : _access(path, mode) ? *_errno() : 0;
}
EXPORT int _waccess_s(const u16 *path, int mode) {
    return !path || (mode & ~6) ? (*_errno() = 22) : _waccess(path, mode) ? *_errno() : 0;
}
static int with_path(const char *path, int (*call)(const u16 *)) {
    u16 wide[1024];
    if (!path || !MultiByteToWideChar(0, 0, path, -1, wide, 1024)) {
        *_errno() = path ? 2 : 22;
        return -1;
    }
    return call(wide);
}
EXPORT int _chdir(const char *path) { return with_path(path, _wchdir); }
EXPORT int _rmdir(const char *path) { return with_path(path, _wrmdir); }
EXPORT int _getdrive(void) {
    u16 path[1024];
    u32 n = GetCurrentDirectoryW(1024, path);
    return n && n < 1024 && path[1] == ':' ? (path[0] | 32) - 'a' + 1 : 0;
}
EXPORT int _chdrive(int drive) {
    u16 root[] = {(u16)('A' + drive - 1), ':', 0};
    if (drive < 1 || drive > 26 || !(GetLogicalDrives() >> (drive - 1) & 1)) {
        *_errno() = 13;
        return -1;
    }
    return drive == _getdrive() ? 0 : _wchdir(root);
}
EXPORT u16 *_wgetdcwd(int drive, u16 *out, int size) {
    u16 name[] = {(u16)('A' + drive - 1), ':', '.', 0}, path[1024];
    if (drive < 0 || drive > 26 || (out && size <= 0) || (drive && !(GetLogicalDrives() >> (drive - 1) & 1))) {
        *_errno() = out && size <= 0 ? 22 : 13;
        return NULL;
    }
    u32 n = drive ? GetFullPathNameW(name, 1024, path, NULL) : GetCurrentDirectoryW(1024, path);
    if (!n || n >= 1024 || (out && n >= (u32)size)) {
        *_errno() = 34;
        return NULL;
    }
    if (!out && !(out = malloc(2 * (size_t)(size > (int)n ? size : (int)n + 1)))) return NULL;
    for (u32 i = 0; i <= n; ++i) out[i] = path[i];
    return out;
}
EXPORT int _wcsicoll(const u16 *a, const u16 *b) { return _wcsicmp(a, b); }
static int in_class(u32 c, u16 mask) {
    u16 unit = (u16)c, type = 0;
    return c < 0xffff && GetStringTypeW(1, &unit, 1, &type) ? type & mask : 0;
}
EXPORT int iswpunct(u32 c) { return in_class(c, 0x10); }
EXPORT int iswprint(u32 c) { return c != 9 ? in_class(c, 0x157) : 0; } // letter, digit, punctuation, blank
EXPORT int wmemmove_s(u16 *out, size_t size, const u16 *in, size_t n) {
    if (!n) return 0;
    if (!out || !in) return *_errno() = 22;
    if (n > size) return *_errno() = 34;
    if (out < in) for (size_t i = 0; i < n; ++i) out[i] = in[i];
    else while (n--) out[n] = in[n];
    return 0;
}
EXPORT int _timespec64_get(int64_t *out, int base) {
    uint64_t now;
    if (!out || base != 1) return 0; // TIME_UTC
    GetSystemTimeAsFileTime(&now);
    now -= 116444736000000000ull;
    out[0] = (int64_t)(now / 10000000);
    *(int32_t *)(out + 1) = (int32_t)(now % 10000000 * 100);
    return base;
}
EXPORT double _copysign(double a, double b) { return __builtin_copysign(a, b); }
EXPORT __declspec(noreturn) void unexpected(void) { terminate(); }
