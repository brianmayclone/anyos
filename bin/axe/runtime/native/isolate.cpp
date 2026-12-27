// A process that an app wants isolated: it sees neither the data of the app nor
// its other processes, has no network and cannot reach into another process. What
// it may ask the app for is decided in Processes.java.
#include "isolate.h"

#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <sched.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <initializer_list>

namespace {
const char *failed;
bool good(bool value, const char *what) {
  if (!value && !failed) failed = what;
  return value;
}

bool put(const char *path, const char *text, int create = 0) {
  const int fd = syscall(__NR_openat, AT_FDCWD, path, create | O_WRONLY | O_CLOEXEC, 0644);
  if (fd < 0) return false;
  const bool whole = write(fd, text, strlen(text)) == static_cast<ssize_t>(strlen(text));
  close(fd);
  return whole;
}

// Shows PATH in the new root, which is /tmp until it is complete.
bool show(const char *path, bool folder, unsigned long flags) {
  char to[96];
  snprintf(to, sizeof to, "/tmp%s", path);
  if (folder) {
    if (mkdir(to, 0755)) return false;
  } else {
    const int fd = syscall(__NR_openat, AT_FDCWD, to, O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0644);
    if (fd < 0) return false;
    close(fd);
  }
  return !mount(path, to, nullptr, MS_BIND | MS_REC, nullptr) &&
         (!flags || !mount(nullptr, to, nullptr, MS_BIND | MS_REMOUNT | flags, nullptr));
}
bool exists(const char *path) { return !access(path, F_OK); }

// A root of its own: files that this process leaves there reach nobody else.
bool new_root() {
  umask(022);
  if (mount("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, "mode=0755,size=64m")) return false;
  for (const char *folder : {"/tmp/app", "/tmp/data", "/tmp/dev", "/tmp/dev/socket", "/tmp/proc", "/tmp/tmp", "/tmp/odm"})
    if (mkdir(folder, 0755)) return false;
  return true;
}

// The system, and the programs and libraries of the app. Not its data.
bool show_programs() {
  constexpr unsigned long flags = MS_RDONLY | MS_NOSUID | MS_NODEV;
  for (const char *path : {"/system", "/apex", "/product", "/system_ext", "/vendor", "/linkerconfig", "/data/app", "/data/.translated", "/app/base.apk"})
    if (exists(path) && !show(path, path[1] != 'a' || path[4] != '/', flags)) return false;
  for (int i = 1;; i++) {
    char part[32];
    snprintf(part, sizeof part, "/app/part%d.apk", i);
    if (!exists(part)) return true;
    if (!show(part, false, flags)) return false;
  }
}

bool show_devices() {
  for (const char *path : {"/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom"})
    if (exists(path) && !show(path, false, 0)) return false;
  // Android counts the processors here, see launcher/enter.c.
  char text[16], to[64];
  cpu_set_t set;
  const int count = sched_getaffinity(0, sizeof set, &set) ? 1 : CPU_COUNT(&set);
  for (const char *folder : {"/tmp/sys", "/tmp/sys/devices", "/tmp/sys/devices/system", "/tmp/sys/devices/system/cpu"})
    if (mkdir(folder, 0755)) return false;
  snprintf(text, sizeof text, count > 1 ? "0-%d\n" : "0\n", count - 1);
  for (const char *name : {"online", "possible", "present"}) {
    snprintf(to, sizeof to, "/tmp/sys/devices/system/cpu/%s", name);
    if (!put(to, text, O_CREAT)) return false;
  }
  for (int i = 0; i < count; i++) {
    snprintf(to, sizeof to, "/tmp/sys/devices/system/cpu/cpu%d", i);
    if (mkdir(to, 0755)) return false;
  }
  return true;
}

// Only this process and what is the same for all.
bool show_processes(pid_t pid) {
  char own[32];
  snprintf(own, sizeof own, "/proc/%d", pid);
  if (!show(own, true, 0) || !show("/proc/self", true, 0) || !show("/proc/sys", true, 0)) return false;
  for (const char *path : {"/proc/cpuinfo", "/proc/meminfo", "/proc/stat", "/proc/version", "/proc/uptime", "/proc/loadavg", "/proc/filesystems"})
    if (exists(path) && !show(path, false, 0)) return false;
  return true;
}

bool enter_root() {
  const int old = open("/", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
  const bool done = old >= 0 && !chdir("/tmp") && !syscall(__NR_pivot_root, ".", ".") && !fchdir(old) && !umount2(".", MNT_DETACH) && !chdir("/");
  if (old >= 0) close(old);
  return done;
}

// Same user as the app, so the kernel would let it signal and read the others.
bool keep_to_itself(pid_t pid) {
#define LOAD(field) BPF_STMT(BPF_LD | BPF_W | BPF_ABS, static_cast<unsigned>(offsetof(seccomp_data, field)))
#define REFUSE(number) BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, number, 0, 1), BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM)
#define ONLY_ME(number) BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, number, 0, 4), LOAD(args[0]), \
    BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, static_cast<unsigned>(pid), 0, 1), BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW), \
    BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM)
#if defined(__aarch64__)
  constexpr unsigned audit_arch = AUDIT_ARCH_AARCH64;
#elif defined(__x86_64__)
  constexpr unsigned audit_arch = AUDIT_ARCH_X86_64;
#else
#error "AXE needs a seccomp architecture for this target"
#endif
  sock_filter code[] = {
      LOAD(arch), BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, audit_arch, 1, 0), BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
      LOAD(nr), BPF_JUMP(BPF_JMP | BPF_JGE | BPF_K, 0x40000000, 0, 1), BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | ENOSYS),
      REFUSE(__NR_ptrace), REFUSE(__NR_process_vm_readv), REFUSE(__NR_process_vm_writev), REFUSE(__NR_process_madvise),
      REFUSE(__NR_pidfd_open), REFUSE(__NR_pidfd_getfd), REFUSE(__NR_pidfd_send_signal), REFUSE(__NR_kcmp), REFUSE(__NR_tkill),
      REFUSE(__NR_unshare), REFUSE(__NR_setns), REFUSE(__NR_mount), REFUSE(__NR_umount2), REFUSE(__NR_move_mount), REFUSE(__NR_open_tree),
      REFUSE(__NR_fsopen), REFUSE(__NR_fsmount), REFUSE(__NR_pivot_root), REFUSE(__NR_bpf), REFUSE(__NR_perf_event_open), REFUSE(__NR_io_uring_setup),
      REFUSE(__NR_keyctl), REFUSE(__NR_add_key), REFUSE(__NR_request_key), REFUSE(__NR_userfaultfd),
      ONLY_ME(__NR_kill), ONLY_ME(__NR_tgkill), ONLY_ME(__NR_rt_sigqueueinfo), ONLY_ME(__NR_rt_tgsigqueueinfo),
      BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
  };
  const sock_fprog program{sizeof code / sizeof *code, code};
  return !prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) && !prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program);
}
}  // namespace

// Called between fork and exec, KEEP is the connection to the app.
// Returns what did not work, null if the process is isolated.
const char *axe_isolate(int keep) {
  const pid_t pid = syscall(__NR_getpid);
  char users[48], groups[48];
  snprintf(users, sizeof users, "%u %u 1\n", getuid(), getuid());
  snprintf(groups, sizeof groups, "%u %u 1\n", getgid(), getgid());
  good(!unshare(CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWNET | CLONE_NEWIPC), "namespaces") &&
      good(put("/proc/self/setgroups", "deny") && put("/proc/self/gid_map", groups) && put("/proc/self/uid_map", users), "user") &&
      good(!mount(nullptr, "/", nullptr, MS_PRIVATE | MS_REC, nullptr), "mounts") && good(new_root(), "new root") &&
      good(show_programs(), "programs") && good(show_devices(), "devices") && good(show_processes(pid), "processes") &&
      good(enter_root(), "root") &&
      good(!syscall(__NR_close_range, 3u, keep - 1u, 0) && !syscall(__NR_close_range, keep + 1u, ~0u, 0), "descriptors") &&
      good(keep_to_itself(pid), "filter");
  return failed;
}
