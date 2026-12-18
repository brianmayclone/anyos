// SPDX-License-Identifier: MIT
// Native and compat glibc calls, plus the two i386 SysV IPC entry points.
extern int semget(int, int, int), semctl(int, int, int, ...), getpid(void);
extern int usleep(unsigned), fork(void), waitpid(int, int *, int), kill(int, int);
extern int printf(const char *, ...), puts(const char *), *__errno_location(void);
extern void exit(int) __attribute__((noreturn));
extern void _exit(int) __attribute__((noreturn));
extern long syscall(long, ...);
struct op { unsigned short index; short delta, flags; };
extern int semop(int, struct op *, unsigned long);

enum { create = 01000, excl = 02000, nowait = 04000, undo = 010000,
       remove_set = 0, last_pid = 11, getval = 12,
       getncnt = 14, getzcnt = 15, setval = 16 };
#define ERRNO (*__errno_location())
#define CHECK(e) do { if (!(e)) { printf("SEMCTL FAIL line=%d errno=%d\n", __LINE__, ERRNO); return 1; } } while (0)

#ifndef __i386__
extern void (*signal(int, void (*)(int)))(int);
static volatile int caught;
static void handle(int sig) { caught = sig; }
extern int clone(int (*)(void *), void *, int, void *, ...);
static unsigned char stack[65536] __attribute__((aligned(16)));
static int init_process(void *arg) {
    int id = *(int *)arg;
    CHECK(getpid() == 1 && semctl(id, 0, last_pid) == 0);
    CHECK(!semctl(id, 0, setval, 1) && semctl(id, 0, last_pid) == 1);
    return 0;
}
#endif

static int reaches(int id, int n, int cmd, int expected) {
    for (int i = 0; i < 500; ++i) {
        if (semctl(id, n, cmd) == expected) return 1;
        usleep(2000);
    }
    return 0;
}

