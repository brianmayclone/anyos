// SPDX-License-Identifier: MIT
// ARM64 descriptor operations use _get_osfhandle so that redirection and
// standard streams follow the same path as lowio.h. Name-based stat and
// unlink use the Win64 CRT's path conversion in strings.c and crt64.c.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U32;
typedef uint16_t W;
typedef uintptr_t Handle;
#define IMPORT __attribute__((dllimport))
IMPORT U32 GetFileType(Handle);
IMPORT int GetFileInformationByHandle(Handle, U32 *);
IMPORT int DeleteFileW(const W *);
IMPORT U32 GetLastError(void);
IMPORT void GetSystemTimeAsFileTime(uint64_t *);
IMPORT int SetFileTime(Handle, const uint64_t *, const uint64_t *, const uint64_t *);
IMPORT int MultiByteToWideChar(U32, U32, const char *, int, W *, int);
IMPORT Handle CreateFileW(const W *, U32, U32, const void *, U32, U32, Handle);
IMPORT int CloseHandle(Handle);
int *_errno(void);
intptr_t _get_osfhandle(int);
int _unlink(const char *);

typedef struct {
    U32 drive;
    W ino, mode, links, uid, gid, reserved;
    U32 rdev, pad;
    int64_t size, accessed, modified, created;
} Stat64;
typedef struct {
    U32 drive;
    W ino, mode, links, uid, gid, reserved;
    U32 rdev;
    int32_t size;
    int64_t accessed, modified, created;
} Stat64i32;
_Static_assert(sizeof(Stat64) == 56 && offsetof(Stat64, size) == 24, "_stat64");
_Static_assert(sizeof(Stat64i32) == 48 && offsetof(Stat64i32, size) == 20, "_stat64i32");

static int fail(int value) {
    *_errno() = value;
    return -1;
}

static int file_error(U32 error) {
    switch (error) {
    case 2: case 3: case 123: case 267: return fail(2);
    case 4: return fail(24);
    case 6: return fail(9);
    case 8: return fail(12);
    case 87: return fail(22);
    case 206: return fail(38);
    default: return fail(13);
    }
}

int _wremove(const W *path) {
    if (!path) return fail(22);
    if (!*path) return fail(2);
    return DeleteFileW(path) ? 0 : file_error(GetLastError());
}
int remove(const char *path) { return path ? _unlink(path) : fail(22); }

#define EPOCH UINT64_C(11644473600)
#define HZ UINT64_C(10000000)
static int64_t seconds(const U32 *words) {
    uint64_t ticks = words[0] | ((uint64_t)words[1] << 32);
    return ticks ? (int64_t)(ticks / HZ) - (int64_t)EPOCH : 0;
}

int _fstat64(int fd, Stat64 *out) {
    if (!out) return fail(22);
    Handle h = _get_osfhandle(fd);
    if (h == UINTPTR_MAX) return -1;
    U32 type = GetFileType(h);
    if (type == 2 || type == 3) {
        *out = (Stat64){.drive = fd, .rdev = fd, .links = 1,
                        .mode = type == 2 ? 0x2000 : 0x1000};
        return 0;
    }
    U32 info[13]; // BY_HANDLE_FILE_INFORMATION
    if (type != 1 || !GetFileInformationByHandle(h, info)) return fail(9);
    int directory = (info[0] & 16) != 0;
    uint64_t bytes = directory ? 0 : ((uint64_t)info[8] << 32) | info[9];
    if (bytes > INT64_MAX) return fail(132);
    W mode = (directory ? 0x4000 | 0111 : 0x8000) | 0444;
    if (directory || !(info[0] & 1)) mode |= 0222;
    int64_t modified = seconds(info + 5), accessed = seconds(info + 3), created = seconds(info + 1);
    *out = (Stat64){.drive = 2, .rdev = 2, .mode = mode, .links = (W)info[10],
                    .size = (int64_t)bytes, .modified = modified,
                    .accessed = accessed ? accessed : modified, .created = created ? created : modified};
    return 0;
}

int _fstat64i32(int fd, Stat64i32 *out) {
    if (!out) return fail(22);
    Stat64 s;
    if (_fstat64(fd, &s)) return -1;
    if (s.size > INT32_MAX) return fail(132);
    *out = (Stat64i32){s.drive, s.ino, s.mode, s.links, s.uid, s.gid, 0, s.rdev,
                       (int32_t)s.size, s.accessed, s.modified, s.created};
    return 0;
}

typedef struct { int64_t access, modify; } Times;

static int set_times(Handle h, const Times *times) {
    uint64_t access, modify;
    if (times) {
        // WXE's VFS represents Unix seconds as u32, including for exFAT.
        if ((uint64_t)times->access > UINT32_MAX || (uint64_t)times->modify > UINT32_MAX)
            return fail(22);
        access = (times->access + EPOCH) * HZ;
        modify = (times->modify + EPOCH) * HZ;
    } else {
        GetSystemTimeAsFileTime(&modify);
        access = modify;
    }
    return SetFileTime(h, NULL, &access, &modify) ? 0 : file_error(GetLastError());
}

int _futime64(int fd, const Times *times) {
    Handle h = _get_osfhandle(fd);
    return h == UINTPTR_MAX ? -1 : set_times(h, times);
}

int _wutime64(const W *wide, const Times *times) {
    if (!wide) return fail(22);
    if (!*wide) return fail(2);
    // FILE_WRITE_ATTRIBUTES only, allow readers, writers and deletion.
    Handle h = CreateFileW(wide, 0x100, 7, NULL, 3, 0, 0);
    if (h == UINTPTR_MAX) return file_error(GetLastError());
    int result = set_times(h, times);
    if (!CloseHandle(h) && !result) return file_error(GetLastError());
    return result;
}

int _utime64(const char *path, const Times *times) {
    W wide[1024];
    if (!path) return fail(22);
    if (!*path) return fail(2);
    if (!MultiByteToWideChar(0, 0, path, -1, wide, 1024)) return fail(38);
    return _wutime64(wide, times);
}
