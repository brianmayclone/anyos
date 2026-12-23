/* Memory and semaphores that programs share, waiting for a child by its
 * state, patterns of file names and the page that describes the processor. */
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

// As on macOS, declared here because the headers of MXE do not have them yet.
struct info { int signal, error, code, pid; unsigned user; int status; char rest[80]; };
struct operation { unsigned short index; short change, flags; };
struct segment { char owner[24]; size_t size; char rest[128]; };
int waitid(int, unsigned, struct info *, int);
int shmget(int, size_t, int); void *shmat(int, const void *, int); int shmdt(const void *); int shmctl(int, int, struct segment *);
int semget(int, int, int); int semop(int, struct operation *, size_t); int semctl(int, int, int, ...);
int fnmatch(const char *, const char *, int);
int proc_name(int, void *, unsigned);

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
enum { CREATE = 01000, GET = 5, SET = 8, REMOVE = 0, STAT = 2 };

int main(void) {
    int m = shmget(0, 8192, CREATE | 0600), s = semget(0, 1, CREATE | 0600);
    CHECK(m >= 0); CHECK(s >= 0);
    volatile int *shared = shmat(m, 0, 0);
    CHECK((intptr_t)shared != -1);
    struct segment about; memset(&about, 0, sizeof about);
    CHECK(shmctl(m, STAT, &about) == 0 && about.size == 8192);
    CHECK(semctl(s, 0, SET, 0) == 0 && semctl(s, 0, GET) == 0);
    pid_t child = fork();
    if (!child) { shared[1] = 4711; struct operation up = { 0, 1, 0 }; semop(s, &up, 1); _exit(7); }
    struct operation down = { 0, -1, 0 };
    CHECK(semop(s, &down, 1) == 0 && shared[1] == 4711);
    struct info i; memset(&i, 0, sizeof i);
    CHECK(waitid(1, child, &i, 4) == 0);
    CHECK(i.pid == child && i.code == 1 && i.status == 7 && i.signal == SIGCHLD);
    CHECK(shmdt((void *)shared) == 0 && shmctl(m, REMOVE, 0) == 0 && semctl(s, 0, REMOVE) == 0);
    // 2 = a slash is matched only by a slash, 1 = no escapes
    CHECK(fnmatch("*.c", "a/b.c", 0) == 0); CHECK(fnmatch("*.c", "a/b.c", 2) == 1); CHECK(fnmatch("\\a", "a", 0) == 0); CHECK(fnmatch("\\a", "a", 1) == 1);
    char name[64] = ""; CHECK(proc_name(getpid(), name, sizeof name) > 0 && name[0]);
#ifdef __x86_64__
    const char *page = (const char *)0x7fffffe00000; uint64_t can = *(uint64_t *)(page + 16);
    CHECK(!strcmp(page, "commpage 64-bit")); CHECK((can & 0x207) == 0x207); CHECK((uint8_t)page[0x36] == (can >> 16 & 255) && page[0x36]);
#endif
    printf("share: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