static int check(void) {
    int key = 0x12340000 | (getpid() & 65535);
    int id = semget(key, 2, create | excl | 0600);
    CHECK(id >= 0);
    CHECK(semget(key, 2, create | excl | 0600) == -1 && ERRNO == 17);
    CHECK(semget(key, 0, 0600) == id);
    CHECK(!semctl(id, 0, last_pid) && !semctl(id, 1, last_pid));
    CHECK(semctl(id, 0, setval, 1) == 0 && semctl(id, 0, getval) == 1);
    CHECK(semctl(id, 0, last_pid) == getpid() && semctl(id, 1, last_pid) == 0);

    CHECK(semctl(id, 0, getzcnt) == 0 && semctl(id, 1, getncnt) == 0);
    CHECK(semctl(id, 2, getncnt) == -1 && ERRNO == 22);
    struct op ops[] = {{1, -1, nowait}, {0, 0, 0}};
    CHECK(semop(id, ops, 2) == -1 && ERRNO == 11);
    ops[0].flags = 0;
    long long timeout[] = {0, 20000000};
#ifdef __i386__
    const int timed = 420;
#else
    const int timed = 220;
#endif
    CHECK(syscall(timed, id, ops, 2, timeout) == -1 && ERRNO == 11);
    CHECK(semctl(id, 1, getncnt) == 0);

    int child = fork(), status;
    CHECK(child >= 0);
    if (!child) _exit(semop(id, ops, 2) != 0);
    CHECK(reaches(id, 1, getncnt, 1));
    CHECK(!semctl(id, 1, getzcnt) && !semctl(id, 0, getncnt) && !semctl(id, 0, getzcnt));
#ifdef __i386__
    unsigned arg = 0;
    CHECK(syscall(394, id, 0, last_pid, 0) == getpid());
    CHECK(syscall(117, 3, id, 0, last_pid | 0x100, &arg, 0) == getpid());
    CHECK(syscall(394, id, 1, getncnt | 0x100, 0) == 1);
    CHECK(syscall(117, 3, id, 1, getncnt, &arg, 0) == 1);
#endif
    int second = fork();
    CHECK(second >= 0);
    if (!second) _exit(semop(id, ops + 1, 1) != 0);
    CHECK(reaches(id, 0, getzcnt, 1));
    // The first child's vector now blocks at its second operation.
    CHECK(!semctl(id, 1, setval, 1));
    CHECK(reaches(id, 0, getzcnt, 2));
    CHECK(!semctl(id, 1, getncnt) && semctl(id, 1, getval) == 1);
    CHECK(semctl(id, 1, last_pid) == getpid()); // No partially committed vector.
    struct op release = {0, -1, 0};
    CHECK(!semop(id, &release, 1));
    CHECK(waitpid(child, &status, 0) == child && !status);
    CHECK(waitpid(second, &status, 0) == second && !status);
    CHECK(!semctl(id, 0, getzcnt) && !semctl(id, 1, getval));
    CHECK(semctl(id, 1, last_pid) == child);

    // A successful wait-for-zero changes the PID but not the value.
    // Exit-time SEM_UNDO then records the child, never a kernel reaper.
    CHECK(!semctl(id, 0, setval, 1));
    child = fork();
    CHECK(child >= 0);
    if (!child) {
        struct op take = {0, -1, undo};
        _exit(semop(id, &take, 1) != 0 || semop(id, ops, 1) != 0);
    }
    CHECK(reaches(id, 1, getncnt, 1) && semctl(id, 0, last_pid) == child);
    CHECK(!semop(id, ops + 1, 1) && semctl(id, 0, last_pid) == getpid());
    CHECK(!semctl(id, 1, setval, 1));
    CHECK(waitpid(child, &status, 0) == child && !status);
    CHECK(semctl(id, 0, getval) == 1 && semctl(id, 0, last_pid) == child);

#ifndef __i386__
    // A PID namespace sees no process number for an ancestor's operation.
    // The parent sees the native ID of namespace init even after waitpid.
    child = clone(init_process, stack + sizeof(stack), 0x30000000 | 17, &id);
    CHECK(child > 1 && waitpid(child, &status, 0) == child && !status);
    CHECK(semctl(id, 0, last_pid) == child);

    // LXE currently supports the rt_sigaction handler ABI on x86-64.
    child = fork();
    CHECK(child >= 0);
    if (!child) {
        signal(10, handle);
        _exit(semop(id, ops, 1) != -1 || ERRNO != 4 || caught != 10);
    }
    CHECK(reaches(id, 1, getncnt, 1));
    CHECK(!kill(child, 10) && waitpid(child, &status, 0) == child && !status);
    CHECK(!semctl(id, 1, getncnt));
#endif

    child = fork();
    CHECK(child >= 0);
    if (!child) _exit(semop(id, ops, 1) != 0);
    CHECK(reaches(id, 1, getncnt, 1));
    CHECK(!kill(child, 9) && waitpid(child, &status, 0) == child);
    CHECK(reaches(id, 1, getncnt, 0));

    child = fork();
    CHECK(child >= 0);
    if (!child) _exit(semop(id, ops, 1) != -1 || ERRNO != 43);
    CHECK(reaches(id, 1, getncnt, 1));
    CHECK(!semctl(id, 0, remove_set));
    CHECK(waitpid(child, &status, 0) == child && !status);
    CHECK(semctl(id, 0, getzcnt) == -1 && ERRNO == 22);
    id = semget(0, 1, create | 0200);
    CHECK(id >= 0 && semctl(id, 0, getzcnt) == -1 && ERRNO == 13);
    CHECK(semctl(id, 0, getncnt) == -1 && ERRNO == 13);
    CHECK(semctl(id, 0, last_pid) == -1 && ERRNO == 13);
    CHECK(!semctl(id, 0, remove_set));
    puts("LXE_SEMCTL_OK");
    return 0;
}

#ifdef __i386__
__attribute__((force_align_arg_pointer)) void _start(void) { exit(check()); }
#else
int main(void) { return check(); }
#endif
