// SPDX-License-Identifier: MIT
#include "cabinet.inc"
typedef struct {
    int size;
    const char *name, *disk, *path;
    void *user;
    int file;
    uint16_t date, time, attr, set, index, folder;
    int error;
} CabNotice;
__declspec(dllimport) void *FDICreate(void *(*)(u32), void (*)(void *), int (*)(const char *, int, int),
                                      u32 (*)(int, void *, u32), u32 (*)(int, const void *, u32),
                                      int (*)(int), int (*)(int, int, int), int, int *);
__declspec(dllimport) int FDICopy(void *, const char *, const char *, int, int (*)(int, CabNotice *), void *,
                                  void *);
__declspec(dllimport) int FDIDestroy(void *);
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
    if (fd != 3 || cursor > sizeof cabinet || n > sizeof cabinet - cursor)
        return ~0u;
    for (u32 i = 0; i < n; i++)
        ((unsigned char *)dst)[i] = cabinet[cursor++];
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
    if (fd != 3 || mode || offset < 0 || (u32)offset > sizeof cabinet)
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
    return FDIDestroy(ctx) && !allocs;
}
