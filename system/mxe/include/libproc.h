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
__BEGIN_DECLS
int proc_pidinfo(int, int, uint64_t, void *, int); int proc_name(int, void *, uint32_t); int proc_pidpath(int, void *, uint32_t);
__END_DECLS
