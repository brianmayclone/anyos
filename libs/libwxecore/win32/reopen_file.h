// SPDX-License-Identifier: MIT
// ReOpenFile for both PE formats: another handle to the file of a handle, with
// an access, a share mode, a position and locks of its own.
DISPATCH_IMPORT int __stdcall GetFileInformationByHandle(uintptr_t, void *);
DISPATCH_IMPORT u32 __stdcall GetFinalPathNameByHandleW(uintptr_t, u16 *, u32, u32);

// Installers rely on getting the same file, so a file that has taken over the
// name meanwhile is refused. So is one that cannot be told apart from others:
// only exFAT has file numbers so far, and none for a deleted file.
static int same_file(uintptr_t a, uintptr_t b) {
    enum { VOLUME = 7, INDEX_HIGH = 11, INDEX_LOW = 12 }; // BY_HANDLE_FILE_INFORMATION
    u32 first[13], second[13];
    return GetFileInformationByHandle(a, first) && GetFileInformationByHandle(b, second) &&
           first[INDEX_LOW] && first[VOLUME] == second[VOLUME] && first[INDEX_HIGH] == second[INDEX_HIGH] &&
           first[INDEX_LOW] == second[INDEX_LOW];
}
uintptr_t WIN(ReOpenFile, 16) ReOpenFile(uintptr_t file, u32 access, u32 share, u32 flags) {
    enum { DELETE_ON_CLOSE = 0x04000000 };
    u32 error = 87;
    if (flags & DELETE_ON_CLOSE) {
        // The file is compared after it is open. Closing a wrong one would delete it.
        error = 50;
    } else if (!(flags & 0xfffff) && !(share & ~7u)) { // flags only, no attributes
        u16 *path = malloc(PATH_CAP * sizeof *path);
        u32 n = path ? GetFinalPathNameByHandleW(file, path, PATH_CAP, 0) : 0;
        error = !path ? 8 : !n ? GetLastError() : 206;
        if (n && n < PATH_CAP) {
            uintptr_t again = CreateFileW(path, access, share, NULL, 3, flags, 0);
            error = again == UINTPTR_MAX ? GetLastError() : 0;
            if (!error && !same_file(file, again)) {
                CloseHandle(again);
                error = 2;
            }
            if (!error) {
                free(path);
                return again;
            }
        }
        free(path);
    }
    SetLastError(error);
    return UINTPTR_MAX;
}
