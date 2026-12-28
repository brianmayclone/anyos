// System functions whose arguments differ between ARM64 and x86-64, or that
// have to know about translated code. Everything else is called directly.
#include "bridge.h"

#include <android/log.h>
#include <cerrno>
#include <cfenv>
#include <csignal>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <android/dlext.h>
#include <fcntl.h>
#include <jni.h>
#include <link.h>
#include <memory>
#include <malloc.h>
#include <pthread.h>
#include <string_view>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/utsname.h>
#include <ucontext.h>
#include <spawn.h>
#include <unistd.h>
#include <unordered_map>

namespace {

template <class T>
T* p(u64 v) { return reinterpret_cast<T*>(v); }
u64 n(const void* v) { return reinterpret_cast<u64>(v); }
template <class F>
F* original(const Thread& t) { return reinterpret_cast<F*>(t.called); }

// Function pointers at these positions are called by native code.
template <int... At>
void with_callbacks(Thread& t) {
  (t.x(At, n(callable(t.x(At)))), ...);
  call_native(t, p<void>(t.called));
}

// va_list
struct GuestList { u64 stack, general, vector; int general_left, vector_left; };
struct NativeList { u32 general, vector; void* stack; void* saved; };

template <int At>
void with_list(Thread& t) {
  const GuestList list = *p<GuestList>(t.x(At));
  struct { u64 general[6]; alignas(16) u64 vector[8][2]; } saved;
  u64 stack[72];
  const int integers = list.general_left < 0 ? -list.general_left / 8 : 0;
  const int vectors = list.vector_left < 0 ? -list.vector_left / 16 : 0;
  const u64* general = p<u64>(list.general) - integers;
  NativeList native{48, static_cast<u32>(48 + 16 * (8 - vectors)), p<void>(list.stack), &saved};
  memcpy(saved.vector[8 - vectors], p<char>(list.vector) - 16 * vectors, 16 * vectors);
  const int direct = integers < 6 ? integers : 6;
  native.general = 48 - 8 * direct;
  memcpy(saved.general + 6 - direct, general, 8 * direct);
  if (integers > 6) {
    // The rest comes before what the guest had on its stack.
    const int extra = integers - 6;
    memcpy(stack, general + 6, 8 * extra);
    size_t length = 64 * 8;
    const u64 end = n(t.stack) + t.stack_size;
    if (list.stack < end && end - list.stack < length) length = end - list.stack;
    memcpy(stack + extra, p<void>(list.stack), length);
    native.stack = stack;
  }
  t.x(At, n(&native));
  call_native(t, p<void>(t.called));
}

// On x86-64 the arguments that do not fit into registers share the stack in
// their order, and other ones fit than on ARM64. printf knows their types.
bool kinds_of(const char* format, std::string& kinds) {
  for (const char* f = format; *f; f++) {
    if (*f != '%') continue;
    bool wide = false;
    for (f++; *f && strchr("-+ #0123456789.*hlqjztLwvm'I$", *f); f++) {
      if (*f == '$') return false;
      if (*f == '*') kinds += 'i';
      if (*f == 'L') wide = true;
    }
    if (!*f) break;
    if (*f == '%') continue;
    kinds += strchr("aAeEfFgG", *f) ? wide ? 'q' : 'f' : 'i';
  }
  return true;
}

struct Arguments {
  NativeList list;
  struct { u64 general[6]; alignas(16) u64 vector[8][2]; } saved;
  alignas(16) std::vector<u64> stack;

