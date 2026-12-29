// The processes of an app: starting further ones, and starting the app again.
#include "process.h"
#include "binder.h"
#include "isolate.h"
#include "shared.h"
#include "stream.h"

#include <android/log.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#include <atomic>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#define EXPORT extern "C" __attribute__((visibility("default")))
#define WARN(...) __android_log_print(ANDROID_LOG_WARN, "AXE", "process: " __VA_ARGS__)

extern char **environ;

namespace {
std::vector<std::string> command;
pid_t main_process;
int output[3] = {-1, -1, -1};  // The app may put its own in the place of 1 and 2.

// The command line as it was, before the app gives itself a name.
__attribute__((constructor)) void remember() {
  main_process = getpid();
  for (int f : {1, 2}) output[f] = fcntl(f, F_DUPFD_CLOEXEC, 210);
  setenv("ANDROID_DNS_MODE", "local", 1);
  FILE *f = fopen("/proc/self/cmdline", "re");
  if (!f) return;
  std::string all;
  char part[4096];
  for (size_t n; (n = fread(part, 1, sizeof part, f)) > 0;) all.append(part, n);
  fclose(f);
  for (size_t at = 0; at < all.size();) {
    command.emplace_back(all.c_str() + at);
    at += command.back().size() + 1;
  }
}
// The command line for a window of this size.
std::vector<std::string> sized(int width, int height) {
  const std::string size[] = {"width=" + std::to_string(width), "height=" + std::to_string(height)};
  std::vector<std::string> out = command;
  for (auto &a : out) for (auto &s : size) if (!a.compare(0, s.find('=') + 1, s, 0, s.find('=') + 1)) a = s;
  return out;
}
}  // namespace

// Start this program again as another process of the app. Returns its number.
// It reaches the desktop over the stream `screen`, or not at all with -1.
int axe_spawn(const char *name, bool isolated, int screen, int width, int height) {
  enum { THERE = 200, SCREEN = 201, FILES = 202 };
  int pair[2];
  if (!axe_binder_first() || command.empty() || socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) return -1;
  int size = 1 << 20;
  for (int f : pair) setsockopt(f, SOL_SOCKET, SO_SNDBUF, &size, sizeof size);
  const unsigned number = axe_binder_number();
  std::vector<std::string> values = {std::string("AXE_PROCESS=") + name, "AXE_BINDER_FD=" + std::to_string(THERE),
                                     "AXE_BINDER_SELF=" + std::to_string(number)};
  std::vector<char *> env, args;
  std::vector<std::string> wired;
  // An isolated process has no files.
  const int files = isolated ? -1 : axe_shared_for_child();
  for (char **e = environ; *e; e++)
    if (strncmp(*e, "AXE_IN_FD=", 10) && strncmp(*e, "AXE_OUT_FD=", 11)) env.push_back(*e);
  for (auto &v : values) env.push_back(v.data());
  if (screen >= 0) for (const char *n : {"AXE_IN_FD=", "AXE_OUT_FD="}) wired.push_back(n + std::to_string(SCREEN));
  if (files >= 0) wired.push_back("AXE_FILES_FD=" + std::to_string(FILES));
  for (auto &v : wired) env.push_back(v.data());
  std::vector<std::string> now = sized(width, height);
  for (auto &a : now) args.push_back(a.data());
  env.push_back(nullptr);
  args.push_back(nullptr);
  // Not posix_spawn: it asks for the action of SIGKILL, which LXE refuses.
  const pid_t pid = fork();
  if (!pid) {
    sigset_t none;
    sigemptyset(&none);
    sigprocmask(SIG_SETMASK, &none, nullptr);
    for (int f : {1, 2}) if (output[f] >= 0) dup2(output[f], f);
    if (dup2(pair[1], THERE) != THERE || (screen >= 0 && dup2(screen, SCREEN) != SCREEN) || (files >= 0 && dup2(files, FILES) != FILES)) syscall(__NR_exit_group, 127);
    if (const char *problem = isolated ? axe_isolate(THERE) : nullptr) {
      // Rather no process than one with the rights of the app.
      dprintf(2, "AXE_ISOLATION_FAILED %s: %s\n", problem, strerror(errno));
      if (!getenv("AXE_WEAK_ISOLATION")) syscall(__NR_exit_group, 126);
    }
    execve(args[0], args.data(), env.data());
    syscall(__NR_exit_group, 127);
  }
  const int e = pid < 0 ? errno : 0;
  close(pair[1]);
  if (files >= 0) close(files);
  if (e) { WARN("%s does not start: %s", name, strerror(e)); close(pair[0]); return -1; }
  axe_binder_attach(number, pair[0], pid, isolated);
  return number;
}

