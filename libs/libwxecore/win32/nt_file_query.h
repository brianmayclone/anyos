// SPDX-License-Identifier: MIT
// NtQueryInformationFile on top of the Win32 calls. libuv, and so every program
// with Node.js, asks for all information at once when it looks at a file.
DISPATCH_IMPORT u32 WxeNtQueryInformationFile(uintptr_t, IoStatus *, void *, u32, u32);
u32 NtQueryObject(uintptr_t, u32, void *, u32, u32 *);

enum { BASIC = 4, INTERNAL = 6, ACCESS = 8, POSITION = 14, ALL = 18, NETWORK_OPEN = 34 };

// The name without its drive: \Users\NAME\file. Bytes that fit are copied,
// the length counts all of them.
static u32 put_name(uintptr_t file, u8 *out, u32 room, u32 *used) {
    u16 path[1024];
    u32 n = GetFinalPathNameByHandleW(file, path, 1024, 0), from = 6; // \\?\C:
    if (!n || n >= 1024) return file_status(n ? 206 : GetLastError());
    if (n <= from || path[5] != ':') from = 0;
    u32 bytes = 2 * (n - from), fits = room < bytes ? room & ~1u : bytes;
    put(out, 0, bytes, 4);
    for (u32 i = 0; i < fits / 2; ++i) put(out, 4 + 2 * i, path[from + i], 2);
    *used = fits;
    return fits < bytes ? 0x80000005u : 0; // STATUS_BUFFER_OVERFLOW
}

static u32 query_file(uintptr_t file, u8 *out, u32 length, u32 class, u32 *used) {
    if (class == ACCESS) { // libuv tells the direction of a pipe by it
        u32 object[14], status;
        if (length < 4) return MISMATCH;
        if ((status = NtQueryObject(file, 0, object, sizeof object, NULL))) return status;
        *used = 4;
        return put(out, 0, object[1], 4), 0;
    }
    const u32 need = class == BASIC ? 40 : class == INTERNAL || class == POSITION ? 8 : class == ALL ? 104 : 56;
    if (length < need) return MISMATCH;
    int64_t position = 0;
    if ((class == POSITION || class == ALL) && !SetFilePointerEx(file, 0, &position, 1)) {
        if (class == POSITION) return file_status(GetLastError());
        position = 0; // A folder has none
    }
    *used = need;
    if (class == POSITION) return put(out, 0, position, 8), 0;
    // Attributes, three times, volume, size, links and index
    u32 info[13];
    if (!GetFileInformationByHandle(file, info)) return file_status(GetLastError());
    AttributeData data = {info[0], {info[1], info[2]}, {info[3], info[4]}, {info[5], info[6]}, info[8], info[9]};
    const uint64_t size = data.size_low | (uint64_t)data.size_high << 32, index = info[12] | (uint64_t)info[11] << 32;
    const uint64_t allocated = (size + 4095) & ~4095ull;
    if (class == INTERNAL) return put(out, 0, index, 8), 0;
    put_times(out, &data);
    if (class == NETWORK_OPEN) {
        put(out, 32, allocated, 8);
        put(out, 40, size, 8);
        put(out, 48, data.attributes, 8);
        return 0;
    }
    put(out, 32, data.attributes, 8);
    if (class == BASIC) return 0;
    put(out, 40, allocated, 8);
    put(out, 48, size, 8);
    put(out, 56, info[10], 4);
    put(out, 60, (data.attributes >> 4 & 1) << 8, 4); // Not to be deleted, whether a folder
    put(out, 64, index, 8);
    u32 object[14] = {0}, mode = 0;
    IoStatus io;
    if (NtQueryObject(file, 0, object, sizeof object, NULL)) object[1] = 0;
    if (WxeNtQueryInformationFile(file, &io, &mode, 4, 16)) mode = 0;
    put(out, 72, 0, 4); // No extended attributes
    put(out, 76, object[1], 4); // Granted access
    put(out, 80, position, 8);
    put(out, 88, mode, 4);
    put(out, 92, 0, 4); // Any alignment
    u32 name = 0, status = put_name(file, out + 96, length - 100, &name);
    *used = 100 + name;
    return status;
}

__declspec(dllexport) u32 NtQueryInformationFile(uintptr_t file, IoStatus *io, void *out, u32 length, u32 class) {
    if (class != BASIC && class != INTERNAL && class != ACCESS && class != POSITION && class != ALL && class != NETWORK_OPEN)
        return WxeNtQueryInformationFile(file, io, out, length, class);
    if (!io || !out) return 0xc0000005u;
    u32 used = 0, status = query_file(file, out, length, class, &used);
    if (status < 0xc0000000u) *io = (IoStatus){status, used};
    return status;
}
