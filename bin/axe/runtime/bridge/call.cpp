// Calls between translated and native code.
#include "bridge.h"

#include <cerrno>
#include <cstring>
#include <mutex>
#include <new>
#include <pthread.h>
#include <shared_mutex>
#include <signal.h>
#include <sys/mman.h>
#include <ucontext.h>
#include <unistd.h>
#include <unordered_map>

namespace {

constexpr size_t kStack = 8 << 20;
constexpr int kStackWords = 24;  // most a call passes on the stack

// Both conventions agree on more than they differ. Integers and pointers go
// in order through registers, then the stack; ARM64 has eight registers for
// them, x86-64 six. Floating point has eight on both. So no signature is
// needed, except with more than eight floating point arguments.
extern "C" void axe_call_native(void* function, Registers* r, const u64* stack);
asm(R"(
.text
.type axe_call_native,@function
axe_call_native:
  push %rbp
  mov %rsp,%rbp
  push %rbx
  sub $216,%rsp
  mov %rsi,%rbx
  mov %rdi,%r11
  movups 48(%rbx),%xmm0
  movups %xmm0,(%rsp)
)"
#define COPY(n) "movups " #n "(%rdx),%xmm0\n movups %xmm0,16+" #n "(%rsp)\n"
COPY(0) COPY(16) COPY(32) COPY(48) COPY(64) COPY(80) COPY(96) COPY(112) COPY(128) COPY(144) COPY(160) COPY(176)
R"(
  movaps 64(%rbx),%xmm0
  movaps 80(%rbx),%xmm1
  movaps 96(%rbx),%xmm2
  movaps 112(%rbx),%xmm3
  movaps 128(%rbx),%xmm4
  movaps 144(%rbx),%xmm5
  movaps 160(%rbx),%xmm6
  movaps 176(%rbx),%xmm7
  mov (%rbx),%rdi
  mov 8(%rbx),%rsi
  mov 16(%rbx),%rdx
  mov 24(%rbx),%rcx
  mov 32(%rbx),%r8
  mov 40(%rbx),%r9
  mov $8,%eax
  call *%r11
  mov %rax,(%rbx)
  mov %rdx,8(%rbx)
  movaps %xmm0,64(%rbx)
  movaps %xmm1,80(%rbx)
  mov -8(%rbp),%rbx
  leave
  ret
.size axe_call_native,.-axe_call_native

// r11: guest function, r10: Method or 0.
.globl axe_enter_guest
.hidden axe_enter_guest
.type axe_enter_guest,@function
axe_enter_guest:
  push %rbp
  mov %rsp,%rbp
  sub $192,%rsp
  mov %rdi,(%rsp)
  mov %rsi,8(%rsp)
  mov %rdx,16(%rsp)
  mov %rcx,24(%rsp)
  mov %r8,32(%rsp)
  mov %r9,40(%rsp)
  movaps %xmm0,64(%rsp)
  movaps %xmm1,80(%rsp)
  movaps %xmm2,96(%rsp)
  movaps %xmm3,112(%rsp)
  movaps %xmm4,128(%rsp)
  movaps %xmm5,144(%rsp)
  movaps %xmm6,160(%rsp)
  movaps %xmm7,176(%rsp)
  mov %rsp,%rdi
  lea 16(%rbp),%rsi
  mov %r11,%rdx
  mov %r10,%rcx
  call axe_guest_entry
  mov (%rsp),%rax
  mov 8(%rsp),%rdx
  movaps 64(%rsp),%xmm0
  movaps 80(%rsp),%xmm1
  leave
  ret
.size axe_enter_guest,.-axe_enter_guest
)");
extern "C" void axe_enter_guest();

struct Method {
  std::string kinds;  // 'i' or 'f' for each argument
};

std::shared_mutex special_lock;
std::unordered_map<u64, Special> specials;
u32 specials_state = 0;  // counts changes

