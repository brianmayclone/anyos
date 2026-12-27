// Runs an ARM64 program that an app starts as a process of its own.
#include "bridge.h"

#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <unistd.h>

namespace {
int count;
char** arguments;

void on_signal(int signal, siginfo_t* info, void* context) {
  if (enter_guest_fault(signal, info, context)) return;
  if (guest_fault(signal, info, context)) return;
  report_fault(info->si_addr);
  ::signal(signal, SIG_DFL);  // happens again and ends the program
}
}  // namespace

// The start code of the program calls this with the address of its main. The
// arguments come from here, its stack does not hold them.
void start_main(Thread& t) {
  const u64 args[] = {static_cast<u64>(count), reinterpret_cast<u64>(arguments), reinterpret_cast<u64>(environ)};
  exit(static_cast<int>(call_guest(t.x(2), args, 3)));
}

extern "C" [[gnu::visibility("default")]] int axe_run_program(const char* path, int argc, char** argv) {
  count = argc;
  arguments = argv;
  static char stack[64 << 10];
  const stack_t other{.ss_sp = stack, .ss_size = sizeof stack};
  sigaltstack(&other, nullptr);
  struct sigaction action{};
  action.sa_flags = SA_SIGINFO | SA_ONSTACK;
  action.sa_sigaction = on_signal;
  sigaction(SIGSEGV, &action, nullptr);
  Library* program = load_library(path);
  const u64 entry = program ? entry_point(program) : 0;
  if (!entry) {
    const char* why = load_error();
    fprintf(stderr, "%s: %s\n", path, why ? why : "not a program");
    return 127;
  }
  call_guest(entry, nullptr, 0);
  return 127;
}
