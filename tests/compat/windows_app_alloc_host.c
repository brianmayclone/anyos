// SPDX-License-Identifier: MIT
// cc -std=c11 -Wall -Wextra -Werror tests/compat/windows_app_alloc_host.c -o /tmp/app-alloc
#include <assert.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>
#define DISPATCH_IMPORT
#define WIN(name, bytes)
typedef uint32_t u32;
void *VirtualAlloc(void *, size_t, u32, u32);
void SetLastError(u32);
#include "../../libs/libwxecore/win32/app_alloc.h"

static u32 error, calls, reports, race, queries;
static const uintptr_t start = 0x200000000ULL;
void SetLastError(u32 e) { error = e; }
u32 GetLastError(void) { return error; }
void OutputDebugStringA(const char *text) {
    assert(strstr(text, "VirtualAlloc2FromApp") && !strstr(text, "200000000"));
    ++reports;
    error = 0;
}
size_t VirtualQuery(const void *p, void *out, size_t n) {
    ++queries;
    AppRegion *r = out;
    assert(n == sizeof *r);
    r->base = (uintptr_t)p;
    r->size = r->base == start ? 65536 : 0x800000;
    r->state = r->base == start ? 0x2000 : 0x10000;
    return n;
}
void *VirtualAlloc(void *address, size_t bytes, u32 kind, u32 protect) {
    ++calls;
    assert(bytes == 4096 && kind == 0x3000 && protect == 4);
    if (race) {
        race = 0;
        return app_error(487);
    }
    return address ? address : (void *)start;
}
int main(void) {
    AppAddressRequirements req = {start, start + 0x5fffff, 0x200000};
    AppParameter param = {1, &req};
    assert(VirtualAlloc2FromApp(0, NULL, 4096, 0x3000, 4, NULL, 0) == (void *)start);
    race = 1;
    assert(VirtualAlloc2FromApp(UINTPTR_MAX, NULL, 4096, 0x1000, 4, &param, 1)
           == (void *)(start + 0x400000));
    assert(calls == 3 && queries == 3 && reports == 0);
    req.high = start + 0x1fffff;
    assert(!VirtualAlloc2FromApp(0, NULL, 4096, 0x3000, 4, &param, 1) && error == 8);
    req.alignment = 0x30000;
    assert(!VirtualAlloc2FromApp(0, NULL, 4096, 0x3000, 4, &param, 1) && error == 87);
    param.type = 2;
    assert(!VirtualAlloc2FromApp(0, NULL, 4096, 0x3000, 4, &param, 1) && error == 50);
    for (unsigned i = 0; i < 10; ++i)
        assert(!VirtualAlloc2FromApp(0, NULL, 4096, 0x3000, 0x40, NULL, 0) && error == 87);
    assert(reports == 8 && calls == 3);
}
