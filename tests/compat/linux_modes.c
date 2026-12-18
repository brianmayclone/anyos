// SPDX-License-Identifier: MIT
// Exercise the same creation modes and descriptor semantics on both ABIs.
extern int puts(const char *);
extern int getpid(void);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern long syscall(long, ...);
extern int open(const char *, int, ...);
extern int close(int);
extern long read(int, void *, __SIZE_TYPE__);
extern long write(int, const void *, __SIZE_TYPE__);
extern int ftruncate(int, long);
extern long pread64(int, void *, __SIZE_TYPE__, long long);
extern long pwrite64(int, const void *, __SIZE_TYPE__, long long);
extern int fsync(int);
extern int stat(const char *, void *);
extern int fstat(int, void *);
extern int fstatat(int, const char *, void *, int);
extern int strcmp(const char *, const char *);
extern int fchmod(int, unsigned);
extern int chmod(const char *, unsigned);
extern int access(const char *, int);
extern int rename(const char *, const char *);
extern int unlink(const char *);
extern int mkdir(const char *, unsigned);
extern int mkdirat(int, const char *, unsigned);
extern int symlink(const char *, const char *);
extern int *__errno_location(void);
extern int rmdir(const char *);
extern int fork(void);
extern int waitpid(int, int *, int);
extern unsigned umask(unsigned);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);

#ifdef __i386__
enum { open_nr = 5, creat_nr = 8, getdents64_nr = 220, fchmodat_nr = 306, statx_nr = 383 };
#else
enum { open_nr = 2, creat_nr = 85, getdents64_nr = 217, fchmodat_nr = 268, statx_nr = 332 };
#endif

// Use the ordinary glibc ABI. In particular, stat() on i386 rejects an
// unrepresentable inode even when the file is small and stat64() succeeds.
static unsigned long stat_inode(const unsigned long long *info) {
#ifdef __i386__
    return info[1] >> 32; // st_ino at offset 12
#else
    return info[1];       // st_ino at offset 8
#endif
}

static int check_inode(int dir, const char *name, const char *path, int fd) {
    unsigned long long info[32] = {0};
    if (stat(path, info))
        return 14;
    unsigned long ino = stat_inode(info);
    if (!ino || fstat(fd, info) || stat_inode(info) != ino ||
        fstatat(dir, name, info, 0) || stat_inode(info) != ino)
        return 15;
    if (syscall(statx_nr, dir, name, 0, 0x7ff, info) || info[4] != ino)
        return 16;
    char entries[4096];
    long n;
    while ((n = syscall(getdents64_nr, dir, entries, sizeof entries)) > 0) {
        for (long pos = 0; pos + 20 <= n; ) {
            unsigned short len;
            __builtin_memcpy(&len, entries + pos + 16, sizeof len);
            if (len < 20 || pos + len > n || !__builtin_memchr(entries + pos + 19, 0, len - 19))
                return 17;
            if (!strcmp(entries + pos + 19, name)) {
                unsigned long long entry_ino;
                __builtin_memcpy(&entry_ino, entries + pos, sizeof entry_ino);
                return entry_ino == ino ? 0 : 18;
            }
            pos += len;
        }
    }
    return 19;
}

static int mode_at(int fd, const char *path) {
    // Both ABIs have the same statx layout, stx_mode is at offset 28.
    unsigned short metadata[128] = {0};
    if (syscall(statx_nr, fd, path, *path ? 0 : 0x1000, 0x7ff, metadata))
        return -1;
    return metadata[14] & 0777;
}

static void *change_mask(void *arg) {
    return umask(0007) == 0027 ? arg : (void *)0;
}

static int check_positioned_io(int fd) {
    char data[5] = {0};
    if (pwrite64(fd, "abcd", 4, 0) != 4 || pwrite64(fd, "XY", 2, 1) != 2 ||
        pread64(fd, data, 3, 1) != 3 || strcmp(data, "XYd"))
        return 26;
    // Dropping the high word would turn this EOF into a read from offset one.
    if (pread64(fd, data, 1, (1LL << 32) + 1) != 0 ||
        pread64(fd, data, 1, -1) != -1 || *__errno_location() != 22 ||
        pwrite64(fd, "z", 1, -1) != -1 || *__errno_location() != 22)
        return 27;
    // Neither positioned operation may advance the ordinary file offset.
    if (read(fd, data, 4) != 4 || strcmp(data, "aXYd"))
        return 28;
    return 0;
}

static int check_unlinked(const char *path) {
    // A temporary file can lose its name before it receives a size.
    // Independently opened descriptors retain the same file across reuse.
    int fd = open(path, 0xc2, 0600);
    int reader = open(path, 0);
    if (fd < 0 || reader < 0 || unlink(path) || !access(path, 0))
        return 30;
    int replacement = open(path, 0xc2, 0600);
    if (replacement < 0 || write(replacement, "new", 3) != 3 ||
        ftruncate(fd, 8192) || pwrite64(fd, "XY", 2, 4095) != 2 || fsync(fd))
        return 31;
    char data[5] = {0};
    unsigned long long metadata[32] = {0};
    if (syscall(statx_nr, reader, "", 0x1000, 0x7ff, metadata) || metadata[5] != 8192 ||
        close(fd) || pread64(reader, data, 4, 4094) != 4 ||
        data[0] || data[1] != 'X' || data[2] != 'Y' || data[3] || close(reader))
        return 32;
    if (pread64(replacement, data, 4, 0) != 3 || strcmp(data, "new") ||
        unlink(path) || pread64(replacement, data, 4, 0) != 3 || strcmp(data, "new") ||
        close(replacement))
        return 33;
    int writer = open(path, 0xc1, 0600);
    if (writer < 0 || unlink(path) || ftruncate(writer, 4) || write(writer, "x", 1) != 1 ||
        close(writer))
        return 34;
    return 0;
}

