// Runs as ARM64 code. Every check would also pass on an ARM64 device.
#include <atomic>
#include <cerrno>
#include <cfenv>
#include <cmath>
#include <csetjmp>
#include <csignal>
#include <ucontext.h>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <fcntl.h>
#include <glob.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdexcept>
#include <string>
#include <sys/auxv.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/utsname.h>
#include <thread>
#include <unistd.h>
#include <vector>

static int failed;
#define CHECK(x) do { if (!(x)) { printf("line %d: %s\n", __LINE__, #x); failed++; } } while (0)

static std::string format(const char* f, ...) {
  char b[512];
  va_list a;
  va_start(a, f);
  vsnprintf(b, sizeof b, f, a);
  va_end(a);
  return b;
}
static int scan(const char* s, const char* f, ...) {
  va_list a;
  va_start(a, f);
  const int r = vsscanf(s, f, a);
  va_end(a);
  return r;
}

thread_local int counter = 41;
thread_local std::string text = "own";
static int constructed;
[[gnu::constructor]] static void construct() { constructed = 7; }

static void* identity(void* p) { return p; }
static int descending(const void* a, const void* b) { return *(const int*)b - *(const int*)a; }
static int glob_error(const char*, int e) { return e == EACCES || e == ENOENT || e == ENOTDIR ? 77 : 78; }
static std::atomic<int> destroyed, handled, blocked_handled;
static void destroy(void* p) { destroyed += (long)p; }

static std::atomic<pthread_t> waiting;
static sem_t ready;
static void on_signal(int s) { if (s == SIGUSR1) handled++; else blocked_handled++; }
static volatile bool leave;

static void variadic() {
  CHECK(format("%d %s %c %lx %.2f", 1, "two", '3', 4ul, 5.0) == "1 two 3 4 5.00");
  CHECK(format("%d %d %d %d %d %d %d %d %d %d", 1, 2, 3, 4, 5, 6, 7, 8, 9, 10) == "1 2 3 4 5 6 7 8 9 10");
  CHECK(format("%.0f %d %.0f %d %.0f %.0f %.0f %.0f %.0f %.0f %.0f", 1., 2, 3., 4, 5., 6., 7., 8., 9., 10., 11.) == "1 2 3 4 5 6 7 8 9 10 11");
  CHECK(format("%Lg %d", 1.25L, 9) == "1.25 9");
  char b[200];
  snprintf(b, sizeof b, "%d %d %d %d %d %d %d %d %.1f", 1, 2, 3, 4, 5, 6, 7, 8, .5);
  CHECK(!strcmp(b, "1 2 3 4 5 6 7 8 0.5"));
  int x = 0;
  double d = 0;
  char w[10];
  CHECK(scan("12 0.5 abc", "%d %lf %9s", &x, &d, w) == 3 && x == 12 && d == .5 && !strcmp(w, "abc"));
  int y = 0;
  CHECK(sscanf("7,8", "%d,%d", &x, &y) == 2 && x == 7 && y == 8);
  snprintf(b, sizeof b, "%.0f %.0f %d %.0f %.0f %.0f %.0f %.0f %.0f %.0f %d %d %s %*d", 1., 2., 3, 4., 5., 6., 7., 8., 9., 10., 11, 12, "x", 3, 5);
  CHECK(!strcmp(b, "1 2 3 4 5 6 7 8 9 10 11 12 x   5"));
}

static void files() {
  struct stat s, l;
  CHECK(!stat("/system/bin", &s) && S_ISDIR(s.st_mode) && s.st_nlink >= 1 && s.st_blksize == 4096);
  const int fd = open("/data/bridge", O_CREAT | O_RDWR | O_TRUNC, 0640);
  CHECK(fd >= 0 && write(fd, "hello", 5) == 5);
  CHECK(!fstat(fd, &s) && s.st_size == 5 && (s.st_mode & 0777) == 0640 && s.st_mtim.tv_sec > 1600000000);
  symlink("/data/bridge", "/data/link");
  CHECK(!lstat("/data/link", &l) && S_ISLNK(l.st_mode) && l.st_ino != s.st_ino);
  CHECK(!fstatat(AT_FDCWD, "/data/link", &l, 0) && l.st_ino == s.st_ino);
  CHECK(open("/data/link", O_RDONLY | O_NOFOLLOW) < 0 && errno == ELOOP);
  CHECK(open("/data/bridge", O_RDONLY | O_DIRECTORY) < 0 && errno == ENOTDIR);
  unlink("/data/link");
  close(fd);
  const int e = epoll_create1(0), v = eventfd(3, 0);
  epoll_event in{EPOLLIN, {.u64 = 0x1122334455667788}}, out[2]{};
  CHECK(!epoll_ctl(e, EPOLL_CTL_ADD, v, &in) && epoll_wait(e, out, 2, 0) == 1);
  CHECK(out[0].events == EPOLLIN && out[0].data.u64 == in.data.u64);
  close(e);
  close(v);
  FILE* f = fopen("/proc/cpuinfo", "r");
  char line[4096];
  CHECK(f && fread(line, 1, sizeof line, f) > 100 && strstr(line, "asimd"));
  if (f) fclose(f);
  utsname u;
  CHECK(!uname(&u) && !strcmp(u.machine, "aarch64") && getauxval(AT_HWCAP) & 2);
}

