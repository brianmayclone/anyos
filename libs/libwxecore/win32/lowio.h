// SPDX-License-Identifier: MIT
// WXE file handles are native CRT descriptors, see descriptor_mode.h for what
// they know beyond that.
CRT int _wsopen_s(int *out, const u16 *path, int flags, int sharing, int permissions) {
    enum {
        WRITE = 1, UPDATE = 2, APPEND = 8, TEMPORARY = 0x40, SHORT_LIVED = 0x1000, TEXT = 0x4000, RANDOM_ACCESS = 0x10, SEQUENTIAL = 0x20, NOINHERIT = 0x80,
        CREATE = 0x100, TRUNCATE = 0x200, EXCLUSIVE = 0x400, BINARY = 0x8000
    };
    if (!out)
        return crt_errno = 22;
    *out = -1;
    int mode = flags & 3;
    if (!path || !*path || 
        flags & ~(APPEND | TEMPORARY | SHORT_LIVED | TEXT | WRITE | UPDATE | RANDOM_ACCESS | SEQUENTIAL | NOINHERIT |
                  CREATE | TRUNCATE | EXCLUSIVE | BINARY) ||
        mode == 3 || (!mode && (flags & TRUNCATE)) ||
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
    u32 attributes = (flags & CREATE) && !(permissions & 0x80) ? 1 : 0x80; // without _S_IWRITE
    if (flags & TEMPORARY) attributes |= 0x04000000, access |= 0x10000, share |= 4; // removed by its last close
    uintptr_t fd = CreateFileW(path, access, share, (const void *)&attrs, creation, attributes, 0);
    if (fd == UINTPTR_MAX) {
        u32 e = GetLastError();
        return crt_errno = e == 2 || e == 3 || e == 206 ? 2 : e == 80 || e == 183 ? 17 :
                           e == 8 ? 12 : e == 87 || e == 123 ? 22 : e == 4 ? 24 : e == 112 ? 28 : 13;
    }
    const int text = flags & TEXT || (!(flags & BINARY) && !default_binary());
    if (!set_mode_of((int)fd, (text ? FD_TEXT : 0) | (flags & APPEND ? FD_APPEND : 0))) {
        CloseHandle(fd);
        return crt_errno = 24; // EMFILE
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

CRT int64_t _lseeki64(int fd, int64_t offset, int method) {
    int64_t pos;
    if (fd < 0 || (unsigned)method > 2 || !SetFilePointerEx(handle_of(fd), offset, &pos, method)) {
        crt_errno = fd < 0 || ((unsigned)method <= 2 && GetLastError() == 6) ? 9 : 22;
        return -1;
    }
    DescriptorMode *m = mode_of(fd);
    if (m) m->flags &= (u8)~(FD_END | FD_HELD);
    return pos;
}

static int descriptor_transfer(int fd, void *data, unsigned count, int writing) {
    if (fd < 0 || (!data && count) || count > INT32_MAX) {
        crt_errno = fd < 0 ? 9 : 22;
        return -1;
    }
    uintptr_t h = handle_of(fd);
    DescriptorMode *m = mode_of(fd);
    if (writing && m && m->flags & FD_APPEND) SetFilePointerEx(h, 0, NULL, 2);
    if (m && m->flags & FD_TEXT) return writing ? write_text(h, data, count) : read_text(h, m, data, count);
    unsigned done = 0;
    while (done < count) {
        u32 n = count - done, actual = 0;
        if (n > 65536)
            n = 65536;
        u8 *ptr = (u8 *)data + done;
        if (writing ? !WriteFile(h, ptr, n, &actual, NULL) : !read_some(h, ptr, n, &actual)) {
            if (writing) crt_errno = io_errno(GetLastError());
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
    return _wsopen_s(&fd, path, flags, 0x40, permissions & 0x180) ? -1 : fd;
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
#else
CRT intptr_t WxeGetOsfHandle(int fd) {
#endif
    uintptr_t handle = handle_of(fd);
    if (fd < 0 || !GetFileType(handle)) {
        crt_errno = 9;
        return -1;
    }
    return handle;
}

CRT int _close(int fd) {
    if ((unsigned)fd < 3) return fclose(standard + fd);
    // Forgotten first: as soon as the handle is closed, its number can be used again.
    if (fd > 2) set_mode_of(fd, 0);
    if (fd < 0 || !CloseHandle(handle_of(fd))) {
        crt_errno = 9;
        return -1;
    }
    return 0;
}
// Files, pipes and devices. The descriptor owns the handle from now on.
CRT int _open_osfhandle(intptr_t handle, int flags) {
    const uintptr_t h = (uintptr_t)handle;
    if (!h || h > INT32_MAX || !GetFileType(h)) {
        crt_errno = 9;
        return -1;
    }
    if (h > 2 && !set_mode_of((int)h, (flags & 0x4000 ? FD_TEXT : 0) | (flags & 8 ? FD_APPEND : 0))) {
        crt_errno = 24;
        return -1;
    }
    return (int)h;
}

CRT long _lseek(int fd, long offset, int method) {
    int64_t result = _lseeki64(fd, offset, method);
    if (result > INT32_MAX) {
        crt_errno = 22;
        return -1;
    }
    return (long)result;
}

// Resolve standard descriptors through the current redirection, too.
CRT int _isatty(int fd) {
    uintptr_t h = handle_of(fd);
    u32 kind = h == UINTPTR_MAX ? 0 : GetFileType(h);
    if (!kind && (h == UINTPTR_MAX || GetLastError() == 6)) crt_errno = 9;
    return kind == 2 ? 0x40 : 0;
}
