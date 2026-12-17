// Freestanding anyOS x86-64 binary. Only run in the small disposable guest.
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

// A second thread shares its creator's page table. It must neither overwrite
// existing mappings nor remove its own mappings when the thread terminates.
static volatile uint32_t *volatile parent, *volatile child;
static volatile uint32_t parent_id, child_id;

static uint32_t *map(uint32_t id) {
  return (uint32_t *)call(SYS_SHM_MAP, id, 0, 0);
}

static __attribute__((noreturn)) void worker(void) {
  child_id = call(SYS_SHM_CREATE, 8192, 0, 0);
  child = map(child_id);
  int rc = 1;
  if (child && child != parent && map(parent_id) == parent &&
      parent[1024] == 0x1234abcd) {
    child[1024] = 0xdeadbeef;
    parent[0] = 0xcafe;
    rc = 0;
  }
  call(SYS_EXIT, rc, 0, 0);
  __builtin_unreachable();
}

static int exercise(void) {
  parent_id = call(SYS_SHM_CREATE, 8192, 0, 0);
  // A transfer is a temporary mapping. Wrong creator, wrong page count,
  // or an existing mapping in this address space must all be rejected.
  uint32_t self = call(SYS_GETPID, 0, 0, 0);
  if (call(SYS_SHM_MAP_TRANSFER, parent_id, self + 1, 8192) ||
      call(SYS_SHM_MAP_TRANSFER, parent_id, self, 4096) ||
      call(SYS_SHM_MAP_TRANSFER, parent_id, self, 8193) ||
      call(SYS_SHM_MAP_TRANSFER, parent_id, self, 0))
    return 11;
  parent = (uint32_t *)call(SYS_SHM_MAP_TRANSFER, parent_id, self, 4097);
  if (!parent || call(SYS_SHM_MAP_TRANSFER, parent_id, self, 8192) ||
      map(parent_id) != parent || call(SYS_SHM_UNMAP, parent_id, 0, 0))
    return 12;
  parent = map(parent_id);
  if (!parent)
    return 1;
  parent[1024] = 0x1234abcd;
  uint64_t stack_id = call(SYS_SHM_CREATE, 65536, 0, 0);
  uint64_t *stack = (uint64_t *)map(stack_id);
  if (!stack)
    return 2;
  stack[8191] = (uintptr_t)worker;
  register uint64_t rsp __asm__("r10") = (uintptr_t)&stack[8191];
  uint64_t tid = SYS_THREAD_CREATE;
  __asm__ volatile("syscall"
                   : "+a"(tid)
                   : "b"(worker), "r"(rsp), "d"("shm-sibling"), "S"(11), "D"(0)
                   : "memory", "cc", "rcx", "r11");
  if (!tid || call(SYS_WAITPID, tid, 0, 0))
    return 3;
  if (parent[0] != 0xcafe || parent[1024] != 0x1234abcd ||
      map(child_id) != child || child[1024] != 0xdeadbeef)
    return 4;
  if (call(SYS_SHM_DESTROY, child_id, 0, 0) || child[1024] != 0xdeadbeef ||
      call(SYS_SHM_UNMAP, child_id, 0, 0) || map(child_id))
    return 5;
  // The forked process inherits a mapping, not ownership of the region.
  // Destroying the owner reference must not invalidate either mapping.
  if (call(SYS_SHM_DESTROY, parent_id, 0, 0))
    return 7;
  uint64_t pid = call(SYS_FORK, 0, 0, 0);
  if (!pid) {
    if (map(parent_id) != parent || parent[0] != 0xcafe)
      return 8;
    parent[1024] = 0xc001d00d;
    if (call(SYS_SHM_UNMAP, parent_id, 0, 0))
      return 9;
    call(SYS_EXIT, 0, 0, 0);
    __builtin_unreachable();
  }
  if (pid == UINT32_MAX || call(SYS_WAITPID, pid, 0, 0) ||
      parent[1024] != 0xc001d00d || map(parent_id) != parent ||
      call(SYS_SHM_UNMAP, parent_id, 0, 0) || map(parent_id))
    return 10;
  // Exercise teardown beyond the former 32-entry fixed cleanup buffer.
  for (int i = 0; i < 40; ++i) {
    volatile uint32_t *p = map(call(SYS_SHM_CREATE, 4096, 0, 0));
    if (!p || *p)
      return 6;
    *p = i + 1;
  }
  return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
  int rc = exercise();
  const char *msg = rc ? "NATIVE_SHM_FAILED\n" : "NATIVE_SHM_OK\n";
  call(SYS_WRITE, 1, (uintptr_t)msg, rc ? 18 : 14);
  call(SYS_EXIT, rc, 0, 0);
  __builtin_unreachable();
}
