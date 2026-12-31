// SPDX-License-Identifier: MIT
// Unbuffered UCRT file streams. The descriptor is the native WXE handle.
// This file shares Stream, errno and stream locks with stdio.c.
// MinGW locks opened MSVCRT streams through a critical section after FILE.
static Stream *new_stream(void) {
#ifdef _M_IX86
    enum { SECTION = sizeof(OpenStream) - sizeof(Stream) };
    void __stdcall InitializeCriticalSection(void *);
#else
    enum { SECTION = 40 };
    IMPORT int InitializeCriticalSectionEx(void *, u32, u32);
#define InitializeCriticalSection(section) InitializeCriticalSectionEx(section, 0, 0)
#endif
    Stream *s = calloc(1, sizeof *s + SECTION);
    if (s) InitializeCriticalSection(s + 1);
    return s;
}

static Stream *open_failed(int code) {
    crt_errno = code;
    return NULL;
}

CRT Stream *_wfsopen(const u16 *path, const u16 *mode, int sharing) {
    if (!path || !*path || !mode || (*mode != 'r' && *mode != 'w' && *mode != 'a'))
        return open_failed(22);
    unsigned action = *mode++;
    int update = 0, exclusive = 0, format = 0, inherit = 1;
    for (; *mode; ++mode) {
        switch (*mode) {
        case ' ':
            continue;
        case '+':
            if (update)
                return open_failed(22);
            update = 1;
            break;
        case 'x':
            if (exclusive || action != 'w')
                return open_failed(22);
            exclusive = 1;
            break;
        case 't':
        case 'b':
            if (format)
                return open_failed(22);
            format = *mode;
            break;
        case 'N':
            inherit = 0;
            break;
        case 'S':
        case 'R':
            break; // Sequential and random hints do not change stream semantics.
        default:
            return open_failed(22);
        }
    }
    int read = action == 'r' || update, write = action != 'r' || update;
    u32 share;
    switch (sharing) {
    case 0x10: share = 0; break; // _SH_DENYRW
    case 0x20: share = 1; break; // _SH_DENYWR
    case 0x30: share = 2; break; // _SH_DENYRD
    case 0x40: share = 3; break; // _SH_DENYNO
    case 0x80: share = write ? 0 : 1; break; // _SH_SECURE
    default: return open_failed(22);
    }
    Stream *s = new_stream();
    if (!s)
        return open_failed(12);
    u32 creation = action == 'r' ? 3 : action == 'a' ? 4 : exclusive ? 1 : 2;
    struct {
        u32 length;
        void *descriptor;
        int inherit;
    } attrs = {sizeof attrs, NULL, inherit};
    u32 access = (read ? 0x80000000u : 0) | (write ? 0x40000000u : 0);
    s->fd = CreateFileW(path, access, share, (const void *)&attrs, creation, 0x80, 0);
    if (s->fd == UINTPTR_MAX) {
        u32 error = GetLastError();
        free(s);
        return open_failed(error == 2 || error == 3 ? 2 : error == 80 || error == 183 ? 17 :
                           error == 8 ? 12 : error == 87 ? 22 : 13);
    }
    s->readable = read;
    s->writable = write;
    s->text = format ? format == 't' : !default_binary();
    s->append = action == 'a';
    return s;
}

CRT Stream *_wfopen(const u16 *path, const u16 *mode) { return _wfsopen(path, mode, 0x40); }

// Caller holds the stream lock and owns the FILE allocation.
static int close_stream(Stream *s) {
    int slot = standard_index(s);

    int shared = 0;
    if (slot >= 0 && s->fd != UINTPTR_MAX && s->fd) {
        for (int i = 0; i < 3; ++i)
            if (slot != i && GetStdHandle(-10 - i) == s->fd) shared = 1;
    }
    int ok = shared || CloseHandle(s->fd);
    if (ok && slot >= 0) {
        SetStdHandle(-10 - slot, UINTPTR_MAX);
        set_mode_of(slot, 0);
        standard[slot].text = standard[slot].append = 0;
#ifdef _M_IX86
        standard[slot].reopened = 0;
        replace_slot(slot);
#endif
    }
    s->fd = UINTPTR_MAX;
    s->readable = s->writable = 0;
    return ok;
}

CRT int fclose(Stream *s) {
    if (!s) {
        crt_errno = 22;
        return -1;
    }
    _lock_file(s);
    int ok = close_stream(s);
    _unlock_file(s);
    if (s != standard && s != standard + 1 && s != standard + 2) {
        free(s);
    }
    if (!ok)
        crt_errno = 9;
    return ok ? 0 : -1;
}

CRT int feof(Stream *s) {
    if (!s) return 0;
    _lock_file(s);
    int eof = s->eof;
    _unlock_file(s);
    return eof;
}
CRT void clearerr(Stream *s) {
    if (s) {
        _lock_file(s);
        s->eof = s->error = 0;
        _unlock_file(s);
    }
}

