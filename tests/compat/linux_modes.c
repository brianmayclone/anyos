// SPDX-License-Identifier: MIT
// Exercise the same creation modes and descriptor semantics on both ABIs.
extern int puts(const char *);
extern int getpid(void);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern long syscall(long, ...);
extern int open(const char *, int, ...);
extern int close(int);
extern int fsync(int);
extern int fchmod(int, unsigned);
extern int chmod(const char *, unsigned);
extern int access(const char *, int);
extern int rename(const char *, const char *);
extern int unlink(const char *);
extern int mkdir(const char *, unsigned);
extern int rmdir(const char *);
extern int fork(void);
extern int waitpid(int, int *, int);
extern unsigned umask(unsigned);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));
extern int pthread_create(unsigned long *, const void *, void *(*)(void *), void *);
extern int pthread_join(unsigned long, void **);

#ifdef __i386__
enum { open_nr = 5, creat_nr = 8, fchmodat_nr = 306, statx_nr = 383 };
#else
enum { open_nr = 2, creat_nr = 85, fchmodat_nr = 268, statx_nr = 332 };
#endif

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
    if (fd < 0 || close(fd) || mode_at(dir, name) != 0 || !access(path, 1) || unlink(path))
        return 12;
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
