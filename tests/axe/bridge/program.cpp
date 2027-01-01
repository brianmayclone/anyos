// An ARM64 program that starts itself in every way an app might use.
#include <atomic>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <spawn.h>
#include <string>
#include <sys/mman.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>

static bool constructed;
__attribute__((constructor)) static void construct() { constructed = true; }

static bool ended(pid_t pid, int wanted) {
  int status = 0;
  return waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == wanted;
}

// Code that no thread has run before.
static int fresh_code(int value) {
  auto* page = static_cast<unsigned*>(mmap(nullptr, 4096, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
  if (page == MAP_FAILED) return -1;
  page[0] = 0x52800000u | (value & 0xffff) << 5;  // mov w0, value
  page[1] = 0xd65f03c0;  // ret
  __builtin___clear_cache(reinterpret_cast<char*>(page), reinterpret_cast<char*>(page + 2));
  const int result = reinterpret_cast<int (*)()>(page)();
  munmap(page, 4096);
  return result;
}

// Threads that run a function all the time get its new version once it is changed.
static bool change_for_all_threads() {
  auto* page = static_cast<unsigned*>(mmap(nullptr, 4096, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
  if (page == MAP_FAILED) return false;
  const auto write = [&](int value) {
    __atomic_store_n(page, 0x52800000u | value << 5, __ATOMIC_RELEASE);  // mov w0, value
    __builtin___clear_cache(reinterpret_cast<char*>(page), reinterpret_cast<char*>(page + 1));
  };
  page[1] = 0xd65f03c0;  // ret
  __builtin___clear_cache(reinterpret_cast<char*>(page), reinterpret_cast<char*>(page + 2));
  write(0);
  constexpr int kThreads = 4, kVersions = 500;
  std::atomic<int> seen[kThreads]{};
  std::atomic<bool> done{false};
  std::thread all[kThreads];
  for (int i = 0; i < kThreads; i++) all[i] = std::thread([&, i] { while (!done) seen[i] = reinterpret_cast<int (*)()>(page)(); });
  bool right = true;
  for (int version = 1; right && version <= kVersions; version++) {
    write(version);
    for (auto& s : seen) {
      for (int wait = 0; s != version && wait < 5000; wait++) usleep(1000);
      right &= s == version;
    }
  }
  done = true;
  for (auto& t : all) t.join();
  munmap(page, 4096);
  printf("changed code in all threads: %s\n", right ? "ok" : "FAILED");
  return right;
}

// Forks while other threads need translations all the time.
static bool fork_while_translating() {
  // The C++ library of this program sets itself up with the first thread. A child
  // born meanwhile would wait forever, on every system.
  std::thread([] {}).join();
  std::atomic<bool> done{false};
  std::thread busy[3];
  for (auto& t : busy) t = std::thread([&] { for (int i = 0; !done; i++) fresh_code(i); });
  int good = 0;
  for (int i = 0; i < 400; i++) {
    fflush(stdout);
    const pid_t pid = fork();
    if (!pid) {
      alarm(5);
      bool right = true;
      for (int k = 0; k < 5; k++) right &= fresh_code(k + 7) == k + 7;
      std::thread([&] { right &= fresh_code(3) == 3; }).join();
      _exit(right ? 42 : 1);
    }
    good += ended(pid, 42);
    if (good != i + 1) break;
  }
  done = true;
  for (auto& t : busy) t.join();
  printf("fork while translating: %s\n", good == 400 ? "ok" : "FAILED");
  return good == 400;
}

int main(int argc, char** argv) {
  if (argc == 3 && !strcmp(argv[1], "child")) {
    const char* value = getenv("AXE_TEST");
    return constructed && !strcmp(argv[0], "name") && value && !strcmp(value, "a b") ? atoi(argv[2]) : 1;
  }
  const char* self = argv[1];
  setenv("AXE_TEST", "a b", 1);
  const std::string path = self;
  setenv("PATH", path.substr(0, path.rfind('/')).c_str(), 1);
  const char* name = strrchr(self, '/') + 1;
  int failed = 0, code = 10;
  const auto check = [&](const char* what, auto start) {
    code++;
    char number[8];
    snprintf(number, sizeof number, "%d", code);
    char* args[] = {(char*)"name", (char*)"child", number, nullptr};
    const bool good = ended(start(args), code);
    printf("%s: %s\n", what, good ? "ok" : "FAILED");
    failed += !good;
  };
  const auto forked = [](auto run) {
    fflush(stdout);
    const pid_t pid = fork();
    if (!pid) run(), _exit(99);
    return pid;
  };
  check("execve", [&](char** a) { return forked([&] { execve(self, a, environ); }); });
  check("execv", [&](char** a) { return forked([&] { execv(self, a); }); });
  check("execvp", [&](char** a) { return forked([&] { execvp(name, a); }); });
  check("posix_spawn", [&](char** a) { pid_t p = -1; posix_spawn(&p, self, nullptr, nullptr, a, environ); return p; });
  check("posix_spawnp", [&](char** a) { pid_t p = -1; posix_spawnp(&p, name, nullptr, nullptr, a, environ); return p; });
  failed += !fork_while_translating();
  failed += !change_for_all_threads();
  int sum = 0;
  std::thread([&] { sum = argc; }).join();
  puts(failed || sum != argc || !constructed ? "FAILED" : "all ok");
  exit(failed ? 1 : 0);
}
