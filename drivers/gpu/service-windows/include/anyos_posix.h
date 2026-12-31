/* SPDX-License-Identifier: MIT
 * What virglrenderer's Venus part needs of Linux, for a Windows program in WXE.
 * Included before every file. The functions are in posix.c. */
#ifndef ANYOS_POSIX_H
#define ANYOS_POSIX_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <io.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

/* Memory that program and worker share. The numbers stand for descriptors. */
int memfd_create(const char *name, unsigned flags);
int anyos_ftruncate(int fd, uint64_t bytes);
void *mmap(void *at, size_t bytes, int protection, int flags, int fd, int64_t offset);
int munmap(void *at, size_t bytes);
int anyos_close(int fd);
int anyos_dup(int fd);
#define ftruncate anyos_ftruncate
#define close anyos_close
#define MFD_CLOEXEC 1u
#define MFD_ALLOW_SEALING 2u
#define PROT_READ 1
#define PROT_WRITE 2
#define MAP_SHARED 1
#define MAP_FAILED ((void *)-1)
static inline int getpagesize(void) { return 4096; }

/* Sleeps on a word that others may change, also in another process. */
long anyos_word(const volatile void *word, int op, uint32_t value, const struct timespec *limit);
#define FUTEX_WAIT 0
#define FUTEX_WAKE 1
#define SYS_futex 202
#define syscall(number, word, op, value, limit, ...) anyos_word(word, op, value, limit)

int anyos_clock(int clock, struct timespec *now);
#define clock_gettime anyos_clock

/* Threads keep the priority they have. */
#define PRIO_PROCESS 0
static inline int setpriority(int which, int who, int value) { (void)which, (void)who, (void)value; return 0; }
static inline int getpriority(int which, int who) { (void)which, (void)who; return 0; }
static inline int gettid(void) { return 0; }
#endif
