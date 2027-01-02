// SPDX-License-Identifier: MIT
// Extended allocation for PE32+ applications. Use VirtualAlloc for the
// actual reservation so competing threads cannot replace a live mapping.
#pragma once

DISPATCH_IMPORT int IsBadWritePtr(void *, size_t);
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

DISPATCH_IMPORT void *WxeMapViewAt(uintptr_t, u32, u32, u32, size_t, void *);
DISPATCH_IMPORT void *WxeReplaceView(uintptr_t, u32, u32, u32, size_t, void *);
DISPATCH_IMPORT int WxePreserveView(void *);
DISPATCH_IMPORT int UnmapViewOfFile(const void *);

typedef struct {
    uintptr_t section;
    uint64_t offset;
    u32 access;
} AppMapping;

static void *app_place(void *at, size_t bytes, u32 kind, u32 protect, const AppMapping *map) {
    if (!map) return VirtualAlloc(at, bytes, kind, protect);
    return (kind == 0x4000 ? WxeReplaceView : WxeMapViewAt)(
        map->section, map->access, (u32)(map->offset >> 32), (u32)map->offset, bytes, at);
}

static void *app_range(AppAddressRequirements r, size_t bytes, u32 kind, u32 protect,
                       const AppMapping *map) {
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
    if (!map) kind |= 0x2000;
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
        void *base = app_place((void *)at, bytes, kind, protect, map);
        if (base || GetLastError() != 487) return base;
        // A competing allocation changed the gap. Query the next candidate.
        next = at + alignment;
    }
    return app_error(8);
}

static void *app_allocate(uintptr_t process, void *address, size_t bytes, u32 kind,
        u32 protect, const AppParameter *params, u32 count, int from_app, const AppMapping *map) {
    if (process && process != UINTPTR_MAX) return app_error(6);
    int replace = (kind & 0x4000) != 0;
    // MEM_RESET and a commit work on pages of an existing reservation. Only
    // a new reservation and a view start at the allocation granularity.
    int reset = !map && kind == 0x80000;
    int pages = replace || reset || (!map && (kind & ~0x100000u) == 0x1000);
    if ((count && !params) || (replace && (!address || !bytes)) || (reset && !address) ||
        ((uintptr_t)address & (pages ? 4095 : 65535))) return app_error(87);
    if (!map) {
        if (!bytes || (bytes & 4095) || (protect != 1 && protect != 2 && protect != 4 &&
            (from_app || (protect != 16 && protect != 32 && protect != 64)))) return app_error(87);
        u32 op = kind & ~0x100000u;
        if (replace) {
            if (kind != 0x6000 && kind != 0x7000) return app_error(87);
        } else if (op == 0x42000) {
            if (protect != 1) return app_error(87);
        } else if (!reset && op != 0x1000 && op != 0x2000 && op != 0x3000) return app_error(50);
    }
    if (count) {
        if (count != 1 || params->type != 1) return app_error(50);
        if (!params->address) return app_error(87);
        AppAddressRequirements r = *params->address;
        if (r.low || r.high || r.alignment) {
            if (address || !bytes) return app_error(87);
            if (kind & 0x100000) return app_error(50); // constrained MEM_TOP_DOWN
            return app_range(r, bytes, kind, protect, map);
        }
    }
    return app_place(address, bytes, kind, protect, map);
}

DISPATCH_IMPORT void OutputDebugStringA(const char *);
static char *app_hex(char *out, uint64_t value) {
    if (value >= 16) out = app_hex(out, value >> 4);
    *out++ = "0123456789abcdef"[value & 15];
    return out;
}

WIN(VirtualAlloc2FromApp, 28) void *VirtualAlloc2FromApp(uintptr_t process, void *address,
        size_t bytes, u32 kind, u32 protect, const AppParameter *params, u32 count) {
    void *result = app_allocate(process, address, bytes, kind, protect, params, count, 1, NULL);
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

WIN(VirtualAlloc2, 28) void *VirtualAlloc2(uintptr_t process, void *address, size_t bytes,
        u32 kind, u32 protect, const AppParameter *params, u32 count) {
    return app_allocate(process, address, bytes, kind, protect, params, count, 0, NULL);
}

WIN(NtAllocateVirtualMemoryEx, 28) u32 NtAllocateVirtualMemoryEx(uintptr_t process, void **base,
        size_t *size, u32 kind, u32 protect, const AppParameter *params, u32 count) {
    if (!base || !size || IsBadWritePtr(base, sizeof *base) || IsBadWritePtr(size, sizeof *size))
        return 0xc0000005;
    size_t bytes = *size;
    if (!bytes || bytes > SIZE_MAX - 4095) return 0xc000000d;
    bytes = (bytes + 4095) & ~(size_t)4095;
    u32 saved = GetLastError();
    void *result = VirtualAlloc2(process, *base, bytes, kind, protect, params, count);
    u32 error = GetLastError();
    SetLastError(saved);
    if (!result) {
        switch (error) {
        case 6: return 0xc0000008;
        case 8: return 0xc0000017;
        case 50: return 0xc00000bb;
        case 487: return 0xc0000018;
        case 1655: return 0xc0000604;
        default: return 0xc000000d;
        }
    }
    *base = result;
    *size = bytes;
    return 0;
}

WIN(MapViewOfFile3, 36) void *MapViewOfFile3(uintptr_t section, uintptr_t process,
        void *base, uint64_t offset, size_t bytes, u32 kind, u32 protection,
        const AppParameter *params, u32 count) {
    if (kind != 0 && kind != 0x4000) return app_error(50);
    if ((offset & (kind ? 4095 : 65535)) || (bytes & 4095)) return app_error(87);
    u32 access = protection == 2 ? 4 : protection == 4 ? 2 : protection == 8 ? 1 : 0;
    if (!access || (kind && access == 1)) return app_error(50);
    AppMapping map = {section, offset, access};
    return app_allocate(process, base, bytes, kind, protection, params, count, 0, &map);
}

WIN(UnmapViewOfFile2, 12) int UnmapViewOfFile2(uintptr_t process, void *base, u32 flags) {
    if (process && process != UINTPTR_MAX) { SetLastError(6); return 0; }
    if (flags == 2) return WxePreserveView(base);
    if (!flags) return UnmapViewOfFile(base);
    SetLastError(87);
    return 0;
}