static int check_mkdir_links(int dir, const char *name, const char *path, const char *link) {
    char actual[80], alias[80];
    snprintf(actual, sizeof actual, "%s/sub", path);
    snprintf(alias, sizeof alias, "%s/sub", link);
    // A dangling final symlink already occupies the requested directory entry.
    enum { eexist = 17 };
    if (symlink(path, link) || mkdir(link, 0777) != -1 || *__errno_location() != eexist)
        return 20;
    // Prime the negative cache under both names before creating through the symlink.
    if (mkdir(path, 0777) || mode_at(-100, actual) != -1 || mode_at(-100, alias) != -1)
        return 21;
    if (mkdir(alias, 0777) || mode_at(-100, actual) != 0750 || mode_at(-100, alias) != 0750)
        return 22;
    // mkdirat resolves a relative symlink from its parent directory.
    if (unlink(link) || symlink(name, link))
        return 23;
    snprintf(alias, sizeof alias, "%s-b/other", name);
    char other[80];
    snprintf(other, sizeof other, "%s/other", path);
    if (mkdirat(dir, alias, 0700) || mode_at(-100, other) != 0700)
        return 24;
    if (unlink(link) || rmdir(other) || rmdir(actual) || rmdir(path))
        return 25;
    return 0;
}

static int check(void) {
    char name[48], path[64], dst[68];
    snprintf(name, sizeof name, "lxe-mode-%d", getpid());
    snprintf(path, sizeof path, "/tmp/%s", name);
    snprintf(dst, sizeof dst, "%s-b", path);
    if (umask(010027) != 0077) // lxe-user sets 0077 before exec
        return 1;
    int dir = open("/tmp", 0x10000);
    if (dir < 0)
        return 2;
    int fd = open(path, 0xc2, 0777); // O_CREAT | O_EXCL | O_RDWR
    if (fd < 0 || mode_at(dir, name) != 0750 || mode_at(fd, "") != 0750 || access(path, 1))
        return 3;
    int identity = check_inode(dir, name, path, fd);
    if (identity) {
        close(fd);
        unlink(path);
        return identity;
    }
    int positioned = check_positioned_io(fd);
    if (positioned)
        return positioned;
    if (fchmod(fd, 0711) || fsync(fd) || mode_at(fd, "") != 0711 || close(fd))
        return 4;
    fd = syscall(open_nr, path, 0x42, 0600);
    if (fd < 0 || mode_at(fd, "") != 0711)
        return 5;
    if (syscall(fchmodat_nr, dir, name, 0604) || mode_at(fd, "") != 0604 ||
        !access(path, 1) || close(fd))
        return 6;
    if (chmod(path, 0751) || rename(path, dst) || mode_at(-100, dst) != 0751)
        return 7;
    fd = syscall(creat_nr, path, 0777);
    if (fd < 0 || close(fd) || rename(path, dst) || mode_at(-100, dst) != 0750 || unlink(dst))
        return 8;
    if (mkdir(path, 0777) || mode_at(dir, name) != 0750 || rmdir(path))
        return 9;
    int links = check_mkdir_links(dir, name, path, dst);
    if (links)
        return links;
    int unlinked = check_unlinked(path);
    if (unlinked)
        return unlinked;
    int pid = fork(), status;
    if (pid == 0)
        _exit(umask(0777) == 0027 ? 0 : 1);
    if (pid < 0 || waitpid(pid, &status, 0) != pid || status)
        return 10;
    unsigned long thread;
    void *result;
    if (pthread_create(&thread, 0, change_mask, path) ||
        pthread_join(thread, &result) || result != path || umask(0777) != 0007)
        return 11;
    fd = open(path, 0xc2, 0777);
    if (fd < 0 || write(fd, "m", 1) != 1 || close(fd) ||
        mode_at(dir, name) != 0 || !access(path, 1))
        return 12;
    // O_CREAT honors the caller's mask on creation. A later open cannot
    // replace mode 000 or truncate the file without write permission.
    if (open(path, 0) != -1 || *__errno_location() != 13 ||
        open(path, 0x241, 0600) != -1 || *__errno_location() != 13)
        return 26;
    char magic[64], byte;
    fd = open(path, 0x200000); // O_PATH avoids requesting data access
    snprintf(magic, sizeof magic, "/proc/self/fd/%d", fd);
    if (fd < 0 || chmod(magic, 0400) || mode_at(fd, "") != 0400 || close(fd))
        return 27;
    fd = open(path, 0);
    if (fd < 0 || read(fd, &byte, 1) != 1 || byte != 'm' || close(fd) || unlink(path))
        return 28;
    if (close(dir))
        return 13;
    puts("LXE_MODES_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
