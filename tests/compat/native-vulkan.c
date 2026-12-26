// The Vulkan calls for native programs, see docs/graphics-api.md. Needs the
// graphics service, so a guest without a virtual 3D card.
// clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I include -c tests/compat/native-vulkan.c -o native.o
// (or gcc with the same options)
// ld.lld -T libs/stdlib/link.ld --oformat=binary native.o -o vulkantest
#include <sys/syscall.h>
#include <stdint.h>
#include "native-vulkan-commands.h"

enum { OPEN = 0, CLOSE, MAP, CONTROL, MEMORY, CAPS = 7, FREE, NUMBERED, WATCH, FENCE, COMMANDS };
enum { TOO_LONG = 2, LOST = 64, EVENT = 0x104, ROUNDS = 2000 };

static uint64_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e) {
  register uint64_t arg2 __asm__("r10") = b;
  __asm__ volatile("syscall" : "+a"(nr) : "b"(a), "r"(arg2), "d"(c), "S"(d), "D"(e) : "memory", "cc", "rcx", "r11");
  return nr;
}
static uint64_t gpu(uint64_t op, uint64_t instance, uint64_t a, uint64_t b, uint64_t c) {
  return call(SYS_GPU_VULKAN, a, b, c, instance, op);
}

// Tell the worker of this instance to read commands from a resource. It only
// agrees if it knows the resource under this number.
static int ring(uint64_t instance, uint32_t resource, uint32_t name) {
  enum { N = 4096 };
  uint32_t w[35] = {188, 0, name, 0, 1, 0, 1000384000, 1, 0, 1000384006, 0, 0, 3000000, 0, resource,
                    0, 0, N + 196, 0, 1000000, 0, 0, 0, 64, 0, 128, 0, 192, 0, N, 0, N + 192, 0, 4, 0};
  return gpu(CONTROL, instance, (uintptr_t)w, sizeof w, 0) == 1;
}
static int ring_end(uint64_t instance, uint32_t name) {
  uint32_t w[4] = {189, 0, name, 0};
  return gpu(CONTROL, instance, (uintptr_t)w, sizeof w, 0) == 1;
}

// A flat program only gets memory for what is in its file.
#define IN_FILE __attribute__((section(".data")))
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
static int exercise(void) {
  static uint8_t IN_FILE caps[256];
  uint32_t id = 0;
  CHECK(gpu(CAPS, 0, (uintptr_t)caps, 256, 0) == 256);
  uint64_t a = gpu(OPEN, 0, 0, 0, 0), b = gpu(OPEN, 0, 0, 0, 0);
  CHECK(a && b && a != b);

  // The kernel chooses the number.
  uint32_t *first = (uint32_t *)gpu(MAP, a, 8192, (uintptr_t)&id, 0);
  CHECK(first && id);
  for (int i = 0; i < 2048; i++) CHECK(first[i] == 0);
  first[2047] = 7;
  CHECK(gpu(FREE, a, (uintptr_t)first, id, 0) == 1);
  CHECK(gpu(FREE, a, (uintptr_t)first, id, 0) == 0);

  // The program chooses it.
  uint32_t *own = (uint32_t *)gpu(NUMBERED, a, 8192, 77, 0);
  CHECK(own);
  own[0] = 0;
  CHECK(!gpu(NUMBERED, a, 8192, 77, 0));
  CHECK(!gpu(NUMBERED, b, 8192, 77, 0));
  CHECK(!gpu(NUMBERED, a, 8192, 0, 0));
  CHECK(!gpu(NUMBERED, a, 8192, 1u << 31 | 5, 0));
  CHECK(ring(a, 77, 1));
  CHECK(ring_end(a, 1));
  CHECK(gpu(FREE, a, (uintptr_t)own, 77, 0) == 1);
  own = (uint32_t *)gpu(NUMBERED, a, 8192, 77, 0);
  CHECK(own && own[2047] == 0);
  CHECK(ring(a, 77, 2));

  CHECK(gpu(CLOSE, a, 0, 0, 0) == 1);
  CHECK(gpu(CLOSE, a, 0, 0, 0) == 0);
  // The pages stay until the program gives them up.
  own[2047] = 9;
  CHECK(own[2047] == 9);
  CHECK(gpu(CLOSE, b, 0, 0, 0) == 1);
  return 0;
}

