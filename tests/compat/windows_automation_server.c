// SPDX-License-Identifier: MIT
// The same literal PE32 request and response must work on both native ABIs.
// Build alongside win32/automation.c with -ffreestanding -fshort-wchar
// -fno-stack-protector -fno-builtin -Os -ffunction-sections -fdata-sections
// -Wl,--gc-sections -nostdlib -static and either -m32 or -m64.
#include "../../libs/libwxecore/win32/automation.h"
#include "../../libs/libwxecore/automation_wire.h"

#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)
static uintptr_t *arena;
static unsigned used, live;
void *malloc(size_t size) {
    unsigned words = (size + sizeof(uintptr_t) - 1) / sizeof(uintptr_t);
    if (words + 1 > 128 - used) return NULL;
    ++live;
    arena[used++] = 1;
    void *result = arena + used;
    used += words;
    return result;
}
void free(void *p) {
    if (!p) return;
    if (((uintptr_t *)p)[-1] != 1) __builtin_trap();
    ((uintptr_t *)p)[-1] = 0;
    --live;
}
void *memset(void *dst, int c, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = c;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = ((const uint8_t *)src)[i];
    return dst;
}

static int check(void) {
    uintptr_t storage[128];
    arena = storage;
    const WxeMethod m = {-3, 7, 1, 7, 7, {
        {8,1,0,1}, {11,1,0,1}, {3,1,0,1}, {29,1,1,1},
        {11,2,1,1}, {3,2,1,1}, {8,10,1,1}
    }};
#define SIGNATURE 0xfd,0xff,0xff,0xff, 8,1,0, 11,1,0, 3,1,0, 29,1,1, 11,2,1, 3,2,1, 8,10,1
    static const uint8_t request[] = {
        7,1,7,1,SIGNATURE, 5,0,0,0,'a',0,0,0,'b', 0xff,0xff, 2,0,0,0x80, 0,0,0,0
    };
    static const uint8_t response[] = {
        7,1,7,2,SIGNATURE, 1,0,0,0, 0xff,0xff, 1,0,0,0x80, 3,0,0,0,'x',0,'y'
    };
    WxeDecodedArgs d;
    uint8_t buf[sizeof response];
    uint32_t len = sizeof buf;
    CHECK(wxe_wire_decode_request(&m, request, sizeof request - 1, &d) == WXE_WIRE_INVALID);
    CHECK(!live);
    CHECK(!wxe_wire_decode_request(&m, request, sizeof request, &d));
    CHECK(d.args[0] == d.values[0] && SysStringByteLen((u16 *)d.args[0]) == 5);
    CHECK(((char *)d.args[0])[4] == 'b' && d.args[1] == UINT32_MAX);
    CHECK(d.args[2] == 0x80000002 && !d.args[3]);
    for (unsigned i = 4; i < 7; ++i) CHECK(d.args[i] == (uintptr_t)&d.values[i]);
#if UINTPTR_MAX > UINT32_MAX && defined(__linux__)
    CHECK(d.args[0] > UINT32_MAX && d.args[6] > UINT32_MAX);
#endif
    *(u16 *)d.args[4] = 0xffff;
    *(u32 *)d.args[5] = 0x80000001;
    *(u16 **)d.args[6] = SysAllocStringByteLen("x\0y", 3);
    CHECK(live == 2);
    CHECK(!wxe_wire_encode_reply(&m, &d, 1, buf, &len) && len == sizeof response);
    for (unsigned i = 0; i < len; ++i) CHECK(buf[i] == response[i]);
    wxe_wire_free(&d);
    CHECK(!live);
    return 0;
}

__attribute__((force_align_arg_pointer, noreturn)) void _start(void) {
    int rc = check();
#if defined(__x86_64__)
    __asm__ volatile ("syscall" :: "a"(60), "D"(rc) : "rcx", "r11", "memory");
#else
    __asm__ volatile ("int $0x80" :: "a"(1), "b"(rc) : "memory");
#endif
    __builtin_unreachable();
}
