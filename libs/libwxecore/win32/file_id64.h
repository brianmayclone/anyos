// SPDX-License-Identifier: MIT
// Use the same namespace and access checks as the wide query.
EXPORT u32 GetFinalPathNameByHandleA(uintptr_t file, char *out, u32 capacity, u32 flags) {
    u16 path[1024];
    u32 count = GetFinalPathNameByHandleW(file, path, 1024, flags);
    if (!count) return 0;
    if (count >= 1024) return fail(206);
    int needed = WideCharToMultiByte(0, 0, path, count + 1, NULL, 0, NULL, NULL);
    if (!needed || capacity < (u32)needed) return needed;
    if (!out) return fail(87);
    if (!WideCharToMultiByte(0, 0, path, count + 1, out, needed, NULL, NULL)) return 0;
    return needed - 1;
}

DISPATCH_IMPORT uintptr_t CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
int GetFileInformationByHandleEx(uintptr_t, u32, void *, u32);
typedef struct { u32 size, kind; uint64_t id[2]; } IdDescriptor;

static uintptr_t id_error(u32 code) {
    SetLastError(code);
    return UINTPTR_MAX;
}

// exFAT exposes an identity for an open file but has no volume-wide ID
// index. Only reopen the reference file. Verify volume and ID on both
// handles and never pass destructive flags to a name-based open.
EXPORT uintptr_t OpenFileById(uintptr_t reference, const IdDescriptor *desc, u32 access,
                              u32 share, const void *security, u32 flags) {
    if (!desc || desc->size != sizeof *desc || desc->kind > 2 || (share & ~7u))
        return id_error(87);
    if (desc->kind == 1 || security || (flags & ~0x80u)) return id_error(50);
    uint64_t before[3], after[3];
    if (!GetFileInformationByHandleEx(reference, 18, before, sizeof before)) return UINTPTR_MAX;
    if (desc->id[0] != before[1] || (desc->kind == 2 && desc->id[1] != before[2]))
        return id_error(50);
    u16 path[1024];
    u32 n = GetFinalPathNameByHandleW(reference, path, 1024, 0);
    if (!n) return UINTPTR_MAX;
    if (n >= 1024) return id_error(206);
    uintptr_t result = CreateFileW(path, access, share, NULL, 3, flags, 0);
    if (result == UINTPTR_MAX) return result;
    if (GetFileInformationByHandleEx(result, 18, after, sizeof after) &&
        before[0] == after[0] && before[1] == after[1] && before[2] == after[2])
        return result;
    CloseHandle(result);
    return id_error(2);
}
