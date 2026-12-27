/* Memory and semaphores that programs share, waiting for a child by its
 * state, patterns of file names and the page that describes the processor. */
#include <errno.h>
#include <pthread.h>
#include <sys/socket.h>
#include <dirent.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <sys/event.h>
#include <sys/stat.h>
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

// What happens to an open file or folder arrives in the event queue.
static void watched(void) {
    char folder[] = "/tmp/mxe-watch-XXXXXX", file[64], other[64]; CHECK(mkdtemp(folder) != 0);
    snprintf(file, sizeof file, "%s/a", folder); snprintf(other, sizeof other, "%s/b", folder);
    int q = kqueue(), d = open(folder, O_RDONLY), f = open(file, O_CREAT | O_RDWR, 0600); CHECK(q >= 0 && d >= 0 && f >= 0);
    unsigned all = NOTE_DELETE | NOTE_WRITE | NOTE_EXTEND | NOTE_ATTRIB | NOTE_RENAME; struct timespec none = {0, 0}, second = {1, 0};
    struct kevent k[2], e[2]; EV_SET(&k[0], f, EVFILT_VNODE, EV_ADD | EV_CLEAR, all, 0, (void *)1); EV_SET(&k[1], d, EVFILT_VNODE, EV_ADD | EV_CLEAR, all, 0, (void *)2);
    CHECK(kevent(q, k, 2, 0, 0, 0) == 0); CHECK(kevent(q, 0, 0, e, 2, &none) == 0);
    CHECK(write(f, "x", 1) == 1); CHECK(kevent(q, 0, 0, e, 2, &second) == 1 && e[0].udata == (void *)1 && e[0].filter == EVFILT_VNODE && e[0].fflags & NOTE_WRITE);
    CHECK(kevent(q, 0, 0, e, 2, &none) == 0);
    CHECK(rename(file, other) == 0); unsigned seen[3] = {0}; for (int n; (n = kevent(q, 0, 0, e, 2, &(struct timespec){0, 200000000})) > 0;) while (n--) seen[(size_t)e[n].udata] |= e[n].fflags;
    CHECK(seen[1] & NOTE_RENAME); CHECK(seen[2] & NOTE_WRITE);
    CHECK(unlink(other) == 0); seen[1] = seen[2] = 0; for (int n; (n = kevent(q, 0, 0, e, 2, &(struct timespec){0, 200000000})) > 0;) while (n--) seen[(size_t)e[n].udata] |= e[n].fflags;
    CHECK(seen[1] & NOTE_DELETE); CHECK(seen[2] & NOTE_WRITE);
    k[0].flags = EV_DELETE; CHECK(kevent(q, k, 1, 0, 0, 0) == 0); close(f); close(d); close(q); rmdir(folder);
}

// Accents: one name in two spellings, for old and new files.
static void accents(void) {
    static const char *const forms[][2] = {{"B\u00e4r", "Ba\u0308r"}, {"\u1ec7", "e\u0323\u0302"}, {"\ud55c\uae00", "\u1112\u1161\u11ab\u1100\u1173\u11af"}, {"\u304c", "\u304b\u3099"}};
    char folder[] = "/tmp/mxe-names-XXXXXX", a[200], b[200]; struct stat s; CHECK(mkdtemp(folder) != 0);
    for (int i = 0; i < 4; i++) {
        snprintf(a, sizeof a, "%s/%s", folder, forms[i][0]); snprintf(b, sizeof b, "%s/%s", folder, forms[i][1]);
        CHECK(mkdir(b, 0700) == 0 && stat(a, &s) == 0 && mkdir(a, 0700) == -1);
        DIR *d = opendir(folder); int found = 0; for (struct dirent *e; (e = readdir(d));) found |= !strcmp(e->d_name, forms[i][0]); closedir(d); CHECK(found);
        strcat(a, "/x"); strcat(b, "/y"); int f = open(b, O_CREAT | O_RDWR, 0600); CHECK(f >= 0); close(f); CHECK(rename(b, a) == 0); b[strlen(b) - 1] = 'x'; CHECK(access(b, F_OK) == 0 && unlink(b) == 0);
        b[strlen(b) - 2] = 0; CHECK(chdir(b) == 0 && chdir("/") == 0 && rmdir(b) == 0 && stat(a, &s) == -1);
    }
    CHECK(rmdir(folder) == 0);
}

