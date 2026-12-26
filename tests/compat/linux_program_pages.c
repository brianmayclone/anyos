/* Pages of a program itself come on first use: code, constants, data and data
   without content. The kernel or a child may be the first. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s (errno %d)\n", __LINE__, #x, errno); exit(1); } } while (0)
#define KB 1024
#define PAGE 4096
#define N (600 * KB)

/* 400 KB of constants and 400 KB of data, with content all over. */
static const volatile int constants[100 * KB] = { [0 ... 100 * KB - 1] = 0x12345678 };
static volatile int data[100 * KB] = { [0 ... 100 * KB - 1] = 0x87654321 };
static char blank[N], blank2[N];

#define PAD __asm__(".rept 30000\n nop\n .endr")
static __attribute__((noinline)) int far1(int x) { PAD; return x + 1; }
static __attribute__((noinline)) int far2(int x) { PAD; return far1(x) + 1; }
static __attribute__((noinline)) int far3(int x) { PAD; return far2(x) + 1; }

static int ended(pid_t pid)
{
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status));
    return WEXITSTATUS(status);
}

static void all_right(void)
{
    for (int i = 0; i < 100 * KB; i += 100) CHECK(constants[i] == 0x12345678);
    for (int i = 4 * KB; i < 100 * KB; i += 100) CHECK(data[i] == (int)0x87654321);
    for (int i = 300 * KB; i < N; i += 100) CHECK(!blank[i]);
    CHECK(far3(1) == 4);
}

static void copy(const char *from, const char *to)
{
    static char buf[64 * KB];
    int in = open(from, O_RDONLY), out = open(to, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    ssize_t n;
    CHECK(in >= 0 && out >= 0);
    while ((n = read(in, buf, sizeof buf)) > 0) CHECK(write(out, buf, n) == n);
    CHECK(!n && !close(in) && !close(out));
}

int main(int argc, char **argv)
{
    char *page(const volatile void *p) { return (char *)(((unsigned long)p + PAGE - 1) & ~(PAGE - 1ul)); }
    if (argc == 2 && !strcmp(argv[1], "wait")) {
        char c;
        CHECK(write(1, "r", 1) == 1);
        CHECK(read(0, &c, 1) == 1);
        /* Its file is gone or another one now. */
        all_right();
        return 20;
    }

    /* The kernel comes first. */
    int p[2], zero = open("/dev/zero", O_RDONLY), null = open("/dev/null", O_WRONLY);
    CHECK(zero >= 0 && null >= 0 && !pipe(p));
    CHECK(write(null, (void *)(constants + 50 * KB), 100 * KB) == 100 * KB);
    CHECK(write(p[1], (void *)(constants + 90 * KB), 8) == 8);
    CHECK(read(p[0], (void *)(data + 2 * KB), 8) == 8 && data[2 * KB] == 0x12345678 && data[2 * KB + 2] == (int)0x87654321);
    CHECK(write(p[1], blank2 + 500 * KB, 8) == 8 && read(p[0], blank2 + 400 * KB, 8) == 8 && !blank2[400 * KB]);
    CHECK(read(zero, blank2 + 100 * KB, 90 * KB) == 90 * KB);
    struct stat *st = (struct stat *)page(blank2 + 200 * KB);
    CHECK(!stat("/", st) && S_ISDIR(st->st_mode));
    errno = 0;
    CHECK(read(zero, (void *)constants, 8) == -1 && errno == EFAULT);

    /* A child has its own data, no matter who used a page first. */
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        data[1 * KB] = 5; blank[10 * KB] = 5;
        all_right();
        _exit(11);
    }
    CHECK(ended(pid) == 11 && data[1 * KB] == (int)0x87654321 && !blank[10 * KB]);

    /* Other ways to pages that were not used yet. */
    int got = 0;
    struct iovec to = { &got, 4 }, from = { (void *)(data + 3 * KB), 4 };
    CHECK(process_vm_readv(getpid(), &to, 1, &from, 1, 0) == 4 && got == (int)0x87654321);
    got = 6;
    from.iov_base = blank2 + 300 * KB;
    CHECK(process_vm_writev(getpid(), &to, 1, &from, 1, 0) == 4 && blank2[300 * KB] == 6);

    /* Rights change before the first use. */
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        char *a = page(data + 60 * KB), *b = page(blank + 100 * KB), *c = page(constants + 20 * KB);
        CHECK(!mprotect(a, PAGE, PROT_READ) && !mprotect(b, PAGE, PROT_READ) && !mprotect(c, PAGE, PROT_READ | PROT_WRITE));
        CHECK(*(int *)a == (int)0x87654321 && !*b);
        CHECK(read(zero, a, 1) == -1 && read(zero, b, 1) == -1);
        *(int *)c = 1;
        CHECK(*(int *)c == 1 && ((int *)c)[1] == 0x12345678);
        _exit(14);
    }
    CHECK(ended(pid) == 14);

    /* The file goes, or another takes its place, while the program runs. */
    char dir[] = "/tmp/pagesXXXXXX", name[64], other[64];
    CHECK(mkdtemp(dir));
    snprintf(name, sizeof name, "%s/program", dir);
    snprintf(other, sizeof other, "%s/other", dir);
    for (int way = 0; way < 2; way++) {
        int in[2], out[2];
        char c;
        copy("/proc/self/exe", name);
        CHECK(!pipe(in) && !pipe(out));
        pid = fork();
        CHECK(pid >= 0);
        if (!pid) {
            dup2(in[0], 0); dup2(out[1], 1);
            execl(name, name, "wait", (char *)NULL);
            _exit(15);
        }
        CHECK(read(out[0], &c, 1) == 1);
        if (way) {
            copy("/dev/null", other);
            CHECK(!rename(other, name));
        } else {
            CHECK(!unlink(name));
        }
        CHECK(write(in[1], "g", 1) == 1);
        CHECK(ended(pid) == 20);
        close(in[0]); close(in[1]); close(out[0]); close(out[1]);
    }
    unlink(name);
    CHECK(!rmdir(dir));
    all_right();
    puts("PASS linux program pages");
    return 0;
}