// The way of a virtual machine: a guest's commands, its fences, one channel.
static uint32_t IN_FILE channel, IN_FILE listener, IN_FILE micros;
static int event(uint32_t *words) {
  if (call(SYS_EVT_CHAN_WAIT, channel, listener, 5000, 0, 0) != 1) return 0;
  return call(SYS_EVT_CHAN_POLL, channel, listener, (uintptr_t)words, 0, 0) == 1;
}
static int reported(uint64_t instance, volatile uint64_t *page, uint32_t timeline, uint64_t number) {
  uint32_t w[5];
  if (!event(w)) return 0;
  return page[timeline] == number && w[0] == EVENT && w[1] == instance && w[2] == timeline
      && (w[3] | (uint64_t)w[4] << 32) == number;
}
static int guest(void) {
  static uint32_t IN_FILE packet[16385];
  uint32_t w[5];
  channel = call(SYS_EVT_CHAN_CREATE, (uintptr_t)"vulkantest", 10, 0, 0, 0);
  listener = call(SYS_EVT_CHAN_SUBSCRIBE, channel, 0, 0, 0, 0);
  CHECK(channel && listener);
  uint64_t a = gpu(OPEN, 0, 0, 0, 0);
  CHECK(a);
  CHECK(!gpu(FENCE, a, 0, 1, 0));
  volatile uint64_t *page = (volatile uint64_t *)gpu(WATCH, a, channel, 0, 0);
  CHECK(page && !page[0] && !page[LOST]);
  CHECK(!gpu(WATCH, a, channel, 0, 0));

  // Work, then its report on the timeline of the queue.
  CHECK(gpu(COMMANDS, a, (uintptr_t)guest_commands, sizeof guest_commands, 0) == 1);
  CHECK(gpu(FENCE, a, 0, 5, 0) == 1);
  CHECK(reported(a, page, 0, 5));
  CHECK(gpu(FENCE, a, 1, 1ull << 40, 0) == 1);
  CHECK(reported(a, page, 1, 1ull << 40));
  CHECK(!gpu(FENCE, a, 1, 7, 0) && !gpu(FENCE, a, 64, 7, 0));
  CHECK(gpu(COMMANDS, a, (uintptr_t)packet, sizeof packet, 0) == TOO_LONG);
  CHECK(!gpu(COMMANDS, a, (uintptr_t)packet, 6, 0));

  // How long a report takes, and many at once.
  uint64_t from = call(SYS_UPTIME_MS, 0, 0, 0, 0, 0);
  for (uint64_t n = 1; n <= ROUNDS; n++) {
    CHECK(gpu(FENCE, a, 1, (1ull << 40) + n, 0) == 1);
    CHECK(reported(a, page, 1, (1ull << 40) + n));
  }
  micros = (call(SYS_UPTIME_MS, 0, 0, 0, 0, 0) - from) * 1000 / ROUNDS;
  for (uint64_t n = 6; n <= 1000; n++) CHECK(gpu(FENCE, a, 0, n, 0) == 1);
  while (page[0] != 1000) CHECK(event(w));
  while (call(SYS_EVT_CHAN_POLL, channel, listener, (uintptr_t)w, 0, 0) == 1) {}

  // Nonsense ends this instance only, and the program hears of it.
  uint64_t b = gpu(OPEN, 0, 0, 0, 0);
  CHECK(b);
  packet[0] = 0xffffffff;
  CHECK(gpu(COMMANDS, a, (uintptr_t)packet, 65536, 0) == 1);
  CHECK(event(w) && w[1] == a && w[2] == 0xffffffff && page[LOST] == 1);
  CHECK(!gpu(FENCE, a, 0, 2000, 0) && page[0] == 1000);
  CHECK(gpu(CLOSE, a, 0, 0, 0) == 1);
  CHECK(page[LOST] == 1);
  CHECK(gpu(FREE, a, (uintptr_t)page, 0, 0) == 1);

  // A queue that the guest has not bound.
  page = (volatile uint64_t *)gpu(WATCH, b, channel, 0, 0);
  CHECK(page && !page[LOST]);
  CHECK(gpu(FENCE, b, 2, 1, 0) == 1);
  CHECK(event(w) && w[1] == b && w[2] == 0xffffffff && page[LOST] == 1);
  CHECK(gpu(CLOSE, b, 0, 0, 0) == 1);
  return 0;
}

// Ends in the middle of the work of as many instances as allowed. If the
// kernel kept any, a few more runs would find none left.
static int leave(void) {
  for (int i = 0; i < 32; i++) {
    uint64_t in = gpu(OPEN, 0, 0, 0, 0);
    CHECK(in && gpu(WATCH, in, channel, 0, 0));
    CHECK(gpu(COMMANDS, in, (uintptr_t)guest_commands, sizeof guest_commands, 0) == 1);
    for (uint64_t n = 1; n <= 20; n++) CHECK(gpu(FENCE, in, 1, n, 0) == 1);
  }
  CHECK(!gpu(OPEN, 0, 0, 0, 0));
  return 0;
}

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
  int line = exercise();
  if (!line) line = guest();
  if (!line) line = leave();
  char msg[] = "NATIVE_VULKAN_FAILED line 000\n";
  if (line) {
    for (int i = 28; i > 25; i--, line /= 10) msg[i] = '0' + line % 10;
    call(SYS_WRITE, 1, (uintptr_t)msg, sizeof msg - 1, 0, 0);
    call(SYS_EXIT, 1, 0, 0, 0, 0);
  }
  char took[] = "NATIVE_VULKAN_OK, a report takes 00000 us\n";
  for (int i = 37; i > 32; i--, micros /= 10) took[i] = '0' + micros % 10;
  call(SYS_WRITE, 1, (uintptr_t)took, sizeof took - 1, 0, 0);
  call(SYS_EXIT, 0, 0, 0, 0, 0);
  __builtin_unreachable();
}
