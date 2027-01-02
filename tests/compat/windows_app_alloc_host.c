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
static void *read_only;
int IsBadWritePtr(void *p, size_t n) {
    assert(n == sizeof(uintptr_t));
    return p == read_only || (uintptr_t)p < 65536;
}
#include "../../libs/libwxecore/win32/app_alloc.h"

static u32 error, calls, reports, race, queries;
static u32 expect_kind = 0x3000, expect_protect = 4;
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
    assert(bytes == 4096 && kind == expect_kind && protect == expect_protect);
    if (race) {
        race = 0;
        return app_error(487);
    }
    return address ? address : (void *)start;
}
// Failures of exact replacement and preservation must never fall back
// to an ordinary map or unmap.
static u32 maps, replacements, unmaps, restores, reject;
static const uintptr_t section = 0x1234567887654321ULL;
void *WxeMapViewAt(uintptr_t handle, u32 access, u32 high, u32 low, size_t bytes, void *at) {
    ++maps;
    assert(handle == section && access == 4 && high == 3 && low == 65536 && bytes == 65536);
    if (race) {
        race = 0;
        return app_error(487);
    }
    return at;
}
void *WxeReplaceView(uintptr_t handle, u32 access, u32 high, u32 low, size_t bytes, void *at) {
    ++replacements;
    assert(handle == section && access == 2 && high == 2 && low == 4096 && bytes == 4096);
    return reject ? app_error(487) : at;
}
int WxePreserveView(void *base) {
    ++restores;
    assert(base == (void *)(start + 4096));
    if (reject) SetLastError(87);
    return !reject;
}
int UnmapViewOfFile(const void *base) {
    ++unmaps;
    assert(base == (void *)(start + 0x400000));
    return 1;
}

static void allocation_checks(void) {
    void *base = NULL;
    size_t size = 1;
    SetLastError(123);
    assert(NtAllocateVirtualMemoryEx(UINTPTR_MAX, NULL, &size, 0x3000, 4, NULL, 0) == 0xc0000005u);
    assert(NtAllocateVirtualMemoryEx(UINTPTR_MAX, &base, NULL, 0x3000, 4, NULL, 0) == 0xc0000005u);
    read_only = &base;
    assert(NtAllocateVirtualMemoryEx(UINTPTR_MAX, &base, &size, 0x3000, 4, NULL, 0) == 0xc0000005u);
    read_only = &size;
    assert(NtAllocateVirtualMemoryEx(UINTPTR_MAX, &base, &size, 0x3000, 4, NULL, 0) == 0xc0000005u);
    read_only = NULL;
    assert(!base && size == 1 && error == 123 && calls == 3);
    assert(!NtAllocateVirtualMemoryEx(UINTPTR_MAX, &base, &size, 0x3000, 4, NULL, 0));
    assert(base == (void *)start && size == 4096 && error == 123);
    size = 42;
    race = 1;
    assert(NtAllocateVirtualMemoryEx(0, &base, &size, 0x3000, 4, NULL, 0) == 0xc0000018u);
    assert(base == (void *)start && size == 42 && error == 123);
    assert(NtAllocateVirtualMemoryEx(5, &base, &size, 0x3000, 4, NULL, 0) == 0xc0000008u);
    size = SIZE_MAX;
    assert(NtAllocateVirtualMemoryEx(0, &base, &size, 0x3000, 4, NULL, 0) == 0xc000000du);
    assert(size == SIZE_MAX && error == 123);

    expect_kind = 0x42000;
    expect_protect = 1;
    assert(!VirtualAlloc2(0, NULL, 4096, 0x42000, 4, NULL, 0) && error == 87);
    assert(VirtualAlloc2(0, NULL, 4096, 0x42000, 1, NULL, 0) == (void *)start);
    expect_kind = 0x7000;
    expect_protect = 4;
    base = (void *)(start + 4096);
    assert(!VirtualAlloc2(0, NULL, 4096, 0x7000, 4, NULL, 0) && error == 87);
    assert(VirtualAlloc2FromApp(0, base, 4096, 0x7000, 4, NULL, 0) == base);
    assert(calls == 7);
}

