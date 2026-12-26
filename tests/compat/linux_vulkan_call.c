// The kernel's way in for the Vulkan library, for programs of 64 and 32 bits.
// cc -O2 -static [-m32] linux_vulkan_call.c. Needs the display capability.
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#define CHECK(x) do { if (!(x)) { printf("VKCALL failed at line %d: %s\n", __LINE__, #x); exit(1); } } while (0)
enum { OPEN, CLOSE, MAP, CONTROL, MEMORY, CAPS = 7, FREE };

static uintptr_t call(uintptr_t a, uintptr_t b, uintptr_t c, unsigned instance, unsigned op) {
  long r = syscall(0x4159564eL, a, b, c, (unsigned long)instance, (unsigned long)op, 0UL);
  return r == -1 ? 0 : (uintptr_t)r;
}

int main(void) {
  uint32_t caps[64] = {0};
  CHECK(call((uintptr_t)caps, sizeof caps, 0, 0, CAPS) >= 156 && caps[4] && caps[38]);
  CHECK(!call(16, sizeof caps, 0, 0, CAPS));
  unsigned one = call(0, 0, 0, 0, OPEN), two = call(0, 0, 0, 0, OPEN);
  CHECK(one && two && one != two);
  // Every size arrives whole, writable and separate from the others.
  const size_t sizes[] = {4096, 65536, 1 << 20, 4 << 20};
  for (int round = 0; round < 50; round++) {
    unsigned char *at[4]; uint32_t id[4] = {0};
    for (int i = 0; i < 4; i++) {
      at[i] = (void *)call(sizes[i], (uintptr_t)&id[i], 0, i & 1 ? two : one, MAP);
      CHECK(at[i] && !((uintptr_t)at[i] & 4095) && id[i]);
      memset(at[i], 0x11 * (i + 1), sizes[i]);
    }
    for (int i = 0; i < 4; i++) CHECK(at[i][0] == 0x11 * (i + 1) && at[i][sizes[i] - 1] == 0x11 * (i + 1));
    for (int i = 0; i < 4; i++) CHECK(call((uintptr_t)at[i], id[i], 0, i & 1 ? two : one, FREE));
  }
  uint32_t id = 0;
  CHECK(!call(0, (uintptr_t)&id, 0, one, MAP));
  CHECK(!call((4 << 20) + 1, (uintptr_t)&id, 0, one, MAP));
  CHECK(!call(4096, 16, 0, one, MAP));
  CHECK(!call(4096, (uintptr_t)&id, 0, one ^ 0x55, MAP));
  CHECK(!call(4096, (uintptr_t)&id, 0x1234, one, MEMORY));  // no such object
  CHECK(!call((uintptr_t)caps, 20, 0, one, CONTROL));
  CHECK(!call(0, 0, 0, one, 99));
  // A child has none of the instances.
  pid_t child = fork(); CHECK(child >= 0);
  if (!child) _exit(call(4096, (uintptr_t)&id, 0, two, MAP) != 0);
  int status; CHECK(waitpid(child, &status, 0) == child && status == 0);
  CHECK(call(0, 0, 0, two, CLOSE) && !call(0, 0, 0, two, CLOSE));
  printf("VKCALL_OK %d bits\n", (int)sizeof(void *) * 8);
  return 0;
}