// Both directions of a socket become ready at once, but the caller has room for one event. The other must not be lost.
static void edges(void) {
    int s[2], q = kqueue(); struct timespec none = {0, 0}, some = {0, 300000000}; struct kevent k[2], e[2]; char c[8]; CHECK(socketpair(AF_UNIX, SOCK_STREAM, 0, s) == 0 && write(s[1], "abc", 3) == 3);
    EV_SET(&k[0], s[0], EVFILT_READ, EV_ADD | EV_CLEAR, 0, 0, 0); EV_SET(&k[1], s[0], EVFILT_WRITE, EV_ADD | EV_CLEAR, 0, 0, 0); CHECK(kevent(q, k, 2, 0, 0, 0) == 0);
    int seen = 0; for (int i = 0; i < 2; i++) if (kevent(q, 0, 0, e, 1, &some) == 1) seen |= e[0].filter == EVFILT_READ ? 1 : 2; CHECK(seen == 3); CHECK(kevent(q, 0, 0, e, 1, &none) == 0);
    // Only the reader wants each change once, the writer is told as long as there is room.
    k[1].flags = EV_ADD; CHECK(kevent(q, k, 2, 0, 0, 0) == 0); CHECK(kevent(q, 0, 0, e, 2, &some) == 2);
    for (int i = 0; i < 3; i++) CHECK(kevent(q, 0, 0, e, 2, &some) == 1 && e[0].filter == EVFILT_WRITE);
    CHECK(write(s[1], "d", 1) == 1); seen = 0; for (int i = 0; i < 4; i++) if (kevent(q, 0, 0, e, 1, &some) == 1) seen |= e[0].filter == EVFILT_READ ? 1 : 2; CHECK(seen == 3);
    CHECK(write(s[1], "e", 1) == 1); int n = kevent(q, 0, 0, e, 2, &some); CHECK(n == 2 && e[0].filter != e[1].filter);
    // What waits for its turn goes with its watch.
    k[0].flags = k[1].flags = EV_DELETE; CHECK(kevent(q, k, 2, 0, 0, 0) == 0 && kevent(q, 0, 0, e, 2, &none) == 0); CHECK(read(s[0], c, 8) == 5); close(s[0]); close(s[1]); close(q);
}
// How programs wait for a number in memory since macOS 14.4.
extern int os_sync_wait_on_address(void *, uint64_t, size_t, uint32_t), os_sync_wait_on_address_with_timeout(void *, uint64_t, size_t, uint32_t, uint32_t, uint64_t), os_sync_wake_by_address_any(void *, size_t, uint32_t), os_sync_wake_by_address_all(void *, size_t, uint32_t);
static _Atomic uint64_t word8 = 1; static _Atomic uint32_t word4 = 1;
static void *waits(void *wide) { if (wide) while (word8 == 1) os_sync_wait_on_address((void *)&word8, 1, 8, 0); else while (word4 == 1) os_sync_wait_on_address((void *)&word4, 1, 4, 0); return wide; }
static void addresses(void) {
    /* macOS has no such folder. Programs look there first and would find MXE. */
    char self[1024]; CHECK(readlink("/proc/self/exe", self, sizeof self) == -1 && errno == ENOENT); CHECK(access("/proc", 0) == -1 && access("/processes", 0) == -1 && mkdir("/proc/x", 0700) == -1);
    CHECK(os_sync_wait_on_address((void *)&word4, 2, 4, 0) >= 0); CHECK(os_sync_wait_on_address((void *)&word4, 1, 3, 0) == -1 && errno == EINVAL);
    CHECK(os_sync_wait_on_address_with_timeout((void *)&word4, 1, 4, 0, 32, 30000000) == -1 && errno == ETIMEDOUT); CHECK(os_sync_wait_on_address_with_timeout((void *)&word8, 1, 8, 1, 32, 30000000) == -1 && errno == ETIMEDOUT);
    CHECK(os_sync_wake_by_address_any((void *)&word4, 4, 0) == -1 && errno == ENOENT);
    for (int wide = 0; wide < 2; wide++) { pthread_t t; pthread_create(&t, 0, waits, (void *)(long)wide); usleep(20000); if (wide) { word8 = 1ull << 32 | 1; os_sync_wake_by_address_all((void *)&word8, 8, 0); } else { word4 = 2; os_sync_wake_by_address_any((void *)&word4, 4, 0); } void *r; CHECK(!pthread_join(t, &r) && r == (void *)(long)wide); }
    extern void *sbrk(int); char *at = sbrk(4096); CHECK(at != (char *)-1 && sbrk(0) == at + 4096); at[0] = at[4095] = 1; CHECK(sbrk(5 << 20) == (void *)-1 && errno == ENOMEM && sbrk(-4096) == at + 4096 && sbrk(0) == at);
}
int main(void) {
    accents();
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
    watched(); edges(); addresses();
    printf("share: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
