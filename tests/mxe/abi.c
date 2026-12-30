/* Checks every place where macOS and Linux disagree about constants or
 * structures. Prints one line per group. */
#include "abi.h"

static int failures, checks;
static void check(int ok, const char *what, int line) {
  checks++;
  if (!ok) { failures++; printf("FAIL line %d: %s (errno %d)\n", line, what, errno); }
}
#define CHECK(x) check(!!(x), #x, __LINE__)
static char dir[] = "/tmp/mxe-abi-XXXXXX";
static char path_buffer[256];
static const char *in_dir(const char *name) { snprintf(path_buffer, 256, "%s/%s", dir, name); return path_buffer; }

static void files(void) {
  CHECK(mkdtemp(dir));
  CHECK(open(in_dir("none"), 0) == -1 && errno == 2);
  int fd = open(in_dir("file"), 0x2 | 0x200 | 0x800, 0640); /* RDWR CREAT EXCL */
  CHECK(fd >= 0);
  CHECK(open(in_dir("file"), 0x1 | 0x200 | 0x800, 0640) == -1 && errno == 17);
  CHECK(write(fd, "hello", 5) == 5);
  struct stat s, t;
  memset(&s, 0xaa, sizeof s);
  CHECK(fstat(fd, &s) == 0 && s.st_size == 5 && (s.st_mode & 0170000) == 0100000 && s.st_nlink == 1);
  CHECK(s.st_flags == 0 && s.st_blksize >= 512);
  struct timespec times[2] = {{1000000000, 0}, {1100000000, 0}};
  CHECK(utimensat(-2, in_dir("file"), times, 0) == 0);
  CHECK(stat(in_dir("file"), &t) == 0 && t.st_ino == s.st_ino && t.st_mtim.tv_sec == 1100000000);
  CHECK(fcntl(fd, 3) == 2);                         /* F_GETFL */
  CHECK(fcntl(fd, 4, 0x8 | 0x4) == 0);              /* F_SETFL APPEND NONBLOCK */
  CHECK((fcntl(fd, 3) & 0xc) == 0xc);
  char full[1024], name[1024];
  CHECK(fcntl(fd, 50, full) == 0);                  /* F_GETPATH */
  CHECK(realpath(in_dir("file"), name) && !strcmp(full, name));
  int copy = fcntl(fd, 67, 40);                     /* F_DUPFD_CLOEXEC */
  CHECK(copy >= 40 && fcntl(copy, 1) == 1);
  struct { off_t start, len; pid_t pid; short type, whence; } lock = {0, 0, 0, 3, 0};
  CHECK(fcntl(fd, 8, &lock) == 0);                  /* F_SETLK, write lock */
  if (!fork()) { lock.type = 3; _exit(fcntl(fd, 7, &lock) == 0 && lock.type == 3 && lock.pid > 0 ? 7 : 1); }
  int status; CHECK(waitpid(-1, &status, 0) > 0 && status == 7 << 8);
  close(copy); close(fd);
  CHECK(symlink("file", in_dir("link")) == 0);
  CHECK(lstat(in_dir("link"), &t) == 0 && (t.st_mode & 0170000) == 0120000);
  CHECK(open(in_dir("link"), 0x100) == -1 && errno == 62); /* NOFOLLOW, ELOOP */
  { int link(const char *, const char *); char *strdup(const char *), *from = strdup(in_dir("link")); CHECK(link(from, in_dir("second")) == 0 && lstat(in_dir("second"), &t) == 0 && (t.st_mode & 0170000) == 0100000 && unlink(in_dir("second")) == 0); }
  CHECK(open(in_dir("file"), 0x100000) == -1 && errno == 20);
  CHECK(mkdir(in_dir("sub"), 0755) == 0);
  void *d = opendir(dir); int seen = 0; struct dirent *e;
  while ((e = readdir(d))) {
    CHECK(strlen(e->d_name) == e->d_namlen);
    if (!strcmp(e->d_name, "file")) seen |= e->d_type == 8 ? 1 : 0;
    if (!strcmp(e->d_name, "sub")) seen |= e->d_type == 4 ? 2 : 0;
    if (!strcmp(e->d_name, "link")) seen |= e->d_type == 10 ? 4 : 0;
  }
  CHECK(seen == 7 && closedir(d) == 0);
  CHECK(rmdir(dir) == -1 && errno == 66);           /* ENOTEMPTY */
  unlink(in_dir("link")); unlink(in_dir("file")); rmdir(in_dir("sub"));
  CHECK(rmdir(dir) == 0);
  CHECK(strcmp(strerror(35), strerror(2)) && strerror(35)[0] == 'R'); /* EAGAIN */
  puts("files");
}

