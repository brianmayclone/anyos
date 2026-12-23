// An ARM64 program that starts itself in every way an app might use.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <spawn.h>
#include <string>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>

static bool constructed;
__attribute__((constructor)) static void construct() { constructed = true; }

static bool ended(pid_t pid, int wanted) {
  int status = 0;
  return waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == wanted;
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
  int sum = 0;
  std::thread([&] { sum = argc; }).join();
  puts(failed || sum != argc || !constructed ? "FAILED" : "all ok");
  exit(failed ? 1 : 0);
}
