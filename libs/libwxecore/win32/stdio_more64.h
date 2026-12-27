// SPDX-License-Identifier: MIT
// PE32+ stream and descriptor functions beyond the common set. Shares Stream
// with stdio.c.
IMPORT int SetStdHandle(u32, uintptr_t);
IMPORT int DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
IMPORT uintptr_t GetCurrentProcess(void);
IMPORT int GetFileSizeEx(uintptr_t, int64_t *);
IMPORT int SetEndOfFile(uintptr_t);
IMPORT int FlushFileBuffers(uintptr_t);
int mbtowc(u16 *, const char *, size_t);

#define descriptor_handle handle_of
CRT int fopen_s(Stream **out, const char *path, const char *mode) {
    if (!out) return crt_errno = 22;
    *out = _fsopen(path, mode, 0x80); // _SH_SECURE
    return *out ? 0 : crt_errno;
}
CRT int putc(int c, Stream *s) { return fputc(c, s); }
CRT int putchar(int c) { return fputc(c, __acrt_iob_func(1)); }

// The stream object keeps its address and takes over the new file.
CRT Stream *_wfreopen(const u16 *path, const u16 *mode, Stream *s) {
    if (!s) return open_failed(22);
    Stream *next = _wfsopen(path, mode, 0x40);
    _lock_file(s);
    if (s->fd != UINTPTR_MAX) CloseHandle(s->fd);
    s->fd = next ? next->fd : UINTPTR_MAX;
    s->readable = next && next->readable;
    s->writable = next && next->writable;
    s->text = next && next->text;
    s->append = next && next->append;
    s->eof = s->pending = 0;
    s->error = 0;
    for (int i = 0; next && i < 3; ++i)
        if (s == standard + i) SetStdHandle(-10 - i, next->fd);
    _unlock_file(s);
    free(next);
    return next ? s : NULL;
}

// Text streams hold multibyte characters, binary streams UTF-16 units.
CRT u16 fgetwc(Stream *s) {
    if (!s) {
        crt_errno = 22;
        return UINT16_MAX;
    }
    u16 unit = UINT16_MAX;
    _lock_file(s);
    if (!s->text) {
        if (fread(&unit, 1, 2, s) != 2) unit = UINT16_MAX;
    } else {
        char bytes[3];
        int c = fgetc(s), width = c < 0x80 ? 1 : c < 0xe0 ? 2 : 3, n = 1;
        if (c >= 0) {
            bytes[0] = (char)c;
            if (c >= 0x80 && mbtowc(&unit, bytes, 1) == 1) width = 1;
            for (; n < width && (c = fgetc(s)) >= 0; ++n) bytes[n] = (char)c;
            if (mbtowc(&unit, bytes, n) < 0) {
                s->error = 1;
                unit = UINT16_MAX;
            }
        }
    }
    _unlock_file(s);
    return unit;
}
CRT u16 ungetwc(u16 unit, Stream *s) {
    if (!s || unit == UINT16_MAX) return UINT16_MAX;
    if (s->text && unit < 0x80) return ungetc(unit, s) < 0 ? UINT16_MAX : unit;
    // A unit just read can be given back by position, another one cannot.
    int64_t at = _ftelli64(s);
    u16 last;
    if (s->text || at < 2 || _fseeki64(s, -2, 1) || fread(&last, 1, 2, s) != 2) return UINT16_MAX;
    if (last != unit) return UINT16_MAX;
    return _fseeki64(s, -2, 1) ? UINT16_MAX : unit;
}

