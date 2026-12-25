/*
 * Copyright (c) 2024-2026 Christian Moeller
 * SPDX-License-Identifier: MIT
 *
 * libc64 — x86_64 stat/fstat/mkdir.
 */

#include <sys/stat.h>
#include <errno.h>
#include <string.h>

#include <sys/syscall.h>

extern long _syscall(long num, long a1, long a2, long a3, long a4, long a5);

/* The same conversion as libs/stdlib/src/posix.rs: anyOS keeps read, modify,
 * delete and create per class, bit 15 marks modes with execute bits 12-14. */
#define MODE_POSIX 0x8000u

unsigned int __mode_from_unix(unsigned int bits, int directory) {
    unsigned int mode = MODE_POSIX;
    if (directory && (bits & 01000)) mode |= 0x400;
    for (int i = 0; i < 3; i++) {
        unsigned int rwx = (bits >> (3 * i)) & 7;
        unsigned int own = (rwx >> 2) | (rwx & 2);
        if (directory && (rwx & 3) == 3) own |= 8;
        mode |= own << (4 * i) | (rwx & 1) << (12 + i);
    }
    return mode;
}

static unsigned int mode_to_unix(unsigned int mode, int directory) {
    unsigned int bits = 0;
    for (int i = 0; i < 3; i++) {
        unsigned int own = mode >> (4 * i), rwx;
        if (mode & MODE_POSIX)
            rwx = (own & 1) << 2 | (own & 2) | ((mode >> (12 + i)) & 1);
        else if (directory)
            rwx = (own & 1) * 5 | (own & 8) >> 2;
        else /* No execute bit is stored, so whoever may read may also run. */
            rwx = (own & 1) * 5 | (own & 2);
        bits |= rwx << (3 * i);
    }
    return bits;
}

/* The other calls have only 32 bits and say 0xFFFFFFFF for larger files. */
static off_t full_size(long target, int is_fd, unsigned int size) {
    unsigned long full = 0;
    if (size == 0xFFFFFFFFu && _syscall(SYS_FILE_SIZE, target, is_fd ? 2 : 0, (long)&full, 0, 0) == 0)
        return (off_t)full;
    return (off_t)size;
}

int stat(const char *path, struct stat *buf) {
    /* Kernel writes 7 × u32 (4 bytes each); use unsigned int to match. */
    unsigned int info[7]; /* type, size, flags, uid, gid, mode, mtime */
    long ret = _syscall(SYS_STAT, (long)path, (long)info, 0, 0, 0);
    if (ret < 0) { errno = (int)-ret; return -1; }
    if (buf) {
        memset(buf, 0, sizeof(*buf));
        unsigned int mode = info[5];
        if (info[0] == 1)
            buf->st_mode = S_IFDIR | (mode ? mode_to_unix(mode, 1) : 0755);
        else if (info[0] == 2)
            buf->st_mode = S_IFCHR | 0666;
        else
            buf->st_mode = S_IFREG | (mode ? mode_to_unix(mode, 0) : 0644);
        buf->st_size = full_size((long)path, 0, info[1]);
        buf->st_nlink = 1;
        buf->st_uid = (uid_t)info[3];
        buf->st_gid = (gid_t)info[4];
        buf->st_mtime = (time_t)info[6];
        buf->st_atime = (time_t)info[6];
        buf->st_ctime = (time_t)info[6];
    }
    return 0;
}

int fstat(int fd, struct stat *buf) {
    /* Kernel writes 4 × u32 (4 bytes each); use unsigned int to match. */
    unsigned int info[4]; /* type, size, position, mtime */
    long ret = _syscall(SYS_FSTAT, fd, (long)info, 0, 0, 0);
    if (ret < 0) { errno = (int)-ret; return -1; }
    if (buf) {
        memset(buf, 0, sizeof(*buf));
        if (info[0] == 0) buf->st_mode = S_IFREG | 0644;
        else if (info[0] == 1) buf->st_mode = S_IFDIR | 0755;
        else buf->st_mode = S_IFCHR | 0666;
        buf->st_size = full_size(fd, 1, info[1]);
        buf->st_nlink = 1;
        buf->st_mtime = (time_t)info[3];
        buf->st_atime = (time_t)info[3];
        buf->st_ctime = (time_t)info[3];
    }
    return 0;
}

int lstat(const char *path, struct stat *buf) {
    /* anyOS has no symlinks, lstat == stat */
    return stat(path, buf);
}

int mkdir(const char *path, unsigned int mode) {
    (void)mode;
    long ret = _syscall(SYS_MKDIR, (long)path, 0, 0, 0, 0);
    if (ret < 0) { errno = (int)-ret; return -1; }
    return 0;
}
