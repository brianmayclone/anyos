// SPDX-License-Identifier: MIT
// What a CRT descriptor knows beyond its handle: text mode and appending.
// Shares errno and the imports with stdio.c. Descriptors without an entry
// transfer bytes unchanged.
#ifdef _M_IX86
int API SetFilePointerEx(u32, int64_t, int64_t *, u32);
#else
IMPORT int SetFilePointerEx(uintptr_t, int64_t, int64_t *, u32);
IMPORT u32 GetFileType(uintptr_t);
#endif
IMPORT int *__p__fmode(void);
enum { FD_TEXT = 1, FD_APPEND = 2, FD_END = 4, FD_HELD = 8, FD_MODES = 512 };
typedef struct {
    u32 fd; // 0 is free, the first three have their own entries
    u8 flags, byte;
} DescriptorMode;
static DescriptorMode standard_modes[3], descriptor_modes[FD_MODES];
static u32 descriptor_top; // entries in use lie below

static uintptr_t handle_of(int fd) { return fd < 0 ? UINTPTR_MAX : fd < 3 ? GetStdHandle(-10 - fd) : (uintptr_t)fd; }
static int default_binary(void) { return *__p__fmode() == 0x8000; } // _O_BINARY
static DescriptorMode *mode_of(int fd) {
    if ((unsigned)fd < 3) return standard_modes + fd;
    const u32 top = __atomic_load_n(&descriptor_top, __ATOMIC_ACQUIRE);
    for (u32 i = 0; i < top; ++i)
        if (__atomic_load_n(&descriptor_modes[i].fd, __ATOMIC_ACQUIRE) == (u32)fd) return descriptor_modes + i;
    return NULL;
}
static int set_mode_of(int fd, u32 flags) {
    DescriptorMode *m = mode_of(fd);
    if (m) {
        m->flags = (u8)flags;
        if (!flags && fd > 2) __atomic_store_n(&m->fd, 0, __ATOMIC_RELEASE);
        return 1;
    }
    if (!flags) return 1;
    for (u32 i = 0; i < FD_MODES; ++i) {
        u32 none = 0;
        // The descriptor is new, so nobody else asks for it yet.
        if (!__atomic_compare_exchange_n(&descriptor_modes[i].fd, &none, (u32)fd, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) continue;
        descriptor_modes[i].flags = (u8)flags;
        u32 top = __atomic_load_n(&descriptor_top, __ATOMIC_ACQUIRE);
        while (top <= i && !__atomic_compare_exchange_n(&descriptor_top, &top, i + 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {}
        return 1;
    }
    return 0;
}

static int io_errno(u32 e) {
    switch (e) {
    case 5: case 6: return 9;       // EBADF, the descriptor does not allow it
    case 109: case 232: return 32;  // EPIPE
    case 112: return 28;            // ENOSPC
    }
    return 5; // EIO
}
// The end of a pipe is the end of the file.
static int read_some(uintptr_t h, u8 *out, u32 n, u32 *got) {
    *got = 0;
    if (ReadFile(h, out, n, got, NULL)) return 1;
    const u32 e = GetLastError();
    if (e == 109) return 1;
    crt_errno = io_errno(e);
    return 0;
}
static int write_all(uintptr_t h, const u8 *p, u32 n) {
    for (u32 done = 0, some; done < n; done += some)
        if (!WriteFile(h, p + done, n - done, &some, NULL) || !some) {
            crt_errno = io_errno(GetLastError());
            return 0;
        }
    return 1;
}
// CR LF becomes LF, and Ctrl+Z ends the text.
static int read_text(uintptr_t h, DescriptorMode *m, u8 *out, u32 count) {
    u32 got = 0, used = 0;
    if (!count || m->flags & FD_END) return 0;
    if (m->flags & FD_HELD) {
        m->flags &= (u8)~FD_HELD;
        out[got++] = m->byte;
    } else if (!read_some(h, out, count > 65536 ? 65536 : count, &got)) return -1;
    for (u32 at = 0; at < got; ++at) {
        u8 c = out[at];
        if (c == 26) {
            m->flags |= FD_END;
            break;
        }
        if (c == '\r' && at + 1 < got && out[at + 1] == '\n') c = '\n', ++at;
        else if (c == '\r' && at + 1 == got) {
            u8 next;
            u32 one;
            if (read_some(h, &next, 1, &one) && one) {
                if (next == '\n') c = '\n';
                else if (GetFileType(h) != 1 || !SetFilePointerEx(h, -1, NULL, 1)) m->byte = next, m->flags |= FD_HELD;
            }
        }
        out[used++] = c;
    }
    return (int)used;
}
static int write_text(uintptr_t h, const u8 *p, u32 count) {
    u8 buffer[1024];
    for (u32 at = 0; at < count;) {
        const u32 from = at;
        u32 n = 0;
        while (at < count && n + 2 <= sizeof buffer) {
            if (p[at] == '\n') buffer[n++] = '\r';
            buffer[n++] = p[at++];
        }
        if (!write_all(h, buffer, n)) return from ? (int)from : -1;
    }
    return (int)count;
}
