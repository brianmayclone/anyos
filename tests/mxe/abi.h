/* Declarations of the public macOS interface used by the tests. Written
 * from the documented layouts, so no SDK is needed. */
#pragma once
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
typedef long ssize_t; typedef int64_t off_t; typedef int pid_t; typedef uint32_t socklen_t;
struct timespec { long tv_sec, tv_nsec; };
struct timeval { long tv_sec; int tv_usec; };
struct stat {
  int32_t st_dev; uint16_t st_mode, st_nlink; uint64_t st_ino; uint32_t st_uid, st_gid; int32_t st_rdev;
  struct timespec st_atim, st_mtim, st_ctim, st_btim; off_t st_size; int64_t st_blocks; int32_t st_blksize;
  uint32_t st_flags, st_gen; int32_t st_lspare; int64_t st_qspare[2];
};
struct dirent { uint64_t d_ino, d_seekoff; uint16_t d_reclen, d_namlen; uint8_t d_type; char d_name[1024]; };
typedef struct { long sig; char opaque[56]; } pthread_mutex_t;
typedef struct { long sig; char opaque[40]; } pthread_cond_t;
typedef struct { long sig; char opaque[8]; } pthread_once_t;
typedef struct { long sig; char opaque[8]; } pthread_mutexattr_t;
typedef struct { long sig; char opaque[56]; } pthread_attr_t;
typedef struct { long sig; char opaque[192]; } pthread_rwlock_t;
typedef void *pthread_t; typedef unsigned long pthread_key_t;
#define PTHREAD_MUTEX_INITIALIZER {0x32AAABA7, {0}}
#define PTHREAD_RECURSIVE_MUTEX_INITIALIZER {0x32AAABA2, {0}}
#define PTHREAD_COND_INITIALIZER {0x3CB0B1BB, {0}}
#define PTHREAD_ONCE_INIT {0x30B1BCBA, {0}}
struct siginfo { int si_signo, si_errno, si_code, si_pid; uint32_t si_uid; int si_status; void *si_addr; uint64_t pad[9]; };
struct sigaction { void (*handler)(int, struct siginfo *, void *); uint32_t mask; int flags; };
struct regs { uint64_t rax, rbx, rcx, rdx, rdi, rsi, rbp, rsp, r8, r9, r10, r11, r12, r13, r14, r15, rip, rflags, cs, fs, gs; };
struct mcontext { uint16_t trapno, cpu; uint32_t err; uint64_t faultvaddr; struct regs ss; };
struct ucontext { int onstack; uint32_t sigmask; void *sp; size_t size; int flags; void *link; size_t mcsize; struct mcontext *mc; };
struct kevent { uint64_t ident; int16_t filter; uint16_t flags; uint32_t fflags; int64_t data; void *udata; };
struct sockaddr_in { uint8_t sin_len, sin_family; uint16_t sin_port; uint32_t sin_addr; char zero[8]; };
struct sockaddr_in6 { uint8_t sin6_len, sin6_family; uint16_t sin6_port; uint32_t flow; uint8_t addr[16]; uint32_t scope; };
struct addrinfo { int flags, family, socktype, protocol; socklen_t addrlen; char *canonname; void *addr; struct addrinfo *next; };
struct iovec { void *base; size_t len; };
struct msghdr { void *name; socklen_t namelen; struct iovec *iov; int iovlen; void *control; socklen_t controllen; int flags; };
struct termios { unsigned long iflag, oflag, cflag, lflag; uint8_t cc[20]; unsigned long ispeed, ospeed; };
typedef struct FILE FILE;
extern FILE *__stdoutp, *__stderrp;
extern struct { char magic[8], encoding[32]; void *a, *b; int invalid; uint32_t types[256]; int lower[256], upper[256]; } _DefaultRuneLocale;
int *__error(void);
#define errno (*__error())
extern char **environ;
int printf(const char *, ...); int snprintf(char *, size_t, const char *, ...); int fprintf(FILE *, const char *, ...);
int vsnprintf(char *, size_t, const char *, va_list); int fflush(FILE *); int puts(const char *);
int open(const char *, int, ...); int close(int); ssize_t read(int, void *, size_t); ssize_t write(int, const void *, size_t);
int stat(const char *, struct stat *) __asm("_stat$INODE64"); int fstat(int, struct stat *) __asm("_fstat$INODE64");
int lstat(const char *, struct stat *) __asm("_lstat$INODE64");
void *opendir(const char *) __asm("_opendir$INODE64"); struct dirent *readdir(void *) __asm("_readdir$INODE64"); int closedir(void *);
int unlink(const char *); int rmdir(const char *); char *mkdtemp(char *); int mkdir(const char *, uint16_t); int symlink(const char *, const char *);
int fcntl(int, int, ...); int dup(int); int pipe(int *); off_t lseek(int, off_t, int); int utimensat(int, const char *, const struct timespec *, int);
char *realpath(const char *, char *) __asm("_realpath$DARWIN_EXTSN");
void *mmap(void *, size_t, int, int, int, off_t); int munmap(void *, size_t); int mprotect(void *, size_t, int);
void *malloc(size_t); void free(void *); int posix_memalign(void **, size_t, size_t); size_t malloc_size(void *);
void *memcpy(void *, const void *, size_t); void *memset(void *, int, size_t); int memcmp(const void *, const void *, size_t);
size_t strlen(const char *); int strcmp(const char *, const char *); char *strerror(int); void memset_pattern16(void *, const void *, size_t);
long strtol(const char *, char **, int); double strtod(const char *, char **); void qsort_r(void *, size_t, size_t, void *, int (*)(void *, const void *, const void *));
int pthread_create(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *); int pthread_join(pthread_t, void **); pthread_t pthread_self(void);
int pthread_mutex_lock(pthread_mutex_t *); int pthread_mutex_unlock(pthread_mutex_t *); int pthread_mutex_trylock(pthread_mutex_t *);
int pthread_mutex_init(pthread_mutex_t *, const pthread_mutexattr_t *); int pthread_mutex_destroy(pthread_mutex_t *);
int pthread_mutexattr_init(pthread_mutexattr_t *); int pthread_mutexattr_settype(pthread_mutexattr_t *, int);
int pthread_cond_wait(pthread_cond_t *, pthread_mutex_t *); int pthread_cond_signal(pthread_cond_t *); int pthread_cond_broadcast(pthread_cond_t *);
int pthread_cond_timedwait_relative_np(pthread_cond_t *, pthread_mutex_t *, const struct timespec *); int pthread_cond_destroy(pthread_cond_t *);
int pthread_once(pthread_once_t *, void (*)(void)); int pthread_key_create(pthread_key_t *, void (*)(void *));
int pthread_setspecific(pthread_key_t, const void *); void *pthread_getspecific(pthread_key_t); int pthread_main_np(void);
int pthread_attr_init(pthread_attr_t *); int pthread_attr_setstacksize(pthread_attr_t *, size_t); size_t pthread_get_stacksize_np(pthread_t);
void *pthread_get_stackaddr_np(pthread_t); int pthread_kill(pthread_t, int);
int pthread_rwlock_wrlock(pthread_rwlock_t *); int pthread_rwlock_tryrdlock(pthread_rwlock_t *); int pthread_rwlock_unlock(pthread_rwlock_t *);
int pthread_rwlock_init(pthread_rwlock_t *, void *);
void os_unfair_lock_lock(uint32_t *); void os_unfair_lock_unlock(uint32_t *);
int sigaction(int, const struct sigaction *, struct sigaction *); int raise(int); int kill(pid_t, int); int sigprocmask(int, const uint32_t *, uint32_t *);
int kqueue(void); int kevent(int, const struct kevent *, int, struct kevent *, int, const struct timespec *);
int socket(int, int, int); int bind(int, const void *, socklen_t); int listen(int, int); int accept(int, void *, socklen_t *); int connect(int, const void *, socklen_t);
int getsockname(int, void *, socklen_t *); int socketpair(int, int, int, int *); int setsockopt(int, int, int, const void *, socklen_t); int getsockopt(int, int, int, void *, socklen_t *);
ssize_t sendmsg(int, const struct msghdr *, int); ssize_t recvmsg(int, struct msghdr *, int);
int getaddrinfo(const char *, const char *, const struct addrinfo *, struct addrinfo **); void freeaddrinfo(struct addrinfo *);
pid_t getpid(void); pid_t fork(void); pid_t waitpid(pid_t, int *, int); void _exit(int); void exit(int); int execv(const char *, char *const *); int atexit(void (*)(void));
int posix_spawn(pid_t *, const char *, void *const *, void *const *, char *const *, char *const *);
int posix_spawn_file_actions_init(void **); int posix_spawn_file_actions_adddup2(void **, int, int); int posix_spawn_file_actions_destroy(void **);
int clock_gettime(int, struct timespec *); int gettimeofday(struct timeval *, void *); int nanosleep(const struct timespec *, struct timespec *); uint64_t mach_absolute_time(void); int mach_timebase_info(uint32_t *);
int select(int, void *, void *, void *, struct timeval *); int getppid(void); int sysctlnametomib(const char *, int *, size_t *); extern const char *const sys_errlist[]; extern const int sys_nerr; int sysctl(int *, unsigned, void *, size_t *, void *, size_t); int sysctlbyname(const char *, void *, size_t *, void *, size_t); long sysconf(int);
int setjmp(int *) __attribute__((returns_twice)); void longjmp(int *, int) __attribute__((noreturn)); int _NSGetExecutablePath(char *, uint32_t *);
void *dlopen(const char *, int); void *dlsym(void *, const char *); char *dlerror(void); int posix_openpt(int); int ioctl(int, unsigned long, ...); char *ptsname(int); int isatty(int); int tcgetattr(int, struct termios *); int tcsetattr(int, int, const struct termios *);
void *dispatch_semaphore_create(long); long dispatch_semaphore_signal(void *); long dispatch_semaphore_wait(void *, uint64_t); uint64_t dispatch_time(uint64_t, int64_t);
char *setlocale(int, const char *); char *getenv(const char *); int setenv(const char *, const char *, int);
