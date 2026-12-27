/* The first stack of a program: its pages come on first use, wherever that is. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s (errno %d)\n", __LINE__, #x, errno); exit(1); } } while (0)
#define KB 1024

static volatile unsigned long low;
static volatile sig_atomic_t handled;

/* Uses `depth` KB of the stack, then runs `last` there. */
static __attribute__((noinline)) unsigned deep(int depth, unsigned (*last)(void))
{
    volatile char room[16 * KB];
    room[0] = (char)depth;
    room[sizeof room - 1] = 1;
    if (depth <= 16) return last() + room[sizeof room - 1] - 1;
    unsigned result = deep(depth - 16, last);
    CHECK(room[0] == (char)depth);
    return result;
}

static unsigned nothing(void) { return 7; }

/* The kernel is the first to touch these pages. */
static unsigned kernel_writes(void)
{
    char buf[200 * KB];
    int p[2];
    CHECK(!pipe2(p, 0));
    CHECK(write(p[1], "deep", 4) == 4);
    CHECK(read(p[0], buf, sizeof buf) == 4 && !memcmp(buf, "deep", 4));
    char *middle = buf + 96 * KB;
    CHECK(!getrusage(RUSAGE_SELF, (struct rusage *)(((unsigned long)middle | 15) + 1)));
    int zero = open("/dev/zero", O_RDONLY);
    CHECK(zero >= 0 && read(zero, buf, sizeof buf) == sizeof buf);
    for (unsigned i = 0; i < sizeof buf; i += 1000) CHECK(!buf[i]);
    close(zero); close(p[0]); close(p[1]);
    return 8;
}

static void note(int sig) { (void)sig; char big[300 * KB]; big[0] = 1; handled = big[0]; }

static unsigned signal_here(void) { handled = 0; raise(SIGUSR1); CHECK(handled); return 9; }

static unsigned fork_here(void)
{
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) _exit(deep(3000, nothing) == 7 ? 40 : 41);
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 40);
    return 10;
}

static __attribute__((noinline)) void endless(void)
{
    volatile char room[8 * KB];
    room[0] = 1; low = (unsigned long)room;
    if (low) endless();
    room[1] = 1;
}

static void overflow(int sig) { (void)sig; _exit(50); }

static void *other_thread(void *there)
{
    /* Pages of the first stack, first touched by another thread. */
    memset(there, 5, 64 * KB);
    return NULL;
}

static void find_stack(unsigned long *start, unsigned long *end)
{
    char line[512];
    unsigned long here = (unsigned long)line;
    FILE *maps = fopen("/proc/self/maps", "r");
    CHECK(maps);
    *start = *end = 0;
    while (fgets(line, sizeof line, maps))
        if (strstr(line, "[stack]")) CHECK(sscanf(line, "%lx-%lx", start, end) == 2);
    fclose(maps);
    CHECK(*start < here && here < *end);
}

int main(int argc, char **argv)
{
    if (argc == 2001) return 62;
    if (argc == 3 && !strcmp(argv[1], "long")) return strlen(argv[2]) == 100 * KB ? 60 : 61;

    unsigned long start, end;
    find_stack(&start, &end);
    if (end - start >= 7 << 20) {
        /* anyOS shows the whole stack at once. Pages far below, before the
           program itself has been there. */
        char seen = 1;
        struct iovec to = { &seen, 1 }, from = { (void *)(start + 300 * KB), 1 };
        CHECK(process_vm_readv(getpid(), &to, 1, &from, 1, 0) == 1 && !seen);
        pthread_t thread;
        CHECK(!pthread_create(&thread, NULL, other_thread, (void *)(start + 512 * KB)));
        CHECK(!pthread_join(thread, NULL));
        CHECK(*(char *)(start + 512 * KB) == 5 && *(char *)(start + 575 * KB) == 5);
    }

    signal(SIGUSR1, note);
    CHECK(deep(1000, nothing) == 7);
    CHECK(deep(2000, kernel_writes) == 8);
    CHECK(deep(3000, signal_here) == 9);
    CHECK(deep(3500, fork_here) == 10);
    CHECK(deep(7000, nothing) == 7);
    find_stack(&start, &end);
    CHECK(end - start >= 6 << 20);

    /* Access rights hold for pages that nobody has used yet. */
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        char *page = (char *)((start + 200 * KB) & ~4095ul);
        CHECK(!mprotect(page, 4096, PROT_READ));
        CHECK(!page[0]);
        int zero = open("/dev/zero", O_RDONLY);
        CHECK(read(zero, page, 1) == -1 && errno == EFAULT);
        CHECK(!mprotect(page, 4096, PROT_READ | PROT_WRITE));
        page[0] = 1;
        _exit(30);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 30);

    /* Below the stack is nothing, and the program learns of it. */
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        static char alt[64 * KB];
        stack_t stack = { .ss_sp = alt, .ss_size = sizeof alt };
        struct sigaction act = { .sa_handler = overflow, .sa_flags = SA_ONSTACK };
        CHECK(!sigaltstack(&stack, NULL) && !sigaction(SIGSEGV, &act, NULL));
        endless();
    }
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 50);

    /* Long arguments need more of it at the start. */
    char *text = malloc(100 * KB + 1), *many[2002];
    memset(text, 'x', 100 * KB);
    text[100 * KB] = 0;
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) { execl("/proc/self/exe", argv[0], "long", text, (char *)NULL); _exit(62); }
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 60);
    char *more = malloc(200 * KB + 1);
    memset(more, 'x', 200 * KB);
    more[200 * KB] = 0;
    errno = 0;
    CHECK(execl("/proc/self/exe", argv[0], "long", more, (char *)NULL) == -1 && errno == E2BIG);
    text[900] = 0;
    many[0] = argv[0];
    for (int i = 1; i <= 2000; i++) many[i] = text;
    many[2001] = NULL;
    pid = fork();
    CHECK(pid >= 0);
    if (!pid) { execv("/proc/self/exe", many); _exit(63); }
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 62);

    puts("PASS linux main stack");
    return 0;
}
