// SPDX-License-Identifier: MIT
// Use glibc's startup vector as an independent reference for /proc/self/auxv.
extern int puts(const char *);
extern int open(const char *, int, ...);
extern int openat(int, const char *, int, ...);
extern int close(int);
extern __PTRDIFF_TYPE__ read(int, void *, __SIZE_TYPE__);
extern unsigned long getauxval(unsigned long);
extern int strcmp(const char *, const char *);
extern char *realpath(const char *, char *);
extern __PTRDIFF_TYPE__ readlink(const char *, char *, __SIZE_TYPE__);
extern __PTRDIFF_TYPE__ readlinkat(int, const char *, char *, __SIZE_TYPE__);
extern int *__errno_location(void);
extern long syscall(long, ...);
extern int getpid(void);
extern int getppid(void);
extern int snprintf(char *, __SIZE_TYPE__, const char *, ...);
extern int fork(void);
extern int prctl(int, ...);
extern int waitpid(int, int *, int);
extern int execve(const char *, char *const *, char *const *);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

#ifdef __i386__
static const char exe[] = "/opt/aux32";
enum { statx_nr = 383 };
#else
static const char exe[] = "/opt/aux64";
enum { statx_nr = 332 };
#endif

static int check_root(void) {
    enum { directory = 0x10000, nofollow = 0x20000, path_only = 0x200000 };
    char path[64], bytes[4];
    snprintf(path, sizeof path, "/proc/%d/root", getpid());
    int self = open("/proc/self", directory);
    if (self < 0 || readlink(path, bytes, 2) != 1 || bytes[0] != '/' ||
        readlinkat(self, "root", bytes, 2) != 1 || bytes[0] != '/')
        return 20;
    unsigned short metadata[128] = {0};
    if (syscall(statx_nr, self, "root", 0x100, 0x7ff, metadata) ||
        (metadata[14] & 0170000) != 0120000 ||
        syscall(statx_nr, self, "root", 0, 0x7ff, metadata) ||
        (metadata[14] & 0170000) != 0040000)
        return 21;
    if (open(path, nofollow) != -1 || *__errno_location() != 40)
        return 22;
    int link = open(path, path_only | nofollow);
    if (link < 0 || readlinkat(link, "", bytes, 2) != 1 || bytes[0] != '/' ||
        read(link, bytes, 1) != -1 || *__errno_location() != 9 || close(link))
        return 23;
    for (int i = 0; i < 2; ++i) {
        int root = i ? openat(self, "root", path_only | directory)
                     : open("/proc/self/root", directory);
        int fd = openat(root, "opt/elf32", 0);
        if (root < 0 || fd < 0 || read(fd, bytes, 4) != 4 ||
            bytes[0] != 127 || bytes[1] != 'E' || close(fd) || close(root))
            return 24;
    }
    int nested = open("/proc/self/root/../opt/elf32", 0);
    if (nested < 0 || close(nested) || close(self))
        return 25;
    return 0;
}

static int check_self(void) {
    char expected[48], path[4096];
    int n = snprintf(expected, sizeof expected, "%d", getpid());
    if (readlink("/proc/self", path, sizeof path) != n)
        return 13;
    path[n] = 0;
    if (strcmp(path, expected))
        return 14;
    int dir = open("/proc", 0x10000);
    if (dir < 0 || readlinkat(dir, "self", path, 1) != 1 || path[0] != expected[0])
        return 15;
    unsigned short metadata[128] = {0};
    if (syscall(statx_nr, dir, "self", 0x100, 0x7ff, metadata) ||
        (metadata[14] & 0170000) != 0120000 ||
        syscall(statx_nr, dir, "self", 0, 0x7ff, metadata) ||
        (metadata[14] & 0170000) != 0040000 || close(dir))
        return 16;
    if (readlink("/proc/self/auxv", path, sizeof path) >= 0 || *__errno_location() != 22)
        return 17;
    if (!realpath("/proc/self/exe", path) || strcmp(path, exe))
        return 18;
    return check_root();
}

