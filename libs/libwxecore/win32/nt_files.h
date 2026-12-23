// SPDX-License-Identifier: MIT
// NtQueryAttributesFile, NtQueryFullAttributesFile and NtSetInformationFile
// for PE32+, on top of the Win32 calls of the kernel.
typedef struct {
    u32 size;
    uintptr_t root;
    const NtString *name;
    u32 flags;
    void *security, *qos;
} NtAttributes;
typedef struct {
    u32 attributes, created[2], accessed[2], written[2], size_high, size_low;
} AttributeData;
DISPATCH_IMPORT int GetFileAttributesExW(const u16 *, u32, void *);
DISPATCH_IMPORT int SetFileInformationByHandle(uintptr_t, u32, const void *, u32);
DISPATCH_IMPORT int SetFilePointerEx(uintptr_t, int64_t, int64_t *, u32);
uintptr_t CreateIoCompletionPort(uintptr_t, uintptr_t, uintptr_t, u32);

static u32 file_status(u32 error) {
    switch (error) {
    case 2: return 0xc0000034u;   // STATUS_OBJECT_NAME_NOT_FOUND
    case 3: return 0xc000003au;   // STATUS_OBJECT_PATH_NOT_FOUND
    case 24: return MISMATCH;
    case 50: return 0xc00000bbu;  // STATUS_NOT_SUPPORTED
    case 123: return 0xc0000033u; // STATUS_OBJECT_NAME_INVALID
    case 145: return 0xc0000101u; // STATUS_DIRECTORY_NOT_EMPTY
    case 998: return 0xc0000005u;
    default: return status_of(error);
    }
}

static u32 query_attributes(const NtAttributes *oa, AttributeData *data) {
    if (!oa || oa->size != sizeof *oa || !oa->name || !oa->name->text) return INVALID;
    if (oa->root) return 0xc00000bbu;
    // Win32 knows the same name with \\?\ in front.
    const u16 *text = oa->name->text;
    u32 units = oa->name->length / 2;
    if (units < 5 || text[0] != '\\' || text[1] != '?' || text[2] != '?' || text[3] != '\\')
        return 0xc000003bu; // STATUS_OBJECT_PATH_SYNTAX_BAD
    u16 path[1024];
    if (units >= 1024) return 0xc0000106u; // STATUS_NAME_TOO_LONG
    for (u32 i = 0; i < units; ++i) path[i] = text[i];
    path[1] = '\\';
    path[units] = 0;
    return GetFileAttributesExW(path, 0, data) ? 0 : file_status(GetLastError());
}

// The change time of the file is not known here, its last write is.
static void put_times(u8 *out, const AttributeData *data) {
    put(out, 0, pair(data->created), 8);
    put(out, 8, pair(data->accessed), 8);
    put(out, 16, pair(data->written), 8);
    put(out, 24, pair(data->written), 8);
}

// FILE_BASIC_INFORMATION
__declspec(dllexport) u32 NtQueryAttributesFile(const NtAttributes *oa, u8 *out) {
    AttributeData data;
    if (!out) return 0xc0000005u;
    u32 status = query_attributes(oa, &data);
    if (status) return status;
    put_times(out, &data);
    put(out, 32, data.attributes, 8);
    return 0;
}

// FILE_NETWORK_OPEN_INFORMATION
__declspec(dllexport) u32 NtQueryFullAttributesFile(const NtAttributes *oa, u8 *out) {
    AttributeData data;
    if (!out) return 0xc0000005u;
    u32 status = query_attributes(oa, &data);
    if (status) return status;
    uint64_t size = data.size_low | (uint64_t)data.size_high << 32;
    put_times(out, &data);
    put(out, 32, (size + 4095) & ~4095ull, 8);
    put(out, 40, size, 8);
    put(out, 48, data.attributes, 8);
    return 0;
}

static u32 set_information(uintptr_t file, const void *data, u32 length, u32 class) {
    u32 win32;
    switch (class) {
    case 4: win32 = 0; break;   // FileBasicInformation
    case 13: win32 = 4; break;  // FileDispositionInformation
    case 20: win32 = 6; break;  // FileEndOfFileInformation
    case 64: win32 = 21; break; // FileDispositionInformationEx
    case 14:                    // FilePositionInformation
        if (length < 8) return MISMATCH;
        if (*(const int64_t *)data < 0) return INVALID;
        return SetFilePointerEx(file, *(const int64_t *)data, 0, 0) ? 0 : file_status(GetLastError());
    case 30: { // FileCompletionInformation: port and key
        const uintptr_t *bind = data;
        if (length < 16) return MISMATCH;
        return CreateIoCompletionPort(file, bind[0], bind[1], 0) ? 0 : file_status(GetLastError());
    }
    default: return 0xc00000bbu;
    }
    return SetFileInformationByHandle(file, win32, data, length) ? 0 : file_status(GetLastError());
}

__declspec(dllexport) u32 NtSetInformationFile(uintptr_t file, IoStatus *io, const void *data, u32 length, u32 class) {
    if (!io || !data) return 0xc0000005u;
    u32 status = set_information(file, data, length, class);
    if (!status) *io = (IoStatus){0, 0};
    return status;
}
