// host LIBRARY: loads an ARM64 library through the bridge like Android does.
#include <chrono>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <ucontext.h>
#include <unistd.h>

struct Bridge {
  uint32_t version;
  bool (*initialize)(const void*, const char*, const char*);
  void* (*load)(const char*, int);
  void* (*trampoline)(void*, const char*, const char*, uint32_t);
  bool (*supported)(const char*);
  const void* (*environment)(const char*);
  bool (*compatible)(uint32_t);
  bool (*(*signal_handler)(int))(int, siginfo_t*, void*);
  int (*unload)(void*);
  const char* (*error)();
};
static bool (*handler)(int, siginfo_t*, void*);

int main(int argc, char** argv) {
  void* h = dlopen("/system/lib64/libaxebridge.so", RTLD_NOW);
  if (!h) return fprintf(stderr, "%s\n", dlerror()), 1;
  auto* b = (const Bridge*)dlsym(h, "NativeBridgeItf");
  handler = b->signal_handler(SIGSEGV);
  struct sigaction a{};
  a.sa_flags = SA_SIGINFO | SA_ONSTACK;
  a.sa_sigaction = [](int s, siginfo_t* i, void* c) {
    if (handler(s, i, c)) return;
    signal(s, SIG_DFL);
  };
  sigaction(SIGSEGV, &a, nullptr);
  if (!b->initialize(nullptr, "/data", "arm64")) return 1;
  void* l = b->load(argv[1], RTLD_NOW);
  if (!l) return fprintf(stderr, "load: %s\n", b->error()), 1;
  auto* test = (int (*)(int))b->trampoline(l, "test", nullptr, 0);
  if (!test) return fprintf(stderr, "no test\n"), 1;
  // Libraries of Android refuse callbacks to code that is in no library.
  Dl_info place{};
  int failed = !dladdr((void*)test, &place) || !strstr(place.dli_fname, "libaxebridge");
  if (failed) puts("callbacks are in no library");
  for (int i = argc > 2 ? atoi(argv[2]) : 0; i < 9; i++) failed += test(i);
  const auto now = [] { return std::chrono::duration<double, std::nano>(std::chrono::steady_clock::now().time_since_epoch()).count(); };
  double t = now();
  test(-1000000);
  printf("native call %.0f ns\n", (now() - t) / 1e6);
  t = now();
  for (int i = 0; i < 100000; i++) test(100);
  printf("guest call %.0f ns\n", (now() - t) / 1e5);
  puts(failed ? "FAILED" : "all ok");
  fflush(stdout);
  _exit(failed != 0);
}
