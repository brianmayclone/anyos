// For virtual cards that the processor of the host computes. Linux shares at
// most 64 MB per block through /dev/udmabuf (size_limit_mb), so Vulkan memory
// above that fails with VK_ERROR_OUT_OF_DEVICE_MEMORY, which no real card does.
// Preloaded into QEMU and its render server, this hands out the memory file
// itself instead. Both only map it, so they see the same pages.
//
//   cc -shared -fPIC -O2 -o large_buffers.so tests/graphics/large_buffers.c
//   LD_PRELOAD=$PWD/large_buffers.so qemu-system-x86_64 ...
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/udmabuf.h>
#include <stdarg.h>
#include <sys/syscall.h>
#include <unistd.h>

int ioctl(int fd, unsigned long request, ...) {
  va_list list;
  va_start(list, request);
  void *data = va_arg(list, void *);
  va_end(list);
  long result = syscall(SYS_ioctl, fd, request, data);
  if (result >= 0 || request != UDMABUF_CREATE || errno != EINVAL) return result;
  const struct udmabuf_create *block = data;
  if (block->offset || block->size <= 64ull << 20) return result;
  return fcntl(block->memfd, F_DUPFD_CLOEXEC, 0);
}
