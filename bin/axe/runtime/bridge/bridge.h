// Runs the ARM64 libraries of an app. Only their code is translated: libc,
// graphics and every other system library stay native. Both sides share one
// address space, so a pointer means the same everywhere.
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

#include "a64.h"

using u64 = uint64_t;
using u32 = uint32_t;

// One host thread that runs guest code.
struct Thread {
  a64_cpu* cpu = nullptr;
  char* stack = nullptr;
  size_t stack_size = 0;
  bool own_stack = true;
  u64 slots[16] = {};  // what bionic keeps at the thread pointer
  std::vector<void*> tls;  // blocks of thread local variables, by module
  std::vector<std::pair<u64, u64>> at_exit;  // destructors of thread local objects
  u64 called = 0;          // the native function a Special stands for
  bool running = false;    // inside translated code
  uint64_t pending = 0;    // signals to hand over between two blocks
  int depth = 0;           // calls of the guest inside each other
  bool exact = false;      // a fault leaves all registers as they were
  int fault = 0;           // the signal of a fault that the app handles itself
  bool in_fault = false;   // its handler runs
  alignas(8) unsigned char fault_info[128] = {};  // siginfo_t
  u64 signal_stack = 0, signal_stack_size = 0;  // where handlers run that ask for it

  // The first are general registers, A64_SP and A64_PC.
  u64* registers = nullptr;
  u64 (*vectors)[2] = nullptr;
  u64 x(int i) const { return i <= A64_PC ? registers[i] : a64_get(cpu, i); }
  void x(int i, u64 v) {
    if (i <= A64_PC) registers[i] = v;
    else a64_set(cpu, i, v);
  }

  // What find_special said about a native function.
  struct Known {
    u64 address = 0;
    void (*special)(Thread&) = nullptr;
  } known[256];
  u32 known_state = 0;
};

Thread& self();
Thread& start_thread_state(char* stack, size_t size);

// call.cpp
struct Registers {
  u64 x[8];
  alignas(16) u64 v[8][2];
};
void call_native(Thread& t, void* function);
u64 call_guest(u64 function, const u64* args, int count);
// A native function that runs the guest function. The shorty of a Java method
// is needed only if arguments are on the stack; critical ones have no
// environment and class.
void* callable(u64 function, const char* shorty = nullptr, bool critical = false);
void run_thread_exit(Thread& t);
// Reads a register that describes the processor. Linux answers for programs.
bool processor_register(Thread& t, u32 instruction);
void deliver_signal(Thread& t, int signal, void* info);
// A fault goes to the handler of the app the way Linux does it: the handler runs in
// place of the code and returns to signal_return, or it leaves with longjmp.
void enter_fault_handler(Thread& t);
void leave_fault_handler(Thread& t);
bool handles_fault(int signal);  // the app has a handler for it
bool guest_fault(int signal, void* info, void* context);
// Runtimes that answer faults themselves need exact ones, which cost time. Threads
// take part from their next call on.
void want_exact_faults();
void report_fault(void* address);

// Handlers of the guest need the locks of the bridge like all other code of it.
// While a thread holds one, signals wait: it would wait for itself. Has to be
// there before the lock and stay longer.
class SignalsWait {
 public:
  SignalsWait();
  ~SignalsWait();
  SignalsWait(const SignalsWait&) = delete;
};
void signals_wait();
void signals_arrive();
bool postpone_signal(int signal);  // false: hand it over now
void hand_over_signal(int signal, void* info);  // info may be null
bool enter_guest_fault(int signal, void* info, void* context);

// A native function that needs more than converted registers.
using Special = void (*)(Thread&);
void add_special(void* address, Special special);
Special find_special(u64 address);
Special special_by_name(const char* name);
// shorty: of a method, given the environment and its identifier.
void add_jni(void* env, const char* (*shorty)(void*, void*));

// program.cpp
void start_main(Thread& t);

// cache.cpp
a64_cache* code_cache();  // may be null
u64 usual_place(const std::string& name, u64 size);  // 0 if there is none

// loader.cpp
struct Library;
void add_search_path(const std::string& paths);
Library* load_library(const char* name);
u64 find_symbol(Library* library, const char* name);
u64 entry_point(Library* library);  // 0 if it is not a program
const char* load_error();
bool is_guest(u64 address);  // code of the guest
bool is_library_code(u64 address);  // stays as it is
void set_guest_code(u64 start, size_t length, bool executable);
void discard_code(u64 start, size_t length);
void add_thread(Thread* t);
void remove_thread(Thread* t);
void replace_cpu(Thread& t, a64_cpu* cpu);
void hold_for_fork();
void release_after_fork(bool child, Thread* only);  // only: what is left in the child
void* tls_block(Thread& t, size_t module);
extern const u64 guest_return;  // where guest functions return to
extern const u64 signal_return;  // where handlers of faults return to

int each_library(int (*callback)(struct dl_phdr_info*, size_t, void*), void* data);
bool find_address(u64 address, void* dl_info);

void show_place(u64 address);
void show_calls(Thread& t);

[[noreturn, gnu::format(printf, 1, 2)]] void die(const char* format, ...);
[[gnu::format(printf, 1, 2)]] void note(const char* format, ...);
