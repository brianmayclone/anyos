// SPDX-License-Identifier: MIT
// These helpers call the other functions of kernel32 directly. File handles,
// paths and timestamps stay on the ordinary WXE filesystem service path.
#include <stddef.h>
#include <stdint.h>
#include "../folder_paths.h"
#define EXPORT __declspec(dllexport)
#define WIN(name, n) EXPORT
#define DISPATCH_IMPORT
typedef uint16_t Unit, u16;
typedef uint32_t u32;
extern u32 GetLastError(void);
extern void SetLastError(u32);
extern u32 GetLogicalDrives(void);
extern u32 GetCurrentDirectoryW(u32, u16 *);
extern u32 GetTempPathA(u32, char *);
extern u32 GetLongPathNameW(const u16 *, u16 *, u32);
extern int GetFileInformationByHandle(uintptr_t, void *);
extern int GetFileAttributesExW(const u16 *, u32, void *);
extern int RemoveDirectoryW(const u16 *);
extern uintptr_t FindFirstFileW(const u16 *, void *);
extern int FindNextFileW(uintptr_t, void *);
extern int FindClose(uintptr_t);
extern int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
__declspec(dllimport) u16 RtlUpcaseUnicodeChar(u16);
static u16 wxe_uppercase(u16 c) { return RtlUpcaseUnicodeChar(c); }
static int fail(u32 error) { SetLastError(error); return 0; }

// GetLongPathNameA uses paths_ansi.c's pointer-valued widen, while the
// CLR wrappers use an equivalent boolean result for their MAX_PATH buffer.
enum { CAP = 260 };
typedef uint8_t u8;
typedef struct { uintptr_t status, information; } IoStatus;
__declspec(dllimport) u32 NtQueryDirectoryFile(uintptr_t, uintptr_t, void *, void *,
    IoStatus *, void *, u32, u32, u8, const void *, u8);
#define WxeFileInformation WxeGetFileInformationByHandleEx
#include "extra_files_shared.h"
#undef WxeFileInformation
#include "../win32/drive_strings.h"

EXPORT u32 GetLogicalDriveStringsW(u32 cap, u16 *out) { return drive_strings(cap, out, 1); }
EXPORT u32 GetLogicalDriveStringsA(u32 cap, char *out) { return drive_strings(cap, out, 0); }
EXPORT u32 GetSystemWindowsDirectoryW(u16 *out, u32 cap) { return GetWindowsDirectoryW(out, cap); }
EXPORT u32 GetSystemWindowsDirectoryA(char *out, u32 cap) { return GetWindowsDirectoryA(out, cap); }
EXPORT u32 GetTempPath2A(u32 cap, char *out) { return GetTempPathA(cap, out); }
EXPORT int MoveFileA(const char *from, const char *to) { return MoveFileExA(from, to, 2); }

EXPORT uintptr_t FindFirstFileExA(const char *name, u32 level, FindDataA *data,
                                 u32 operation, const void *filter, u32 flags) {
    if (!name || !data || level > 1 || operation > 2 || filter || (flags & ~7u)) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    if (operation == 2 || (flags & 1)) {
        SetLastError(50);
        return UINTPTR_MAX;
    }
    return FindFirstFileA(name, data);
}
