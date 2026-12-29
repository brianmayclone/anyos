// What a program asks about its own rights and those of others.
#include <errno.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

// The state of a signature: programs here have none that a system checked, and no rules that come with one.
int csops(pid_t pid, unsigned op, void *out, size_t room) {
  if (op || room < 4) { errno = EINVAL; return -1; }
  if (pid && kill(pid, 0) && errno == ESRCH) return -1;
  memset(out, 0, 4); return 0;
}
// Calls into a module of the kernel for rules, such as the one behind `sandbox_init`. There is none, and that is what a program is told.
int __mac_syscall(const char *policy, int call, void *arg) { errno = ENOSYS; return -1; }
// The older name of the same call. Chromium asks with it for the state of the system's own rules.
int __sandbox_ms(const char *policy, int call, void *arg) { return __mac_syscall(policy, call, arg); }
// Passes the right to a file on to another process. Rights belong to users here, so there is nothing to pass on.
const char *APP_SANDBOX_READ = "com.apple.app-sandbox.read", *APP_SANDBOX_READ_WRITE = "com.apple.app-sandbox.read-write";
char *sandbox_extension_issue_file(const char *kind, const char *path, uint32_t flags) { errno = ENOTSUP; return NULL; }
int64_t sandbox_extension_consume(const char *token) { errno = ENOTSUP; return -1; }
int sandbox_extension_release(int64_t handle) { errno = EINVAL; return -1; }
// Each process answers for itself.
pid_t responsibility_get_pid_responsible_for_pid(pid_t pid) { return pid; }
// Descriptors that only their owner closes: the owner is not checked.
int change_fdguard_np(int fd, const uint64_t *old, unsigned old_flags, const uint64_t *new, unsigned new_flags, int *fd_flags) { return 0; }
int guarded_close_np(int fd, const uint64_t *guard) { return close(fd); }
