#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
#include <signal.h>
#include <dlfcn.h>
#include <mach/mach.h>
#include <sys/mman.h>
#include <sys/event.h>
/* A child must not inherit locks of threads that it does not have. Here they
 * run new code all the time, which the translator for ARM64 has to translate. */
#define F(n) __attribute__((noinline)) static double f##n(double x) { for (int i = 0; i < 3; i++) x = x * n + i; return x; }
#define T(n) F(n##0) F(n##1) F(n##2) F(n##3) F(n##4) F(n##5) F(n##6) F(n##7) F(n##8) F(n##9)
T(1) T(2) T(3) T(4) T(5) T(6) T(7) T(8) T(9)
#define G(n) x = f##n(x);
#define U(n) G(n##0) G(n##1) G(n##2) G(n##3) G(n##4) G(n##5) G(n##6) G(n##7) G(n##8) G(n##9)
static double all(double x) { U(1) U(2) U(3) U(4) U(5) U(6) U(7) U(8) U(9) return x; }
static void *once(void *p) { volatile double d = all(1); (void)d; return p; }
static void *work(void *p) { for (int i = 0; i < 60; i++) { pthread_t t; pthread_create(&t, 0, once, 0); pthread_join(t, 0); } return p; }
/* Children that end while the next one starts: the handler must not wait for that fork. */
#define MANY 300
static _Atomic int ended; /* handlers may run on two threads at once */
static void child_ended(int n) { int e = errno, s; (void)n; while (waitpid(-1, &s, WNOHANG) > 0) ended++; errno = e; }
static int storm(void) {
  struct sigaction a = {0}; a.sa_handler = child_ended; a.sa_flags = SA_RESTART; sigaction(SIGCHLD, &a, 0); alarm(40);
  for (int i = 0; i < MANY; i++) { while (i - ended > 8) usleep(200); /* never more than a few at once */ pid_t c = fork(); if (!c) _exit(0); if (c < 0) { printf("FAIL fork %d: errno %d\n", i, errno); return 0; } }
  for (int i = 0; i < 2000 && ended < MANY; i++) usleep(5000);
  signal(SIGCHLD, SIG_DFL); alarm(0); if (ended != MANY) printf("FAIL %d of %d ended\n", ended, MANY); return ended == MANY;
}
/* What children do before they start a program, while threads of the parent do the same. */
static _Atomic int over;
static int descriptors(void) { int d = dup(0), q = kqueue(); return d >= 0 && q >= 0 && !close(d) && !close(q); }
static int memory(void) { void *p = mmap(0, 1 << 16, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0); return p != MAP_FAILED && !mprotect(p, 1 << 16, PROT_READ) && !munmap(p, 1 << 16); }
static int names(void) { return dlsym(RTLD_DEFAULT, "getpid") && !dlsym(RTLD_DEFAULT, "there is no such name"); }
static int ports(void) { mach_port_t p = 0; return !mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &p) && !mach_port_mod_refs(mach_task_self(), p, MACH_PORT_RIGHT_RECEIVE, -1); }
static int keys(void) { pthread_key_t k; return !pthread_key_create(&k, 0) && !pthread_key_delete(k); }
static int (*const does[])(void) = {descriptors, memory, names, ports, keys};
static const char *const called[] = {"descriptors", "memory", "names", "ports", "keys"};
static void *busy(void *p) { while (!over) does[(size_t)p](); return 0; }
static int same_work(size_t what) {
  over = 0; pthread_t t[4]; for (int i = 0; i < 4; i++) pthread_create(t + i, 0, busy, (void *)what);
  int good = 0; for (int i = 0; i < 100; i++) { pid_t c = fork(); if (!c) { alarm(5); _exit(does[what]() ? 7 : 1); } int s = 0; waitpid(c, &s, 0); if (s == 7 << 8) good++; else { printf("FAIL child %d of %s: status %x\n", i, called[what], s); break; } }
  over = 1; for (int i = 0; i < 4; i++) pthread_join(t[i], 0); return good == 100;
}
int main(void) { pthread_t t[6]; for (int i = 0; i < 6; i++) pthread_create(t + i, 0, work, 0); int good = 0;
  for (int i = 0; i < 100; i++) { pid_t c = fork(); if (!c) { alarm(5); volatile double d = all(2); (void)d; _exit(7); } int s; waitpid(c, &s, 0); good += WIFEXITED(s) && WEXITSTATUS(s) == 7; if (s != 7 << 8) printf("FAIL child %d: status %x\n", i, s); }
  for (int i = 0; i < 6; i++) pthread_join(t[i], 0); good += storm(); for (size_t i = 0; i < 5; i++) good += same_work(i); printf("fork: %d checks, %d failures\n", 106, 106 - good); return good != 106; }
