// SPDX-License-Identifier: MIT
// Runs one program of the Android tree on its own, without an app and a window:
//   inside TREE PROGRAM [ARGUMENTS]
// The launcher for apps is bin/axe/runtime/launcher/enter.c.
#define _GNU_SOURCE
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#define DO(call) do { if ((call) < 0) { perror(#call); exit(111); } } while (0)

static void put(const char *file, const char *text) {
  int fd = open(file, O_WRONLY);
  DO(fd);
  DO(write(fd, text, strlen(text)));
  close(fd);
}

static void attach(const char *from, const char *to) {
  DO(mount(from, to, NULL, MS_BIND | MS_REC | MS_SILENT, NULL));
}

int main(int argc, char **argv) {
  if (argc < 3 || argc > 20) return 64;
  char line[8192], from[600], *env[64], *args[32];
  unsigned uid = getuid(), gid = getgid();
  DO(unshare(CLONE_NEWUSER | CLONE_NEWNS));
  put("/proc/self/setgroups", "deny");
  snprintf(line, sizeof line, "10000 %u 1\n", gid);
  put("/proc/self/gid_map", line);
  snprintf(line, sizeof line, "10000 %u 1\n", uid);
  put("/proc/self/uid_map", line);
  // The same steps as for an app: a root in memory, the old one below it.
  DO(mount(NULL, "/", NULL, MS_SLAVE | MS_REC | MS_SILENT, NULL));
  DO(mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, NULL));
  DO(chdir("/tmp"));
  DO(mkdir("newroot", 0755));
  DO(mkdir("oldroot", 0755));
  DO(mount("newroot", "newroot", NULL, MS_SILENT | MS_MGC_VAL | MS_BIND | MS_REC, NULL));
  DO(syscall(SYS_pivot_root, "/tmp", "oldroot"));
  DO(chdir("/"));
  static const char *const parts[] = {"/system", "/apex", "/product", "/system_ext", "/vendor", "/linkerconfig"};
  char to[600];
  for (unsigned i = 0; i < sizeof parts / sizeof *parts; i++) {
    snprintf(from, sizeof from, "/oldroot%s%s", argv[1], parts[i]);
    snprintf(to, sizeof to, "/newroot%s", parts[i]);
    DO(mkdir(to, 0755));
    attach(from, to);
  }
  DO(mkdir("/newroot/data", 0755));
  DO(mkdir("/newroot/proc", 0755));
  attach("/oldroot/proc", "/newroot/proc");
  DO(mkdir("/newroot/dev", 0755));
  static const char *const devices[] = {"/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"};
  for (unsigned i = 0; i < sizeof devices / sizeof *devices; i++) {
    snprintf(from, sizeof from, "/oldroot%s", devices[i]);
    snprintf(to, sizeof to, "/newroot%s", devices[i]);
    int fd = open(to, O_CREAT | O_WRONLY, 0600);
    DO(fd);
    close(fd);
    attach(from, to);
  }
  DO(umount2("/oldroot", MNT_DETACH));
  DO(chdir("/newroot"));
  DO(syscall(SYS_pivot_root, ".", "."));
  DO(umount2(".", MNT_DETACH));
  DO(chdir("/"));
  int n = 0, a = 0, file = open("/linkerconfig/environment", O_RDONLY);
  DO(file);
  ssize_t size = read(file, line, sizeof line - 1);
  DO(size);
  line[size] = 0;
  for (char *s = strtok(line, "\n"); s && n < 60; s = strtok(NULL, "\n")) env[n++] = s;
  env[n] = NULL;
  args[a++] = "/apex/com.android.runtime/bin/linker64";
  for (int i = 2; i < argc; i++) args[a++] = argv[i];
  args[a] = NULL;
  execve(args[0], args, env);
  perror(args[0]);
  return 111;
}
