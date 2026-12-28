/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/types.h>
typedef struct _copyfile_state *copyfile_state_t; typedef __uint32_t copyfile_flags_t;
#define COPYFILE_ACL 1
#define COPYFILE_STAT 2
#define COPYFILE_XATTR 4
#define COPYFILE_DATA 8
#define COPYFILE_SECURITY (COPYFILE_STAT | COPYFILE_ACL)
#define COPYFILE_METADATA (COPYFILE_SECURITY | COPYFILE_XATTR)
#define COPYFILE_RECURSIVE (1 << 15)
#define COPYFILE_CHECK (1 << 16)
#define COPYFILE_EXCL (1 << 17)
#define COPYFILE_NOFOLLOW_SRC (1 << 18)
#define COPYFILE_NOFOLLOW_DST (1 << 19)
#define COPYFILE_NOFOLLOW (COPYFILE_NOFOLLOW_SRC | COPYFILE_NOFOLLOW_DST)
#define COPYFILE_MOVE (1 << 20)
#define COPYFILE_UNLINK (1 << 21)
#define COPYFILE_CLONE (1 << 24)
#define COPYFILE_CLONE_FORCE (1 << 25)
#define COPYFILE_STATE_COPIED 8
#define COPYFILE_STATE_WAS_CLONED 10
#define COPYFILE_ALL (COPYFILE_METADATA | COPYFILE_DATA)
__BEGIN_DECLS

int copyfile(const char *, const char *, copyfile_state_t, copyfile_flags_t); int fcopyfile(int, int, copyfile_state_t, copyfile_flags_t);
copyfile_state_t copyfile_state_alloc(void); int copyfile_state_free(copyfile_state_t); int copyfile_state_get(copyfile_state_t, __uint32_t, void *);
__END_DECLS