  Arguments(GuestList from, const std::string& kinds) {
    int integers = 0, vectors = 0;
    stack.reserve(kinds.size() * 2 + 2);
    for (const char kind : kinds) {
      u64 value[2] = {};
      const int words = kind == 'q' ? 2 : 1;
      if (kind == 'i' && from.general_left < 0) {
        value[0] = *p<u64>(from.general + from.general_left);
        from.general_left += 8;
      } else if (kind != 'i' && from.vector_left < 0) {
        memcpy(value, p<void>(from.vector + from.vector_left), 16);
        from.vector_left += 16;
      } else {
        if (words == 2) from.stack = (from.stack + 15) & ~u64{15};
        memcpy(value, p<void>(from.stack), 8 * words);
        from.stack += 8 * words;
      }
      if (kind == 'i' && integers < 6) {
        saved.general[integers++] = value[0];
      } else if (kind != 'i' && vectors < 8) {
        memcpy(saved.vector[vectors++], value, 16);
      } else {
        if (words == 2 && stack.size() % 2) stack.push_back(0);
        stack.insert(stack.end(), value, value + words);
      }
    }
    list = {0, 48, stack.data(), &saved};
  }
};

// printf and its relatives with a list: Format and At are positions.
template <int Format, int At>
void print_list(Thread& t) {
  std::string kinds;
  if (!kinds_of(p<char>(t.x(Format)), kinds)) return with_list<At>(t);
  Arguments a(*p<GuestList>(t.x(At)), kinds);
  t.x(At, n(&a.list));
  call_native(t, p<void>(t.called));
}

// The same with the arguments themselves, which start at position At.
template <int Format, int At, auto Function>
void print(Thread& t) {
  std::string kinds;
  if (!kinds_of(p<char>(t.x(Format)), kinds)) return call_native(t, p<void>(t.called));
  u64 general[8];
  alignas(16) u64 vector[8][2];
  for (int i = 0; i < 8; i++) {
    general[i] = t.x(i);
    a64_get_vector(t.cpu, i, vector[i]);
  }
  Arguments a({t.x(A64_SP), n(general + 8), n(vector + 8), -8 * (8 - At), -128}, kinds);
  t.x(At, n(&a.list));
  call_native(t, reinterpret_cast<void*>(Function));
}

// Files. Four flags of open have other values.
int flags(int f) { return (f & ~0x3c000) | (f & 0xc000) << 2 | (f & 0x30000) >> 2; }

struct GuestStat {
  u64 dev, ino;
  u32 mode, nlink, uid, gid;
  u64 rdev, pad;
  int64_t size;
  int blksize, pad2;
  int64_t blocks;
  timespec atim, mtim, ctim;
  u64 unused;
};
static_assert(sizeof(GuestStat) == 128);

void convert(const struct stat& s, u64 to) {
  *p<GuestStat>(to) = {s.st_dev, s.st_ino, s.st_mode, static_cast<u32>(s.st_nlink), s.st_uid, s.st_gid, s.st_rdev, 0, s.st_size,
                       static_cast<int>(s.st_blksize), 0, s.st_blocks, s.st_atim, s.st_mtim, s.st_ctim, 0};
}

template <int At>
void with_stat(Thread& t) {
  struct stat s;
  const u64 to = t.x(At);
  t.x(At, n(&s));
  call_native(t, p<void>(t.called));
  if (static_cast<int>(t.x(0)) == 0) convert(s, to);
}

struct GuestEvent { u32 events, pad; u64 data; };

int wait_events(int fd, u64 to, int count, int timeout, const sigset64_t* mask) {
  if (count <= 0 || count > 1 << 16) return errno = EINVAL, -1;
  std::vector<epoll_event> events(count);
  const int found = epoll_pwait64(fd, events.data(), count, timeout, mask);
  for (int i = 0; i < found; i++) p<GuestEvent>(to)[i] = {events[i].events, 0, events[i].data.u64};
  return found;
}

int control_events(int fd, int op, int target, u64 event) {
  if (!event) return epoll_ctl(fd, op, target, nullptr);
  epoll_event e{p<GuestEvent>(event)->events, {}};
  e.data.u64 = p<GuestEvent>(event)->data;
  return epoll_ctl(fd, op, target, &e);
}

constexpr u32 kFeatures = 0x1fb | 1 << 15;  // FP ASIMD AES PMULL SHA1 SHA2 CRC32 ATOMICS, LRCPC

int processor_file() {
  std::string text;
  for (long i = 0; i < sysconf(_SC_NPROCESSORS_ONLN); i++) {
    text += "processor\t: " + std::to_string(i) +
            "\nBogoMIPS\t: 48.00\nFeatures\t: fp asimd aes pmull sha1 sha2 crc32 atomics lrcpc\n"
            "CPU implementer\t: 0x41\nCPU architecture: 8\nCPU variant\t: 0x1\nCPU part\t: 0xd0b\nCPU revision\t: 0\n\n";
  }
  const int fd = memfd_create("cpuinfo", MFD_CLOEXEC);
  if (fd >= 0) {
    write(fd, text.data(), text.size());
    lseek(fd, 0, SEEK_SET);
  }
  return fd;
}

bool is_processor_file(u64 path) { return path && !strcmp(p<char>(path), "/proc/cpuinfo"); }

template <int Path>
void open_file(Thread& t) {
  if (is_processor_file(t.x(Path))) return t.x(0, processor_file());
  t.x(Path + 1, flags(t.x(Path + 1)));
  call_native(t, p<void>(t.called));
}

// Memory. Code of the guest is never executable for the processor.
u64 map(u64 at, size_t size, int protection, int how, int fd, off_t offset) {
  void* r = mmap(p<void>(at), size, protection & ~PROT_EXEC, how, fd, offset);
  if (r != MAP_FAILED) set_guest_code(n(r), size, protection & PROT_EXEC);
  if (r != MAP_FAILED && how & MAP_FIXED) discard_code(n(r), size);
  return n(r);
}

int protect(u64 at, size_t size, int protection) {
  const int r = mprotect(p<void>(at), size, protection & ~PROT_EXEC);
  if (r == 0) {
    // Without the right, the code is about to change.
    set_guest_code(at, size, protection & PROT_EXEC);
    discard_code(at, size);
  }
  return r;
}

int unmap(u64 at, size_t size) {
  // First, because another thread may get the same place at once.
  if (at % 4096 == 0 && size && at + size > at) {
    set_guest_code(at, size, false);
    discard_code(at, size);
  }
  return munmap(p<void>(at), size);
}

// Signals
struct sigaction handlers[65];

bool is_fault(int s) { return s == SIGSEGV || s == SIGBUS || s == SIGILL || s == SIGFPE || s == SIGTRAP || s == SIGABRT; }

// Faults must always arrive: the runtime and the translation answer some, and
// the kernel ends a process at once when a fault is blocked.
u64 without_faults(u64 mask) {
  for (int s = 1; s < 64; s++) if (is_fault(s)) mask &= ~(u64{1} << (s - 1));
  return mask;
}

// What a handler wants blocked while it runs.
u64 blocked_by(int s, const struct sigaction& action) {
  u64 mask = 0;
  memcpy(&mask, &action.sa_mask, sizeof action.sa_mask < 8 ? sizeof action.sa_mask : 8);
  if (!(action.sa_flags & SA_NODEFER)) mask |= u64{1} << (s - 1);
  return without_faults(mask);
}

void on_signal(int s, siginfo_t* info, void*) {
  if (!postpone_signal(s)) hand_over_signal(s, info);
}

int set_action(int s, const struct sigaction* wanted, struct sigaction* old) {
  if (s < 1 || s > 63) return errno = EINVAL, -1;
  const struct sigaction before = handlers[s];
  if (wanted) {
    const bool own = wanted->sa_handler != SIG_DFL && wanted->sa_handler != SIG_IGN;
    // guest_fault hands these over, with the registers of the guest.
    if (!is_fault(s)) {
      struct sigaction native = *wanted;
      if (own) {
        native.sa_sigaction = on_signal;
        native.sa_flags |= SA_SIGINFO;
        const u64 mask = blocked_by(s, *wanted);
        memcpy(&native.sa_mask, &mask, sizeof native.sa_mask < 8 ? sizeof native.sa_mask : 8);
      }
      if (sigaction(s, &native, nullptr)) return -1;
    }
    handlers[s] = *wanted;
  }
  if (old) *old = before;
  return 0;
}

int signal_stack(u64 wanted, u64 old) {
  Thread& t = self();
  const stack_t before{p<void>(t.signal_stack), t.signal_stack ? 0 : SS_DISABLE, t.signal_stack_size};
  if (wanted) {
    const stack_t next = *p<stack_t>(wanted);
    if (next.ss_flags & SS_DISABLE) {
      t.signal_stack = t.signal_stack_size = 0;
    } else {
      if (next.ss_size < 2048) return errno = ENOMEM, -1;
      t.signal_stack = n(next.ss_sp);
      t.signal_stack_size = next.ss_size;
    }
  }
  if (old) *p<stack_t>(old) = before;
  return 0;
}

// The same as the function, in the layout of the kernel.
struct KernelAction {
  u64 handler, flags, restorer, mask;
};
int set_kernel_action(int s, u64 wanted, u64 old) {
  struct sigaction next{}, before{};
  if (wanted) {
    const auto& k = *p<KernelAction>(wanted);
    next.sa_handler = p<void(int)>(k.handler);
    next.sa_flags = k.flags & ~u64{0x04000000};  // SA_RESTORER
    memcpy(&next.sa_mask, &k.mask, sizeof next.sa_mask < 8 ? sizeof next.sa_mask : 8);
  }
  if (set_action(s, wanted ? &next : nullptr, &before)) return -1;
  if (old) {
    KernelAction k{n(p<void>(reinterpret_cast<u64>(before.sa_handler))), static_cast<u64>(static_cast<u32>(before.sa_flags)), 0, 0};
    memcpy(&k.mask, &before.sa_mask, sizeof before.sa_mask < 8 ? sizeof before.sa_mask : 8);
    *p<KernelAction>(old) = k;
  }
  return 0;
}

// Go blocks all signals for a moment, past libc.
int block_signals(int how, u64 wanted, u64 old, size_t size) {
  u64 mask = 0;
  if (wanted) {
    if (size != sizeof mask) return errno = EINVAL, -1;
    mask = *p<u64>(wanted);
    if (how != SIG_UNBLOCK) mask = without_faults(mask);
  }
  return syscall(SYS_rt_sigprocmask, how, wanted ? &mask : nullptr, old, size);
}

struct GuestContext {
  u64 flags, link;
  stack_t stack;
  u64 mask;
  unsigned char unused[128 - 8];
  alignas(16) u64 fault_address;
  u64 x[31], sp, pc, pstate;
  alignas(16) u32 magic, size, fpsr, fpcr;  // fpsimd_context
  u64 v[32][2];
  u64 end[2];
};

// setjmp
constexpr int kKept = 12;  // x19 to x30

void set_jump(Thread& t) {
  u64* b = p<u64>(t.x(0));
  for (int i = 0; i < kKept; i++) b[i] = t.x(19 + i);
  b[kKept] = t.x(A64_SP);
  for (int i = 0; i < 8; i++) {
    u64 v[2];
    a64_get_vector(t.cpu, 8 + i, v);
    b[kKept + 1 + i] = v[0];
  }
  t.x(0, 0);
}

void long_jump(Thread& t) {
  t.in_fault = false;  // Perhaps this leaves its handler.
  const u64* b = p<u64>(t.x(0));
  const int value = t.x(1);
  for (int i = 0; i < kKept; i++) t.x(19 + i, b[i]);
  t.x(A64_SP, b[kKept]);
  for (int i = 0; i < 8; i++) {
    const u64 v[2] = {b[kKept + 1 + i], 0};
    a64_set_vector(t.cpu, 8 + i, v);
  }
  t.x(0, value ? value : 1);
  t.x(A64_PC, t.x(30));
}

// Threads
struct Start { u64 function, argument; char* stack; size_t size; };

void* start_thread(void* data) {
  const Start s = *static_cast<Start*>(data);
  delete static_cast<Start*>(data);
  start_thread_state(s.stack, s.size);
  void* result = p<void>(call_guest(s.function, &s.argument, 1));
  run_thread_exit(self());
  return result;
}

void create_thread(Thread& t) {
  pthread_attr_t attr;
  if (t.x(1)) attr = *p<pthread_attr_t>(t.x(1));
  else pthread_attr_init(&attr);
  auto* s = new Start{t.x(2), t.x(3), static_cast<char*>(attr.stack_base), attr.stack_size};
  attr.stack_base = nullptr;
  // The native side needs room of its own.
  if (attr.stack_size < 1 << 20) attr.stack_size = 1 << 20;
  const int r = pthread_create(p<pthread_t>(t.x(0)), &attr, start_thread, s);
  if (r) delete s;
  t.x(0, r);
}

void thread_attributes(Thread& t) {
  const bool own = pthread_equal(t.x(0), pthread_self());
  auto* attr = p<pthread_attr_t>(t.x(1));
  call_native(t, p<void>(t.called));
  if (own && t.x(0) == 0) {
    attr->stack_base = t.stack;
    attr->stack_size = t.stack_size;
  }
}

// Libraries
char main_program;

Library* handle(u64 h) { return h == 0 || h == ~u64{0} || h == n(&main_program) ? nullptr : p<Library>(h); }

void open_library(Thread& t) {
  const char* name = p<char>(t.x(0));
  t.x(0, name ? n(load_library(name)) : n(&main_program));
}

void open_library_extended(Thread& t) {
  const auto* info = p<android_dlextinfo>(t.x(2));
  if (info && info->flags & ANDROID_DLEXT_USE_LIBRARY_FD && !(info->flags & ANDROID_DLEXT_USE_LIBRARY_FD_OFFSET)) {
    t.x(0, n(load_library(("/proc/self/fd/" + std::to_string(info->library_fd)).c_str())));
  } else {
    open_library(t);
  }
}

// Direct system calls
struct Call { short guest, native; };
constexpr Call calls[] = {
  {17, SYS_getcwd}, {19, SYS_eventfd2}, {20, SYS_epoll_create1}, {23, SYS_dup}, {24, SYS_dup3}, {26, SYS_inotify_init1}, {27, SYS_inotify_add_watch},
  {28, SYS_inotify_rm_watch}, {29, SYS_ioctl}, {32, SYS_flock}, {34, SYS_mkdirat}, {35, SYS_unlinkat}, {36, SYS_symlinkat}, {37, SYS_linkat},
  {38, SYS_renameat}, {43, SYS_statfs}, {44, SYS_fstatfs}, {45, SYS_truncate}, {46, SYS_ftruncate}, {47, SYS_fallocate}, {48, SYS_faccessat},
  {49, SYS_chdir}, {50, SYS_fchdir}, {52, SYS_fchmod}, {53, SYS_fchmodat}, {57, SYS_close}, {61, SYS_getdents64}, {62, SYS_lseek}, {63, SYS_read},
  {64, SYS_write}, {65, SYS_readv}, {66, SYS_writev}, {67, SYS_pread64}, {68, SYS_pwrite64}, {71, SYS_sendfile}, {72, SYS_pselect6}, {73, SYS_ppoll},
  {78, SYS_readlinkat}, {81, SYS_sync}, {82, SYS_fsync}, {83, SYS_fdatasync}, {85, SYS_timerfd_create}, {86, SYS_timerfd_settime},
  {87, SYS_timerfd_gettime}, {88, SYS_utimensat}, {90, SYS_capget}, {93, SYS_exit}, {94, SYS_exit_group}, {95, SYS_waitid}, {98, SYS_futex},
  {101, SYS_nanosleep}, {113, SYS_clock_gettime}, {114, SYS_clock_getres}, {115, SYS_clock_nanosleep}, {118, SYS_sched_setparam},
  {119, SYS_sched_setscheduler}, {120, SYS_sched_getscheduler}, {121, SYS_sched_getparam}, {122, SYS_sched_setaffinity}, {123, SYS_sched_getaffinity},
  {124, SYS_sched_yield}, {125, SYS_sched_get_priority_max}, {126, SYS_sched_get_priority_min}, {129, SYS_kill}, {130, SYS_tkill}, {131, SYS_tgkill},
  {136, SYS_rt_sigpending}, {140, SYS_setpriority}, {141, SYS_getpriority}, {153, SYS_times}, {155, SYS_getpgid},
  {163, SYS_getrlimit}, {165, SYS_getrusage}, {166, SYS_umask}, {167, SYS_prctl}, {168, SYS_getcpu}, {169, SYS_gettimeofday}, {172, SYS_getpid},
  {173, SYS_getppid}, {174, SYS_getuid}, {175, SYS_geteuid}, {176, SYS_getgid}, {177, SYS_getegid}, {178, SYS_gettid}, {179, SYS_sysinfo},
  {198, SYS_socket}, {199, SYS_socketpair}, {200, SYS_bind}, {201, SYS_listen}, {202, SYS_accept}, {203, SYS_connect}, {204, SYS_getsockname},
  {205, SYS_getpeername}, {206, SYS_sendto}, {207, SYS_recvfrom}, {208, SYS_setsockopt}, {209, SYS_getsockopt}, {210, SYS_shutdown},
  {211, SYS_sendmsg}, {212, SYS_recvmsg}, {216, SYS_mremap}, {227, SYS_msync}, {228, SYS_mlock}, {229, SYS_munlock}, {232, SYS_mincore},
  {233, SYS_madvise}, {242, SYS_accept4}, {243, SYS_recvmmsg}, {260, SYS_wait4}, {261, SYS_prlimit64}, {269, SYS_sendmmsg},
  {270, SYS_process_vm_readv}, {274, SYS_sched_setattr}, {275, SYS_sched_getattr}, {276, SYS_renameat2}, {277, SYS_seccomp}, {278, SYS_getrandom},
  {279, SYS_memfd_create}, {283, SYS_membarrier}, {291, SYS_statx}, {293, SYS_rseq},
};

long system_call(long number, const u64* a) {
  switch (number) {
    case 21: return control_events(a[0], a[1], a[2], a[3]);
    case 22: return wait_events(a[0], a[1], a[2], a[3], p<sigset64_t>(a[4]));
    case 25: {
      const bool set = a[1] == F_SETFL;
      const long r = fcntl(a[0], a[1], set ? flags(a[2]) : a[2]);
      return a[1] == F_GETFL && r >= 0 ? flags(r) : r;
    }
    case 56: return is_processor_file(a[1]) ? processor_file() : syscall(SYS_openat, a[0], a[1], flags(a[2]), a[3]);
    case 59: return pipe2(p<int>(a[0]), flags(a[1]));
    case 79: case 80: {
      struct stat s;
      const int r = number == 79 ? fstatat(a[0], p<char>(a[1]), &s, a[3]) : fstat(a[0], &s);
      if (r == 0) convert(s, a[number == 79 ? 2 : 1]);
      return r;
    }
    case 132: return signal_stack(a[0], a[1]);
    case 134: return set_kernel_action(a[0], a[1], a[2]);
    case 135: return block_signals(a[0], a[1], a[2], a[3]);
    case 160: {
      const int r = uname(p<utsname>(a[0]));
      if (r == 0) strcpy(p<utsname>(a[0])->machine, "aarch64");
      return r;
    }
    case 215: return unmap(a[0], a[1]);
    case 222: return map(a[0], a[1], a[2], a[3], a[4], a[5]);
    case 226: return protect(a[0], a[1], a[2]);
  }
  if (number >= 424) return syscall(number, a[0], a[1], a[2], a[3], a[4], a[5]);  // the same everywhere
  for (const Call& c : calls) {
    if (c.guest == number) return syscall(c.native, a[0], a[1], a[2], a[3], a[4], a[5]);
  }
  note("system call %ld is not supported", number);
  return errno = ENOSYS, -1;
}

// Floating point environment. Bits of the flags and modes differ.
int round_mode(Thread& t) { return t.x(A64_FPCR) >> 22 & 3; }
void set_flags(Thread& t, int clear, int set) { t.x(A64_FPSR, (t.x(A64_FPSR) & ~u64(clear)) | set); }

void at_thread_exit(Thread& t) {
  t.at_exit.push_back({t.x(0), t.x(1)});
  t.x(0, 0);
}

template <auto Spawn>
void start_program(Thread& t) {
  t.x(0, Spawn(p<pid_t>(t.x(0)), p<char>(t.x(1)), p<const posix_spawn_file_actions_t>(t.x(2)), p<const posix_spawnattr_t>(t.x(3)),
               p<char*>(t.x(4)), p<char*>(t.x(5))));
}

const std::unordered_map<std::string_view, Special> table = {
  {"abort", [](Thread& t) {
    note("abort called by:");
    show_calls(t);
    abort();
  }},
  {"svc", [](Thread& t) {
    const u64 a[] = {t.x(0), t.x(1), t.x(2), t.x(3), t.x(4), t.x(5)};
    const long r = system_call(t.x(8), a);
    t.x(0, r == -1 ? -errno : r);
  }},
  {"syscall", [](Thread& t) {
    const u64 a[] = {t.x(1), t.x(2), t.x(3), t.x(4), t.x(5), t.x(6)};
    t.x(0, system_call(static_cast<int>(t.x(0)), a));
  }},

  {"vprintf", print_list<0, 1>}, {"vfprintf", print_list<1, 2>}, {"vsprintf", print_list<1, 2>}, {"vsnprintf", print_list<2, 3>}, {"vdprintf", print_list<1, 2>},
  {"vasprintf", print_list<1, 2>}, {"vscanf", with_list<1>}, {"vfscanf", with_list<2>}, {"vsscanf", with_list<2>}, {"vwprintf", with_list<1>},
  {"vfwprintf", with_list<2>}, {"vswprintf", with_list<3>}, {"vwscanf", with_list<1>}, {"vfwscanf", with_list<2>}, {"vswscanf", with_list<2>},
  {"__vsnprintf_chk", print_list<4, 5>}, {"__vsprintf_chk", print_list<3, 4>}, {"vsyslog", print_list<1, 2>}, {"__android_log_vprint", print_list<2, 3>},
  {"vwarn", with_list<1>}, {"vwarnx", with_list<1>}, {"verr", with_list<2>}, {"verrx", with_list<2>},

  {"printf", print<0, 1, vprintf>}, {"fprintf", print<1, 2, vfprintf>}, {"sprintf", print<1, 2, static_cast<int (*)(char*, const char*, va_list)>(vsprintf)>},
  {"snprintf", print<2, 3, static_cast<int (*)(char*, size_t, const char*, va_list)>(vsnprintf)>}, {"dprintf", print<1, 2, vdprintf>},
  {"asprintf", print<1, 2, vasprintf>}, {"__android_log_print", print<2, 3, __android_log_vprint>},

  {"qsort", with_callbacks<3>}, {"bsearch", with_callbacks<4>}, {"lfind", with_callbacks<4>}, {"lsearch", with_callbacks<4>},
  {"tsearch", with_callbacks<2>}, {"tfind", with_callbacks<2>}, {"tdelete", with_callbacks<2>}, {"twalk", with_callbacks<1>}, {"tdestroy", with_callbacks<1>},
  {"scandir", with_callbacks<2, 3>}, {"scandir64", with_callbacks<2, 3>}, {"atexit", with_callbacks<0>}, {"at_quick_exit", with_callbacks<0>},
  {"__cxa_atexit", with_callbacks<0>}, {"__cxa_thread_atexit_impl", at_thread_exit}, {"__cxa_thread_atexit", at_thread_exit}, {"pthread_atfork", with_callbacks<0, 1, 2>},
  {"__register_atfork", with_callbacks<0, 1, 2>}, {"pthread_once", with_callbacks<1>}, {"pthread_key_create", with_callbacks<1>},
  {"tss_create", with_callbacks<1>}, {"call_once", with_callbacks<1>}, {"__pthread_cleanup_push", with_callbacks<1>},
  {"AMediaCodec_setOnFrameRendered", with_callbacks<1>}, {"glDebugMessageCallback", with_callbacks<0>}, {"glDebugMessageCallbackKHR", with_callbacks<0>},
  {"ALooper_addFd", with_callbacks<4>}, {"AChoreographer_postFrameCallback", with_callbacks<1>}, {"AChoreographer_postFrameCallback64", with_callbacks<1>},
  {"AAudioStreamBuilder_setDataCallback", with_callbacks<1>}, {"AAudioStreamBuilder_setErrorCallback", with_callbacks<1>},

  {"stat", with_stat<1>}, {"stat64", with_stat<1>}, {"lstat", with_stat<1>}, {"lstat64", with_stat<1>}, {"fstat", with_stat<1>}, {"fstat64", with_stat<1>},
  {"fstatat", with_stat<2>}, {"fstatat64", with_stat<2>},
  {"open", open_file<0>}, {"open64", open_file<0>}, {"__open_2", open_file<0>},
  {"openat", open_file<1>}, {"openat64", open_file<1>}, {"__openat_2", open_file<1>},
  {"fopen", [](Thread& t) {
    if (is_processor_file(t.x(0))) return t.x(0, n(fdopen(processor_file(), "r")));
    call_native(t, p<void>(t.called));
  }},
  {"pipe2", [](Thread& t) { t.x(0, pipe2(p<int>(t.x(0)), flags(t.x(1)))); }},
  {"fcntl", [](Thread& t) {
    const u64 a[] = {t.x(0), static_cast<u32>(t.x(1)), t.x(2)};
    t.x(0, system_call(25, a));
  }},
  {"epoll_ctl", [](Thread& t) { t.x(0, control_events(t.x(0), t.x(1), t.x(2), t.x(3))); }},
  {"epoll_wait", [](Thread& t) { t.x(0, wait_events(t.x(0), t.x(1), t.x(2), t.x(3), nullptr)); }},
  {"epoll_pwait", [](Thread& t) { t.x(0, wait_events(t.x(0), t.x(1), t.x(2), t.x(3), p<sigset64_t>(t.x(4)))); }},
  {"epoll_pwait64", [](Thread& t) { t.x(0, wait_events(t.x(0), t.x(1), t.x(2), t.x(3), p<sigset64_t>(t.x(4)))); }},

  {"mmap", [](Thread& t) { t.x(0, map(t.x(0), t.x(1), t.x(2), t.x(3), t.x(4), t.x(5))); }},
  {"mmap64", [](Thread& t) { t.x(0, map(t.x(0), t.x(1), t.x(2), t.x(3), t.x(4), t.x(5))); }},
  {"mprotect", [](Thread& t) { t.x(0, protect(t.x(0), t.x(1), t.x(2))); }},
  {"munmap", [](Thread& t) { t.x(0, unmap(t.x(0), t.x(1))); }},

  // A handler may bring new code, and translating it takes memory, too. It must
  // not begin while this thread is inside of the allocator.
  {"malloc", [](Thread& t) { const SignalsWait wait; t.x(0, n(malloc(t.x(0)))); }},
  {"calloc", [](Thread& t) { const SignalsWait wait; t.x(0, n(calloc(t.x(0), t.x(1)))); }},
  {"realloc", [](Thread& t) { const SignalsWait wait; t.x(0, n(realloc(p<void>(t.x(0)), t.x(1)))); }},
  {"free", [](Thread& t) { const SignalsWait wait; free(p<void>(t.x(0))); }},
  {"memalign", [](Thread& t) { const SignalsWait wait; t.x(0, n(memalign(t.x(0), t.x(1)))); }},
  {"aligned_alloc", [](Thread& t) { const SignalsWait wait; t.x(0, n(aligned_alloc(t.x(0), t.x(1)))); }},
  {"posix_memalign", [](Thread& t) { const SignalsWait wait; t.x(0, posix_memalign(p<void*>(t.x(0)), t.x(1), t.x(2))); }},

  {"sigaction", [](Thread& t) { t.x(0, set_action(t.x(0), p<struct sigaction>(t.x(1)), p<struct sigaction>(t.x(2)))); }},
  {"sigaction64", [](Thread& t) { t.x(0, set_action(t.x(0), p<struct sigaction>(t.x(1)), p<struct sigaction>(t.x(2)))); }},
  {"signal", [](Thread& t) {
    struct sigaction wanted{}, old;
    wanted.sa_handler = p<void(int)>(t.x(1));
    wanted.sa_flags = SA_RESTART;
    t.x(0, set_action(t.x(0), &wanted, &old) ? ~u64{0} : n(p<void>(reinterpret_cast<u64>(old.sa_handler))));
  }},
  {"sigaltstack", [](Thread& t) { t.x(0, signal_stack(t.x(0), t.x(1))); }},

  {"setjmp", set_jump}, {"_setjmp", set_jump}, {"sigsetjmp", set_jump},
  {"longjmp", long_jump}, {"_longjmp", long_jump}, {"siglongjmp", long_jump},

  // The child of vfork would work with the registers of its parent, which are memory here.
  {"vfork", [](Thread& t) { t.x(0, fork()); }},
  // These start ARM64 programs too, see native/programs.cpp.
  {"execve", [](Thread& t) { t.x(0, execve(p<char>(t.x(0)), p<char*>(t.x(1)), p<char*>(t.x(2)))); }},
  {"execv", [](Thread& t) { t.x(0, execv(p<char>(t.x(0)), p<char*>(t.x(1)))); }},
  {"execvp", [](Thread& t) { t.x(0, execvp(p<char>(t.x(0)), p<char*>(t.x(1)))); }},
  {"execvpe", [](Thread& t) { t.x(0, execvpe(p<char>(t.x(0)), p<char*>(t.x(1)), p<char*>(t.x(2)))); }},
  {"posix_spawn", start_program<posix_spawn>}, {"posix_spawnp", start_program<posix_spawnp>},
  {"__libc_init", start_main},
  {"pthread_create", create_thread}, {"pthread_getattr_np", thread_attributes},

  {"dlopen", open_library}, {"android_dlopen_ext", open_library_extended},
  {"dlsym", [](Thread& t) { t.x(0, find_symbol(handle(t.x(0)), p<char>(t.x(1)))); }},
  {"dlvsym", [](Thread& t) { t.x(0, find_symbol(handle(t.x(0)), p<char>(t.x(1)))); }},
  {"dlclose", [](Thread& t) { t.x(0, 0); }},
  {"dlerror", [](Thread& t) { t.x(0, n(load_error())); }},
  {"dladdr", [](Thread& t) {
    if (find_address(t.x(0), p<void>(t.x(1)))) t.x(0, 1);
    else call_native(t, p<void>(t.called));
  }},
  {"dl_iterate_phdr", [](Thread& t) { t.x(0, each_library(p<int(dl_phdr_info*, size_t, void*)>(t.x(0)), p<void>(t.x(1)))); }},
  {"__tlsdesc", [](Thread& t) {
    const u64 where = p<u64>(t.x(0))[1];
    const size_t module = where >> 48;
    // A weak variable without definition has the address 0.
    t.x(0, (module ? n(tls_block(t, module)) + (where & 0xffffffffffff) : 0) - t.x(A64_TPIDR));
  }},
  {"__tls_get_addr", [](Thread& t) {
    const u64* where = p<u64>(t.x(0));
    t.x(0, where[0] ? n(tls_block(t, where[0])) + where[1] : 0);
  }},
  // Stacks of the guest mean nothing to the native unwinder.
  {"_Unwind_Backtrace", [](Thread& t) { t.x(0, 5); }},

  {"getauxval", [](Thread& t) {
    if (t.x(0) == 16) t.x(0, kFeatures);
    else if (t.x(0) == 26) t.x(0, 0);
    else call_native(t, p<void>(t.called));
  }},
  {"uname", [](Thread& t) {
    const u64 a[] = {t.x(0)};
    t.x(0, system_call(160, a));
  }},

  {"fegetround", [](Thread& t) { t.x(0, round_mode(t)); }},
  {"fesetround", [](Thread& t) {
    if (t.x(0) > 3) return t.x(0, 1);
    t.x(A64_FPCR, (t.x(A64_FPCR) & ~u64(3 << 22)) | t.x(0) << 22);
    t.x(0, 0);
  }},
  {"feclearexcept", [](Thread& t) { set_flags(t, t.x(0) & 31, 0); t.x(0, 0); }},
  {"feraiseexcept", [](Thread& t) { set_flags(t, 0, t.x(0) & 31); t.x(0, 0); }},
  {"fetestexcept", [](Thread& t) { t.x(0, t.x(A64_FPSR) & t.x(0) & 31); }},
  {"fegetexceptflag", [](Thread& t) { *p<u32>(t.x(0)) = t.x(A64_FPSR) & t.x(1) & 31; t.x(0, 0); }},
  {"fesetexceptflag", [](Thread& t) { set_flags(t, t.x(1) & 31, *p<u32>(t.x(0)) & t.x(1) & 31); t.x(0, 0); }},
  {"fegetenv", [](Thread& t) { u32* e = p<u32>(t.x(0)); e[0] = t.x(A64_FPCR); e[1] = t.x(A64_FPSR); t.x(0, 0); }},
  {"feholdexcept", [](Thread& t) { u32* e = p<u32>(t.x(0)); e[0] = t.x(A64_FPCR); e[1] = t.x(A64_FPSR); set_flags(t, 31, 0); t.x(0, 0); }},
  {"fesetenv", [](Thread& t) {
    const u32 none[2] = {}, *e = t.x(0) == ~u64{0} ? none : p<u32>(t.x(0));
    t.x(A64_FPCR, e[0]); t.x(A64_FPSR, e[1]); t.x(0, 0);
  }},
  {"feupdateenv", [](Thread& t) {
    const u32 none[2] = {}, *e = t.x(0) == ~u64{0} ? none : p<u32>(t.x(0));
    t.x(A64_FPCR, e[0]); t.x(A64_FPSR, e[1] | (t.x(A64_FPSR) & 31)); t.x(0, 0);
  }},
};

const char* (*method_shorty)(JNIEnv*, jmethodID);

template <class T>
void small_result(Thread& t) {
  call_native(t, p<void>(t.called));
  t.x(0, static_cast<u32>(static_cast<T>(t.x(0))));
}

// Lists of a Java method: its description tells the types.
template <int At, auto Member>
void call_java(Thread& t) {
  auto* env = p<JNIEnv>(t.x(0));
  std::string kinds;
  const char* shorty = method_shorty(env, p<_jmethodID>(t.x(At - 1)));
  const char result = *shorty;
  for (const char* s = shorty + 1; *s; s++) kinds += *s == 'F' || *s == 'D' ? 'f' : 'i';
  Arguments a(*p<GuestList>(t.x(At)), kinds);
  t.x(At, n(&a.list));
  call_native(t, reinterpret_cast<void*>(env->functions->*Member));
  switch (result) {
    case 'Z': return t.x(0, static_cast<jboolean>(t.x(0)));
    case 'B': return t.x(0, static_cast<u32>(static_cast<jbyte>(t.x(0))));
    case 'C': return t.x(0, static_cast<jchar>(t.x(0)));
    case 'S': return t.x(0, static_cast<u32>(static_cast<jshort>(t.x(0))));
  }
}

template <int At, auto Member>
void call_java_direct(Thread& t) {
  u64 general[8];
  alignas(16) u64 vector[8][2];
  for (int i = 0; i < 8; i++) {
    general[i] = t.x(i);
    a64_get_vector(t.cpu, i, vector[i]);
  }
  GuestList list{t.x(A64_SP), n(general + 8), n(vector + 8), -8 * (8 - At), -128};
  t.x(At, n(&list));
  call_java<At, Member>(t);
}

void register_natives(Thread& t) {
  auto* env = p<JNIEnv>(t.x(0));
  const auto* methods = p<JNINativeMethod>(t.x(2));
  const int count = t.x(3);
  std::vector<JNINativeMethod> native(methods, methods + (count > 0 ? count : 0));
  for (auto& m : native) {
    if (!is_guest(n(m.fnPtr))) continue;
    std::string shorty = "V";
    const char* s = strchr(m.signature, '(');
    for (s = s ? s + 1 : ""; *s && *s != ')'; s++) {
      const bool array = *s == '[';
      while (*s == '[') s++;
      if (*s == 'L') while (*s && *s != ';') s++;
      if (!*s) break;
      shorty += array || *s == ';' ? 'L' : *s;
    }
    m.fnPtr = callable(n(m.fnPtr), shorty.c_str());
  }
  t.x(0, env->functions->RegisterNatives(env, p<_jclass>(t.x(1)), native.data(), count));
}

}  // namespace

