// SPDX-License-Identifier: MIT
#include "cabinet.inc"
#include "windows_fdi.h"
static const unsigned char *cab_data = cabinet;
static unsigned cab_size = sizeof cabinet;
static unsigned cursor, delivered, closed, allocs;
static void *cab_alloc(u32 n) {
    void *p = HeapAlloc(GetProcessHeap(), 0, n);
    if (p)
        allocs++;
    return p;
}
static void cab_free(void *p) {
    if (HeapFree(GetProcessHeap(), 0, p))
        allocs--;
}
static int cab_open(const char *file, int mode, int perm) {
    (void)mode;
    (void)perm;
    cursor = 0;
    return file[0] == 'a' ? 3 : -1;
}
static u32 cab_read(int fd, void *dst, u32 n) {
    if (fd != 3 || cursor > cab_size || n > cab_size - cursor)
        return ~0u;
    for (u32 i = 0; i < n; i++)
        ((unsigned char *)dst)[i] = cab_data[cursor++];
    return n;
}
static u32 cab_write(int fd, const void *src, u32 n) {
    if (fd != 4)
        return ~0u;
    for (u32 i = 0; i < n; i++)
        if (((const unsigned char *)src)[i] != (unsigned char)delivered++)
            return ~0u;
    return n;
}
static int cab_close(int fd) {
    if (fd == 3)
        closed++;
    return 0;
}
static int cab_seek(int fd, int offset, int mode) {
    if (fd != 3 || mode || offset < 0 || (u32)offset > cab_size)
        return -1;
    return cursor = offset;
}
static int cab_notice(int event, CabNotice *n) {
    if (n->user != &delivered)
        return -1;
    if (event == 0)
        return n->set == 7 ? 0 : -1;
    if (event == 2)
        return n->size == 33792 && n->name[0] == 't' ? 4 : -1;
    if (event == 3)
        return n->file == 4 ? 1 : -1;
    return -1;
}
static int cabinet_test(void) {
    int err[3];
    void *ctx = FDICreate(cab_alloc, cab_free, cab_open, cab_read, cab_write, cab_close, cab_seek, -1, err);
    if (!ctx || !FDICopy(ctx, "a.cab", "", 0, cab_notice, 0, &delivered) || delivered != 33792 ||
        closed != 1 || err[2])
        return 0;
    cabinet[sizeof cabinet - 1] ^= 1;
    if (FDICopy(ctx, "a.cab", "", 0, cab_notice, 0, &delivered) || err[0] != 4 || !err[2] ||
        delivered != 33792 || closed != 2)
        return 0;
    for (unsigned aligned = 0; aligned < 2; ++aligned) {
        cab_data = aligned ? lzx1 : lzx0;
        cab_size = aligned ? sizeof lzx1 : sizeof lzx0;
        delivered = 0;
        if (!FDICopy(ctx, "a.cab", "", 0, cab_notice, 0, &delivered) ||
            delivered != 33792 || err[2] || closed != 3 + aligned)
            return 0;
    }
    // Remove the second frame's packed data while keeping its declared
    // output size. The codec must reject it before any file callback.
    delivered = 0;
    lzx1[cab_size - 6] = 0;
    if (FDICopy(ctx, "a.cab", "", 0, cab_notice, 0, &delivered) ||
        err[0] != 4 || !err[2] || delivered || closed != 5)
        return 0;
    return FDIDestroy(ctx) && !allocs;
}