static int inspect(const char *path, const char *execfn) {
    int fd = open(path, 0);
    if (fd < 0)
        return 1;
    unsigned long pairs[64];
    unsigned used = 0;
    for (;;) {
        // Exercise procfs offsets that split both key and value fields.
        if (used + 13 > sizeof pairs)
            return 2;
        long n = read(fd, (char *)pairs + used, 13);
        if (n < 0)
            return 3;
        if (!n)
            break;
        used += n;
    }
    if (close(fd) || !used || used % (2 * sizeof(long)))
        return 4;
    unsigned words = used / sizeof(long), seen = 0;
    for (unsigned i = 0; i < words; i += 2) {
        unsigned long key = pairs[i], value = pairs[i + 1];
        if (!key)
            return !value && i + 2 == words && seen == 31 ? 0 : 5;
        if (value != getauxval(key))
            return 6;
        if (key == 3 && value) seen |= 1;   // AT_PHDR
        if (key == 6 && value == 4096) seen |= 2;
        if (key == 9 && value) seen |= 4;   // AT_ENTRY
        if (key == 17 && value == 100) seen |= 16; // AT_CLKTCK
        if (key == 31 && value && !strcmp((const char *)value, execfn)) seen |= 8;
    }
    return 7;
}

static int parent_root(int visible) {
    enum { directory = 0x10000 };
    char path[48], target[4] = {0, '!'};
    snprintf(path, sizeof path, "/proc/%d/root", getppid());
    long n = readlink(path, target, sizeof target);
    int root = open(path, directory);
    if (!visible) {
        if (n != -1) return 26;
        if (root != -1) return 27;
        return 0;
    }
    if (n != 1 || target[0] != '/' || target[1] != '!') return 28;
    if (root < 0 || close(root)) return 29;
    return 0;
}

static int check(char *arg) {
    int second = !strcmp(arg, "alternate");
    *arg = 'X'; // neither argv[0] nor its buffer should supply AT_EXECFN
    int rc = check_self();
    if (rc)
        return rc;
    rc = inspect("/proc/self/auxv", second ? "/proc/self/exe" : exe);
    if (rc)
        return rc;
    if (second) {
        puts("LXE_AUXV_OK");
        return 0;
    }
    char path[48];
    snprintf(path, sizeof path, "/proc/%d/auxv", getpid());
    int fd = open(path, 0);
    if (fd < 0 || open("/proc/self/auxv", 1) >= 0)
        return 8;
    int pid = fork(), status;
    if (!pid) {
        char byte;
        if (read(fd, &byte, 1) > 0 || open(path, 0) >= 0)
            _exit(10); // do not disclose the parent's addresses
        // A shared visible root does not grant access to the parent's auxv.
        rc = parent_root(1);
        if (rc) _exit(rc);
        _exit(inspect("/proc/self/auxv", exe));
    }
    if (pid < 0 || waitpid(pid, &status, 0) != pid || status || close(fd))
        return 9;
    // Keep the parent non-dumpable until the second child has tried both APIs.
    enum { get_dumpable = 3, set_dumpable = 4 };
    if (prctl(get_dumpable, 0UL, 0UL, 0UL, 0UL) != 1) return 33;
    if (prctl(set_dumpable, 0UL, 0UL, 0UL, 0UL)) return 30;
    pid = fork();
    if (!pid) _exit(parent_root(0));
    if (pid < 0 || waitpid(pid, &status, 0) != pid || status) return 31;
    if (prctl(set_dumpable, 1UL, 0UL, 0UL, 0UL)) return 32;
    char *args[] = { "alternate", 0 }, *env[] = { 0 };
    execve("/proc/self/exe", args, env);
    return 11;
}

#ifdef __i386__
// No multilib startup files needed. The initial stack starts with argc.
__asm__(".global _start\n_start:\n pushl 4(%esp)\n call start_auxv\n");
__attribute__((force_align_arg_pointer)) void start_auxv(char *arg) { exit(check(arg)); }
#else
int main(int argc, char **argv) { return argc ? check(argv[0]) : 12; }
#endif
