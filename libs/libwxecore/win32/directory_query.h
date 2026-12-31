// SPDX-License-Identifier: MIT
// The entries of an open directory: NtQueryDirectoryFile and the same lists of
// GetFileInformationByHandleEx, for both PE formats. The kernel keeps the
// position with the handle.
#ifdef _M_IX86
#define WxeListDirectory(file, mode, filter, data) wxe_call(0x31a, file, mode, U(filter), U(data))
#define WxeFileInformation(file, class, data, bytes) wxe_call(0x2d2, file, class, U(data), bytes)
#else
typedef uint8_t u8;
DISPATCH_IMPORT int WxeListDirectory(uintptr_t, uintptr_t, const u16 *, void *);
DISPATCH_IMPORT int WxeFileInformation(uintptr_t, u32, void *, u32);
#endif
typedef struct { u16 length, capacity; const u16 *text; } NtString;
typedef struct { uintptr_t status, information; } IoStatus;
typedef struct {
    u32 attributes, created[2], accessed[2], written[2], size_high, size_low, reserved[2];
    u16 name[260], alternate[14];
} FindData;
_Static_assert(sizeof(FindData) == 592, "WIN32_FIND_DATAW");
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT int __stdcall SetEvent(uintptr_t);

enum { INVALID_CLASS = 0xc0000003u, INVALID_HANDLE = 0xc0000008u, INVALID = 0xc000000du,
       NO_SUCH_FILE = 0xc000000fu, NO_MORE = 0x80000006u, OVERFLOW = 0x80000005u, MISMATCH = 0xc0000004u };

// Offset of the name for each supported information class
static u32 name_offset(u32 class) {
    switch (class) {
    case 1: return 64;   // FileDirectoryInformation
    case 2: return 68;   // FileFullDirectoryInformation
    case 3: return 94;   // FileBothDirectoryInformation
    case 12: return 12;  // FileNamesInformation
    case 37: return 104; // FileIdBothDirectoryInformation
    case 38: return 80;  // FileIdFullDirectoryInformation
    default: return 0;
    }
}
static void put(u8 *out, u32 at, uint64_t value, u32 bytes) {
    for (u32 i = 0; i < bytes; ++i) out[at + i] = (u8)(value >> 8 * i);
}
static uint64_t pair(const u32 v[2]) { return v[0] | (uint64_t)v[1] << 32; }

static u32 status_of(u32 error) {
    return error == 6 ? INVALID_HANDLE : error == 5 ? 0xc0000022u : error == 3 ? 0xc0000103u
         : error == 8 ? 0xc0000017u : error == 18 ? NO_MORE : INVALID;
}

// The two flags are bytes in their own places on the stack.
u32 WIN(NtQueryDirectoryFile, 44)
    NtQueryDirectoryFile(uintptr_t file, uintptr_t event, void *routine, void *context, IoStatus *io, void *buffer,
                         u32 length, u32 class, u8 single, const NtString *pattern, u8 restart) {
    (void)context;
    u32 names = name_offset(class);
    if (!names) return INVALID_CLASS;
    if (!io || !buffer || routine) return INVALID;
    if (length < names + 2) return MISMATCH;
    u16 name[260];
    const u16 *filter = 0;
    if (pattern && pattern->length) {
        u32 units = pattern->length / 2;
        if (units >= 260 || !pattern->text) return INVALID;
        for (u32 i = 0; i < units; ++i) name[i] = pattern->text[i];
        name[units] = 0;
        filter = name;
    }
    u8 *out = buffer;
    u32 used = 0, last = 0, count = 0, status = 0;
    FindData data;
    for (;;) {
        u32 start = (used + 7) & ~7u;
        if (!WxeListDirectory(file, restart && !count, filter, &data)) {
            status = count ? 0 : status_of(GetLastError());
            if (status == (u32)NO_MORE && restart) status = NO_SUCH_FILE;
            break;
        }
        u32 units = 0;
        while (data.name[units]) ++units;
        u32 need = names + units * 2;
        if (start > length || need > length - start) {
            if (!count) status = OVERFLOW;
            break;
        }
        u8 *entry = out + start;
        for (u32 i = 0; i < names; ++i) entry[i] = 0;
        uint64_t size = data.size_low | (uint64_t)data.size_high << 32;
        if (class == 12) {
            put(entry, 8, units * 2, 4);
        } else {
            put(entry, 8, pair(data.created), 8);
            put(entry, 16, pair(data.accessed), 8);
            put(entry, 24, pair(data.written), 8);
            put(entry, 32, pair(data.written), 8);
            put(entry, 40, size, 8);
            put(entry, 48, (size + 4095) & ~4095ull, 8);
            put(entry, 56, data.attributes, 4);
            put(entry, 60, units * 2, 4);
            // A reparse point stores its tag in place of the EA size.
            if (class != 1 && (data.attributes & 0x400)) put(entry, 64, data.reserved[0], 4);
        }
        for (u32 i = 0; i < units; ++i) put(entry, names + 2 * i, data.name[i], 2);
        if (count) put(out, last, start - last, 4);
        last = start;
        used = start + need;
        ++count;
        WxeListDirectory(file, 2, 0, 0);
        if (single) break;
    }
    io->status = status;
    io->information = used;
    if (event && !(status >> 30 == 3)) SetEvent(event);
    return status;
}
// The same lists under the numbers of kernel32. The kernel knows the others.
u32 __stdcall RtlNtStatusToDosError(u32);
int WIN(GetFileInformationByHandleEx, 16) GetFileInformationByHandleEx(uintptr_t file, u32 class, void *data, u32 bytes) {
    const u32 restart = class & 1; // 11 and 15
    u32 list;
    switch (class) {
    case 10: case 11: list = 37; break; // FileIdBothDirectory(Restart)Info
    case 14: case 15: list = 2; break;  // FileFullDirectory(Restart)Info
    default: return WxeFileInformation(file, class, data, bytes);
    }
    IoStatus io;
    const u32 status = NtQueryDirectoryFile(file, 0, 0, 0, &io, data, bytes, list, 0, 0, (u8)restart);
    if (!status) return 1;
    SetLastError(RtlNtStatusToDosError(status));
    return 0;
}
