// SPDX-License-Identifier: MIT
// Test the WXE transfer loop with deterministic short reads and writes.
// Discard unrelated Windows entry points at link time.
#include <assert.h>
#include <string.h>
#define __declspec(x)
#define __stdcall
#define remove wxe_remove
#include "../../libs/libwxecore/win32/find.c"
#undef remove

enum Fault { OK, READ_ZERO, READ_LONG, WRITE_ZERO, WRITE_LONG, FULL, FAIL_READ };
static struct {
    u32 size, read, written, reads, writes, limit, callbacks, action;
    int cancel, cancel_after_write;
    enum Fault fault;
} io;
static unsigned char source[262145], dest[sizeof source], buffer[BLOCK];

int GetFileSizeEx(uintptr_t h, int64_t *size) {
    assert(h == 1);
    *size = io.size;
    return 1;
}

u32 GetLastError(void) {
    return io.fault == FULL ? 112 : 0;
}

int ReadFile(uintptr_t h, void *p, u32 n, u32 *got, void *overlapped) {
    assert(h == 1 && !overlapped && n && n <= sizeof buffer);
    assert(n <= io.size - io.read && io.read == io.written);
    ++io.reads;
    if (io.fault == FAIL_READ) return 0;
    if (io.fault == READ_ZERO || io.fault == READ_LONG) {
        *got = io.fault == READ_ZERO ? 0 : n + 1;
        return 1;
    }
    *got = io.limit && n > io.limit ? io.limit : n;
    memcpy(p, source + io.read, *got);
    io.read += *got;
    return 1;
}

int WriteFile(uintptr_t h, const void *p, u32 n, u32 *done, void *overlapped) {
    assert(h == 2 && !overlapped && n && n == io.read - io.written);
    ++io.writes;
    if (io.fault == FULL && io.written) return 0;
    if (io.fault == WRITE_ZERO || io.fault == WRITE_LONG) {
        *done = io.fault == WRITE_ZERO ? 0 : n + 1;
        return 1;
    }
    *done = io.limit && n > 701 ? 701 : n;
    memcpy(dest + io.written, p, *done);
    io.written += *done;
    if (io.cancel_after_write) io.cancel = 1;
    return 1;
}

static u32 progress(int64_t size, int64_t copied, int64_t stream, int64_t offset,
                    u32 number, u32 reason, uintptr_t in, uintptr_t out, void *context) {
    assert(size == io.size && stream == size && copied == io.written && offset == copied);
    assert(number == 1 && reason == (copied == 0) && in == 1 && out == 2 && context == &io);
    assert(copied == (io.callbacks * 65536u > io.size ? io.size : io.callbacks * 65536u));
    ++io.callbacks;
    return copied ? io.action : 0;
}

static void reset(u32 size) {
    memset(&io, 0, sizeof io);
    io.size = size;
    memset(dest, 0xa5, sizeof dest);
}

static u32 run(CopyProgress callback) {
    CopyOptions options = {callback, &io, &io.cancel};
    return copy_bytes(1, 2, buffer, &options);
}

int main(void) {
    for (u32 i = 0; i < sizeof source; ++i)
        source[i] = (unsigned char)(i ^ (i >> 8) ^ (i >> 16));
    const u32 sizes[] = {0, 1, 65535, 65536, 65537, 131071, 131072, 131073, 262144};
    for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; ++i) {
        u32 n = sizes[i];
        reset(n);
        assert(run(progress) == 0 && io.callbacks == 1 + (n + 65535) / 65536);
        assert(io.written == n && !memcmp(source, dest, n) && dest[n] == 0xa5);
        reset(n);
        io.limit = 4093;
        assert(run(NULL) == 0 && io.written == n && !memcmp(source, dest, n));
        assert(dest[n] == 0xa5 && (!n || io.writes >= io.reads));
    }
    reset(131073);
    io.action = 1;
    assert(run(progress) == 1235 && io.written == 65536 && io.callbacks == 2);
    reset(131073);
    io.action = 3;
    assert(run(progress) == 0 && io.written == io.size && io.callbacks == 2);
    reset(131073);
    io.cancel = 1;
    assert(run(progress) == 1235 && !io.reads && !io.callbacks);
    reset(131073);
    io.cancel_after_write = 1;
    assert(run(NULL) == 1235 && io.reads == 1 && io.written == 65536);
    const u32 errors[] = {0, 30, 30, 29, 29, 112, 5};
    for (unsigned i = 1; i < sizeof errors / sizeof *errors; ++i) {
        reset(131073);
        io.limit = 4093;
        io.fault = (enum Fault)i;
        assert(run(NULL) == errors[i]);
        assert(io.written == (i == FULL ? 701 : 0));
    }
    return 0;
}
