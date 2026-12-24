// SPDX-License-Identifier: MIT
#include "cabinet.inc"
#include "windows_fdi.h"
static const unsigned char *cab_data = cabinet;
static unsigned cab_size = sizeof cabinet;
static unsigned cursor, delivered, closed, allocs;
static void *cab_alloc(uint32_t n) {
    void *p = HeapAlloc(GetProcessHeap(), 0, n);
    if (p)
        allocs++;
    return p;
}
static void cab_free(void *p) {
    if (HeapFree(GetProcessHeap(), 0, p))
        allocs--;
}
static intptr_t cab_open(const char *file, int mode, int perm) {
    (void)mode;
    (void)perm;
    cursor = 0;
    return file[0] == 'a' ? 3 : -1;
}
static uint32_t cab_read(intptr_t fd, void *dst, uint32_t n) {
    if (fd != 3 || cursor > cab_size || n > cab_size - cursor)
        return ~0u;
    for (uint32_t i = 0; i < n; i++)
        ((unsigned char *)dst)[i] = cab_data[cursor++];
    return n;
}
static uint32_t cab_write(intptr_t fd, const void *src, uint32_t n) {
    if (fd != 4)
        return ~0u;
    for (uint32_t i = 0; i < n; i++)
        if (((const unsigned char *)src)[i] != (unsigned char)delivered++)
            return ~0u;
    return n;
}
static int cab_close(intptr_t fd) {
    if (fd == 3)
        closed++;
    return 0;
}
static int cab_seek(intptr_t fd, int offset, int mode) {
    if (fd != 3 || mode || offset < 0 || (uint32_t)offset > cab_size)
        return -1;
    return cursor = offset;
}
static intptr_t cab_notice(int event, CabNotice *n) {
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

typedef uint32_t (__stdcall *CabCallback)(void *, uint32_t, uintptr_t, uintptr_t);
__declspec(dllimport) int __stdcall SetupIterateCabinetW(const uint16_t *, uint32_t, CabCallback, void *);
static uint16_t cab_dest[260];
static uint32_t cab_action, cab_step;
static uint32_t __stdcall cab_callback(void *user, uint32_t event, uintptr_t param, uintptr_t source) {
    if (user != &cab_step || !param)
        return 87;
    if (event == 0x10 && cab_step == 0 && !source) {
        const struct { const uint16_t *dir, *file, *disk; uint16_t set, index; } *info = (void *)param;
        if (!info->dir || !info->file || info->set != 7)
            return 87;
        ++cab_step;
        return 0;
    }
    if (event == 0x11 && cab_step == 1 && source) {
        struct {
            const uint16_t *name;
            uint32_t size, error;
            uint16_t date, time, attributes, target[260];
        } *member = (void *)param;
        if (!member->name || *member->name != 't' || member->size != 33792 || member->error)
            return 87;
        ++cab_step;
        for (unsigned i = 0; i < 260; ++i)
            member->target[i] = cab_dest[i];
        return cab_action;
    }
    if (event == 0x13 && cab_step == 2 && !source) {
        const struct { const uint16_t *target, *source; uint32_t error, flags; } *paths = (void *)param;
        if (!paths->target || !paths->source || paths->error)
            return 87;
        ++cab_step;
        return 0;
    }
    return 87;
}

static int setup_cabinet_case(const unsigned char *data_in, unsigned len) {
    uint16_t dir[260], src[260];
    unsigned done;
    cab_step = 0;
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"SRC", 0, src) ||
        !GetTempFileNameW(dir, L"DST", 0, cab_dest))
        return 0;
    uintptr_t file = CreateFileW(src, 0x40000000, 0, 0, 3, 0, 0);
    if (file == UINTPTR_MAX || !WriteFile(file, data_in, len, &done, 0) || done != len ||
        !CloseHandle(file) || SetupIterateCabinetW(src, 1, cab_callback, &cab_step) ||
        GetLastError() != 87)
        return 0;
    cab_action = 0;
    if (SetupIterateCabinetW(src, 0, cab_callback, &cab_step) || cab_step != 2 || GetLastError() != 995)
        return 0;
    cab_action = 2;
    cab_step = 0;
    if (!SetupIterateCabinetW(src, 0, cab_callback, &cab_step) || cab_step != 2)
        return 0;
    cab_action = 1;
    cab_step = 0;
    if (!SetupIterateCabinetW(src, 0, cab_callback, &cab_step) || cab_step != 3)
        return 0;
    file = CreateFileW(cab_dest, 0x80000000, 1, 0, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return 0;
    unsigned char data[1024];
    for (unsigned i = 0; i < 33; ++i) {
        if (!ReadFile(file, data, sizeof data, &done, 0) || done != sizeof data)
            return 0;
        for (unsigned j = 0; j < sizeof data; ++j)
            if (data[j] != (unsigned char)j)
                return 0;
    }
    return ReadFile(file, data, 1, &done, 0) && !done && CloseHandle(file) &&
           DeleteFileW(src) && DeleteFileW(cab_dest);
}

static int setup_cabinet_test(void) {
    if (!setup_cabinet_case(cabinet, sizeof cabinet) || !setup_cabinet_case(lzx1, sizeof lzx1))
        return 0;
    return setup_cabinet_case(lzx0, sizeof lzx0);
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
    cabinet[sizeof cabinet - 1] ^= 1;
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
    const unsigned char packed = lzx1[cab_size - 6];
    lzx1[cab_size - 6] = 0;
    if (FDICopy(ctx, "a.cab", "", 0, cab_notice, 0, &delivered) ||
        err[0] != 4 || !err[2] || delivered || closed != 5)
        return 0;
    lzx1[cab_size - 6] = packed;
    // A failed copy must leave the context usable for stored folders too.
    cab_data = stored_cab;
    cab_size = sizeof stored_cab;
    delivered = 0;
    if (!FDICopy(ctx, "a.cab", "", 0, cab_notice, 0, &delivered) ||
        delivered != 33792 || err[2] || closed != 6)
        return 0;
    return FDIDestroy(ctx) && !allocs && setup_cabinet_test();
}
