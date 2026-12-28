// SPDX-License-Identifier: MIT
// NtQueryInformationFile for PE32+, on top of the Win32 calls of the kernel.
// QUERY_FILE is the service of the kernel itself. It knows whether a handle
// waits for its transfers, and the sizes of what is no file on a disk.
DISPATCH_IMPORT int GetFileInformationByHandleEx(uintptr_t, u32, void *, u32);
DISPATCH_IMPORT u32 QUERY_FILE(uintptr_t, IoStatus *, void *, u32, u32);
DISPATCH_IMPORT uintptr_t OBJECT_INFO(uintptr_t, u32);

enum { FILE_BASIC = 4, FILE_STANDARD = 5, FILE_INTERNAL = 6, FILE_EA = 7, FILE_ACCESS = 8, FILE_NAME = 9,
       FILE_POSITION = 14, FILE_MODE = 16, FILE_ALIGNMENT = 17, FILE_ALL = 18, FILE_NETWORK_OPEN = 34, FILE_TAG = 35 };

// How much of FILE_ALL_INFORMATION lies before each part.
enum { ALL_STANDARD = 40, ALL_INTERNAL = 64, ALL_EA = 72, ALL_ACCESS = 76, ALL_POSITION = 80, ALL_MODE = 88,
       ALL_ALIGNMENT = 92, ALL_NAME = 96, ALL_BYTES = 104 };

static u32 part_of(uintptr_t file, u32 class, u8 *out, u32 length, u32 *used);

// One of the records that Win32 has in the same form.
static u32 win32_part(uintptr_t file, u32 class, u8 *out, u32 length, u32 bytes, u32 *used) {
    if (length < bytes) return MISMATCH;
    if (!GetFileInformationByHandleEx(file, class, out, bytes)) return file_status(GetLastError());
    *used = bytes;
    return 0;
}

static u32 name_part(uintptr_t file, u8 *out, u32 length, u32 *used) {
    if (length < 8) return MISMATCH;
    u32 whole = GetFileInformationByHandleEx(file, 2, out, length), error = whole ? 0 : GetLastError();
    if (error && error != 234) return file_status(error);
    u32 bytes = *(const u32 *)out;
    *used = whole ? 4 + bytes : 4 + ((length - 4) & ~1u);
    return whole ? 0 : OVERFLOW;
}

static u32 all_parts(uintptr_t file, u8 *out, u32 length, u32 *used) {
    static const struct { u32 class, at; } parts[] = {
        {FILE_BASIC, 0}, {FILE_STANDARD, ALL_STANDARD}, {FILE_INTERNAL, ALL_INTERNAL}, {FILE_EA, ALL_EA},
        {FILE_ACCESS, ALL_ACCESS}, {FILE_POSITION, ALL_POSITION}, {FILE_MODE, ALL_MODE},
        {FILE_ALIGNMENT, ALL_ALIGNMENT}, {FILE_NAME, ALL_NAME},
    };
    if (length < ALL_BYTES) return MISMATCH;
    u32 status = 0, bytes = 0;
    for (u32 i = 0; i < sizeof parts / sizeof *parts; ++i) {
        status = part_of(file, parts[i].class, out + parts[i].at, length - parts[i].at, &bytes);
        if (status >= 0xc0000000u) return status;
    }
    *used = ALL_NAME + bytes;
    return status;
}

static u32 number_part(uintptr_t file, u32 class, u8 *out, u32 length, u32 *used) {
    u32 bytes = class == FILE_INTERNAL || class == FILE_POSITION ? 8 : 4, info[13];
    uint64_t value = 0; // no extended attributes, and data may lie anywhere
    if (length < bytes) return MISMATCH;
    if (class == FILE_INTERNAL) {
        if (!GetFileInformationByHandle(file, info)) return file_status(GetLastError());
        value = info[12] | (uint64_t)info[11] << 32;
    } else if (class == FILE_POSITION) {
        int64_t at = 0;
        // A folder has none.
        if (SetFilePointerEx(file, 0, &at, 1)) value = at;
    } else if (class == FILE_ACCESS) {
        value = OBJECT_INFO(file, 5);
    }
    put(out, 0, value, bytes);
    *used = bytes;
    return 0;
}

static u32 network_part(uintptr_t file, u8 *out, u32 length, u32 *used) {
    u8 basic[40], standard[24];
    u32 bytes, status = length < 56 ? MISMATCH : part_of(file, FILE_BASIC, basic, sizeof basic, &bytes);
    if (!status) status = part_of(file, FILE_STANDARD, standard, sizeof standard, &bytes);
    if (status) return status;
    for (u32 i = 0; i < 32; ++i) out[i] = basic[i];
    for (u32 i = 0; i < 16; ++i) out[32 + i] = standard[i];
    put(out, 48, *(const u32 *)(basic + 32), 8);
    *used = 56;
    return 0;
}

static u32 part_of(uintptr_t file, u32 class, u8 *out, u32 length, u32 *used) {
    IoStatus io = {0, 0};
    u32 status;
    switch (class) {
    case FILE_BASIC: return win32_part(file, 0, out, length, 40, used);
    case FILE_STANDARD:
        if (length < 24) return MISMATCH;
        if (GetFileType(file) == 1 && !win32_part(file, 1, out, length, 24, used)) return 0;
        break;
    case FILE_INTERNAL: case FILE_EA: case FILE_ACCESS: case FILE_POSITION: case FILE_ALIGNMENT:
        if (GetFileType(file) != 1) return GetLastError() == 6 ? 0xc0000008u : 0xc0000010u;
        return number_part(file, class, out, length, used);
    case FILE_NAME: return name_part(file, out, length, used);
    case FILE_MODE: break;
    case FILE_ALL: return all_parts(file, out, length, used);
    case FILE_NETWORK_OPEN: return network_part(file, out, length, used);
    case FILE_TAG: return win32_part(file, 9, out, length, 8, used);
    default: return 0xc0000003u; // STATUS_INVALID_INFO_CLASS
    }
    status = QUERY_FILE(file, &io, out, length, class);
    *used = (u32)io.information;
    return status;
}

__declspec(dllexport) u32 NtQueryInformationFile(uintptr_t file, IoStatus *io, void *out, u32 length, u32 class) {
    if (!io || !out) return 0xc0000005u;
    u32 used = 0, status = part_of(file, class, out, length, &used);
    if (status < 0xc0000000u) *io = (IoStatus){status, used};
    return status;
}