static void memory(void) {
  char *p = mmap(0, 8192, 3, 0x1002, -1, 0);        /* ANON PRIVATE */
  CHECK(p != (char *)-1 && p[8191] == 0);
  p[0] = 1; CHECK(mprotect(p, 4096, 1) == 0 && p[0] == 1 && munmap(p, 8192) == 0);
  CHECK(mmap(0, 4096, 3, 0x1002, 0x64 << 24, 0) != (void *)-1); /* tagged */
  void *a; CHECK(posix_memalign(&a, 256, 100) == 0 && (uintptr_t)a % 256 == 0 && malloc_size(a) >= 100); free(a);
  char out[37]; memset_pattern16(out, "0123456789abcdef", 37); CHECK(!memcmp(out + 32, "01234", 5));
  CHECK(sysconf(29) == 4096 && sysconf(58) >= 1);
  int cpus = 0; size_t n = 4; CHECK(sysctlbyname("hw.ncpu", &cpus, &n, 0, 0) == 0 && n == 4 && cpus == sysconf(58));
  { int virtual = -1; n = 4; CHECK(sysctlbyname("kern.hv_vmm_present", &virtual, &n, 0, 0) == 0 && n == 4 && (virtual == 0 || virtual == 1)); n = 4; }
  CHECK(sysctlbyname("no.such", 0, &n, 0, 0) == -1 && errno == 2);
  { int own[4] = {1, 14, 1, getpid()}; _Alignas(8) char info[700]; n = sizeof info; CHECK(sysctl(own, 4, info, &n, 0, 0) == 0 && n == 648 && *(int *)(info + 40) == getpid() && *(int *)(info + 560) == getppid() && !(*(int *)(info + 32) & 0x800)); }
  { int number[2]; size_t two = 2; CHECK(sysctlnametomib("kern.ostype", number, &two) == 0 && two == 2 && number[0] == 1 && number[1] == 1); CHECK(sysctlnametomib("no.such", number, &two) == -1); }
  CHECK(sys_nerr == 107 && !strcmp(sys_errlist[2], strerror(2)) && strcmp(sys_errlist[35], sys_errlist[11]));
  puts("memory");
}

static int by_context(void *base, const void *a, const void *b) { int s = *(int *)base; return s * (*(int *)a - *(int *)b); }
static int formatted(char *out, const char *f, ...) { va_list l; va_start(l, f); int n = vsnprintf(out, 200, f, l); va_end(l); return n; }
static void text(void) {
  char out[200];
  formatted(out, "%d %s %.2f %lld %c %Lg %#x", -1, "abc", 2.5, 1LL << 40, 'z', 1.5L, 255);
  CHECK(!strcmp(out, "-1 abc 2.50 1099511627776 z 1.5 0xff"));
  errno = 0; CHECK(strtol("99999999999999999999", 0, 10) == 0x7fffffffffffffff && errno == 34);
  errno = 0; CHECK(strtol("12", 0, 10) == 12 && errno == 0);
  CHECK(strtod("1e3", 0) == 1000);
  int v[] = {3, 1, 2}, sign = -1; qsort_r(v, 3, 4, &sign, by_context); CHECK(v[0] == 3 && v[1] == 2 && v[2] == 1);
  CHECK(_DefaultRuneLocale.types['a'] & 0x1000 && _DefaultRuneLocale.types['7'] & 0x400);
  CHECK((_DefaultRuneLocale.types['f'] & 0xf) == 15 && _DefaultRuneLocale.upper['q'] == 'Q');
  CHECK(setlocale(0, 0) != 0);
  puts("text");
}

