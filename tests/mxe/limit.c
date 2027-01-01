// Pieces of shared memory up to the limit of open files: the program gets an error then, goes
// on when it has given some back, and a child has the same limit.
//   limit            the checks
//   limit hold N     keeps as many as it can get for N seconds
//   limit show       prints the limit; for a program that was started by exec
#include <mach/mach.h>
#include <mach/mach_vm.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>
#include <fcntl.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
enum { MOST = 9000 };
static mach_port_t piece[MOST];
static unsigned long limit(void) { struct rlimit r = {0, 0}; return getrlimit(RLIMIT_NOFILE, &r) ? 0 : (unsigned long)r.rlim_cur; }
static int fill(void) {
  int n = 0; for (; n < MOST; n++) { memory_object_size_t size = 16384; if (mach_make_memory_entry_64(mach_task_self(), &size, 0, MAP_MEM_NAMED_CREATE | VM_PROT_READ | VM_PROT_WRITE, &piece[n], MACH_PORT_NULL)) break; }
  return n;
}
static void drop(int from, int to) { for (int i = from; i < to; i++) mach_port_deallocate(mach_task_self(), piece[i]); }
static int usable(mach_port_t p) {
  mach_vm_address_t a = 0, b = 0; if (mach_vm_map(mach_task_self(), &a, 16384, 0, VM_FLAGS_ANYWHERE, p, 0, 0, 3, 3, VM_INHERIT_NONE)) return 0;
  if (mach_vm_map(mach_task_self(), &b, 16384, 0, VM_FLAGS_ANYWHERE, p, 0, 0, 3, 3, VM_INHERIT_NONE)) return 0;
  *(volatile uint32_t *)a = 77; int good = *(volatile uint32_t *)b == 77; mach_vm_deallocate(mach_task_self(), a, 16384); mach_vm_deallocate(mach_task_self(), b, 16384); return good;
}
static int open_files(void) { int n = 0; for (int i = 0; i < MOST; i++) n += fcntl(i, F_GETFD) >= 0; return n; }
// Programs give mapped pieces back with the length they asked for, which need not be whole pages.
static void uneven(void) {
  enum { MANY = 60 }; static mach_vm_address_t at[MANY]; int before = open_files(), good = 0;
  for (int i = 0; i < MANY; i++) {
    memory_object_size_t size = 65610; mach_port_t p = 0; at[i] = 0;
    if (mach_make_memory_entry_64(mach_task_self(), &size, 0, MAP_MEM_NAMED_CREATE | VM_PROT_READ | VM_PROT_WRITE, &p, MACH_PORT_NULL)) break;
    good += !mach_vm_map(mach_task_self(), &at[i], 65610, 0, VM_FLAGS_ANYWHERE, p, 0, 0, VM_PROT_READ | VM_PROT_WRITE, VM_PROT_READ | VM_PROT_WRITE, VM_INHERIT_NONE);
    mach_port_deallocate(mach_task_self(), p);
  }
  CHECK(good == MANY); CHECK(open_files() >= before + MANY);
  for (int i = 0; i < MANY; i++) if (i & 1) CHECK(!munmap((void *)at[i], 65610)); else CHECK(!mach_vm_deallocate(mach_task_self(), at[i], 65610));
  int after = open_files(); CHECK(after == before); if (after != before) printf("%d files before, %d after\n", before, after);
}
int main(int argc, char **argv) {
  setvbuf(stdout, 0, _IONBF, 0);
  if (argc > 1 && !strcmp(argv[1], "show")) { printf("limit %lu\n", limit()); return 0; }
  if (argc > 2 && !strcmp(argv[1], "hold")) { int n = fill(); printf("holding %d pieces\n", n); sleep((unsigned)atoi(argv[2])); drop(0, n); printf("gave back %d pieces\n", n); return 0; }
  uneven();
  const unsigned long most = limit(); int n = fill(); printf("limit %lu, %d pieces\n", most, n);
  CHECK(n > 900); if (most <= MOST) { CHECK((unsigned long)n < most); CHECK((unsigned long)n + 200 > most); }
  if (n < MOST) CHECK(open("/dev/null", O_RDONLY) < 0);
  CHECK(usable(piece[0]) && usable(piece[n - 1]));
  drop(n - 100, n); int f = open("/dev/null", O_RDONLY); CHECK(f >= 0); close(f);
  memory_object_size_t size = 16384; mach_port_t again = 0; CHECK(!mach_make_memory_entry_64(mach_task_self(), &size, 0, MAP_MEM_NAMED_CREATE | 3, &again, MACH_PORT_NULL)); CHECK(usable(again)); mach_port_deallocate(mach_task_self(), again);
  drop(0, n - 100); int second = fill(); CHECK(second == n); drop(0, second);
  pid_t child = fork(); if (!child) _exit(limit() == most ? 7 : 8); int status = 0; CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 7);
  child = fork(); if (!child) { int out[2]; pipe(out); if (!fork()) { dup2(out[1], 1); execv(argv[0], (char *[]){argv[0], "show", 0}); _exit(1); } close(out[1]); char t[64] = "", want[64]; read(out[0], t, 63); snprintf(want, 64, "limit %lu\n", most); _exit(strcmp(t, want) ? 9 : 7); }
  CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 7);
  printf("limit: %d checks, %d failures\n", checks, failures); return failures != 0;
}
