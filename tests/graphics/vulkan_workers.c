/* What an instance of the graphics service costs: opens some through the
 * kernel calls of docs/graphics-api.md, each with a device, and shows by how
 * much the free memory of the system falls.
 * gcc -O2 -static tests/graphics/vulkan_workers.c -o vulkan_workers
 * vulkan_workers PROCESSES INSTANCES */
#define _GNU_SOURCE
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include "../compat/native-vulkan-commands.h"

static long gpu(long op, long instance, long a, long b, long c) {
  return syscall(0x4159564e, a, b, c, instance, op, 0);
}
static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
static long available(void) {
  char text[2048], *at;
  FILE *f = fopen("/proc/meminfo", "r");
  size_t n = f ? fread(text, 1, sizeof text - 1, f) : 0;
  if (f) fclose(f);
  text[n] = 0;
  at = strstr(text, "MemAvailable:");
  return at ? atol(at + 13) : 0;
}

int main(int argc, char **argv) {
  const int processes = argc > 1 ? atoi(argv[1]) : 1, each = argc > 2 ? atoi(argv[2]) : 4;
  pid_t *all = calloc(processes, sizeof *all);
  uint8_t caps[256];
  setbuf(stdout, NULL);
  for (int i = 0; i < 200 && gpu(7, 0, (long)caps, 256, 0) != 256; i++) usleep(20000);
  usleep(1500000);
  const long before = available();
  int failed = 0;
  for (int p = 0; p < processes && !failed; p++) {
    // A pipe for each process, and nobody else holds its writing end. So a
    // process that ends early is noticed at once.
    int ready[2];
    if (pipe(ready)) return 1;
    all[p] = fork();
    if (all[p] < 0) {
      perror("WORKERS fork");
      failed = 1;
      break;
    }
    if (all[p] == 0) {
      close(ready[0]);
      double slowest = 0;
      uint32_t number;
      for (int i = 0; i < each; i++) {
        const double from = now();
        const long in = gpu(0, 0, 0, 0, 0);
        if (now() - from > slowest) slowest = now() - from;
        // Commands are only accepted. The worker answers for memory after it has
        // done them, so that shows whether it is still alive.
        if (!in || gpu(12, in, (long)guest_commands, sizeof guest_commands, 0) != 1 || !gpu(2, in, 4096, (long)&number, 0)) {
          printf("WORKERS instance %d of process %d failed\n", i + 1, p + 1);
          slowest = -1;
          break;
        }
      }
      if (write(ready[1], &slowest, sizeof slowest) != sizeof slowest) _exit(1);
      for (;;) pause();
    }
    close(ready[1]);
    double slowest;
    if (read(ready[0], &slowest, sizeof slowest) != sizeof slowest || slowest < 0) {
      printf("WORKERS process %d gave no result\n", p + 1);
      failed = 1;
      break;
    }
    close(ready[0]);
    usleep(1500000);
    printf("WORKERS %d instances, %.1f MB each, opening took up to %.0f ms\n", (p + 1) * each,
           (before - available()) / 1024.0 / ((p + 1) * each), slowest);
  }
  for (int p = 0; p < processes && all[p] > 0; p++) kill(all[p], SIGKILL), waitpid(all[p], 0, 0);
  usleep(1500000);
  printf("WORKERS all ended, %.1f MB missing\n", (before - available()) / 1024.0);
  return failed;
}
