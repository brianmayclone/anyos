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

// Even root must see zeros through the ordinary filesystem while the
// pager stores real data here. This also runs on a reused boot volume.
static int check_backing(void) {
  static const char path[] = "/swap";
  uint32_t st[7];
  if (call(SYS_STAT, (uintptr_t)path, (uintptr_t)st, 0) || st[0] || st[2] ||
      st[1] < 8192 || st[3] || st[4] || st[5] != 0x300)
    return 7;
  int32_t fd = call(SYS_OPEN, (uintptr_t)path, 0, 0);
  if (fd < 0)
    return 8;
  uint8_t bytes[64];
  if (call(SYS_LSEEK, fd, 4096, 0) != 4096 ||
      call(SYS_READ, fd, (uintptr_t)bytes, sizeof(bytes)) != sizeof(bytes))
    return 9;
  for (unsigned i = 0; i < sizeof(bytes); ++i)
    if (bytes[i])
      return 10;
  call(SYS_CLOSE, fd, 0, 0);
  if ((int32_t)call(SYS_OPEN, (uintptr_t)path, 1, 0) >= 0 ||
      (int32_t)call(SYS_OPEN, (uintptr_t)path, 1 | 8, 0) >= 0)
    return 11;
  return 0;
}

static int exercise(void) {
  uint32_t mem[7] = {0};
  call(SYS_SYSINFO, 0, (uintptr_t)mem, sizeof(mem));
  if (!mem[4] || mem[1] < 128 * 256 || mem[1] > 800 * 256)
    return 1;
  int rc = check_backing();
  if (rc)
    return rc;
  // Re-enable through the regular CLI syscall, without the init-only
  // preparation flag. The following page-outs must still use the pin.
  if (call(SYS_SWAPOFF, (uintptr_t)"/swap", 0, 0) ||
      call(SYS_SWAPON, (uintptr_t)"/swap", 0, 0))
    return 12;
  uint32_t before = mem[5];
  // The kernel first gives up files that it keeps in memory. How much that
  // is depends on what ran before, so write until pages go to the disk.
  uint32_t most = mem[1] + 128 * 256, pages = 0;
  uint64_t size = most * 4096UL;
  uint64_t addr = call(SYS_MMAP_PAGEABLE, size, 0, 0);
  if (!addr || addr == UINT64_MAX)
    return 2;
  volatile uint32_t *p = (volatile uint32_t *)addr;
  do {
    for (uint32_t end = pages + 256; pages < end; ++pages)
      p[pages * 1024] = pages ^ 0x1234abcd;
    call(SYS_SYSINFO, 0, (uintptr_t)mem, sizeof(mem));
  } while (mem[5] + 16 * 256 > before && pages + 256 <= most);
  if (mem[5] >= before)
    return 3;
  if (!call(SYS_SWAPOFF, (uintptr_t)"/swap", 0, 0))
    return 13;
  rc = check_backing();
  if (rc)
    return rc;
  for (uint32_t i = 0; i < pages; ++i)
    if (p[i * 1024] != (i ^ 0x1234abcd))
      return 4;
  if (call(SYS_MUNMAP64, addr, size, 0))
    return 5;
  call(SYS_SYSINFO, 0, (uintptr_t)mem, sizeof(mem));
  return mem[5] == before ? 0 : 6;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
  int rc = exercise();
  const char *msg = rc ? "NATIVE_SWAP_FAILED\n" : "NATIVE_SWAP_OK\n";
  call(SYS_WRITE, 1, (uintptr_t)msg, rc ? 19 : 15);
  call(SYS_EXIT, rc, 0, 0);
  __builtin_unreachable();
}
