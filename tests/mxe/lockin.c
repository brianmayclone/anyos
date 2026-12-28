/* Gives up its rights, itself or in a child of the process, and waits (`free`: keeps them). Then
 * tests/mxe/kept_code.py looks at what the process still has. */
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

int sandbox_init_with_parameters(const char *, uint64_t, const char *const *, char **);

static int lock_in(int really) {
  const char *values[] = {"APP_PATH", "/tmp/app", "PROFILE_DIR", "/tmp/profile", "HOME_PATH", "/tmp", 0};
  char *error = 0, end;
  int bad = really && sandbox_init_with_parameters("(version 1)(deny default)", 0, values, &error) != 0;
  printf("LOCKED %d %d\n", getpid(), bad);
  fflush(stdout);
  read(0, &end, 1);
  printf("lockin: 1 checks, %d failures\n", bad);
  fflush(stdout);
  return bad;
}

int main(int argc, char **argv) {
  if (argc < 2 || strcmp(argv[1], "child")) return lock_in(argc < 2 || strcmp(argv[1], "free"));
  pid_t child = fork();
  if (child == 0) _exit(lock_in(1));
  int status = 1;
  waitpid(child, &status, 0);
  return status != 0;
}
