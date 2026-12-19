// Android 64-bit Binder ABI fixture. Compile twice for two separate processes.
#include <fcntl.h>
#include <linux/android/binder.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static int fd;
static unsigned char *base;
static unsigned char result[256];

static void fail(int line) {
  char msg[72];
  int n = snprintf(msg, sizeof msg, "AXE_BINDER_FAIL pid=%d line=%d\n",
                   getpid(), line);
  write(1, msg, n);
  _exit(1);
}
#define CHECK(x)                                                               \
  do {                                                                         \
    if (!(x))                                                                  \
      fail(__LINE__);                                                          \
  } while (0)

static uint32_t exchange(const void *src, size_t size, int read) {
  struct binder_write_read request = {.write_size = size,
                                      .write_buffer = (uintptr_t)src,
                                      .read_size = read ? sizeof result : 0,
                                      .read_buffer = (uintptr_t)result};
  CHECK(ioctl(fd, BINDER_WRITE_READ, &request) == 0);
  CHECK(request.write_consumed == size);
  if (!read)
    return 0;
  CHECK(request.read_consumed >= 4);
  uint32_t status;
  memcpy(&status, result, sizeof status);
  CHECK(request.read_consumed == 4 + _IOC_SIZE(status));
  return status;
}
static void expect_error(int desc, const void *src, size_t size, int read) {
  struct binder_write_read request = {.write_size = size,
                                      .write_buffer = (uintptr_t)src,
                                      .read_size = read ? sizeof result : 0,
                                      .read_buffer = (uintptr_t)result};
  CHECK(ioctl(desc, BINDER_WRITE_READ, &request) < 0);
  CHECK(!request.write_consumed && !request.read_consumed);
}
static void release(uint64_t ptr) {
  struct __attribute__((packed)) {
    uint32_t cmd;
    uint64_t ptr;
  } free_buffer = {BC_FREE_BUFFER, ptr};
  exchange(&free_buffer, sizeof free_buffer, 0);
  expect_error(fd, &free_buffer, sizeof free_buffer, 0);
}
static struct binder_transaction_data receive(uint32_t type) {
  CHECK(exchange(NULL, 0, 1) == type);
  struct binder_transaction_data t;
  memcpy(&t, result + 4, sizeof t);
  CHECK(t.data.ptr.buffer == (uintptr_t)base);
  return t;
}
static void send(uint32_t cmd, int code, int flags, const void *bytes,
                 size_t size) {
  binder_size_t offset = 0;
  struct __attribute__((packed)) {
    uint32_t command;
    struct binder_transaction_data t;
  } message = {.command = cmd,
               .t = {.code = code,
                     .flags = flags,
                     .sender_pid = -1,
                     .sender_euid = 0xffffffff,
                     .data_size = size,
                     .offsets_size = code == 42 ? sizeof offset : 0,
                     .data.ptr = {(uintptr_t)bytes, (uintptr_t)&offset}}};
  if (code == 42) {
    offset = size;
    expect_error(fd, &message, sizeof message, 0);
    offset = 0;
    struct binder_fd_object invalid = {.hdr.type = BINDER_TYPE_FD, .fd = 1};
    message.t.data.ptr.buffer = (uintptr_t)&invalid;
    expect_error(fd, &message, sizeof message, 0);
    message.t.data.ptr.buffer = (uintptr_t)bytes;
  }
  CHECK(exchange(&message, sizeof message, 1) == BR_TRANSACTION_COMPLETE);
}