pthread_key_t thread_key;
thread_local Thread* current;
// Only this thread and its signal handlers use them.
thread_local int waits = 0;  // SignalsWait inside each other
thread_local u64 postponed = 0;

void end_thread(void* p) {
  auto* t = static_cast<Thread*>(p);
  run_thread_exit(*t);
  // Destructors of the guest may still follow, in any order.
  if (++t->slots[15] < PTHREAD_DESTRUCTOR_ITERATIONS) {
    pthread_setspecific(thread_key, t);
    return;
  }
  current = nullptr;
  remove_thread(t);
  a64_destroy(t->cpu);
  if (t->own_stack) munmap(t->stack, t->stack_size);
  for (void* block : t->tls) free(block);
  delete t;
}

void system_call(void*, a64_cpu*, u32) {
  static const Special special = special_by_name("svc");
  special(self());
}

Special known_special(Thread& t, u64 address) {
  if (const u32 state = __atomic_load_n(&specials_state, __ATOMIC_ACQUIRE); state != t.known_state) {
    for (auto& k : t.known) k = {};
    t.known_state = state;
  }
  auto& k = t.known[(address >> 4 ^ address >> 12) & 255];
  if (k.address != address) k = {address, find_special(address)};
  return k.special;
}

// Only signal handlers of this very thread look at running and pending.
void set_running(Thread& t, bool running) {
  __atomic_signal_fence(__ATOMIC_SEQ_CST);
  t.running = running;
  __atomic_signal_fence(__ATOMIC_SEQ_CST);
}

void deliver_pending(Thread& t) {
  if (!__atomic_load_n(&t.pending, __ATOMIC_RELAXED)) return;
  // The app may look at errno later. Nothing in between may change it.
  const int error = errno;
  while (const u64 pending = __atomic_exchange_n(&t.pending, 0, __ATOMIC_SEQ_CST)) {
    for (int s = 1; s < 64; s++) if (pending >> s & 1) deliver_signal(t, s, nullptr);
  }
  errno = error;
}

