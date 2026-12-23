/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/types.h>
typedef struct fsid { __int32_t val[2]; } fsid_t;
struct statfs { __uint32_t f_bsize; __int32_t f_iosize; __uint64_t f_blocks, f_bfree, f_bavail, f_files, f_ffree; fsid_t f_fsid; uid_t f_owner; __uint32_t f_type, f_flags, f_fssubtype;
  char f_fstypename[16], f_mntonname[1024], f_mntfromname[1024]; __uint32_t f_flags_ext, f_reserved[7]; };
#define MNT_RDONLY 1
#define MNT_LOCAL 0x1000
#define MNT_WAIT 1
#define MNT_NOWAIT 2
__BEGIN_DECLS
int statfs(const char *, struct statfs *) __asm("_statfs$INODE64"); int fstatfs(int, struct statfs *) __asm("_fstatfs$INODE64");
int getfsstat(struct statfs *, int, int) __DARWIN_INODE64(getfsstat); int getmntinfo(struct statfs **, int) __DARWIN_INODE64(getmntinfo);
__END_DECLS
