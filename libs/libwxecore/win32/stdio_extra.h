// SPDX-License-Identifier: MIT
// Shared stream input and descriptor operations, included after lowio.h.
IMPORT int API SetEndOfFile(uintptr_t);
IMPORT int API FlushFileBuffers(uintptr_t);
int mbtowc(u16 *, const char *, size_t);

CRT int putc(int c, Stream *s) { return fputc(c, s); }
CRT int putchar(int c) { return fputc(c, __acrt_iob_func(1)); }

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
#ifndef _M_IX86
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

#else
CRT u16 ungetwc(u16 unit, Stream *s) {
    if (!s || unit == UINT16_MAX) return UINT16_MAX;
    _lock_file(s);
    u16 result = UINT16_MAX;
    if (s->readable && !s->pending) {
        char byte = (char)unit;
        u16 decoded;
        if (!s->text || (unit <= 255 && mbtowc(&decoded, &byte, 1) >= 0 && decoded == unit)) {
            s->pending = s->text ? 1 : 2;
            s->pushed = (u8)unit;
            s->high = (u8)(unit >> 8);
            s->eof = 0;
            result = unit;
        }
    }
    _unlock_file(s);
    return result;
}
#endif

CRT int _chsize_s(int fd, int64_t size) {
    if (size < 0) return crt_errno = 22;
    int64_t at = _lseeki64(fd, 0, 1);
    if (at < 0) return crt_errno = 9;
    int ok = _lseeki64(fd, size, 0) == size && SetEndOfFile(handle_of(fd));
    u32 error = GetLastError();
    _lseeki64(fd, at, 0);
    return ok ? 0 : (crt_errno = error == 112 ? 28 : 13);
}
CRT int _commit(int fd) {
    if (FlushFileBuffers(handle_of(fd))) return 0;
    crt_errno = 9;
    return -1;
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