// The guest calls a native function, without leaving a64_run. That function
// may run the guest again.
int guest_calls(void* user, a64_cpu*, uint64_t pc) {
  Thread& t = *static_cast<Thread*>(user);
  if (pc == guest_return || pc == signal_return) return 0;
  set_running(t, false);
  deliver_pending(t);
  // A signal can send the thread elsewhere, as Go does. Up to here it comes back
  // to call the function, from here on the function returns there. One
  // instruction, because the signal can come at any time.
  if (u64 expected = pc; !__atomic_compare_exchange_n(&t.registers[A64_PC], &expected, t.x(30), false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) {
    set_running(t, true);
    return 1;
  }
  if (const Special special = known_special(t, pc)) {
    t.called = pc;
    special(t);
  } else {
    if (pc < 4096) die("jump to %#llx from %#llx", (long long)pc, (long long)t.x(30));
    call_native(t, reinterpret_cast<void*>(pc));
  }
  set_running(t, true);
  return 1;
}

void run(Thread& t, u64 pc) {
  t.x(A64_PC, pc);
  for (;;) {
    set_running(t, true);
    const int why = a64_run(t.cpu);
    set_running(t, false);
    if (why == A64_FAULT) {
      enter_fault_handler(t);
      continue;
    }
    deliver_pending(t);
    if (why == A64_NO_CODE && t.x(A64_PC) == signal_return) {
      leave_fault_handler(t);
      continue;
    }
    if (why == A64_NO_CODE) return;  // guest_return
    if (why == A64_BREAKPOINT || why == A64_UNDEFINED) {
      const int error = errno;
      pc = t.x(A64_PC);
      u32 word;
      memcpy(&word, reinterpret_cast<void*>(pc), 4);
      if (why == A64_UNDEFINED && processor_register(t, word)) {
        t.x(A64_PC, pc + 4);
        errno = error;
        continue;
      }
      die("%s at %#llx (%08x)", why == A64_BREAKPOINT ? "breakpoint" : "unknown instruction", (long long)pc, word);
    }
  }
}

bool exact_faults;

a64_cpu* make_cpu(Thread* t) {
  a64_config c{};
  c.size = sizeof c;
  c.user = t;
  c.svc = system_call;
  c.call = guest_calls;
  c.fetch = [](void*, u64 address, u32* word) {
    if (!is_guest(address)) return 0;
    memcpy(word, reinterpret_cast<void*>(address), 4);
    return 1;
  };
  c.code_changed = [](void*, a64_cpu*, u64 address, size_t length) { discard_code(address, length); };
  c.cache_size = 256 << 20;  // only reserved, large engines fill 32 MiB many times
  c.cache = code_cache();
  c.verify = getenv("AXE_VERIFY_CODE") != nullptr;
  c.stable = [](void*, u64 address) { return int{is_library_code(address)}; };
  t->exact = c.exact_faults = __atomic_load_n(&exact_faults, __ATOMIC_ACQUIRE);
  a64_cpu* cpu = a64_create(&c);
  if (!cpu) die("no memory for translated code");
  return cpu;
}

// The same thread with exact faults. Not while it runs the guest.
void renew(Thread& t) {
  sigset_t all, before;
  sigfillset(&all);
  pthread_sigmask(SIG_SETMASK, &all, &before);
  a64_cpu* cpu = make_cpu(&t);
  for (int i = 0; i <= A64_TPIDRRO; i++) a64_set(cpu, i, t.x(i));
  for (int i = 0; i < 32; i++) a64_set_vector(cpu, i, t.vectors[i]);
  replace_cpu(t, cpu);
  pthread_sigmask(SIG_SETMASK, &before, nullptr);
}

extern "C" [[gnu::used, gnu::visibility("hidden")]] void axe_guest_entry(Registers* r, const u64* stack, u64 function, const Method* method) {
  Thread& t = self();
  if (!t.depth && t.exact != __atomic_load_n(&exact_faults, __ATOMIC_ACQUIRE)) renew(t);
  const u64 sp = t.x(A64_SP), lr = t.x(30), pc = t.x(A64_PC);
  u64 args[kStackWords + 8];
  int spilled = 0;
  if (!method) {
    // The first two words on the stack may be arguments seven and eight.
    r->x[6] = stack[0];
    r->x[7] = stack[1];
    spilled = 6;
    memcpy(args, stack + 2, spilled * 8);
  } else {
    int integers = 0, floats = 0, from = 0;
    for (const char kind : method->kinds) {
      if (kind == 'f') {
        if (floats++ >= 8) args[spilled++] = stack[from++];
      } else {
        const int i = integers++;
        if (i < 6) continue;
        const u64 value = stack[from++];
        if (i < 8) r->x[i] = value;
        else args[spilled++] = value;
      }
      if (spilled == kStackWords + 8) die("method with too many arguments");
    }
  }
  const u64 low = (sp - 8 * ((spilled + 1) & ~1)) & ~u64{15};
  memcpy(reinterpret_cast<void*>(low), args, spilled * 8);
  memcpy(t.registers, r->x, sizeof r->x);
  memcpy(t.vectors, r->v, sizeof r->v);
  t.x(A64_SP, low);
  t.x(30, guest_return);
  t.depth++;
  run(t, function);
  t.depth--;
  r->x[0] = t.x(0);
  r->x[1] = t.x(1);
  memcpy(r->v, t.vectors, 32);
  t.x(A64_SP, sp);
  t.x(30, lr);
  t.x(A64_PC, pc);
}

}  // namespace

const u64 guest_return = reinterpret_cast<u64>(&axe_call_native) + 1;
const u64 signal_return = guest_return + 1;

void signals_wait() {
  waits = waits + 1;
  __atomic_signal_fence(__ATOMIC_SEQ_CST);
}