// Use the high word even for small seeks. The Win32 low-word-only ABI
// sign-extends the displacement and cannot return a 64-bit position.
static int64_t seek_stream(Stream *s, int64_t delta, int origin) {
    int high = (int)((uint64_t)delta >> 32);
    SetLastError(0);
    u32 low = SetFilePointer(s->fd, (int)delta, &high, origin);
    if ((low == UINT32_MAX && GetLastError()) || high < 0) {
        crt_errno = 22;
        return -1;
    }
    return ((int64_t)high << 32) | low;
}

CRT int _fseeki64(Stream *s, int64_t offset, int method) {
    if (!s || (unsigned)method > 2) {
        crt_errno = 22;
        return -1;
    }
    _lock_file(s);
    if (method == 1 && s->pending) {
        if (offset < INT64_MIN + s->pending) {
            _unlock_file(s);
            return crt_errno = 22, -1;
        }
        offset -= s->pending;
    }
    int ok = seek_stream(s, offset, method) >= 0;
    if (ok) {
        s->eof = 0;
        s->pending = 0;
    }
    _unlock_file(s);
    return ok ? 0 : -1;
}
CRT int fseek(Stream *s, long offset, int method) { return _fseeki64(s, offset, method); }
CRT int64_t _ftelli64(Stream *s) {
    if (!s) {
        crt_errno = 22;
        return -1;
    }
    _lock_file(s);
    int64_t pos = seek_stream(s, 0, 1);
    if (pos > 0 && s->pending)
        pos = pos >= s->pending ? pos - s->pending : 0;
    _unlock_file(s);
    return pos;
}
CRT long ftell(Stream *s) {
    int64_t pos = _ftelli64(s);
    if (pos > INT32_MAX) {
        crt_errno = 132;
        return -1;
    }
    return (long)pos;
}
CRT void rewind(Stream *s) {
    if (!_fseeki64(s, 0, 0))
        clearerr(s);
}

static int io_failure(Stream *s, int err) {
    s->error = 1;
    crt_errno = err;
    return 0;
}

static int stream_read(Stream *s, u8 *dest, u32 n, u32 *done) {
    if (!ReadFile(s->fd, dest, n, done, NULL))
        return io_failure(s, 5);
    if (!*done)
        s->eof = 1;
    return *done != 0;
}

CRT size_t fread(void *dest, size_t width, size_t count, Stream *s) {
    if (!width || !count)
        return 0;
    if (!s || !dest || count > UINT32_MAX / width) {
        crt_errno = 22;
        return 0;
    }
    _lock_file(s);
    u32 used = 0, bytes = count * width;
    u8 *out = dest;
    if (!s->readable)
        io_failure(s, 9);
    while (s->pending && s->readable && used < bytes) {
        out[used++] = s->pushed;
        --s->pending;
#ifdef _M_IX86
        s->pushed = s->high;
#endif
    }
    while (s->readable && !s->eof && used < bytes) {
        u32 n = bytes - used, got;
        if (!stream_read(s, out + used, n > 65536 ? 65536 : n, &got))
            break;
        if (!s->text) {
            used += got;
            continue;
        }
        // Collapse CRLF in place. If CR ends the block, look ahead by
        // one byte and return a non-LF byte to the underlying file.
        u32 end = used + got;
        for (u32 at = used; at < end; ++at) {
            u8 ch = out[at];
            if (ch == 26) {
                s->eof = 1;
                if (at + 1 < end && seek_stream(s, (int64_t)at + 1 - end, 1) < 0)
                    io_failure(s, 5);
                break;
            }
            if (ch == '\r') {
                if (at + 1 < end && out[at + 1] == '\n') {
                    ++at;
                    ch = '\n';
                } else if (at + 1 == end) {
                    u8 look;
                    if (stream_read(s, &look, 1, &got)) {
                        if (look == '\n')
                            ch = '\n';
                        else if (seek_stream(s, -1, 1) < 0)
                            io_failure(s, 5);
                    }
                }
            }
            out[used++] = ch;
        }
    }
    _unlock_file(s);
    return used / width;
}

static u32 write_bytes(Stream *s, const u8 *p, u32 count) {
    u32 total = 0;
    while (total < count) {
        u32 n = count - total, done;
        if (!WriteFile(s->fd, p + total, n > 65536 ? 65536 : n, &done, NULL) || !done) {
            io_failure(s, 5);
            break;
        }
        total += done;
    }
    return total;
}

CRT size_t fwrite(const void *src, size_t width, size_t count, Stream *s) {
    if (!width || !count)
        return 0;
    if (!s || !src || count > UINT32_MAX / width) {
        crt_errno = 22;
        return 0;
    }
    _lock_file(s);
    u32 done = 0, bytes = width * count;
    if (!s->writable)
        io_failure(s, 9);
    else if (s->append && seek_stream(s, 0, 2) < 0)
        io_failure(s, 5);
    else if (!s->text)
        done = write_bytes(s, src, bytes);
    else {
        const u8 *p = src;
        while (done < bytes) {
            u32 stop = done;
            while (stop < bytes && p[stop] != '\n')
                ++stop;
            done += write_bytes(s, p + done, stop - done);
            if (done != stop || done == bytes || write_bytes(s, (const u8 *)"\r\n", 2) != 2)
                break;
            ++done;
        }
    }
    _unlock_file(s);
    return done / width;
}