Special special_by_name(const char* name) {
  const auto it = table.find(name);
  return it == table.end() ? nullptr : it->second;
}

void add_jni(void* env, const char* (*shorty)(void*, void*)) {
  method_shorty = reinterpret_cast<const char* (*)(JNIEnv*, jmethodID)>(shorty);
  const JNINativeInterface* f = static_cast<JNIEnv*>(env)->functions;
#define ONE(Name, At) \
  add_special(reinterpret_cast<void*>(f->Name##V), call_java<At, &JNINativeInterface::Name##V>); \
  add_special(reinterpret_cast<void*>(f->Name), call_java_direct<At, &JNINativeInterface::Name##V>);
#define TYPE(T) ONE(Call##T##Method, 3) ONE(CallStatic##T##Method, 3) ONE(CallNonvirtual##T##Method, 4)
  TYPE(Object) TYPE(Boolean) TYPE(Byte) TYPE(Char) TYPE(Short) TYPE(Int) TYPE(Long) TYPE(Float) TYPE(Double) TYPE(Void)
  ONE(NewObject, 3)
  // Compilers for ARM64 may rely on the unused bits of a small result.
#define SMALL(Name, Type) add_special(reinterpret_cast<void*>(f->Name), small_result<Type>);
  SMALL(ExceptionCheck, jboolean) SMALL(IsSameObject, jboolean) SMALL(IsInstanceOf, jboolean) SMALL(IsAssignableFrom, jboolean)
#define FIELD(Name, Type) SMALL(Get##Name##Field, Type) SMALL(GetStatic##Name##Field, Type) \
  SMALL(Call##Name##MethodA, Type) SMALL(CallStatic##Name##MethodA, Type) SMALL(CallNonvirtual##Name##MethodA, Type)
  FIELD(Boolean, jboolean) FIELD(Byte, jbyte) FIELD(Char, jchar) FIELD(Short, jshort)
  add_special(reinterpret_cast<void*>(f->RegisterNatives), register_natives);
}

namespace {
// What the handler sees, on its stack: siginfo_t, right behind it the context.
static_assert(sizeof(siginfo_t) == 128);
GuestContext* put_context(Thread& t, const struct sigaction& action, const siginfo_t& info) {
  const u64 sp = t.x(A64_SP);
  const bool other = action.sa_flags & SA_ONSTACK && t.signal_stack && sp - t.signal_stack >= t.signal_stack_size;
  auto* c = p<GuestContext>(((other ? t.signal_stack + t.signal_stack_size : sp) - sizeof(GuestContext) - 256) & ~u64{15});
  memset(c, 0, sizeof *c);
  for (int i = 0; i < 31; i++) c->x[i] = t.x(i);
  c->sp = sp;
  c->pc = t.x(A64_PC);
  c->pstate = t.x(A64_NZCV);
  c->magic = 0x46508001;
  c->size = 528;
  c->fpsr = t.x(A64_FPSR);
  c->fpcr = t.x(A64_FPCR);
  for (int i = 0; i < 32; i++) a64_get_vector(t.cpu, i, c->v[i]);
  *p<siginfo_t>(n(c) - sizeof(siginfo_t)) = info;
  t.x(A64_SP, n(c) - sizeof(siginfo_t));
  return c;
}

// A handler may change what it interrupted.
void take_context(Thread& t, const GuestContext* c) {
  for (int i = 0; i < 31; i++) t.x(i, c->x[i]);
  t.x(A64_SP, c->sp);
  t.x(A64_PC, c->pc);
  t.x(A64_NZCV, c->pstate);
  t.x(A64_FPSR, c->fpsr);
  t.x(A64_FPCR, c->fpcr);
  for (int i = 0; i < 32; i++) a64_set_vector(t.cpu, i, c->v[i]);
}

bool has_handler(int s) { return handlers[s].sa_handler != SIG_DFL && handlers[s].sa_handler != SIG_IGN; }
}  // namespace

// No other signal may come while registers are saved or taken back: its handler
// would use the same place of the stack, and what it changes would be lost.
u64 block_all() {
  const u64 all = without_faults(~u64{0});
  u64 before = 0;
  syscall(SYS_rt_sigprocmask, SIG_SETMASK, &all, &before, sizeof all);
  return before;
}

void set_blocked(u64 mask) { syscall(SYS_rt_sigprocmask, SIG_SETMASK, &mask, nullptr, sizeof mask); }

// While the thread is in a native function, or later, between two blocks and
// without info.
void deliver_signal(Thread& t, int s, void* info) {
  const struct sigaction action = handlers[s];
  if (!has_handler(s)) return;
  if (action.sa_flags & SA_RESETHAND) handlers[s].sa_handler = SIG_DFL;
  siginfo_t made{};
  made.si_signo = s;
  // The kernel blocks signals only while the native handler runs. One that is
  // answered later has to do that itself, or handlers pile up on their stack.
  const u64 before = block_all();
  GuestContext* c = put_context(t, action, info ? *static_cast<siginfo_t*>(info) : made);
  if (!info) c->mask = before;
  set_blocked(info ? before : before | blocked_by(s, action));
  const u64 args[] = {static_cast<u64>(s), t.x(A64_SP), n(c)};
  call_guest(n(p<void>(reinterpret_cast<u64>(action.sa_sigaction))), args, 3);
  block_all();
  const u64 after = without_faults(c->mask);
  take_context(t, c);
  if (!info) set_blocked(after);  // else the kernel does it
}

bool handles_fault(int s) { return has_handler(s); }

void enter_fault_handler(Thread& t) {
  const int s = t.fault;
  const struct sigaction action = handlers[s];
  if (action.sa_flags & SA_RESETHAND) handlers[s].sa_handler = SIG_DFL;
  const auto& info = *reinterpret_cast<const siginfo_t*>(t.fault_info);
  const u64 before = block_all();
  GuestContext* c = put_context(t, action, info);
  c->fault_address = n(info.si_addr);
  c->mask = before;
  t.in_fault = !(action.sa_flags & SA_NODEFER);
  t.x(0, s);
  t.x(1, t.x(A64_SP));
  t.x(2, n(c));
  t.x(30, signal_return);
  t.x(A64_PC, reinterpret_cast<u64>(action.sa_sigaction));
  set_blocked(before | blocked_by(s, action));
}

void leave_fault_handler(Thread& t) {
  block_all();
  t.in_fault = false;
  const auto* c = p<GuestContext>(t.x(A64_SP) + sizeof(siginfo_t));
  const u64 after = without_faults(c->mask);
  take_context(t, c);
  set_blocked(after);
}

bool processor_register(Thread& t, u32 instruction) {
  // DIT, the promise of equal time for all data, is not kept: it reads as off.
  if ((instruction & 0xffffffe0) == 0xd53b42a0) {
    if (const int target = instruction & 31; target != 31) t.x(target, 0);
    return true;
  }
  if ((instruction & 0xffffffe0) == 0xd51b42a0 || (instruction & 0xfffff0ff) == 0xd503405f) return true;
  if ((instruction & 0xfffff000) != 0xd5380000) return false;  // mrs, of the group with the features
  u64 value = 0;
  switch (instruction >> 5 & 127) {
    case 0: value = 0x411fd0b0; break;              // MIDR_EL1, as in /proc/cpuinfo
    case 5: value = 0x80000000; break;              // MPIDR_EL1
    case 6 << 3: value = 0x211120; break;           // ID_AA64ISAR0_EL1, the same as kFeatures
    case 6 << 3 | 1: value = 0x100000; break;       // ID_AA64ISAR1_EL1
  }
  if (const int target = instruction & 31; target != 31) t.x(target, value);
  return true;
}
