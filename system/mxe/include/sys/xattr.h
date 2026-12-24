/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <sys/cdefs.h>
#include <sys/types.h>
#define XATTR_NOFOLLOW 1
#define XATTR_CREATE 2
#define XATTR_REPLACE 4
__BEGIN_DECLS
ssize_t getxattr(const char *, const char *, void *, size_t, uint32_t, int); ssize_t fgetxattr(int, const char *, void *, size_t, uint32_t, int);
int setxattr(const char *, const char *, const void *, size_t, uint32_t, int); int fsetxattr(int, const char *, const void *, size_t, uint32_t, int);
int removexattr(const char *, const char *, int); int fremovexattr(int, const char *, int);
ssize_t listxattr(const char *, char *, size_t, int); ssize_t flistxattr(int, char *, size_t, int);
__END_DECLS
