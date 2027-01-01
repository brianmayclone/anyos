// SPDX-License-Identifier: MIT
// Extended allocation for PE32+ applications. Use VirtualAlloc for the
// actual reservation so competing threads cannot replace a live mapping.
#pragma once

DISPATCH_IMPORT size_t VirtualQuery(const void *, void *, size_t);
DISPATCH_IMPORT u32 GetLastError(void);

typedef struct {
    uintptr_t low, high, alignment;
} AppAddressRequirements;
typedef struct {
    uint64_t type;
    const AppAddressRequirements *address;
} AppParameter;
typedef struct {
    uintptr_t base, allocation;
    u32 initial;
    size_t size;
    u32 state, protect, type;
} AppRegion;
_Static_assert(sizeof(AppRegion) == 48, "MEMORY_BASIC_INFORMATION64");

static void *app_error(u32 code) {
    SetLastError(code);
    return NULL;
}

static void *app_range(AppAddressRequirements r, size_t bytes, u32 kind, u32 protect) {
    // Match the explicit reservation window in memory/vma/reservation.rs.
    const uintptr_t first = 0x100000000ULL, limit = 0x7ffe00000000ULL;
    const uintptr_t alignment = r.alignment ? r.alignment : 65536;
    if ((r.low & 65535) || (r.high && (r.high & 65535) != 65535) ||
        r.high > 0x7ffffffeffffULL || (r.high && r.low > r.high) ||
        alignment < 65536 || (alignment & (alignment - 1)))
        return app_error(87);
    uintptr_t end = r.high && r.high < limit ? r.high + 1 : limit;
    uintptr_t next = r.low > first ? r.low : first;
    // A commit with a null base must make its own reservation. Never
    // recommit a page another caller obtained after our query.
    kind |= 0x2000;
    for (unsigned steps = 0; steps < 4096 && next < end; ++steps) {
        uintptr_t at = (next + alignment - 1) & ~(alignment - 1);
        if (at >= end || bytes > end - at) break;
        AppRegion region;
        if (VirtualQuery((void *)at, &region, sizeof region) != sizeof region ||
            region.base > at || region.size <= at - region.base ||
            region.size > UINTPTR_MAX - region.base)
            return app_error(487);
        next = region.base + region.size;
        if (region.state != 0x10000 || bytes > next - at) continue; // MEM_FREE
        void *base = VirtualAlloc((void *)at, bytes, kind, protect);
        if (base || GetLastError() != 487) return base;
        // A competing allocation changed the gap. Query the next candidate.
        next = at + alignment;
    }
    return app_error(8);
}

static void *app_allocate(uintptr_t process, void *address,
        size_t bytes, u32 kind, u32 protect, const AppParameter *params, u32 count) {
    if (process && process != UINTPTR_MAX) return app_error(6);
    if (!bytes || (bytes & 4095) || ((uintptr_t)address & 65535) ||
        (protect != 1 && protect != 2 && protect != 4) || (count && !params))
        return app_error(87);
    if (kind & ~(0x3000u | 0x100000u) || !(kind & 0x3000)) return app_error(50);
    if (count) {
        if (count != 1 || params->type != 1) return app_error(50);
        if (!params->address) return app_error(87);
        AppAddressRequirements r = *params->address;
        if (r.low || r.high || r.alignment) {
            if (address) return app_error(87);
            if (kind & 0x100000) return app_error(50); // constrained MEM_TOP_DOWN
            return app_range(r, bytes, kind, protect);
        }
    }
    return VirtualAlloc(address, bytes, kind, protect);
}

DISPATCH_IMPORT void OutputDebugStringA(const char *);
static char *app_hex(char *out, uint64_t value) {
    if (value >= 16) out = app_hex(out, value >> 4);
    *out++ = "0123456789abcdef"[value & 15];
    return out;
}

WIN(VirtualAlloc2FromApp, 28) void *VirtualAlloc2FromApp(uintptr_t process, void *address,
        size_t bytes, u32 kind, u32 protect, const AppParameter *params, u32 count) {
    void *result = app_allocate(process, address, bytes, kind, protect, params, count);
    if (!result) {
        u32 error = GetLastError();
        // Keep driver diagnostics bounded. Never log handles or addresses.
        static u32 reports;
        if (__atomic_load_n(&reports, __ATOMIC_RELAXED) < 8 &&
            __atomic_fetch_add(&reports, 1, __ATOMIC_RELAXED) < 8) {
            static const char prefix[] = "VirtualAlloc2FromApp hex bytes/type/protect/count/fixed/error ";
            char text[176];
            __builtin_memcpy(text, prefix, sizeof prefix - 1);
            char *p = text + sizeof prefix - 1;
            p = app_hex(p, bytes); *p++ = '/';
            p = app_hex(p, kind); *p++ = '/';
            p = app_hex(p, protect); *p++ = '/';
            p = app_hex(p, count); *p++ = '/';
            p = app_hex(p, address != NULL); *p++ = '/';
            p = app_hex(p, error);
            *p++ = '\n';
            *p = 0;
            OutputDebugStringA(text);
            SetLastError(error);
        }
    }
    return result;
}