__attribute__((force_align_arg_pointer)) void _start(void) {
  CHECK(getauxval(AT_CLKTCK) == 100);
  int probe = open("/dev/binder", O_RDWR | O_CLOEXEC | O_NONBLOCK);
  CHECK(probe >= 0);
  expect_error(probe, NULL, 0, 1);
  CHECK(close(probe) == 0);
  fd = open("/dev/binder", O_RDWR | O_CLOEXEC);
  CHECK(fd >= 0);
  struct binder_version v = {0};
  CHECK(ioctl(fd, BINDER_VERSION, &v) == 0 &&
        v.protocol_version == BINDER_CURRENT_PROTOCOL_VERSION);
  CHECK(ioctl(fd, 0, 0) < 0);
  exchange(NULL, 0, 0);
  base = mmap(NULL, 4096, PROT_READ, MAP_PRIVATE | MAP_NORESERVE, fd, 0);
  CHECK(base != MAP_FAILED);
  CHECK(mprotect(base, 4096, PROT_READ | PROT_WRITE) < 0);
  // Bionic publishes its CFI shadow using read-only fixed remaps.
  unsigned char *src = mmap(NULL, 4096, PROT_READ | PROT_WRITE,
                            MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  unsigned char *dst =
      mmap(NULL, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  CHECK(src != MAP_FAILED && dst != MAP_FAILED);
  src[0] = 17;
  src[4095] = 93;
  unsigned int move = MREMAP_MAYMOVE | MREMAP_FIXED;
  CHECK(mremap(src, 4096, 4096, move, dst) == MAP_FAILED);
  CHECK(mprotect(dst, 4096, PROT_READ) == 0);
  CHECK(mprotect(src, 4096, PROT_READ) == 0);
  CHECK(mremap(src, 4096, 4096, move, base) == MAP_FAILED);
  CHECK(mremap(base, 4096, 4096, move, dst) == MAP_FAILED);
  CHECK(mremap(src, 4096, 8192, move, dst) == MAP_FAILED);
  CHECK(mremap(src, 4096, 4096, move, dst) == dst);
  CHECK(dst[0] == 17 && dst[4095] == 93);
  // Bionic's writable exit-handler array uses MAYMOVE without a fixed
  // destination. Verify the old bytes and the new zero-filled tail.
  CHECK(mremap(dst, 4096, 8192, MREMAP_MAYMOVE) == MAP_FAILED);
  CHECK(mprotect(dst, 4096, PROT_READ | PROT_WRITE) == 0);
  unsigned char *grown = mremap(dst, 4096, 8192, MREMAP_MAYMOVE);
  CHECK(grown != MAP_FAILED && grown[0] == 17 && grown[4095] == 93);
  CHECK(grown[4096] == 0 && grown[8191] == 0);
  grown[8191] = 45;
  CHECK(mremap(grown, 8192, 131072, MREMAP_MAYMOVE) == MAP_FAILED);
  CHECK(grown[8191] == 45);
  CHECK(munmap(grown, 8192) == 0);
#ifdef SERVER
  int dummy = 0;
  CHECK(ioctl(fd, BINDER_SET_CONTEXT_MGR, &dummy) == 0);
  uint32_t enter = BC_ENTER_LOOPER;
  exchange(&enter, sizeof enter, 0);
  struct binder_transaction_data request = receive(BR_TRANSACTION);
  CHECK(request.code == 42 && request.sender_pid > 0 &&
        request.sender_pid != getpid());
  CHECK(request.sender_euid == getuid() && request.offsets_size == 8);
  CHECK(request.data_size == sizeof(struct binder_fd_object));
  CHECK(*(uint64_t *)request.data.ptr.offsets == 0);
  struct binder_fd_object *obj = (struct binder_fd_object *)base;
  CHECK(obj->hdr.type == BINDER_TYPE_FD && obj->fd > 2);
  char magic[4];
  CHECK(pread(obj->fd, magic, sizeof magic, 0) == sizeof magic &&
        memcmp(magic, "\177ELF", 4) == 0);
  CHECK(close(obj->fd) == 0);
  release(request.data.ptr.buffer);
  send(BC_REPLY, 43, 0, &request.sender_pid, sizeof request.sender_pid);
  struct binder_transaction_data done = receive(BR_TRANSACTION);
  CHECK(done.code == 44 && done.flags == TF_ONE_WAY && done.sender_pid == 0);
  release(done.data.ptr.buffer);
#else

  struct __attribute__((packed)) {
    uint32_t cmd;
    struct binder_handle_cookie watch;
  } watch = {BC_REQUEST_DEATH_NOTIFICATION, {0, 0x76543210}};
  // Wait for the server to register, independently of scheduling order.
  for (int attempt = 0; ; ++attempt) {
    struct binder_write_read request = {.write_size = sizeof watch,
                                        .write_buffer = (uintptr_t)&watch};
    if (ioctl(fd, BINDER_WRITE_READ, &request) == 0) {
      CHECK(request.write_consumed == sizeof watch);
      break;
    }
    CHECK(attempt < 200 && !request.write_consumed);
    struct timespec delay = {0, 10000000};
    nanosleep(&delay, NULL);
  }
  CHECK(ioctl(fd, BINDER_SET_CONTEXT_MGR, NULL) < 0);
  int input = open("/system/lib64/libc.so", O_RDONLY | O_CLOEXEC);
  CHECK(input > 2);
  struct binder_fd_object obj = {.hdr.type = BINDER_TYPE_FD, .fd = input};
  send(BC_TRANSACTION, 42, 0, &obj, sizeof obj);
  CHECK(close(input) == 0);
  struct binder_transaction_data reply = receive(BR_REPLY);
  CHECK(reply.code == 43 && reply.data_size == 4 && *(int *)base == getpid());
  release(reply.data.ptr.buffer);
  send(BC_TRANSACTION, 44, TF_ONE_WAY, NULL, 0);
  CHECK(exchange(NULL, 0, 1) == BR_DEAD_BINDER);
  uint64_t cookie;
  memcpy(&cookie, result + 4, 8);
  CHECK(cookie == watch.watch.cookie);
  struct __attribute__((packed)) {
    uint32_t code;
    uint64_t cookie;
  } ack = {BC_DEAD_BINDER_DONE, cookie};
  exchange(&ack, sizeof ack, 0);
#endif
  CHECK(munmap(base, 4096) == 0);
  CHECK(close(fd) == 0);
#ifndef SERVER
  const char ok[] = "AXE_BINDER_OK protocol=8 identity fd reply death\n";
  write(1, ok, sizeof(ok) - 1);
#endif
  _exit(0);
}