// Chromium returns unused pages with MEM_RESET through this call and stops
// if that fails. Inside a reservation a page boundary is enough.
static void page_checks(void) {
    void *page = (void *)(start + 4096);
    u32 before = calls;
    expect_kind = 0x80000;
    expect_protect = 4;
    assert(VirtualAlloc2(UINTPTR_MAX, (void *)start, 4096, 0x80000, 4, NULL, 0) == (void *)start);
    assert(VirtualAlloc2(0, page, 4096, 0x80000, 4, NULL, 0) == page);
    expect_kind = 0x1000;
    assert(VirtualAlloc2(0, page, 4096, 0x1000, 4, NULL, 0) == page);
    assert(calls == before + 3);
    // A reset names its pages and goes with no other flag.
    assert(!VirtualAlloc2(0, NULL, 4096, 0x80000, 4, NULL, 0) && error == 87);
    assert(!VirtualAlloc2(0, (void *)start, 4096, 0x81000, 4, NULL, 0) && error == 50);
    assert(!VirtualAlloc2(0, (void *)start, 4096, 0x180000, 4, NULL, 0) && error == 50);
    assert(!VirtualAlloc2(0, (char *)page + 1, 4096, 0x80000, 4, NULL, 0) && error == 87);
    // A new reservation still starts at the allocation granularity.
    assert(!VirtualAlloc2(0, page, 4096, 0x2000, 4, NULL, 0) && error == 87);
    assert(!VirtualAlloc2(0, page, 4096, 0x3000, 4, NULL, 0) && error == 87);
    assert(calls == before + 3);
}

static void view_checks(void) {
    AppAddressRequirements req = {start, start + 0x40ffff, 0x200000};
    AppParameter param = {1, &req};
    const uint64_t offset = 0x300010000ULL;
    void *chosen = (void *)(start + 0x400000);
    race = 1;
    assert(MapViewOfFile3(section, UINTPTR_MAX, NULL, offset, 65536, 0, 2, &param, 1) == chosen);
    assert(maps == 2 && replacements == 0);
    req.high = start + 0x1fffff;
    assert(!MapViewOfFile3(section, 0, NULL, offset, 65536, 0, 2, &param, 1) && error == 8);
    assert(UnmapViewOfFile2(0, chosen, 0) && unmaps == 1);

    // Non-granular base and offset are allowed only for a replacement.
    void *base = (void *)(start + 4096);
    const uint64_t off = 0x200001000ULL;
    assert(!MapViewOfFile3(section, 0, base, off, 4096, 0, 4, NULL, 0) && error == 87);
    assert(!MapViewOfFile3(section, 0, base, off, 4096, 0x4000, 4, &param, 1) && error == 87);
    assert(!MapViewOfFile3(section, 0, base, off, 0, 0x4000, 4, NULL, 0) && error == 87);
    assert(!MapViewOfFile3(section, 5, base, off, 4096, 0x4000, 4, NULL, 0) && error == 6);
    assert(!UnmapViewOfFile2(5, base, 2) && error == 6);
    assert(!UnmapViewOfFile2(0, base, 4) && error == 87);
    reject = 1;
    assert(!MapViewOfFile3(section, 0, base, off, 4096, 0x4000, 4, NULL, 0) && error == 487);
    assert(!UnmapViewOfFile2(UINTPTR_MAX, base, 2) && error == 87);
    reject = 0;
    assert(MapViewOfFile3(section, 0, base, off, 4096, 0x4000, 4, NULL, 0) == base);
    assert(UnmapViewOfFile2(UINTPTR_MAX, base, 2));
    assert(maps == 2 && replacements == 2 && unmaps == 1 && restores == 2);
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
    allocation_checks();
    page_checks();
    view_checks();
}