static _Thread_local int local_value = 41;
static _Thread_local char local_zero[100];
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER, recursive = PTHREAD_RECURSIVE_MUTEX_INITIALIZER;
static pthread_cond_t cond = PTHREAD_COND_INITIALIZER;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static uint32_t unfair; static int turn, once_count, destroyed; static long total;
static pthread_key_t key;
static void count_once(void) { once_count++; }
static void destroy(void *p) { destroyed += (int)(long)p; }
static void *worker(void *arg) {
  uint64_t self; __asm("movq %%gs:0, %0" : "=r"(self));
  CHECK(self == (uint64_t)pthread_self() && !pthread_main_np());
  CHECK(local_value == 41 && local_zero[99] == 0);
  local_value += (int)(long)arg; local_zero[99] = 1;
  pthread_once(&once, count_once); pthread_setspecific(key, (void *)1);
  for (int i = 0; i < 20000; i++) {
    pthread_mutex_lock(&mutex); total++; pthread_mutex_unlock(&mutex);
    os_unfair_lock_lock(&unfair); total += 0; os_unfair_lock_unlock(&unfair);
  }
  pthread_mutex_lock(&mutex);
  while (turn != (int)(long)arg) pthread_cond_wait(&cond, &mutex);
  turn++; pthread_cond_broadcast(&cond); pthread_mutex_unlock(&mutex);
  return (void *)(long)local_value;
}
static void check_usrstack(void *top) {
  int mib[] = {1, 59};
  uint64_t value = 0;
  size_t n = 0;
  CHECK(sysctl(mib, 2, 0, &n, 0, 0) == 0 && n == sizeof value);
  n = sizeof value;
  CHECK(sysctl(mib, 2, &value, &n, 0, 0) == 0 && n == sizeof value && value == (uintptr_t)top);
  n = 0;
  CHECK(sysctlbyname("kern.usrstack64", 0, &n, 0, 0) == 0 && n == sizeof value);
  n = sizeof value;
  value = 0;
  CHECK(sysctlbyname("kern.usrstack64", &value, &n, 0, 0) == 0 && n == sizeof value && value == (uintptr_t)top);
}
struct wait_arg { void *semaphore, *main_top; };
static void *waiter(void *arg) {
  struct wait_arg *a = arg;
  CHECK(!pthread_main_np() && pthread_get_stackaddr_np(pthread_self()) != a->main_top);
  check_usrstack(a->main_top);
  return (void *)dispatch_semaphore_wait(a->semaphore, ~0ull);
}
static void threads(void) {
  pthread_t t[8]; void *r; pthread_attr_t attr;
  CHECK(pthread_main_np() && pthread_key_create(&key, destroy) == 0);
  pthread_attr_init(&attr); CHECK(pthread_attr_setstacksize(&attr, 1 << 20) == 0);
  for (long i = 0; i < 8; i++) CHECK(pthread_create(&t[i], &attr, worker, (void *)i) == 0);
  for (long i = 0; i < 8; i++) CHECK(pthread_join(t[i], &r) == 0 && r == (void *)(41 + i));
  CHECK(total == 160000 && once_count == 1 && destroyed == 8 && local_value == 41 && turn == 8);
  CHECK(pthread_mutex_lock(&recursive) == 0 && pthread_mutex_lock(&recursive) == 0);
  CHECK(pthread_mutex_unlock(&recursive) == 0 && pthread_mutex_unlock(&recursive) == 0);
  pthread_mutexattr_t ma; pthread_mutex_t m; pthread_mutexattr_init(&ma); pthread_mutexattr_settype(&ma, 1);
  CHECK(pthread_mutex_init(&m, &ma) == 0 && pthread_mutex_lock(&m) == 0 && pthread_mutex_lock(&m) == 11);
  struct timespec wait = {0, 20000000};
  CHECK(pthread_cond_timedwait_relative_np(&cond, &m, &wait) == 60);
  CHECK(pthread_mutex_trylock(&mutex) == 0); pthread_mutex_unlock(&mutex);
  pthread_rwlock_t rw; pthread_rwlock_init(&rw, 0);
  CHECK(pthread_rwlock_wrlock(&rw) == 0 && pthread_rwlock_tryrdlock(&rw) == 16 && pthread_rwlock_unlock(&rw) == 0);
  char *top = pthread_get_stackaddr_np(pthread_self()), here;
  CHECK(&here < top && top - &here < (long)pthread_get_stacksize_np(pthread_self()));
  int mib[2]; size_t count = 2;
  CHECK(sysctlnametomib("kern.usrstack64", mib, &count) == 0 && count == 2 && mib[0] == 1 && mib[1] == 59);
  check_usrstack(top);
  void *s = dispatch_semaphore_create(0);
  CHECK(dispatch_semaphore_wait(s, dispatch_time(0, 10000000)) != 0);
  struct wait_arg arg = {s, top};
  pthread_create(&t[0], 0, waiter, &arg); dispatch_semaphore_signal(s); CHECK(pthread_join(t[0], &r) == 0 && r == 0);
  puts("threads");
}

