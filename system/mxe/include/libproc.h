/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stdint.h>
#include <sys/param.h>
#include <sys/types.h>
#define PROC_PIDT_SHORTBSDINFO 13
#define PROC_FLAG_TRACED 2
#define PROC_PIDPATHINFO_MAXSIZE (4 * MAXPATHLEN)
struct proc_bsdshortinfo { uint32_t pbsi_pid, pbsi_ppid, pbsi_pgid, pbsi_status; char pbsi_comm[16]; uint32_t pbsi_flags; uid_t pbsi_uid; gid_t pbsi_gid; uid_t pbsi_ruid; gid_t pbsi_rgid; uid_t pbsi_svuid; gid_t pbsi_svgid; uint32_t pbsi_rfu; };
#define PROC_PIDT_SHORTBSDINFO_SIZE ((int)sizeof(struct proc_bsdshortinfo))
/* What a process used. Each version adds to the one before; the numbers are RUSAGE_INFO_V0 to V6. */
struct rusage_info_v2 {
  uint8_t ri_uuid[16];
  uint64_t ri_user_time, ri_system_time, ri_pkg_idle_wkups, ri_interrupt_wkups, ri_pageins, ri_wired_size, ri_resident_size, ri_phys_footprint, ri_proc_start_abstime, ri_proc_exit_abstime;
  uint64_t ri_child_user_time, ri_child_system_time, ri_child_pkg_idle_wkups, ri_child_interrupt_wkups, ri_child_pageins, ri_child_elapsed_abstime;
  uint64_t ri_diskio_bytesread, ri_diskio_byteswritten;
};
typedef void *rusage_info_t;
__BEGIN_DECLS
int proc_listpids(uint32_t, uint32_t, void *, int); int proc_listallpids(void *, int); int proc_pid_rusage(int, int, rusage_info_t *);
int proc_regionfilename(int, uint64_t, void *, uint32_t);
int proc_pidinfo(int, int, uint64_t, void *, int); int proc_name(int, void *, uint32_t); int proc_pidpath(int, void *, uint32_t);
__END_DECLS
