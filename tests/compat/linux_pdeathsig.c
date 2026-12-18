// SPDX-License-Identifier: MIT
// Verify parent exit notifications, orphan adoption and fork/exec rules.
extern int puts(const char *);
extern int strcmp(const char *, const char *);
extern long syscall(long, ...);
extern int *__errno_location(void);
extern int prctl(int, ...);
extern int fork(void);
extern int kill(int, int);
extern int waitid(int, int, void *, int);
extern int getpid(void);
extern int getppid(void);
extern int waitpid(int, int *, int);
extern int pipe(int *);
extern int close(int);
extern long read(int, void *, unsigned long);
extern long write(int, const void *, unsigned long);
extern int usleep(unsigned int);
extern int execve(const char *, char *const *, char *const *);
extern void _exit(int) __attribute__((noreturn));
extern void exit(int) __attribute__((noreturn));

enum { set = 1, get = 2, usr1 = 10, term = 15, einval = 22, efault = 14,
       set_reaper = 36, get_reaper = 37 };
#ifdef __i386__
enum { sigprocmask_nr = 175, signalfd_nr = 327 };
#else
enum { sigprocmask_nr = 14, signalfd_nr = 289 };
#endif

static int armed(int expected) {
    int data[2] = {-1, 1234};
    return !prctl(get, data) && data[0] == expected && data[1] == 1234;
}

static int reaper(int expected) {
    int data[2] = {-1, 1234};
    return !prctl(get_reaper, data) && data[0] == expected && data[1] == 1234;
}

static int adopted(void) {
    int status;
    return waitpid(-1, &status, 0) > 0 && status == (51 << 8);
}

// Keep an intermediate ancestor alive while its grandchild is orphaned.
// The grandchild must skip it unless it has registered as a subreaper.
static int subtree(int nested, int forced, int zombie) {
    int top = getpid(), status;
    int ancestor = fork();
    if (!ancestor) {
        int ready[2];
        if (!reaper(0) || prctl(set_reaper, 1) || !reaper(1) ||
            prctl(set_reaper, nested) || !reaper(nested) || pipe(ready))
            _exit(1);
        int expected = nested ? getpid() : top;
        int parent = fork();
        if (!parent) {
            int before = getpid();
            if (!reaper(0))
                _exit(2);
            int child = fork();
            if (!child) {
                if (!zombie) {
                    for (int i = 0; i < 200 && getppid() == before; ++i)
                        usleep(10000);
                }
                int ok = reaper(0) && (zombie || getppid() == expected);
                write(ready[1], ok ? "Y" : "N", 1);
                _exit(51);
            }
            if (child < 0)
                _exit(3);
            if (zombie)
                usleep(100000);
            if (forced)
                kill(before, 9);
            _exit(forced ? 4 : 0);
        }
        close(ready[1]);
        char ch;
        if (forced) {
            // Observe without consuming. The following waitpid must still
            // report this PID and a SIGKILL termination.
            unsigned int info[32];
            int base = sizeof(void *) == 4 ? 3 : 4;
            if (waitid(1, parent, info, 4 | 0x01000000) ||
                info[0] != 17 || info[2] != 2 || info[base] != (unsigned int)parent ||
                info[base + 2] != 9)
                _exit(6);
        }
        if (parent < 0 || waitpid(parent, &status, 0) != parent ||
            status != (forced ? 9 : 0) || read(ready[0], &ch, 1) != 1 || ch != 'Y')
            _exit(5);
        _exit(nested && !adopted());
    }
    return ancestor > 0 && waitpid(ancestor, &status, 0) == ancestor && !status
        && (nested || adopted());
}

static int report(int ready, int sig) {
    int parent = getppid();
    unsigned long long mask = 1ULL << (usr1 - 1);
    if (!armed(0) || syscall(sigprocmask_nr, 0, &mask, 0, 8))
        return 0;
    int fd = syscall(signalfd_nr, -1, &mask, 8, 2048);
    if (fd < 0 || prctl(set, sig) || !armed(sig) || write(ready, "R", 1) != 1)
        return 0;
    for (int i = 0; i < 200; ++i) {
        unsigned int record[32];
        if (read(fd, record, sizeof(record)) == sizeof(record))
            return sig == usr1 && record[0] == usr1 && record[3] == (unsigned int)parent;
        usleep(10000);
    }
    return 0;
}

static int delivery(int sig) {
    int result[2], ready[2];
    if (pipe(result) || pipe(ready))
        return 0;
    int middle = fork();
    if (!middle) {
        int child = fork();
        if (!child) {
            close(result[0]);
            close(ready[0]);
            int ok = report(ready[1], sig);
            write(result[1], ok ? "Y" : "N", 1);
            _exit(0);
        }
        close(ready[1]);
        char c;
        _exit(child < 0 || read(ready[0], &c, 1) != 1 || c != 'R');
    }
    close(ready[0]);
    close(ready[1]);
    close(result[1]);
    int status;
    if (middle < 0 || waitpid(middle, &status, 0) != middle || status)
        return 0;
    char c;
    long n = read(result[0], &c, 1);
    close(result[0]);
    // SIGTERM must have closed the writer before it could report a timeout.
    return sig == term ? n == 0 : n == 1 && c == 'Y';
}

static int check(char *arg) {
    if (!strcmp(arg, "after-exec")) {
        if (!armed(usr1) || prctl(set, 0) || !armed(0) ||
            !reaper(1) || prctl(set_reaper, 0) || !reaper(0))
            return 1;
        puts("LXE_SUBREAPER_OK");
        puts("LXE_PDEATHSIG_OK");
        return 0;
    }
    if (!armed(0) || prctl(set, usr1) || !armed(usr1) ||
        !prctl(set, 65) || *__errno_location() != einval || !armed(usr1) ||
        !prctl(get, 0) || *__errno_location() != efault)
        return 2;
    int child = fork(), status;
    if (!child)
        _exit(!armed(0));
    if (child < 0 || waitpid(child, &status, 0) != child || status || !armed(usr1))
        return 3;
    if (!reaper(0) || !prctl(get_reaper, 0) || *__errno_location() != efault ||
        prctl(set_reaper, 2) || !reaper(1))
        return 8;
    if (!subtree(0, 0, 0))
        return 9;
    if (!subtree(1, 0, 0))
        return 10;
    if (!subtree(0, 1, 0))
        return 11;
    if (!subtree(1, 0, 1))
        return 12;
    if (!delivery(usr1))
        return 4;
    if (!delivery(term))
        return 5;
    char *args[] = { "after-exec", 0 }, *env[] = { 0 };
    execve("/proc/self/exe", args, env);
    return 6;
}

#ifdef __i386__
__asm__(".global _start\n_start:\n pushl 4(%esp)\n call start_pdeathsig\n");
__attribute__((force_align_arg_pointer)) void start_pdeathsig(char *arg) { exit(check(arg)); }
#else
int main(int argc, char **argv) { return argc ? check(argv[0]) : 7; }
#endif
