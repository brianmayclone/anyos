// The Vulkan calls for native programs, see docs/graphics-api.md. Needs the
// graphics service, so a guest without a virtual 3D card.
// clang -O2 -ffreestanding -fno-stack-protector -fno-pie -mno-red-zone -I include -c tests/compat/native-vulkan.c -o native.o
// ld.lld -T libs/stdlib/link.ld --oformat=binary native.o -o vulkantest
#include <sys/syscall.h>
#include <stdint.h>

enum { OPEN = 0, CLOSE, MAP, CONTROL, MEMORY, CAPS = 7, FREE, NUMBERED };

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

#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
static int exercise(void) {
  static uint8_t caps[256];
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

__attribute__((noreturn, section(".text._start"), force_align_arg_pointer))
void _start(void) {
  int line = exercise();
  char msg[] = "NATIVE_VULKAN_FAILED line 000\n";
  if (line) {
    for (int i = 28; i > 25; i--, line /= 10) msg[i] = '0' + line % 10;
    call(SYS_WRITE, 1, (uintptr_t)msg, sizeof msg - 1, 0, 0);
    call(SYS_EXIT, 1, 0, 0, 0, 0);
  }
  call(SYS_WRITE, 1, (uintptr_t)"NATIVE_VULKAN_OK\n", 17, 0, 0);
  call(SYS_EXIT, 0, 0, 0, 0, 0);
  __builtin_unreachable();
}