static volatile int got, got_code; static volatile uint64_t got_address;
static void on_signal(int n, struct siginfo *i, void *c) { got = n; got_code = i->si_pid; }
static void on_fault(int n, struct siginfo *i, void *c) {
  struct ucontext *u = c; got = n; got_address = (uint64_t)i->si_addr;
  CHECK(u->mc->faultvaddr == got_address && u->mc->ss.rcx == 0x1234);
  u->mc->ss.rax = 99; u->mc->ss.rip += 3;           /* skip the load */
}
static void signals(void) {
  struct sigaction a = {on_signal, 0, 0x40}, old;
  CHECK(sigaction(30, &a, 0) == 0 && kill(getpid(), 30) == 0 && got == 30 && got_code == getpid()); /* USR1 */
  CHECK(sigaction(20, &a, &old) == 0 && old.handler == 0);
  if (!fork()) _exit(0);
  int status; while (waitpid(-1, &status, 0) < 0) CHECK(errno == 4);
  CHECK(got == 20);                                  /* SIGCHLD */
  uint32_t block = 1u << 30, previous; CHECK(sigaction(31, &a, 0) == 0);
  CHECK(sigprocmask(1, &block, &previous) == 0 && raise(31) == 0 && got == 20);
  CHECK(sigprocmask(3, &previous, 0) == 0 && got == 31);
  a.handler = on_fault; CHECK(sigaction(11, &a, 0) == 0);
  uint64_t value = 0;
  __asm volatile("movq $0x1234, %%rcx; movq (%1), %%rax; movq %%rax, %0" : "=r"(value) : "r"(0x10L) : "rax", "rcx", "memory");
  CHECK(got == 11 && got_address == 0x10 && value == 99);
  if (!fork()) { a.handler = 0; sigaction(10, &a, 0); raise(10); _exit(1); }
  while (waitpid(-1, &status, 0) < 0) {}
  CHECK((status & 0x7f) == 10);                      /* killed by SIGBUS */
  a.handler = 0; sigaction(20, &a, 0); sigaction(11, &a, 0);
  int jump[48]; volatile int round = 0;
  int r = setjmp(jump); if (!r) { round = 1; longjmp(jump, 5); } CHECK(r == 5 && round == 1);
  puts("signals");
}