// An app restarts itself by asking for its first activity and ending. It
// becomes a new program then and keeps its window.
namespace {
std::atomic<bool> again, closed;
std::atomic<int> again_width, again_height;
std::mutex requests;
std::string wanted_request;  // of this process
std::string order;           // of a further process
time_t ordered_at = -10;
std::atomic<bool> ending;
constexpr time_t TOGETHER = 2, PATIENCE = 3;  // seconds

time_t seconds() {
  timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec;
}

// The new program finds the request in a file without a name.
void hand_over() {
  unsetenv("AXE_START");
  std::lock_guard<std::mutex> g(requests);
  if (wanted_request.empty()) return;
  int fd = syscall(__NR_memfd_create, "start", 0);
  if (fd < 0) return;
  for (size_t at = 0; at < wanted_request.size();) {
    ssize_t n = write(fd, wanted_request.data() + at, wanted_request.size() - at);
    if (n <= 0) { close(fd); return; }
    at += n;
  }
  setenv("AXE_START", std::to_string(fd).c_str(), 1);
}
char **successor;

void restart() {
  if (!axe_binder_first() || !again.exchange(false) || closed || command.empty() || !axe_hold_output()) return;
  __android_log_print(ANDROID_LOG_INFO, "AXE", "AXE_RESTART");
  const char *in = getenv("AXE_IN_FD"), *out = getenv("AXE_OUT_FD");
  const int keep[] = {in ? atoi(in) : -1, out ? atoi(out) : -1};
  for (int f = 3, n = sysconf(_SC_OPEN_MAX); f < n; f++) if (f != keep[0] && f != keep[1]) fcntl(f, F_SETFD, FD_CLOEXEC);
  hand_over();
  std::vector<std::string> now = sized(again_width, again_height);
  std::vector<char *> args;
  for (auto &a : now) args.push_back(a.data());
  args.push_back(nullptr);
  sigset_t none;
  sigemptyset(&none);
  sigprocmask(SIG_SETMASK, &none, nullptr);
  for (const char *once : {"AXE_OPEN", "AXE_NOTICE"}) unsetenv(once);  // for the first start
  for (int f : {1, 2}) if (output[f] >= 0) dup2(output[f], f);
  if (gettid() != getpid()) {
    // The new program must be the process that the launcher waits for. In LXE
    // it is that only if the first thread starts it.
    successor = args.data();
    struct sigaction run = {};
    run.sa_flags = SA_NODEFER;  // The new program starts with the mask of this thread.
    run.sa_handler = [](int) { execve(successor[0], successor, environ); };
    sigaction(SIGURG, &run, nullptr);
    syscall(__NR_tgkill, getpid(), getpid(), SIGURG);
    sleep(3);
  }
  execve(args[0], args.data(), environ);
  WARN("no restart: %s", strerror(errno));
}
template <class F> F next(const char *name) { return (F)dlsym(RTLD_NEXT, name); }
}  // namespace
void axe_restart(bool wanted, int width, int height, std::string request) {
  {
    std::lock_guard<std::mutex> g(requests);
    wanted_request = std::move(request);
  }
  again_width = width;
  again_height = height;
  again = wanted;
}
void axe_stay_closed() { closed = true; }
void axe_end_soon(int width, int height) {
  again_width = width;
  again_height = height;
  if (ending.exchange(true)) return;
  std::thread([] { sleep(PATIENCE); axe_end_now(); }).detach();
}
void axe_end_now() {
  std::string request;
  {
    std::lock_guard<std::mutex> g(requests);
    if (seconds() - ordered_at <= TOGETHER + PATIENCE) request = std::move(order);
  }
  axe_restart(true, again_width, again_height, std::move(request));
  kill(getpid(), SIGKILL);
}
bool axe_order(std::string request) {
  std::lock_guard<std::mutex> g(requests);
  order = std::move(request);
  ordered_at = seconds();
  return ending;
}
std::string axe_ordered() {
  std::string all;
  const char *number = getenv("AXE_START");
  if (!number) return all;
  const int fd = atoi(number);
  unsetenv("AXE_START");
  char part[4096];
  lseek(fd, 0, SEEK_SET);
  for (ssize_t n; (n = read(fd, part, sizeof part)) > 0;) all.append(part, n);
  close(fd);
  return all;
}
EXPORT void exit(int status) {
  if (getpid() == main_process) restart();
  next<void (*)(int)>("exit")(status);
  __builtin_unreachable();
}
EXPORT void _exit(int status) {
  // After fork this is another program in the making.
  if (getpid() == main_process) restart();
  syscall(__NR_exit_group, status);
  __builtin_unreachable();
}
EXPORT int kill(pid_t pid, int signal) {
  if (pid == getpid() && pid == main_process && (signal == SIGKILL || signal == SIGTERM || signal == SIGQUIT)) restart();
  // An activity of another process ends the app to start it again.
  if (!axe_binder_first() && pid == getppid() && signal == SIGKILL && axe_ask_restart()) return 0;
  return syscall(__NR_kill, pid, signal);
}
