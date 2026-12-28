// SPDX-License-Identifier: MIT
// C runtime of PE32+: what an open descriptor is, a file, a pipe or a device.
#include "calls64.h"
int *_errno(void);
DISPATCH_IMPORT u32 GetFileType(uintptr_t);
DISPATCH_IMPORT int GetFileInformationByHandle(uintptr_t, u32 *);

typedef struct {
    u32 drive;
    u16 inode, mode, links, uid, gid, reserved;
    u32 raw_drive, pad;
    int64_t size, accessed, modified, created;
} Stat64;
_Static_assert(sizeof(Stat64) == 56 && offsetof(Stat64, size) == 24, "_stat64");
// The same record with a size of 32 bits.
typedef struct {
    u32 drive;
    u16 inode, mode, links, uid, gid, reserved;
    u32 raw_drive;
    int size;
    int64_t accessed, modified, created;
} Stat64i32;
_Static_assert(sizeof(Stat64i32) == 48 && offsetof(Stat64i32, accessed) == 24, "_stat64i32");

static int failed(int code) {
    *_errno() = code;
    return -1;
}
static int64_t unix_seconds(const u32 *words) {
    const uint64_t ticks = (uint64_t)words[1] << 32 | words[0];
    return ticks ? (int64_t)(ticks / 10000000) - 11644473600 : 0;
}

EXPORT int _fstat64(int fd, Stat64 *out) {
    if (!out) return failed(22);
    const u32 type = fd < 0 ? 0 : GetFileType((uintptr_t)fd);
    if (!type) return failed(9);
    if (type != 1) { // a pipe or a device has no size and no times
        *out = (Stat64){.drive = (u32)fd, .mode = type == 3 ? 0x1000 : 0x2000, .links = 1, .raw_drive = (u32)fd};
        return 0;
    }
    u32 info[13];
    if (!GetFileInformationByHandle((uintptr_t)fd, info)) return failed(9);
    const int directory = (info[0] & 16) != 0;
    u32 mode = directory ? 0x4000 | 0555 : 0x8000 | 0444;
    if (directory || !(info[0] & 1)) mode |= 0222;
    const int64_t created = unix_seconds(info + 1), accessed = unix_seconds(info + 3), modified = unix_seconds(info + 5);
    *out = (Stat64){.drive = 2, .mode = (u16)mode, .links = (u16)info[10], .raw_drive = 2,
                    .size = directory ? 0 : (int64_t)((uint64_t)info[8] << 32 | info[9]),
                    .accessed = accessed ? accessed : modified, .modified = modified,
                    .created = created ? created : modified};
    return 0;
}
EXPORT int _fstat64i32(int fd, Stat64i32 *out) {
    Stat64 s;
    if (!out) return failed(22);
    if (_fstat64(fd, &s)) return -1;
    if (s.size > INT32_MAX) return failed(132); // EOVERFLOW
    *out = (Stat64i32){s.drive, 0, s.mode, s.links, 0, 0, 0, s.raw_drive, (int)s.size, s.accessed, s.modified, s.created};
    return 0;
}
