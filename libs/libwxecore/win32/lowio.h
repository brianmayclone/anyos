// SPDX-License-Identifier: MIT
// WXE regular file handles are native CRT descriptors. Binary descriptors
// need no separate text translation buffer or per-process shadow table.
CRT int _wsopen_s(int *out, const u16 *path, int flags, int sharing, int permissions) {
    enum {
        WRITE = 1, UPDATE = 2, RANDOM_ACCESS = 0x10, SEQUENTIAL = 0x20, NOINHERIT = 0x80,
        CREATE = 0x100, TRUNCATE = 0x200, EXCLUSIVE = 0x400, BINARY = 0x8000
    };
    if (!out)
        return crt_errno = 22;
    *out = -1;
    int mode = flags & 3;
    if (!path || !*path || !(flags & BINARY) ||
        flags & ~(WRITE | UPDATE | RANDOM_ACCESS | SEQUENTIAL | NOINHERIT |
                  CREATE | TRUNCATE | EXCLUSIVE | BINARY) ||
        mode == 3 || (!mode && (flags & TRUNCATE)) ||
        ((flags & EXCLUSIVE) && !(flags & CREATE)) ||
        ((flags & CREATE) && (permissions & ~0x180)))
        return crt_errno = 22;
    u32 share;
    switch (sharing) {
    case 0x10: share = 0; break;
    case 0x20: share = 1; break;
    case 0x30: share = 2; break;
    case 0x40: share = 3; break;
    case 0x80: share = mode ? 0 : 1; break;
    default: return crt_errno = 22;
    }
    u32 creation = (flags & CREATE) ? (flags & EXCLUSIVE) ? 1 : (flags & TRUNCATE) ? 2 : 4 :
                   (flags & TRUNCATE) ? 5 : 3;
    u32 access = (mode != WRITE ? 0x80000000u : 0) | (mode ? 0x40000000u : 0);
    struct {
        u32 length;
        void *descriptor;
        int inherit;
    } attrs = {sizeof attrs, NULL, !(flags & NOINHERIT)};
    u32 attributes = (flags & CREATE) && permissions == 0x100 ? 1 : 0x80;
    uintptr_t fd = CreateFileW(path, access, share, (const void *)&attrs, creation, attributes, 0);
    if (fd == UINTPTR_MAX) {
        u32 e = GetLastError();
        return crt_errno = e == 2 || e == 3 ? 2 : e == 80 || e == 183 ? 17 :
                           e == 8 ? 12 : e == 87 ? 22 : 13;
    }
    *out = (int)fd;
    return 0;
}

// The inline UCRT _wopen overloads pass the output descriptor fifth.
// Only the legacy overload ignores unrelated creation permission bits.
CRT int _wsopen_dispatch(const u16 *path, int flags, int sharing, int permissions,
                         int *out, int secure) {
    return _wsopen_s(out, path, flags, sharing, secure ? permissions : permissions & 0x180);
}

#ifdef _M_IX86
int __stdcall SetFilePointerEx(u32, int64_t, int64_t *, u32);
#else
IMPORT int SetFilePointerEx(uintptr_t, int64_t, int64_t *, u32);
#endif
CRT int64_t _lseeki64(int fd, int64_t offset, int method) {
    int64_t pos;
    if (fd < 0 || (unsigned)method > 2 || !SetFilePointerEx(fd, offset, &pos, method)) {
        crt_errno = fd < 0 || ((unsigned)method <= 2 && GetLastError() == 6) ? 9 : 22;
        return -1;
    }
    return pos;
}

static int descriptor_transfer(int fd, void *data, unsigned count, int writing) {
    if (fd < 0 || (!data && count) || count > INT32_MAX) {
        crt_errno = fd < 0 ? 9 : 22;
        return -1;
    }
    uintptr_t h = fd < 3 ? GetStdHandle(-10 - fd) : (uintptr_t)fd;
    unsigned done = 0;
    while (done < count) {
        u32 n = count - done, actual = 0;
        if (n > 65536)
            n = 65536;
        u8 *ptr = (u8 *)data + done;
        if (!(writing ? WriteFile(h, ptr, n, &actual, NULL) : ReadFile(h, ptr, n, &actual, NULL))) {
            crt_errno = GetLastError() == 6 ? 9 : 5;
            return done ? (int)done : -1;
        }
        done += actual;
        if (actual < n)
            break;
    }
    return (int)done;
}
CRT int _read(int fd, void *dst, unsigned count) { return descriptor_transfer(fd, dst, count, 0); }
CRT int _write(int fd, const void *src, unsigned count) { return descriptor_transfer(fd, (void *)src, count, 1); }

#include <stdarg.h>
#ifdef _M_IX86
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
#else
IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
IMPORT void *malloc(size_t);
#endif

CRT int _wopen(const u16 *path, int flags, ...) {
    int fd, permissions = 0;
    if (flags & 0x100) {
        va_list args;
        va_start(args, flags);
        permissions = va_arg(args, int);
        va_end(args);
    }
    return _wsopen_s(&fd, path, flags, 0x40, permissions) ? -1 : fd;
}

CRT int _open(const char *path, int flags, ...) {
    if (!path || !*path) {
        crt_errno = 22;
        return -1;
    }
    int units = MultiByteToWideChar(0, 0, path, -1, NULL, 0);
    if (units <= 0 || units > 32768) {
        crt_errno = units > 32768 ? 38 : 22;
        return -1;
    }
    u16 *wide = malloc(units * sizeof(u16));
    if (!wide) {
        crt_errno = 12;
        return -1;
    }
    int fd = -1;
    if (MultiByteToWideChar(0, 0, path, -1, wide, units) != units)
        crt_errno = 22;
    else if (flags & 0x100) {
        va_list args;
        va_start(args, flags);
        fd = _wopen(wide, flags, va_arg(args, int));
        va_end(args);
    } else {
        fd = _wopen(wide, flags);
    }
    free(wide);
    return fd;
}

#ifdef _M_IX86
CRT intptr_t _get_osfhandle(int fd) {
    u32 handle = (unsigned)fd < 3 ? GetStdHandle(-10 - fd) : (u32)fd;
    if (fd < 0 || !GetFileType(handle)) {
        crt_errno = 9;
        return -1;
    }
    return handle;
}

CRT int _close(int fd) {
    if (fd < 0 || !CloseHandle(fd < 3 ? GetStdHandle(-10 - fd) : (u32)fd)) {
        crt_errno = 9;
        return -1;
    }
    return 0;
}

#endif

CRT long _lseek(int fd, long offset, int method) {
    int64_t result = _lseeki64(fd, offset, method);
    if (result > INT32_MAX) {
        crt_errno = 22;
        return -1;
    }
    return (long)result;
}
