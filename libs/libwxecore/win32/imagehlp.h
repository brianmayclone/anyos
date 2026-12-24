// SPDX-License-Identifier: MIT
// Win64 loaded-image queries. WXE maps a PE image section by section.
// Revalidate every region traversed, including ranges spanning protections.
DISPATCH_IMPORT size_t VirtualQuery(const void *, void *, size_t);
typedef struct {
    uintptr_t base, allocation;
    u32 initial, partition;
    size_t size;
    u32 state, protect, type, pad;
} ImageRegion;
_Static_assert(sizeof(ImageRegion) == 48, "Win64 MEMORY_BASIC_INFORMATION");

static const uint8_t *image_span(uintptr_t image, u32 offset, u32 bytes) {
    if (!image || !bytes || image > UINTPTR_MAX - offset ||
        image + offset > UINTPTR_MAX - bytes)
        return NULL;
    uintptr_t cursor = image + offset, end = cursor + bytes;
    while (cursor < end) {
        ImageRegion r;
        if (VirtualQuery((void *)cursor, &r, sizeof r) != sizeof r ||
            r.allocation != image || r.type != 0x1000000 || r.state != 0x1000 ||
            !(r.protect & 0xee) || (r.protect & 0x100) || r.base > cursor ||
            r.size > UINTPTR_MAX - r.base || r.base + r.size <= cursor)
            return NULL;
        cursor = r.base + r.size;
    }
    return (const uint8_t *)(image + offset);
}
static u32 image_u32(const uint8_t *p) {
    u32 value;
    __builtin_memcpy(&value, p, sizeof value);
    return value;
}
static u16 image_u16(const uint8_t *p) {
    u16 value;
    __builtin_memcpy(&value, p, sizeof value);
    return value;
}

WIN(ImageNtHeader, 4) const uint8_t * ImageNtHeader(uintptr_t base) {
    const uint8_t *dos = image_span(base, 0, 64);
    if (!dos || image_u16(dos) != 0x5a4d)
        return NULL;
    u32 offset = image_u32(dos + 60);
    const uint8_t *nt = image_span(base, offset, 24);
    if (!nt || offset < 64 || image_u32(nt) != 0x4550)
        return NULL;
    // A .NET program for any processor keeps its PE32 header in a Win64 process.
    u32 optional = image_u16(nt + 20), magic = optional >= 96 ? image_u16(nt + 24) : 0;
    if ((magic != 0x20b || optional < 112) && magic != 0x10b) return NULL;
    if (!image_span(base, offset, 24 + optional)) return NULL;
    return nt;
}

WIN(ImageDirectoryEntryToData, 16) const uint8_t *
ImageDirectoryEntryToData(uintptr_t base, uint8_t mapped, u16 index, u32 *size) {
    if (!size) return NULL;
    *size = 0;
    // The certificate directory uses file offsets and is never mapped.
    if (!mapped || index == 4) return NULL;
    const uint8_t *nt = ImageNtHeader(base);
    u32 first = nt && image_u16(nt + 24) == 0x10b ? 96 : 112;
    if (!nt || index >= image_u32(nt + 24 + first - 4) ||
        first + 8u * (index + 1u) > image_u16(nt + 20))
        return NULL;
    const uint8_t *entry = nt + 24 + first + index * 8;
    u32 offset = image_u32(entry), bytes = image_u32(entry + 4);
    u32 image_size = image_u32(nt + 24 + 56);
    if (!offset || offset >= image_size || bytes > image_size - offset)
        return NULL;
    const uint8_t *data = image_span(base, offset, bytes);
    if (data) *size = bytes;
    return data;
}

DISPATCH_IMPORT uintptr_t GetCurrentProcess(void);
DISPATCH_IMPORT u32 GetCurrentProcessId(void);
#ifdef _M_IX86
u32 __stdcall GetProcessId(uintptr_t);
#else
DISPATCH_IMPORT u32 GetProcessId(uintptr_t);
#endif
typedef struct {
    uintptr_t base;
    u32 size;
    uintptr_t entry;
} ModuleInfo;
_Static_assert(sizeof(ModuleInfo) == 24, "Win64 MODULEINFO");

int ReadProcessMemory(uintptr_t, const void *, void *, size_t, size_t *);

WIN(K32GetModuleInformation, 16) int
K32GetModuleInformation(uintptr_t process, uintptr_t base, ModuleInfo *out, u32 bytes) {
    if (process != GetCurrentProcess()) {
        u32 id = GetProcessId(process);
        if (!id) return 0;
        if (id != GetCurrentProcessId()) {
            uint8_t head[64];
            if (!out || bytes < sizeof *out) {
                SetLastError(out ? 122 : 87);
                return 0;
            }
            if (!ReadProcessMemory(process, (void *)base, head, 64, NULL)) return 0;
            uintptr_t nt = base + image_u32(head + 60);
            if (image_u16(head) != 0x5a4d || !ReadProcessMemory(process, (void *)nt, head, 64, NULL) ||
                image_u32(head) != 0x4550) {
                SetLastError(6);
                return 0;
            }
            // The entry and, after 40 more bytes, the size of the image.
            u32 entry = image_u32(head + 40), size;
            if (!ReadProcessMemory(process, (void *)(nt + 80), &size, 4, NULL)) return 0;
            *out = (ModuleInfo){base, size, entry ? base + entry : 0};
            return 1;
        }
    }
    if (!out || bytes < sizeof(*out)) {
        SetLastError(out ? 122 : 87);
        return 0;
    }
    if (!base)
        base = image();
    const uint8_t *nt = ImageNtHeader(base);
    if (!nt) {
        SetLastError(6);
        return 0;
    }
    u32 size = image_u32(nt + 24 + 56);
    u32 entry = image_u32(nt + 24 + 16);
    if (!size || entry >= size || base > UINTPTR_MAX - size) {
        SetLastError(193);
        return 0;
    }
    *out = (ModuleInfo){base, size, entry ? base + entry : 0};
    return 1;
}
