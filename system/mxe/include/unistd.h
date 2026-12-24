/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stddef.h>
#include <sys/types.h>
#include <sys/_timespec.h>
#define STDIN_FILENO 0
#define STDOUT_FILENO 1
#define STDERR_FILENO 2
#define F_OK 0
#define X_OK 1
#define W_OK 2
#define R_OK 4
#ifndef SEEK_SET
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#endif
#define _POSIX_VERSION 200112L
#define _POSIX_THREADS 200112L
#define _POSIX_TIMERS 0
#define _SC_ARG_MAX 1
#define _SC_CLK_TCK 3
#define _SC_OPEN_MAX 5
#define _SC_PAGESIZE 29
#define _SC_PAGE_SIZE _SC_PAGESIZE
#define _SC_NPROCESSORS_CONF 57
#define _SC_NPROCESSORS_ONLN 58
#define _SC_GETPW_R_SIZE_MAX 71
#define _PC_NAME_MAX 4
#define _PC_PATH_MAX 5
__BEGIN_DECLS

int access(const char *, int); int faccessat(int, const char *, int, int); int chdir(const char *); int fchdir(int); int close(int); int dup(int); int dup2(int, int);
int chown(const char *, uid_t, gid_t); int fchown(int, uid_t, gid_t); int lchown(const char *, uid_t, gid_t); void _exit(int) __dead2;
int execl(const char *, const char *, ...); int execlp(const char *, const char *, ...); int execle(const char *, const char *, ...); int execv(const char *, char *const *); int execve(const char *, char *const *, char *const *); int execvp(const char *, char *const *);
pid_t fork(void); pid_t getpid(void); pid_t getppid(void); uid_t getuid(void); uid_t geteuid(void); gid_t getgid(void); gid_t getegid(void);
int fsync(int); int ftruncate(int, off_t); int truncate(const char *, off_t); char *getcwd(char *, size_t); int gethostname(char *, size_t); int isatty(int);
int link(const char *, const char *); int linkat(int, const char *, int, const char *, int); int symlink(const char *, const char *); int symlinkat(const char *, int, const char *);
off_t lseek(int, off_t, int); long pathconf(const char *, int); long fpathconf(int, int); int pipe(int *); ssize_t pread(int, void *, size_t, off_t);
ssize_t pwrite(int, const void *, size_t, off_t); ssize_t read(int, void *, size_t); ssize_t write(int, const void *, size_t);
ssize_t readlink(const char *, char *, size_t); ssize_t readlinkat(int, const char *, char *, size_t); int rmdir(const char *); long sysconf(int);
unsigned sleep(unsigned); int pause(void); int usleep(useconds_t); unsigned alarm(unsigned); int unlink(const char *); int unlinkat(int, const char *, int); int getpagesize(void);
int getentropy(void *, size_t); int issetugid(void); int getopt(int, char *const *, const char *); size_t confstr(int, char *, size_t);
extern char *optarg; extern int optind, opterr, optopt;
pid_t getpgrp(void); int setpgid(pid_t, pid_t); pid_t getpgid(pid_t); pid_t vfork(void); pid_t getsid(pid_t); pid_t tcgetpgrp(int); int tcsetpgrp(int, pid_t);
pid_t setsid(void); int setuid(uid_t); int setgid(gid_t); int initgroups(const char *, int); int getgrouplist(const char *, int, int *, int *); int getgroups(int, gid_t *); int chroot(const char *); int fchownat(int, const char *, uid_t, gid_t, int); void sync(void); int sethostname(const char *, int); int nice(int); char *ttyname(int);
int syscall(int, ...);
__END_DECLS
