// SPDX-License-Identifier: MIT
// Each process opens the name independently. No inherited pipe endpoints
// are used for the rendezvous.
extern int puts(const char *);
extern int getpid(void);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int open(const char *, int, ...);
extern int close(int);
extern int dup(int);
extern int fcntl(int, int, ...);
extern long read(int, void *, __SIZE_TYPE__);
extern long write(int, const void *, __SIZE_TYPE__);
extern int mkdir(const char *, unsigned);
extern int rmdir(const char *);
extern int unlink(const char *);
extern int fork(void);
extern int waitpid(int, int *, int);
extern unsigned umask(unsigned);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));
struct pollfd { int fd; short events, revents; };
extern int poll(struct pollfd *, unsigned long, int);
#ifdef __i386__
enum { mknod_nr = 14, mknodat_nr = 297, statx_nr = 383 };
#else
enum { mknod_nr = 133, mknodat_nr = 259, statx_nr = 332 };
#endif
enum { fifo = 010000, nonblock = 04000, excl_create = 0300,
       enoent = 2, enxio = 6, eagain = 11, eexist = 17, in = 1, out = 4, hup = 16 };

static unsigned long long inode(int fd, const char *path) {
    unsigned short metadata[128] = {0};
    if (syscall(statx_nr, fd, path, *path ? 0 : 0x1000, 0x7ff, metadata))
        return 0;
    unsigned long long ino;
    __builtin_memcpy(&ino, metadata + 16, sizeof ino);
    return metadata[14] == (fifo | 0600) ? ino : 0;
}

static int ready(int fd, short events) {
    struct pollfd p = {fd, events, 0};
    return poll(&p, 1, 0) < 0 ? -1 : p.revents;
}

static int check(void) {
    char dir[64], path[80], c;
    snprintf(dir, sizeof dir, "/tmp/lxe-fifo-%d", getpid());
    snprintf(path, sizeof path, "%s/pipe", dir);
    umask(0077);
    if (mkdir(dir, 0700))
        return 1;
    int base = open(dir, 0x10000);
    if (base < 0 || syscall(mknod_nr, path, fifo | 0666, 0))
        return 2;
    unsigned long long ino = inode(base, "pipe");
    if (!ino || !syscall(mknodat_nr, base, "pipe", fifo | 0600, 0) || *__errno_location() != eexist)
        return 3;
    int meta = open(path, 010000000 | 0400000); // O_PATH | O_NOFOLLOW
    if (meta < 0 || inode(meta, "") != ino)
        return 18;
    int held = dup(meta);
    if (held < 0 || close(meta) || inode(held, "") != ino)
        return 19;
    char link[64];
    snprintf(link, sizeof link, "/proc/self/fd/%d", held);
    if (inode(-100, link) != ino)
        return 21;
    if (open(path, 1 | nonblock) != -1 || *__errno_location() != enxio)
        return 4;
    int r = open(link, nonblock);
    if (r < 0 || inode(r, "") != ino || ready(r, in) || read(r, &c, 1))
        return 5;
    int w = open(link, 1 | nonblock);
    if (w < 0 || ready(w, out) != out || read(r, &c, 1) != -1 || *__errno_location() != eagain)
        return 6;
    if (unlink(path) || open(path, nonblock) != -1 || *__errno_location() != enoent)
        return 7;
    if (syscall(mknodat_nr, base, "pipe", fifo | 0600, 0) ||
        inode(-100, path) == ino || inode(w, "") != ino || open(path, 1 | nonblock) != -1 ||
        *__errno_location() != enxio)
        return 8;
    if (inode(held, "") != ino || inode(-100, link) != ino || open(link, nonblock) != -1 || *__errno_location() != enoent || close(held))
        return 20;
    int copy = dup(w);
    if (copy < 0 || close(w) || write(copy, "Q", 1) != 1 || ready(r, in) != in || close(copy))
        return 9;
    if (ready(r, in) != (in | hup) || read(r, &c, 1) != 1 || c != 'Q' ||
        read(r, &c, 1) || ready(r, in) != hup || close(r))
        return 10;
    if (open(path, excl_create | 1 | nonblock, 0600) != -1 || *__errno_location() != eexist)
        return 15;
    int both = open(path, 2 | nonblock);
    if (both < 0 || ready(both, in | out) != out || write(both, "D", 1) != 1 ||
        ready(both, in | out) != (in | out))
        return 16;
    copy = dup(both);
    if (copy < 0 || close(both) || (fcntl(copy, 3) & (nonblock | 3)) != (nonblock | 2) ||
        read(copy, &c, 1) != 1 || c != 'D' ||
        read(copy, &c, 1) != -1 || *__errno_location() != eagain || close(copy))
        return 17;
    if (close(base))
        return 11;
    int pid = fork(), status;
    if (pid == 0) {
        int fd = open(path, 1);
        _exit(fd < 0 || write(fd, "F", 1) != 1 || close(fd));
    }
    if (pid < 0 || (r = open(path, 0)) < 0)
        return 12;
    if (read(r, &c, 1) != 1 || c != 'F' || read(r, &c, 1) || close(r))
        return 13;
    if (waitpid(pid, &status, 0) != pid || status || unlink(path) || rmdir(dir))
        return 14;
    puts("LXE_FIFO_OK");
    return 0;
}
#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
