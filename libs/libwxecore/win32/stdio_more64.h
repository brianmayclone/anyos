// SPDX-License-Identifier: MIT
// PE32+ stream and descriptor functions beyond the common set. Shares Stream
// with stdio.c.
IMPORT int DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, u32, int, u32);
IMPORT uintptr_t GetCurrentProcess(void);
IMPORT int GetFileSizeEx(uintptr_t, int64_t *);

#define descriptor_handle handle_of
CRT int fopen_s(Stream **out, const char *path, const char *mode) {
    if (!out) return crt_errno = 22;
    *out = _fsopen(path, mode, 0x80); // _SH_SECURE
    return *out ? 0 : crt_errno;
}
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