static void events(void) {
  int q = kqueue(), p[2]; CHECK(q >= 0 && pipe(p) == 0);
  struct kevent e[4], c = {p[0], -1, 1, 0, 0, (void *)7}; struct timespec none = {0, 0}, second = {1, 0};
  CHECK(kevent(q, &c, 1, 0, 0, 0) == 0 && kevent(q, 0, 0, e, 4, &none) == 0);
  write(p[1], "abc", 3);
  CHECK(kevent(q, 0, 0, e, 4, &second) == 1 && e[0].filter == -1 && e[0].data == 3 && e[0].udata == (void *)7);
  close(p[1]); CHECK(kevent(q, 0, 0, e, 4, &second) == 1 && e[0].flags & 0x8000);
  c.flags = 2; CHECK(kevent(q, &c, 1, 0, 0, 0) == 0 && kevent(q, &c, 1, 0, 0, 0) == -1 && errno == 2);
  struct kevent timer = {1, -7, 1 | 0x10, 0, 20, 0}; uint64_t before = mach_absolute_time();
  CHECK(kevent(q, &timer, 1, e, 4, &second) == 1 && e[0].filter == -7 && e[0].data == 1);
  CHECK(mach_absolute_time() - before >= 19000000);
  struct kevent user = {9, -10, 1 | 0x20, 0, 0, 0}, fire = {9, -10, 0, 0x01000000, 0, 0};
  CHECK(kevent(q, &user, 1, e, 4, &none) == 0 && kevent(q, &fire, 1, 0, 0, 0) == 0);
  CHECK(kevent(q, 0, 0, e, 4, &second) == 1 && e[0].ident == 9 && kevent(q, 0, 0, e, 4, &none) == 0);
  pid_t child = fork(); if (!child) { nanosleep(&(struct timespec){0, 20000000}, 0); _exit(0); }
  struct kevent proc = {child, -5, 1, 0x80000000, 0, 0};
  CHECK(kevent(q, &proc, 1, e, 4, &second) == 1 && e[0].ident == (uint64_t)child && e[0].fflags == 0x80000000);
  waitpid(child, 0, 0); close(p[0]);
  // A copy of the descriptor is the same queue, and it stays when the first one is closed.
  int copy = fcntl(q, 67, 0), third = dup(q); CHECK(copy >= 0 && third >= 0);
  struct kevent both = {10, -10, 1 | 0x20 | 0x40, 0, 0, 0}, now = {10, -10, 0, 0x01000000, 0, 0};
  CHECK(kevent(copy, &both, 1, e, 4, &none) == 1 && e[0].flags & 0x4000 && e[0].data == 0);
  CHECK(kevent(third, &now, 1, 0, 0, 0) == 0 && close(q) == 0 && kevent(copy, 0, 0, e, 4, &second) == 1 && e[0].ident == 10);
  close(copy); close(third);
  puts("events");
}

static void network(void) {
  struct sockaddr_in a = {16, 2, 0, 0x0100007f}, b; socklen_t n = sizeof b; int one = 1;
  int s = socket(2, 1, 0); CHECK(setsockopt(s, 0xffff, 4, &one, 4) == 0 && bind(s, &a, 16) == 0 && listen(s, 5) == 0);
  CHECK(getsockname(s, &b, &n) == 0 && n == 16 && b.sin_len == 16 && b.sin_family == 2 && b.sin_port);
  int c = socket(2, 1, 0); CHECK(connect(c, &b, 16) == 0); n = sizeof a; int d = accept(s, &a, &n);
  CHECK(d >= 0 && a.sin_family == 2 && a.sin_addr == 0x0100007f);
  struct timeval limit = {0, 20000}; limit = (struct timeval){0, 20000}; ((int *)&limit)[3] = 0x7777;
  CHECK(setsockopt(d, 0xffff, 0x1006, &limit, sizeof limit) == 0); char byte;
  CHECK(read(d, &byte, 1) == -1 && errno == 35);     /* EAGAIN */
  close(d); close(c); close(s);
  c = socket(2, 1, 0); CHECK(connect(c, &b, 16) == -1 && errno == 61); close(c); /* ECONNREFUSED */
  struct sockaddr_in6 six = {28, 30}; six.addr[15] = 1;
  s = socket(30, 2, 0); if (s >= 0 && bind(s, &six, 28) == 0) { n = 28; CHECK(getsockname(s, &six, &n) == 0 && six.sin6_family == 30 && six.sin6_len == 28); } close(s);
  struct addrinfo hint = {4, 0, 1}, *list; CHECK(getaddrinfo("127.0.0.1", "80", &hint, &list) == 0);
  CHECK(list->family == 2 && ((struct sockaddr_in *)list->addr)->sin_port == 0x5000 && list->addrlen == 16); freeaddrinfo(list);
  CHECK(getaddrinfo("not a number", 0, &hint, &list) == 8);
  /* Pass a descriptor. */
  int pair[2], p[2]; CHECK(socketpair(1, 1, 0, pair) == 0 && pipe(p) == 0);
  struct { socklen_t len; int level, type, fd; } control = {16, 0xffff, 1, p[1]};
  struct iovec v = {&byte, 1}; struct msghdr m = {0, 0, &v, 1, &control, 16, 0};
  CHECK(sendmsg(pair[0], &m, 0) == 1); memset(&control, 0, 16);
  CHECK(recvmsg(pair[1], &m, 0) == 1 && m.controllen == 16 && control.len == 16 && control.level == 0xffff && control.type == 1);
  CHECK(control.fd != p[1] && write(control.fd, "x", 1) == 1 && read(p[0], &byte, 1) == 1 && byte == 'x');
  struct timeval zero = {0, 0}; uint32_t set[32] = {0}; set[p[0] / 32] |= 1u << p[0] % 32;
  CHECK(select(p[0] + 1, set, 0, 0, &zero) == 0 && set[p[0] / 32] == 0);
  puts("network");
}

