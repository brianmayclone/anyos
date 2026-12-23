/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/types.h>
struct dirent { __uint64_t d_ino, d_seekoff; __uint16_t d_reclen, d_namlen; __uint8_t d_type; char d_name[1024]; };
typedef struct _dirdesc DIR;
#define d_fileno d_ino
#define DT_UNKNOWN 0
#define DT_FIFO 1
#define DT_CHR 2
#define DT_DIR 4
#define DT_BLK 6
#define DT_REG 8
#define DT_LNK 10
#define DT_SOCK 12
__BEGIN_DECLS

DIR *opendir(const char *) __DARWIN_INODE64(opendir); DIR *fdopendir(int) __DARWIN_INODE64(fdopendir); struct dirent *readdir(DIR *) __DARWIN_INODE64(readdir);
int closedir(DIR *); void rewinddir(DIR *) __DARWIN_INODE64(rewinddir); int dirfd(DIR *);
__END_DECLS
