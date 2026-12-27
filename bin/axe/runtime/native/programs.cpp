// Native ARM64 uses Bionic's own exec and spawn functions.
#if defined(__x86_64__)
// Programs that an app brings along may be for ARM64. Whoever starts one gets
// the program that translates it, with the same arguments.
#include <alloca.h>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <elf.h>
#include <fcntl.h>
#include <spawn.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <vector>

#define EXPORT extern "C" __attribute__((visibility("default")))

namespace {
constexpr char kTranslator[] = "/system/bin/axe-arm64";

// Runs between fork and exec: nothing here may allocate or lock.
bool is_arm64(const char *path) {
  Elf64_Ehdr e;
  const int fd = syscall(__NR_openat, AT_FDCWD, path, O_RDONLY | O_CLOEXEC, 0);
  if (fd < 0) return false;
  const bool whole = pread(fd, &e, sizeof e, 0) == sizeof e;
  close(fd);
  return whole && !memcmp(e.e_ident, ELFMAG, SELFMAG) && e.e_ident[EI_CLASS] == ELFCLASS64 && e.e_machine == EM_AARCH64;
}

size_t length(char *const *list) {
  size_t n = 0;
  while (list && list[n]) n++;
  return n;
}

// to has room for three more than args.
void translated(const char **to, const char *path, char *const *args) {
  *to++ = kTranslator;
  *to++ = path;
  while (args && *args) *to++ = *args++;
  *to = nullptr;
}
bool too_many(size_t n) { return n > 65536; }

int start(const char *path, char *const *args, char *const *env) {
  if (!path || !is_arm64(path)) return syscall(__NR_execve, path, args, env);
  if (access(path, X_OK)) return -1;
  const size_t n = length(args);
  if (too_many(n)) return errno = E2BIG, -1;
  auto **all = static_cast<const char **>(alloca((n + 3) * sizeof(char *)));
  translated(all, path, args);
  return syscall(__NR_execve, kTranslator, all, env);
}

// Where the shell would find this ARM64 program. False if it is something else.
bool find(const char *name, char (&found)[4096]) {
  if (!name || !*name) return false;
  if (strchr(name, '/')) return strlcpy(found, name, sizeof found) < sizeof found && is_arm64(found);
  const char *path = getenv("PATH");
  while (path && *path) {
    const size_t part = strcspn(path, ":"), rest = strlen(name);
    if (part && part + rest + 2 <= sizeof found) {
      memcpy(found, path, part);
      found[part] = '/';
      memcpy(found + part + 1, name, rest + 1);
      if (!access(found, X_OK)) return is_arm64(found);
    }
    path += part + (path[part] == ':');
  }
  return false;
}

// Looked up before any fork.
decltype(&execvpe) next_execvpe;
decltype(&posix_spawn) next_spawn, next_spawnp;
__attribute__((constructor)) void prepare() {
  next_execvpe = reinterpret_cast<decltype(next_execvpe)>(dlsym(RTLD_NEXT, "execvpe"));
  next_spawn = reinterpret_cast<decltype(next_spawn)>(dlsym(RTLD_NEXT, "posix_spawn"));
  next_spawnp = reinterpret_cast<decltype(next_spawnp)>(dlsym(RTLD_NEXT, "posix_spawnp"));
}

int spawn(decltype(next_spawn) next, bool search, pid_t *pid, const char *name, const posix_spawn_file_actions_t *actions,
          const posix_spawnattr_t *attributes, char *const *args, char *const *env) {
  char found[4096];
  if (!name || !(search ? find(name, found) : is_arm64(name))) return next(pid, name, actions, attributes, args, env);
  const size_t n = length(args);
  if (too_many(n)) return E2BIG;
  std::vector<const char *> all(n + 3);
  translated(all.data(), search ? found : name, args);
  return next_spawn(pid, kTranslator, actions, attributes, const_cast<char *const *>(all.data()), env);
}
}  // namespace

EXPORT int execve(const char *path, char *const *args, char *const *env) { return start(path, args, env); }
EXPORT int execv(const char *path, char *const *args) { return start(path, args, environ); }
EXPORT int execvpe(const char *name, char *const *args, char *const *env) {
  char found[4096];
  return find(name, found) ? start(found, args, env) : next_execvpe(name, args, env);
}
EXPORT int execvp(const char *name, char *const *args) { return execvpe(name, args, environ); }
EXPORT int posix_spawn(pid_t *pid, const char *path, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *attributes,
                       char *const *args, char *const *env) {
  return spawn(next_spawn, false, pid, path, actions, attributes, args, env);
}
EXPORT int posix_spawnp(pid_t *pid, const char *name, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *attributes,
                        char *const *args, char *const *env) {
  return spawn(next_spawnp, true, pid, name, actions, attributes, args, env);
}
#endif