void signals_arrive() {
  __atomic_signal_fence(__ATOMIC_SEQ_CST);
  waits = waits - 1;
  __atomic_signal_fence(__ATOMIC_SEQ_CST);
  if (waits || !__atomic_load_n(&postponed, __ATOMIC_RELAXED)) return;
  const u64 arrived = __atomic_exchange_n(&postponed, 0, __ATOMIC_SEQ_CST);
  for (int s = 1; s < 64; s++) if (arrived >> s & 1) hand_over_signal(s, nullptr);
}

SignalsWait::SignalsWait() { signals_wait(); }
SignalsWait::~SignalsWait() { signals_arrive(); }

bool postpone_signal(int signal) {
  if (!waits) return false;
  __atomic_or_fetch(&postponed, u64{1} << signal, __ATOMIC_SEQ_CST);
  return true;
}

void hand_over_signal(int signal, void* info) {
  Thread& t = self();
  if (__atomic_load_n(&t.running, __ATOMIC_SEQ_CST)) {
    __atomic_or_fetch(&t.pending, u64{1} << signal, __ATOMIC_SEQ_CST);
    a64_stop(t.cpu);
  } else {
    const int e = errno;
    deliver_signal(t, signal, info);
    errno = e;
  }
}

void want_exact_faults() { __atomic_store_n(&exact_faults, true, __ATOMIC_RELEASE); }

void run_thread_exit(Thread& t) {
  while (!t.at_exit.empty()) {
    const auto [function, object] = t.at_exit.back();
    t.at_exit.pop_back();
    call_guest(function, &object, 1);
  }
}

Thread& start_thread_state(char* stack, size_t size) {
  static std::once_flag once;
  std::call_once(once, [] {
    pthread_key_create(&thread_key, end_thread);
    pthread_atfork([] { signals_wait(); special_lock.lock(); hold_for_fork(); }, [] { release_after_fork(false, current); special_lock.unlock(); signals_arrive(); },
                   [] { release_after_fork(true, current); new (&special_lock) std::shared_mutex; signals_arrive(); });
  });
  auto* t = new Thread;
  t->own_stack = !stack;
  t->stack_size = stack ? size : kStack;
  t->stack = stack ? stack : static_cast<char*>(mmap(nullptr, kStack, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0));
  if (t->stack == MAP_FAILED) die("no memory for a stack");
  t->cpu = make_cpu(t);
  t->registers = a64_registers(t->cpu);
  t->vectors = a64_vectors(t->cpu);
  // The stack protector reads its value from slot 5.
  t->slots[5] = 0x5bd1e995a7c3f100;
  a64_set(t->cpu, A64_TPIDR, reinterpret_cast<u64>(t->slots));
  t->x(A64_SP, reinterpret_cast<u64>(t->stack) + t->stack_size - 64);
  current = t;
  pthread_setspecific(thread_key, t);
  add_thread(t);
  return *t;
}

Thread& self() { return current ? *current : start_thread_state(nullptr, 0); }

void call_native(Thread& t, void* function) {
  Registers r;
  memcpy(r.x, t.registers, sizeof r.x);
  memcpy(r.v, t.vectors, sizeof r.v);
  const u64 sp = t.x(A64_SP), end = reinterpret_cast<u64>(t.stack) + t.stack_size;
  u64 copy[kStackWords] = {};
  const u64* stack = reinterpret_cast<const u64*>(sp);
  if (sp < end && sp + sizeof copy > end) {
    memcpy(copy, stack, end - sp);
    stack = copy;
  }
  axe_call_native(function, &r, stack);
  t.x(0, r.x[0]);
  t.x(1, r.x[1]);
  memcpy(t.vectors, r.v, 32);
}

u64 call_guest(u64 function, const u64* args, int count) {
  Registers r{};
  memcpy(r.x, args, count * 8);
  const u64 none[8] = {};
  axe_guest_entry(&r, none, function, nullptr);
  return r.x[0];
}

// Before libraries of Android call back, they ask which library the target
// belongs to (CFI), and end the process if there is none. So the entries for
// native callers are a part of this library. Only used pages take memory.
alignas(4096) unsigned char entries[4 << 20];