CRT int _isatty(int fd) {
    uintptr_t h = descriptor_handle(fd);
    if (h == UINTPTR_MAX) crt_errno = 9;
    else if (GetFileType(h) == 2) return 0x40;
    return 0;
}
CRT int64_t _filelengthi64(int fd) {
    int64_t size;
    if (GetFileSizeEx(descriptor_handle(fd), &size)) return size;
    crt_errno = 9;
    return -1;
}
CRT long _filelength(int fd) {
    int64_t size = _filelengthi64(fd);
    if (size <= INT32_MAX) return (long)size;
    crt_errno = 132;
    return -1;
}
CRT int _chsize_s(int fd, int64_t size) {
    if (size < 0) return crt_errno = 22;
    int64_t at = _lseeki64(fd, 0, 1);
    if (at < 0) return crt_errno = 9;
    int ok = _lseeki64(fd, size, 0) == size && SetEndOfFile(descriptor_handle(fd));
    u32 error = GetLastError();
    _lseeki64(fd, at, 0);
    return ok ? 0 : (crt_errno = error == 112 ? 28 : 13);
}
CRT int _commit(int fd) {
    if (FlushFileBuffers(descriptor_handle(fd))) return 0;
    crt_errno = 9;
    return -1;
}
// The three standard streams share the mode with their descriptors.
CRT int _setmode(int fd, int mode) {
    if (mode != 0x4000 && mode != 0x8000) {
        crt_errno = 22;
        return -1;
    }
    if (fd < 0 || !GetFileType(descriptor_handle(fd))) {
        crt_errno = 9;
        return -1;
    }
    const DescriptorMode *m = mode_of(fd);
    const u32 flags = m ? m->flags : 0;
    if (!set_mode_of(fd, (flags & FD_APPEND) | (mode == 0x4000 ? FD_TEXT : 0))) {
        crt_errno = 24;
        return -1;
    }
    if (fd < 3) standard[fd].text = mode == 0x4000;
    return flags & FD_TEXT ? 0x4000 : 0x8000;
}
CRT int _sopen_s(int *out, const char *path, int flags, int sharing, int permissions) {
    u16 name[1024];
    if (!out) return crt_errno = 22;
    *out = -1;
    if (!path || !MultiByteToWideChar(0, 0, path, -1, name, 1024)) return crt_errno = 22;
    return _wsopen_s(out, name, flags, sharing, permissions);
}
CRT int _creat(const char *path, int permissions) {
    int fd;
    return _sopen_s(&fd, path, 0x8302, 0x40, permissions & 0x180) ? -1 : fd; // BINARY | TRUNC | CREAT | RDWR
}
// A descriptor is its handle, so only the standard ones can be replaced.
CRT int _dup2(int from, int to) {
    uintptr_t copy, source = descriptor_handle(from);
    if (from < 0 || !GetFileType(source) || (from != to && (unsigned)to > 2)) {
        crt_errno = 9;
        return -1;
    }
    if (from == to) return 0;
    if (!DuplicateHandle(GetCurrentProcess(), source, GetCurrentProcess(), &copy, 0, 1, 2)) {
        crt_errno = 24;
        return -1;
    }
    const DescriptorMode *m = mode_of(from);
    set_mode_of(to, m ? m->flags & (FD_TEXT | FD_APPEND) : 0);
    return SetStdHandle(-10 - to, copy) ? 0 : -1;
}

CRT int _set_fmode(int mode) {
    if (mode != 0x4000 && mode != 0x8000 && mode != 0x10000) return crt_errno = 22;
    *__p__fmode() = mode;
    return 0;
}
CRT int _get_fmode(int *mode) {
    if (!mode) return crt_errno = 22;
    *mode = *__p__fmode() ? *__p__fmode() : 0x4000;
    return 0;
}
CRT u16 *fgetws(u16 *buf, int capacity, Stream *s) {
    if (!buf || !s || capacity < 1) {
        crt_errno = 22;
        return NULL;
    }
    _lock_file(s);
    int used = 0;
    while (used < capacity - 1) {
        u16 c = fgetwc(s);
        if (c == UINT16_MAX) break;
        buf[used++] = c;
        if (c == '\n') break;
    }
    int ended = !s->error && (used || capacity == 1);
    if (ended) buf[used] = 0;
    _unlock_file(s);
    return ended ? buf : NULL;
}
