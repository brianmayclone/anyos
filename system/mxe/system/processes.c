// What programs learn of processes through libproc. A program sees only itself.
#include <errno.h>
#include <libproc.h>
#include <mach/mach.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

extern int task_info(mach_port_t, unsigned, void *, unsigned *), getdtablesize(void);

int proc_pidpath(int pid, void *b, uint32_t n) { uint32_t k = n; if (pid != getpid()) { errno = ESRCH; return 0; } return _NSGetExecutablePath(b, &k) ? 0 : (int)strlen(b); }
int proc_get_wakemon_params(pid_t p, int *rate, int *flags) { *rate = 0; *flags = 0; return 0; }
// What a program learns of itself: 1 open files, 4 use of the processor, 13 names and users.
int proc_listpids(uint32_t kind, uint32_t about, void *b, int n) { if (!b) return 4; if (n < 4) return 0; int me = getpid(); memcpy(b, &me, 4); return 4; }
int proc_pidinfo(int pid, int kind, uint64_t arg, void *b, int n) {
  if (pid != getpid()) { errno = ESRCH; return 0; }
  if (kind == 1) { int most = getdtablesize(), k = 0; if (most > 4096) most = 4096; for (int fd = 0; fd < most; fd++) { struct stat s; if (fstat(fd, &s)) continue; if (b && (k + 1) * 8 > n) break; if (b) ((int *)b)[k * 2] = fd, ((int *)b)[k * 2 + 1] = S_ISSOCK(s.st_mode) ? 2 : S_ISFIFO(s.st_mode) ? 6 : 1; k++; } return k * 8; }
  if (kind == 4) {
    struct { uint64_t virtual_size, resident, user, system, threads_user, threads_system; int policy, faults, pageins, copied, sent, received, mach, bsd, switches, threads, running, priority; } t = {0}; if (n < (int)sizeof t) { errno = ENOMEM; return 0; }
    uint64_t m[6] = {0}; unsigned c = 12; if (!task_info(mach_task_self(), 20, m, &c)) t.virtual_size = m[0], t.resident = m[1]; struct rusage u; getrusage(0, &u); t.user = (uint64_t)u.ru_utime.tv_sec * 1000000000 + (uint64_t)u.ru_utime.tv_usec * 1000; t.system = (uint64_t)u.ru_stime.tv_sec * 1000000000 + (uint64_t)u.ru_stime.tv_usec * 1000;
    t.policy = 1; t.faults = (int)(u.ru_minflt + u.ru_majflt); t.pageins = (int)u.ru_majflt; t.switches = (int)(u.ru_nvcsw + u.ru_nivcsw); t.threads = t.running = 1; memcpy(b, &t, sizeof t); return sizeof t;
  }
  if (kind == PROC_PIDT_SHORTBSDINFO) { struct proc_bsdshortinfo i = {.pbsi_pid = (uint32_t)pid, .pbsi_ppid = (uint32_t)getppid(), .pbsi_pgid = (uint32_t)getpgrp(), .pbsi_status = 2, .pbsi_uid = geteuid(), .pbsi_gid = getegid(), .pbsi_ruid = getuid(), .pbsi_rgid = getgid(), .pbsi_svuid = geteuid(), .pbsi_svgid = getegid()}; if (n < (int)sizeof i) { errno = ENOMEM; return 0; } strncpy(i.pbsi_comm, getprogname(), sizeof i.pbsi_comm - 1); memcpy(b, &i, sizeof i); return sizeof i; }
  errno = EINVAL; return 0;
}

/// Unlike `proc_listpids`, the answer is a number of processes and not of bytes.
int proc_listallpids(void *b, int n) {
  const int bytes = proc_listpids(1, 0, b, n);
  return bytes < 0 ? bytes : bytes / (int)sizeof(int);
}

/// Memory of a program has no file here that it could learn the name of.
int proc_regionfilename(int pid, uint64_t at, void *b, uint32_t n) {
  if (n) *(char *)b = 0;
  errno = pid == getpid() ? ENOENT : ESRCH;
  return 0;
}

static uint64_t ticks(struct timeval t) { return (uint64_t)t.tv_sec * 1000000000 + (uint64_t)t.tv_usec * 1000; } // one is a nanosecond

int proc_pid_rusage(int pid, int version, rusage_info_t *out) {
  static const size_t sizes[] = {96, 144, 160, 232, 296, 304, 464};
  if (pid != getpid()) { errno = ESRCH; return -1; }
  if (version < 0 || version >= (int)(sizeof sizes / sizeof *sizes) || !out) { errno = EINVAL; return -1; }
  struct rusage_info_v2 r = {.ri_uuid = {0}};
  struct rusage own, children;
  uint64_t memory[6] = {0};
  unsigned words = sizeof memory / (sizeof(int));
  getrusage(RUSAGE_SELF, &own);
  getrusage(RUSAGE_CHILDREN, &children);
  r.ri_user_time = ticks(own.ru_utime);
  r.ri_system_time = ticks(own.ru_stime);
  r.ri_pageins = (uint64_t)own.ru_majflt;
  r.ri_child_user_time = ticks(children.ru_utime);
  r.ri_child_system_time = ticks(children.ru_stime);
  r.ri_child_pageins = (uint64_t)children.ru_majflt;
  if (!task_info(mach_task_self(), 20, memory, &words)) r.ri_resident_size = r.ri_phys_footprint = memory[1];
  // What the newer versions add is not known here and stays zero.
  const size_t size = sizes[version];
  memset(out, 0, size);
  memcpy(out, &r, size < sizeof r ? size : sizeof r);
  return 0;
}
