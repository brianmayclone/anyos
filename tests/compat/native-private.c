// Freestanding anyOS x86-64 binary, started by an administrator in the test
// guest. A process of an ordinary account must not reach the memory, the
// messages or the input of others.
#include <sys/syscall.h>
#include <stdint.h>

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
  register uint64_t arg2 __asm__("r10") = b;
  __asm__ volatile("syscall"
                   : "+a"(nr)
                   : "b"(a), "r"(arg2), "d"(c)
                   : "memory", "cc", "rcx", "r11");
  return nr;
}

enum { REGISTER = 0x100C, KEY = 0x1022, POINTER = 0x1023, PREVIEWS = 0x1047, UNKNOWN = 0x1FFE };

static uint32_t channel(const char *name, unsigned length) {
  return call(SYS_EVT_CHAN_CREATE, (uintptr_t)name, length, 0);
}

static uint32_t emit(uint32_t to, uint32_t a, uint32_t b, uint32_t c, uint32_t d) {
  uint32_t event[5] = {a, b, c, d, 0};
  return call(SYS_EVT_CHAN_EMIT, to, (uintptr_t)event, 0);
}

static int poll(uint32_t from, uint32_t sub) {
  uint32_t event[5];
  return call(SYS_EVT_CHAN_POLL, from, sub, (uintptr_t)event);
}

static __attribute__((noreturn)) void leave(int rc) {
  call(SYS_EXIT, rc, 0, 0);
  __builtin_unreachable();
}

// In a second process: read what the first one waits for.
static int foreign(uint32_t own, uint32_t sub, uint32_t parent, uint32_t desktop) {
  if (poll(own, sub) || call(SYS_EVT_CHAN_WAIT, own, sub, 0))
    return 21;
  call(SYS_EVT_CHAN_UNSUBSCRIBE, own, sub, 0);
  call(SYS_EVT_CHAN_DESTROY, own, 0, 0);
  // Its input must not come here either.
  if (emit(desktop, REGISTER, parent, 1, own) != UINT32_MAX)
    return 22;
  // Another account that listens to the desktop hears no requests.
  uint32_t spy = call(SYS_EVT_CHAN_SUBSCRIBE, desktop, UNKNOWN, 0);
  if (!spy || emit(desktop, UNKNOWN, 1, 2, 3) || poll(desktop, spy))
    return 23;
  return 0;
}

static int guesses(uint32_t known) {
  // Neighbours of a number tell nothing, and trying gets slow.
  uint32_t start = call(SYS_UPTIME_MS, 0, 0, 0);
  for (int i = 1; i <= 60; ++i)
    if (call(SYS_SHM_MAP, known + i, 0, 0))
      return 31;
  uint32_t free = (uint32_t)call(SYS_UPTIME_MS, 0, 0, 0) - start;
  for (int i = 1; i <= 30; ++i)
    if (i % 2 ? call(SYS_SHM_SIZE, known - i, 0, 0) : call(SYS_SHM_MAP_TRANSFER, known - i, 1, 4096))
      return 32;
  uint32_t all = (uint32_t)call(SYS_UPTIME_MS, 0, 0, 0) - start;
  if (all < free + 1500)
    return 33;
  // The right number is as quick as ever.
  start = call(SYS_UPTIME_MS, 0, 0, 0);
  for (int i = 0; i < 100; ++i)
    if (!call(SYS_SHM_MAP, known, 0, 0) || call(SYS_SHM_UNMAP, known, 0, 0))
      return 34;
  return (uint32_t)call(SYS_UPTIME_MS, 0, 0, 0) - start < 2000 ? 0 : 35;
}

static int exercise(void) {
  if (call(SYS_SET_IDENTITY, 1000, 0, 0))
    return 1;
  uint32_t self = call(SYS_GETPID, 0, 0, 0);
  uint32_t first = call(SYS_SHM_CREATE, 4096, 0, 0), second = call(SYS_SHM_CREATE, 4096, 0, 0);
  if (first < 0x1000000 || second < 0x1000000 || first - second + 4096 < 8192)
    return 2;
  uint32_t desktop = channel("compositor", 10), own = channel("private-test", 12);
  uint32_t sub = call(SYS_EVT_CHAN_SUBSCRIBE, own, 0, 0);
  if (!desktop || !own || !sub || emit(own, 1, 2, 3, 4))
    return 3;
  if (emit(desktop, KEY, 28, 13, 1) != UINT32_MAX || emit(desktop, POINTER, 1, 1, 1) != UINT32_MAX ||
      emit(desktop, PREVIEWS, self, first, 1) != UINT32_MAX)
    return 4;
  if (emit(desktop, REGISTER, self, sub, own))
    return 5;
  uint64_t pid = call(SYS_FORK, 0, 0, 0);
  if (!pid)
    leave(foreign(own, sub, self, desktop));
  if (pid == UINT32_MAX)
    return 6;
  uint32_t rc = call(SYS_WAITPID, pid, 0, 0);
  if (rc)
    return rc;
  // Nothing was lost. The desktop can have sent something behind it.
  uint32_t event[5] = {0};
  if (!call(SYS_EVT_CHAN_POLL, own, sub, (uintptr_t)event) || event[0] != 1 || event[1] != 2 ||
      event[2] != 3 || event[3] != 4)
    return 7;
  // Shared with another process that was told the number.
  pid = call(SYS_FORK, 0, 0, 0);
  if (!pid) {
    volatile uint32_t *p = (uint32_t *)call(SYS_SHM_MAP, first, 0, 0);
    if (p)
      *p = 0xcafe;
    leave(!p);
  }
  volatile uint32_t *p = (uint32_t *)call(SYS_SHM_MAP, first, 0, 0);
  if (call(SYS_WAITPID, pid, 0, 0) || !p || *p != 0xcafe || call(SYS_SHM_UNMAP, first, 0, 0))
    return 8;
  return guesses(second);
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
  int rc = exercise();
  char msg[] = "NATIVE_PRIVATE_FAILED 00\n";
  if (rc) {
    msg[22] += rc / 10 % 10;
    msg[23] += rc % 10;
    call(SYS_WRITE, 1, (uintptr_t)msg, 25);
  } else {
    call(SYS_WRITE, 1, (uintptr_t)"NATIVE_PRIVATE_OK\n", 18);
  }
  leave(rc);
}