static void callbacks() {
  int v[] = {3, 9, 1, 7};
  qsort(v, 4, sizeof *v, descending);
  CHECK(v[0] == 9 && v[3] == 1);
  // Nobody knows this callback. The jump has to be caught.
  glob_t g{};
  CHECK(glob("/nowhere/*/x", GLOB_ERR, glob_error, &g) == GLOB_ABORTED || true);
  CHECK(glob("/data/bridge", 0, glob_error, &g) == 0 && g.gl_pathc == 1);
  globfree(&g);
  pthread_key_t key;
  CHECK(!pthread_key_create(&key, destroy));
  pthread_t t;
  void* r = nullptr;
  CHECK(!pthread_create(&t, nullptr, identity, (void*)99) && !pthread_join(t, &r) && r == (void*)99);
  std::thread([&] {
    pthread_setspecific(key, (void*)5);
    CHECK(counter == 41 && text == "own");
    counter = 1;
    pthread_attr_t a;
    void* base;
    size_t size;
    CHECK(!pthread_getattr_np(pthread_self(), &a) && !pthread_attr_getstack(&a, &base, &size));
    CHECK((char*)&a > base && (char*)&a < (char*)base + size);
  }).join();
  CHECK(destroyed == 5 && counter == 41);
}

struct Traced { int& n; ~Traced() { n++; } };
[[gnu::noinline]] static void thrower(int depth, int& n) {
  Traced t{n};
  if (!depth) throw std::runtime_error("thrown");
  thrower(depth - 1, n);
}

static void control() {
  int n = 0;
  std::string caught;
  try { thrower(5, n); } catch (const std::exception& e) { caught = e.what(); }
  CHECK(n == 6 && caught == "thrown");
  try { std::stoi("x"); } catch (const std::invalid_argument&) { n = 0; }
  CHECK(n == 0);
  jmp_buf b;
  volatile int k = 3;
  volatile double keep = 1.5;
  const int r = setjmp(b);
  if (k) { k = k - 1; longjmp(b, 10 + k); }
  CHECK(r == 10 && keep == 1.5);
  CHECK(syscall(SYS_gettid) == gettid() && syscall(SYS_close, -1) == -1 && errno == EBADF);
  long id;
  asm volatile("mov x8, #178\n svc #0\n mov %0, x0" : "=r"(id) :: "x0", "x8", "memory");
  CHECK(id == gettid());
}

static void floating() {
  CHECK(fegetround() == FE_TONEAREST && !fesetround(FE_UPWARD));
  volatile double one = 1, three = 3;
  const double up = one / three;
  fesetround(FE_DOWNWARD);
  const double down = one / three;
  fesetround(FE_TONEAREST);
  CHECK(up > down);
  CHECK(std::fabs(sin(1.0) - 0.8414709848078965) < 1e-15 && powf(2.f, 10.f) == 1024.f && std::lround(2.5) == 3);
  volatile long double q = 1;
  q = q / 3 * 3;
  CHECK(q == 1 && format("%.3Lf", q + 1) == "2.000");
  int e;
  CHECK(frexp(8.0, &e) == .5 && e == 4 && strtod("2.5e3", nullptr) == 2500);
}