static void processes(char *self) {
  int p[2]; void *actions; pid_t child; int status; char out[64] = "";
  pipe(p); posix_spawn_file_actions_init(&actions); posix_spawn_file_actions_adddup2(&actions, p[1], 1);
  char exe[1024]; uint32_t size = sizeof exe; CHECK(_NSGetExecutablePath(exe, &size) == 0);
  setenv("MXE_TEST", "inherited", 1);
  char *args[] = {"renamed", "child", 0};
  CHECK(posix_spawn(&child, exe, &actions, 0, args, environ) == 0);
  posix_spawn_file_actions_destroy(&actions); close(p[1]);
  size_t n = 0; ssize_t r; while (n < 63 && (r = read(p[0], out + n, 63 - n)) > 0) n += r;
  CHECK(waitpid(child, &status, 0) == child && status == 3 << 8);
  CHECK(!strcmp(out, "renamed inherited at exit\n"));
  CHECK(posix_spawn(&child, "/no/such/file", 0, 0, args, environ) == 2);
  int terminal = posix_openpt(2); struct termios t;
  if (terminal >= 0 && tcgetattr(terminal, &t) == 0) {
    CHECK(t.lflag & 0x100 && t.lflag & 0x8 && t.cc[8] == 3); /* ICANON ECHO VINTR */
    t.lflag &= ~0x108ul; t.cc[16] = 1; CHECK(tcsetattr(terminal, 0, &t) == 0);
    CHECK(tcgetattr(terminal, &t) == 0 && !(t.lflag & 0x108) && t.cc[16] == 1);
  }
  char side[128] = ""; int other = -1; /* TIOCPTYGRANT, TIOCPTYUNLK, TIOCPTYGNAME */
  if (terminal >= 0) CHECK(!ioctl(terminal, 0x20007454) && !ioctl(terminal, 0x20007452) && !ioctl(terminal, 0x40807453, side) && !strcmp(side, ptsname(terminal)) && (other = open(side, 2)) >= 0 && isatty(other));
  close(other);
  int (*length)(const char *) = dlsym((void *)-2, "strlen"); CHECK(length && length("four") == 4);
  CHECK(!dlsym((void *)-2, "no_such_function") && dlerror() && !dlerror());
  CHECK(!dlopen("/no/such.dylib", 1) && dlerror());
  puts("processes");
}

static int constructed; __attribute__((constructor)) static void construct(int argc, char **argv) { constructed = argc && argv[0]; }
static void at_exit(void) { printf(" at exit\n"); }
int main(int argc, char **argv, char **envp, char **apple) {
  CHECK(constructed);
  if (argc > 1 && !strcmp(argv[1], "child")) { atexit(at_exit); printf("%s %s", argv[0], getenv("MXE_TEST")); exit(3); }
  CHECK(apple[0] && !memcmp(apple[0], "executable_path=", 16));
  // The three lists lie behind each other.
  int n = 0; while (envp[n]) n++;
  CHECK(!argv[argc] && envp == argv + argc + 1 && apple == envp + n + 1 && getenv("PATH"));
  files(); memory(); text(); threads(); signals(); events(); network(); processes(argv[0]);
  printf("%d checks, %d failures\n", checks, failures);
  return failures != 0;
}