void* callable(u64 function, const char* shorty, bool critical) {
  if (!function || !is_guest(function)) return reinterpret_cast<void*>(function);
  static std::mutex lock;
  static std::unordered_map<std::string, void*> made;
  static unsigned char* next;
  static size_t left;
  const Method* method = nullptr;
  std::string name;
  if (shorty) {
    std::string kinds = critical ? "" : "ii";
    int integers = critical ? 0 : 2, floats = 0;
    for (const char* p = shorty + 1; *p; p++) {
      const bool f = *p == 'F' || *p == 'D';
      kinds += f ? 'f' : 'i';
      ++(f ? floats : integers);
    }
    if (integers > 6 || floats > 8) {
      method = new Method{kinds};
      name = kinds;
    }
  }
  name.append(reinterpret_cast<const char*>(&function), 8);
  const SignalsWait wait;
  std::lock_guard guard(lock);
  void*& found = made[name];
  if (found) {
    delete method;
    return found;
  }
  constexpr size_t size = 40;
  if (left < size) {
    constexpr int access = PROT_READ | PROT_WRITE | PROT_EXEC;
    if (!next && !mprotect(entries, sizeof entries, access)) {
      next = entries;
      left = sizeof entries;
    } else {  // More than an app ever has. These work for libraries that do not ask.
      left = 1 << 16;
      next = static_cast<unsigned char*>(mmap(nullptr, left, access, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
      if (next == MAP_FAILED) die("no memory for callbacks");
    }
  }
  unsigned char* p = next;
  const u64 target = reinterpret_cast<u64>(&axe_enter_guest);
  memcpy(p, "\x49\xbb", 2);  // mov r11, function
  memcpy(p + 2, &function, 8);
  memcpy(p + 10, "\x49\xba", 2);  // mov r10, method
  memcpy(p + 12, &method, 8);
  memcpy(p + 20, "\xff\x25\0\0\0\0", 6);  // jmp [rip]
  memcpy(p + 26, &target, 8);
  next += size;
  left -= size;
  return found = p;
}

// Native code called a guest function that nobody converted. Guest code is
// not executable for the processor, so the jump itself faults.
bool enter_guest_fault(int signal, void*, void* context) {
  auto& regs = static_cast<ucontext_t*>(context)->uc_mcontext.gregs;
  const u64 pc = regs[REG_RIP];
  if (signal != SIGSEGV || pc == 0 || !is_guest(pc)) return false;
  regs[REG_R11] = pc;
  regs[REG_R10] = 0;
  regs[REG_RIP] = reinterpret_cast<u64>(&axe_enter_guest);
  return true;
}

bool guest_fault(int signal, void* info, void* context) {
  Thread* t = current;
  // Linux too ends a program with a fault in the handler of a fault.
  if (!t || !t->running || !t->exact || t->in_fault || !handles_fault(signal)) return false;
  auto& regs = static_cast<ucontext_t*>(context)->uc_mcontext.gregs;
  u64 at = regs[REG_RIP];
  if (!a64_fault(t->cpu, &at)) return false;
  regs[REG_RIP] = at;
  t->fault = signal;
  memcpy(t->fault_info, info, sizeof(siginfo_t));
  return true;
}

// The exact place is not known, only where the current function returns to.
void report_fault(void* address) {
  if (!current || !current->running) return;
  note("translated code cannot access %p, near:", address);
  show_place(a64_get(current->cpu, A64_PC));
  show_place(current->x(30));
}

void add_special(void* address, Special special) {
  const SignalsWait wait;
  std::unique_lock guard(special_lock);
  specials[reinterpret_cast<u64>(address)] = special;
  __atomic_add_fetch(&specials_state, 1, __ATOMIC_RELEASE);
}

Special find_special(u64 address) {
  const SignalsWait wait;
  std::shared_lock guard(special_lock);
  const auto it = specials.find(address);
  return it == specials.end() ? nullptr : it->second;
}