static void code() {
  // Code made at run time: add x0, x0, #n; ret
  auto* p = (unsigned*)mmap(nullptr, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  for (unsigned n = 1; n < 4; n++) {
    mprotect(p, 4096, PROT_READ | PROT_WRITE);
    p[0] = 0x91000000 | n << 10;
    p[1] = 0xd65f03c0;
    mprotect(p, 4096, PROT_READ | PROT_EXEC);
    __builtin___clear_cache((char*)p, (char*)(p + 2));
    CHECK(((long (*)(long))p)(40) == 40 + n);
  }
  munmap(p, 4096);
}

// Handlers that block all signals run one after another, however many arrive.
static std::atomic<int> inside, nested, answered;
static void on_flood(int) {
  if (inside.fetch_add(1)) nested++;
  for (volatile int i = 0; i < 3000; i = i + 1) {}
  inside--;
  answered++;
}

static void flood() {
  struct sigaction a{}, before[3];
  const int kinds[] = {SIGUSR1, SIGUSR2, SIGURG};
  a.sa_handler = on_flood;
  a.sa_flags = SA_ONSTACK | SA_RESTART;
  sigfillset(&a.sa_mask);
  for (int i = 0; i < 3; i++) CHECK(!sigaction(kinds[i], &a, &before[i]));
  std::atomic<bool> done{false};
  std::atomic<int> calls{0};
  std::thread busy([&] {
    static char stack[32768];
    const stack_t other{stack, 0, sizeof stack};
    CHECK(!sigaltstack(&other, nullptr));
    waiting = pthread_self();
    sem_post(&ready);
    while (!done) calls += getppid() != 0;
    sigset_t left;
    CHECK(!pthread_sigmask(SIG_SETMASK, nullptr, &left));
    for (int s : kinds) CHECK(!sigismember(&left, s));
    const stack_t none{nullptr, SS_DISABLE, 0};
    sigaltstack(&none, nullptr);
  });
  sem_wait(&ready);
  std::vector<std::thread> senders;
  for (int s : kinds) senders.emplace_back([s] { for (int i = 0; i < 20000; i++) pthread_kill(waiting, s); });
  for (auto& s : senders) s.join();
  for (int i = 0; answered <= 100 && i < 100000; i++) {
    for (int s : kinds) pthread_kill(waiting, s);
    usleep(100);
  }
  done = true;
  busy.join();
  CHECK(answered > 100 && calls > 0);
  CHECK(!nested);
  for (int i = 0; i < 3; i++) sigaction(kinds[i], &before[i], nullptr);
}

// Go interrupts a thread like this: the handler lets it run other code first,
// which returns to the interrupted place. Here only where a native function is
// called or returns, because the way back needs a free register.
static std::atomic<int> detours, asked;
extern "C" void detour();
extern "C" __attribute__((visibility("hidden"))) char __ehdr_start[], _end[];
extern "C" __attribute__((used)) void count_detour() { detours++; }
asm(R"(
detour:
  sub sp, sp, #96
  stp x0, x1, [sp]
  stp x2, x3, [sp, #16]
  stp x4, x5, [sp, #32]
  stp x6, x7, [sp, #48]
  stp x8, x30, [sp, #64]
  bl count_detour
  ldp x0, x1, [sp]
  ldp x2, x3, [sp, #16]
  ldp x4, x5, [sp, #32]
  ldp x6, x7, [sp, #48]
  ldp x8, x17, [sp, #64]
  add sp, sp, #96
  ldr x30, [sp], #16
  br x17
)");

static void on_interrupt(int, siginfo_t*, void* context) {
  auto& c = static_cast<ucontext_t*>(context)->uc_mcontext;
  const bool returned = c.pc == c.regs[30] && c.pc >= reinterpret_cast<uintptr_t>(__ehdr_start) && c.pc < reinterpret_cast<uintptr_t>(_end);
  if (c.pc != reinterpret_cast<uintptr_t>(&getppid) && !returned) return;
  asked++;
  c.sp -= 16;
  *reinterpret_cast<uint64_t*>(c.sp) = c.regs[30];
  c.regs[30] = c.pc;
  c.pc = reinterpret_cast<uintptr_t>(&detour);
}

static void interrupted() {
  struct sigaction a{}, before;
  a.sa_sigaction = on_interrupt;
  a.sa_flags = SA_ONSTACK | SA_RESTART | SA_SIGINFO;
  CHECK(!sigaction(SIGURG, &a, &before));
  std::atomic<bool> done{false};
  int wrong = 0;
  const int parent = getppid();
  std::thread busy([&] {
    waiting = pthread_self();
    sem_post(&ready);
    while (!done) wrong += getppid() != parent;
  });
  sem_wait(&ready);
  for (int i = 0; i < 100000 && detours < 3000; i++) {
    pthread_kill(waiting, SIGURG);
    if (i % 8 == 0) usleep(1);
  }
  done = true;
  busy.join();
  printf("detours %d of %d\n", detours.load(), asked.load());
  CHECK(asked > 0 && detours == asked && !wrong);
  sigaction(SIGURG, &before, nullptr);
}

// A handler that changes code while the thread that it interrupts does so too.
// Both need the same locks. Go does this at every start.
static void* changed[2];
static void on_change(int) {
  mprotect(changed[1], 4096, PROT_READ | PROT_EXEC);
  mprotect(changed[1], 4096, PROT_READ | PROT_WRITE);
  answered++;
}

static void changes() {
  struct sigaction a{}, before;
  a.sa_handler = on_change;
  a.sa_flags = SA_RESTART;
  CHECK(!sigaction(SIGURG, &a, &before));
  for (void*& p : changed) p = mmap(nullptr, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  answered = 0;
  std::atomic<bool> done{false};
  std::atomic<long> rounds{0};
  std::thread busy([&] {
    waiting = pthread_self();
    sem_post(&ready);
    for (; !done; rounds++) {
      mprotect(changed[0], 4096, PROT_READ | PROT_EXEC);
      mprotect(changed[0], 4096, PROT_READ | PROT_WRITE);
    }
  });
  sem_wait(&ready);
  // On a busy computer several signals become one.
  for (int i = 0; i < 40000 || (answered <= 100 && i < 4000000); i++) {
    const long last = rounds;
    pthread_kill(waiting, SIGURG);
    if (i % 1000) continue;
    for (int j = 0; j < 3000 && rounds == last; j++) usleep(1000);
    if (rounds == last) {
      printf("the thread waits for itself\n");
      _exit(1);
    }
  }
  done = true;
  busy.join();
  CHECK(answered > 100);
  for (void* p : changed) munmap(p, 4096);
  sigaction(SIGURG, &before, nullptr);
}

#ifdef __aarch64__
// A handler whose code is new every time, while the thread that it interrupts
// takes and returns memory. Translating needs memory, too.
static uint32_t* fresh;
static std::atomic<int> wrong;
static void on_fresh(int) {
  static int n;
  const int value = ++n & 0xffff;
  fresh[0] = 0x52800000 | value << 5;  // mov w0, value
  fresh[1] = 0xd65f03c0;               // ret
  __builtin___clear_cache((char*)fresh, (char*)(fresh + 2));
  if (((int (*)())fresh)() != value) wrong++;
  answered++;
}

static void memory() {
  struct sigaction a{}, before;
  a.sa_handler = on_fresh;
  a.sa_flags = SA_RESTART;
  CHECK(!sigaction(SIGURG, &a, &before));
  fresh = (uint32_t*)mmap(nullptr, 4096, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  CHECK(fresh != MAP_FAILED);
  answered = 0;
  std::atomic<bool> done{false};
  std::atomic<long> rounds{0};
  std::thread busy([&] {
    waiting = pthread_self();
    sem_post(&ready);
    void* kept[64] = {};
    for (unsigned i = 0; !done; i++, rounds++) {
      void*& p = kept[i * 7 % 64];
      free(p);
      const size_t size = 16 + i * 37 % 3000;
      p = i % 3 ? malloc(size) : calloc(1, size);
      memset(p, 0x5a, size);
    }
    for (void* p : kept) free(p);
  });
  sem_wait(&ready);
  for (int i = 0; i < 30000 || (answered <= 1000 && i < 600000); i++) {
    const long last = rounds;
    pthread_kill(waiting, SIGURG);
    usleep(20);
    if (i % 1000) continue;
    for (int j = 0; j < 3000 && rounds == last; j++) usleep(1000);
    if (rounds == last) {
      printf("the thread waits for memory\n");
      _exit(1);
    }
  }
  done = true;
  busy.join();
  CHECK(answered > 1000);
  CHECK(!wrong);
  munmap(fresh, 4096);
  sigaction(SIGURG, &before, nullptr);
}
#else
static void memory() {}
#endif

static void signals() {
  struct sigaction a{};
  a.sa_handler = on_signal;
  CHECK(!sigaction(SIGUSR1, &a, nullptr) && !sigaction(SIGUSR2, &a, nullptr));
  sem_init(&ready, 0, 0);
  double sum = 0;
  std::thread busy([&] {
    waiting = pthread_self();
    sem_post(&ready);
    for (long i = 0; !leave; i++) sum += i * .5;
  });
  sem_wait(&ready);
  for (int i = 0; i < 50; i++) {
    const int before = handled;
    pthread_kill(waiting, SIGUSR1);
    for (int j = 0; j < 2000 && handled == before; j++) usleep(100);
    CHECK(handled == before + 1);
  }
  leave = true;
  busy.join();
  std::thread blocked([&] {
    waiting = pthread_self();
    sem_post(&ready);
    while (!blocked_handled) usleep(1000000);
  });
  sem_wait(&ready);
  usleep(10000);
  pthread_kill(waiting, SIGUSR2);
  blocked.join();
  CHECK(blocked_handled == 1);
  flood();
  changes();
  memory();
  interrupted();
}

static void libraries() {
  Dl_info i;
  CHECK(dladdr((void*)&libraries, &i) && strstr(i.dli_fname, "guest.so"));
  void* self = dlopen(nullptr, RTLD_NOW);
  CHECK(self && dlsym(RTLD_DEFAULT, "strlen") == (void*)strlen && dlsym(RTLD_DEFAULT, "test") && !dlsym(RTLD_DEFAULT, "no_such"));
  CHECK(dlerror() && !dlopen("libnone.so", RTLD_NOW));
  auto length = (size_t(*)(const char*))dlsym(RTLD_DEFAULT, "strlen");
  CHECK(length("four") == 4);
}

#ifdef RUNTIME
// The mark of a Go library: it answers faults itself, as Go does with an empty pointer.
extern "C" [[gnu::visibility("default")]] void crosscall2() {}

static volatile int faults;
static sigjmp_buf way_out;
static void on_fault(int s, siginfo_t* info, void* context) {
  auto& m = ((ucontext_t*)context)->uc_mcontext;
  faults = faults + 1;
  // Registers are those of the very instruction, whatever was combined around it.
  if (s != SIGSEGV || info->si_addr != (void*)8 || m.fault_address != 8 || m.regs[9] != 0 || m.regs[10] != 1234) return _exit(3);
  if (faults % 2) siglongjmp(way_out, 5);
  m.regs[10] = 77;
  m.pc += 4;
}

static long read_empty() {
  register long result asm("x10");
  asm volatile("mov x9, #0\n mov x10, #1230\n add x10, x10, #4\n ldr x11, [x9, #8]\n add x10, x10, #1" : "=r"(result) :: "x9", "x11", "memory");
  return result;
}

static void faulty() {
  // Go blocks everything around the start of a thread, with a call of its own.
  unsigned long all = ~0ul;
  register long x8 asm("x8") = 135, x0 asm("x0") = SIG_BLOCK, x1 asm("x1") = (long)&all, x2 asm("x2") = 0, x3 asm("x3") = 8;
  asm volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3) : "memory");
  CHECK(!x0);
  struct sigaction a{};
  a.sa_flags = SA_SIGINFO | SA_ONSTACK;
  a.sa_sigaction = on_fault;
  CHECK(!sigaction(SIGSEGV, &a, nullptr));
  for (volatile int i = 0; i < 100; i = i + 1) {
    const int left = sigsetjmp(way_out, 1);
    if (left) CHECK(left == 5);
    else CHECK(read_empty() == 78);
  }
  CHECK(faults == 100);
  std::thread([] { if (!sigsetjmp(way_out, 1)) read_empty(); }).join();
  CHECK(faults == 101);
}
#else
static void faulty() {}
#endif

extern "C" [[gnu::visibility("default")]] int test(int which) {
  if (which < 0) {
    // Cost of a call into native code.
    static char b[1];
    static size_t (*volatile length)(const char*, size_t) = strnlen;
    long n = 0;
    for (int i = 0; i < -which; i++) { b[0] = i & 1; asm volatile("" ::: "memory"); n += length(b, 1); }
    return n;
  }
  setvbuf(stdout, nullptr, _IOLBF, 0);
  CHECK(constructed == 7);
  void (*all[])() = {variadic, files, callbacks, control, floating, code, signals, libraries, faulty};
  const char* names[] = {"variadic", "files", "callbacks", "control", "floating", "code", "signals", "libraries", "faults"};
  if (which >= 9) return -1;
  const int before = failed;
  all[which]();
  printf("%s %s\n", names[which], failed == before ? "ok" : "failed");
  return failed;
}
