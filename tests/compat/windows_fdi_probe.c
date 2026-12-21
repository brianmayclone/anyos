// SPDX-License-Identifier: MIT
// Linux i386 host test. The actual cabinet code and ABI are compiled together.
// clang -target i386-linux-gnu -nostdlib -static -ffreestanding -fshort-wchar \
//   -fms-extensions -fno-stack-protector -fno-pie -ffunction-sections \
//   -Wl,--gc-sections -Wno-ignored-attributes -Wno-ignored-pragmas -D_M_IX86=600 \
//   -Os tests/compat/windows_fdi_probe.c -o /tmp/fdi-test && /tmp/fdi-test
#include "../../libs/libwxecore/win32/cabinet.c"

static u32 last_error, cursor, end, failed, freed, missing_seek;
static Context storage;
static u8 input[128];
static Error erf;
void __stdcall SetLastError(u32 err) { last_error = err; }

static void *allocate(u32 size) { return size == sizeof storage ? &storage : NULL; }
static void release(void *ptr) { freed += ptr == &storage; }
static intptr_t open_cb(const char *n, int m, int p) { failed++; return -1; }
static int close_cb(intptr_t fd) { failed++; return -1; }
static u32 write_cb(intptr_t fd, const void *buf, u32 n) { failed++; return 0; }
static int seek_cb(intptr_t fd, int offset, int mode) {
    if (fd || mode != 1 || offset < 0 || cursor + offset > end || missing_seek)
        return -1;
    cursor += offset;
    return cursor;
}
static u32 read_cb(intptr_t fd, void *dst, u32 n) {
    if (fd == 42)
        return UINT32_MAX;
    if (fd || !storage.busy || FDIDestroy(&storage) || FDIIsCabinet(&storage, fd, NULL))
        failed++;
    if (n > 3)
        n = 3;
    if (n > end - cursor)
        n = end - cursor;
    for (u32 i = 0; i < n; ++i)
        ((u8 *)dst)[i] = input[cursor++];
    return n;
}
#define CHECK(c) do { if (!(c)) return __LINE__; } while (0)
static int test(void) {
    Context *ctx = FDICreate(allocate, release, open_cb, read_cb, write_cb, close_cb, seek_cb, -1, &erf);
    CHECK(ctx && !erf.failed);
    erf = (Error){8, 77, 1}; // Only extraction updates a prior error.
    CabinetInfo info;
    info.size = 999;
    CHECK(!FDIIsCabinet(ctx, -1, &info) && last_error == 6);
    last_error = 123;
    CHECK(!FDIIsCabinet(ctx, 0, NULL) && last_error == 160);
    last_error = 123;
    CHECK(!FDIIsCabinet(ctx, 42, &info));
    end = sizeof input;
    CHECK(!FDIIsCabinet(ctx, 0, &info) && last_error == 123);
    CHECK(info.size == 999 && !ctx->busy);
    u8 *h = input + 5;
    h[0] = 'M'; h[1] = 'S'; h[2] = 'C'; h[3] = 'F';
    h[8] = 100; h[16] = 44; h[24] = 3; h[25] = 1;
    h[26] = 1; h[28] = 2; h[32] = 0x34; h[33] = 0x12; h[34] = 9;
    cursor = 5;
    CHECK(FDIIsCabinet(ctx, 0, &info));
    CHECK(info.size == 100 && info.folders == 1 && info.files == 2);
    CHECK(info.set == 0x1234 && info.index == 9);
    CHECK(!info.reserve && !info.previous && !info.next && cursor == 41);
    h[30] = 7; h[16] = 60; h[36] = 2; h[38] = 2;
    h[42] = 'a'; h[44] = 'b'; h[46] = 'c'; h[48] = 'd';
    cursor = 5;
    CHECK(FDIIsCabinet(ctx, 0, &info) && cursor == 55);
    CHECK(info.reserve == 1 && info.previous == 1 && info.next == 1);
    CHECK(last_error == 123);
    for (end = 5; end < 55; end++) {
        cursor = 5;
        CHECK(!FDIIsCabinet(ctx, 0, &info) && erf.failed && !ctx->busy);
        CHECK(erf.operation == 8 && erf.type == 77 && erf.failed == 1);
    }
    missing_seek = 1;
    cursor = 5;
    CHECK(!FDIIsCabinet(ctx, 0, &info));
    missing_seek = 0;
    h[49] = 'e';
    cursor = 5;
    end = sizeof input;
    CHECK(!FDIIsCabinet(ctx, 0, &info) && cursor == 55);
    h[24] = 4;
    cursor = 5;
    CHECK(!FDIIsCabinet(ctx, 0, &info));
    CHECK(erf.operation == 8 && erf.type == 77 && erf.failed == 1);
    CHECK(FDIDestroy(ctx) && freed == 1 && !failed);
    return 0;
}
__attribute__((force_align_arg_pointer)) void _start(void) {
    int code = test();
    __asm__ volatile ("int $0x80" :: "a"(1), "b"(code) : "memory");
    __builtin_unreachable();
}
