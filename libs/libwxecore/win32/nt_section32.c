// SPDX-License-Identifier: MIT
// ntdll sections and mapped files on PE32, as in ntapi64.c for PE32+.
#include "runtime.h"
u32 __stdcall GetLastError(void);
u32 __stdcall VirtualQuery(const void *, u32 *, u32);
u32 __stdcall CreateFileMappingW(u32, void *, u32, u32, u32, const u16 *);
void *__stdcall MapViewOfFileEx(u32, u32, u32, u32, u32, void *);
int __stdcall UnmapViewOfFile(const void *);
u32 __stdcall K32GetMappedFileNameW(uintptr_t, const void *, u16 *, u32);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

enum {
    NT_FAULT = 0xc0000005u,
    NT_BAD_HANDLE = 0xc0000008u,
    NT_BAD_ARG = 0xc000000du,
    NT_CONFLICT = 0xc0000018u,
    NT_NOT_MAPPED = 0xc0000019u,
    NT_DENIED = 0xc0000022u,
    NT_BAD_PROTECTION = 0xc0000045u,
    NT_BAD_IMAGE = 0xc000007bu,
    NT_NOT_SUPPORTED = 0xc00000bbu,
    NT_BAD_ALIGNMENT = 0xc0000220u,
};
typedef struct { u16 length, capacity; u16 *text; } NtString;
typedef struct { u32 length, root; const NtString *name; u32 flags; void *security, *quality; } NtAttributes;

static const u32 CURRENT_PROCESS = UINT32_MAX;

static u32 last_status(void) {
    switch (GetLastError()) {
    case 5: return NT_DENIED;
    case 6: return NT_BAD_HANDLE;
    case 193: return NT_BAD_IMAGE;
    case 487: return NT_CONFLICT;
    default: return NT_BAD_ARG;
    }
}

// Sections without a name. Those with one live in the namespace of Win32.
u32 WIN(NtCreateSection, 28) NtCreateSection(u32 *out, u32 access, const NtAttributes *a, const uint64_t *size,
                                             u32 protection, u32 attributes, u32 file) {
    enum { SEC_IMAGE = 0x1000000, READ_ONLY = 2, EXECUTE = 0x10, EXECUTE_READ = 0x20, INHERIT = 2 };
    struct { u32 length; void *security; int inherit; } sa = {sizeof sa, NULL, 0};
    (void)access; // The handle has all rights of its owner.
    if (!out) return NT_FAULT;
    if (a) {
        if (a->length != sizeof *a) return NT_BAD_ARG;
        if (a->root || (a->name && a->name->length)) return NT_NOT_SUPPORTED;
        sa.security = a->security, sa.inherit = !!(a->flags & INHERIT);
    }
    // The pages of an image have the protection of its sections.
    if (attributes & SEC_IMAGE && (protection == EXECUTE || protection == EXECUTE_READ)) protection = READ_ONLY;
    const uint64_t limit = size ? *size : 0;
    u32 h = CreateFileMappingW(file ? file : UINT32_MAX, &sa, protection | attributes, (u32)(limit >> 32), (u32)limit, NULL);
    if (!h) return last_status();
    *out = h;
    return 0;
}
u32 WIN(NtMapViewOfSection, 40) NtMapViewOfSection(u32 section, u32 process, void **base, u32 zero_bits, u32 commit,
                                                   uint64_t *offset, u32 *size, u32 inherit, u32 type, u32 protection) {
    enum { MAP_COPY = 1, MAP_WRITE = 2, MAP_READ = 4 };
    (void)commit;
    if (!base || !size) return NT_FAULT;
    if (process != CURRENT_PROCESS || zero_bits || type) return NT_NOT_SUPPORTED;
    if (inherit != 1 && inherit != 2) return NT_BAD_ARG; // ViewShare, ViewUnmap
    const u32 access = protection == 4 ? MAP_WRITE | MAP_READ : protection == 8 ? MAP_COPY :
                       protection == 2 || protection == 0x10 || protection == 0x20 ? MAP_READ : 0;
    if (!access) return NT_BAD_PROTECTION;
    const uint64_t from = offset ? *offset : 0;
    if (from & 0xffff) return NT_BAD_ALIGNMENT;
    void *view = MapViewOfFileEx(section, access, (u32)(from >> 32), (u32)from, *size, *base);
    if (!view) return last_status();
    u32 region[7];
    if (VirtualQuery(view, region, sizeof region)) *size = region[3];
    *base = view;
    return 0;
}
// The kernel answers with the record of 64-bit programs. Chromium asks for the
// size of the memory that another process gave it.
u32 WIN(NtQuerySection, 20) NtQuerySection(u32 section, u32 kind, void *out, u32 room, u32 *returned) {
    enum { QUERY_SECTION = 0x12, BASIC = 0, BAD_KIND = 0xc0000003u, BAD_LENGTH = 0xc0000004u };
    struct { uint64_t base; u32 attributes, unused; uint64_t size; } wide;
    struct { u32 base, attributes; uint64_t size; } basic;
    if (kind != BASIC) return BAD_KIND;
    if (room < sizeof basic) return BAD_LENGTH;
    if (!out) return NT_FAULT;
    const u32 status = wxe_call8(QUERY_SECTION, section, BASIC, U(&wide), sizeof wide, 0, 0, 0, 0);
    if (status) return status;
    basic.base = (u32)wide.base, basic.attributes = wide.attributes, basic.size = wide.size;
    __builtin_memcpy(out, &basic, sizeof basic);
    if (returned) *returned = sizeof basic;
    return 0;
}
u32 WIN(NtUnmapViewOfSection, 8) NtUnmapViewOfSection(u32 process, void *base) {
    u32 region[7]; // Any address inside the view names it.
    if (process != CURRENT_PROCESS) return NT_NOT_SUPPORTED;
    return VirtualQuery(base, region, sizeof region) && UnmapViewOfFile(PTR(region[1])) ? 0 : NT_NOT_MAPPED;
}

u32 WIN(K32GetMappedFileNameA, 16) K32GetMappedFileNameA(u32 process, void *address, char *out, u32 room) {
    u16 name[520];
    char text[1040];
    if (!out || !room) {
        SetLastError(out ? 122 : 87);
        return 0;
    }
    if (!K32GetMappedFileNameW(process, address, name, 520)) return 0;
    int n = WideCharToMultiByte(0, 0, name, -1, text, sizeof text, NULL, NULL) - 1;
    if (n < 0) return 0;
    if ((u32)n >= room) {
        n = (int)room - 1;
        SetLastError(122);
    }
    __builtin_memcpy(out, text, (u32)n);
    out[n] = 0;
    return (u32)n;
}
u32 WIN(GetMappedFileNameA, 16) GetMappedFileNameA(u32 process, void *address, char *out, u32 room) {
    return K32GetMappedFileNameA(process, address, out, room);
}
u32 WIN(GetMappedFileNameW, 16) GetMappedFileNameW(u32 process, void *address, u16 *out, u32 room) {
    return K32GetMappedFileNameW(process, address, out, room);
}
