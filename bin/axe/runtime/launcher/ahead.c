#define _GNU_SOURCE
#include "ahead.h"

#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#if defined(__aarch64__)
#define AXE_ISA "arm64"
#define AXE_VARIANT "generic"
#else
#define AXE_ISA "x86_64"
#define AXE_VARIANT "x86_64"
#endif

static char made[600], done[600];

static void names(const char* root, const char* apk) {
  snprintf(done, sizeof done, "%s%s.oat", root, apk);
  snprintf(made, sizeof made, "%s%s.oat.new", root, apk);
}

// The folder and at most the two levels below that the compiler makes.
static int drop(const char* path, int depth) {
  struct stat s;
  if (lstat(path, &s)) return 0;
  if (!S_ISDIR(s.st_mode)) return unlink(path);
  DIR* d = depth ? opendir(path) : NULL;
  if (!d) return rmdir(path);
  char below[1200];
  for (struct dirent* e; (e = readdir(d));)
    if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..") &&
        snprintf(below, sizeof below, "%s/%s", path, e->d_name) < (int)sizeof below) drop(below, depth - 1);
  closedir(d);
  return rmdir(path);
}

const char* ahead_wanted(int count, char** args) {
  for (int i = 8; i < count; i++) {
    if (!strcmp(args[i], "+COMPILE=verify")) return "--compiler-filter=verify";
    if (!strcmp(args[i], "+COMPILE=speed")) return "--compiler-filter=speed";
  }
  return NULL;
}

const char* ahead_begin(const char* apk, unsigned owner) {
  char inner[700];
  names("", apk);
  drop(made, 2);
  snprintf(inner, sizeof inner, "%s/" AXE_ISA, made);
  if (mkdir(made, 0700) || mkdir(inner, 0700)) return NULL;
  if (owner != getuid() && (chown(made, owner, owner) || chown(inner, owner, owner))) return NULL;
  return made;
}

int ahead_finish(const char* apk, int complete) {
  names("", apk);
  if (complete && !drop(done, 2) && !rename(made, done)) return 0;
  drop(made, 2);
  return 1;
}

const char* ahead_result(const char* root, const char* apk) {
  struct stat s;
  names(root, apk);
  return !lstat(done, &s) && S_ISDIR(s.st_mode) ? done : NULL;
}

void ahead_run(const char* kind, char** env) {
  setpriority(PRIO_PROCESS, 0, 19);  // Nobody waits for it.
  char* args[] = {
      "/apex/com.android.runtime/bin/linker64", "/apex/com.android.art/bin/dex2oat64",
      "--dex-file=/app/base.apk", "--dex-location=/app/base.apk",
      "--oat-file=/app/oat/" AXE_ISA "/base.odex", "--output-vdex=/app/oat/" AXE_ISA "/base.vdex",
      "--instruction-set=" AXE_ISA, "--instruction-set-variant=" AXE_VARIANT, (char*)kind,
      "--boot-image=/system/framework/boot.art", "--class-loader-context=PCL[]", "--android-root=/system", "-j2",
      "--runtime-arg", "-Xms64m", "--runtime-arg", "-Xmx512m", "--runtime-arg", "-Xnorelocate", NULL};
  pid_t child = fork();
  if (!child) {
    execve(args[0], args, env);
    _exit(72);
  }
  int status = 72 << 8;
  while (child > 0 && waitpid(child, &status, 0) < 0 && errno == EINTR) {}
  usleep(100000);  // Its last messages end with this process.
  _exit(WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status));
}
