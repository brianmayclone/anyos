/* SPDX-License-Identifier: MIT
 * The few calls of Linux that virglrenderer's Venus part uses. Memory that it
 * shares with a program is mapped once, by the kernel, and counted here:
 * descriptors and mappings only are references to it. */
#include "anyos_posix.h"
#include "worker.h"
#include <errno.h>
#include <stdlib.h>
#include <windows.h>

struct virgl_context;
struct virgl_context *virgl_context_lookup(uint32_t number);

enum { FIRST = 1 << 20 }; /* above all descriptors of the C library */

/* A place without bytes has no memory yet, one without uses is free. */
struct piece { uint64_t at, bytes; uint32_t uses; };
static struct piece *pieces;
static uint32_t count;
static SRWLOCK lock = SRWLOCK_INIT;

static struct piece *of(int fd)
{
   const uint32_t i = (uint32_t)fd - FIRST;
   return i < count && pieces[i].uses ? &pieces[i] : NULL;
}

/* With the lock. Returns the memory that nobody uses any more. */
static struct piece let_go(struct piece *piece)
{
   struct piece last = { 0 };
   if (!--piece->uses)
      last = *piece, *piece = (struct piece){ 0 };
   return last;
}

static void give_back(struct piece piece)
{
   if (piece.at)
      door(UNSHARE, piece.at, piece.bytes, 0);
}

int memfd_create(const char *name, unsigned flags)
{
   (void)name, (void)flags;
   AcquireSRWLockExclusive(&lock);
   uint32_t i = 0;
   while (i < count && pieces[i].uses)
      i++;
   if (i == count) {
      struct piece *more = realloc(pieces, (count + 64) * sizeof *more);
      if (!more) {
         ReleaseSRWLockExclusive(&lock);
         errno = ENOMEM;
         return -1;
      }
      pieces = more;
      for (uint32_t j = 0; j < 64; j++)
         pieces[count++] = (struct piece){ 0 };
   }
   pieces[i].uses = 1;
   ReleaseSRWLockExclusive(&lock);
   return FIRST + i;
}

int anyos_ftruncate(int fd, uint64_t bytes)
{
   const uint64_t whole = (bytes + 4095) & ~4095ull;
   const uint64_t at = whole >= bytes && whole ? door(SHARE, whole, 0, 0) : 0;
   AcquireSRWLockExclusive(&lock);
   struct piece *piece = of(fd);
   const bool good = at && piece && !piece->at;
   if (good)
      piece->at = at, piece->bytes = whole;
   ReleaseSRWLockExclusive(&lock);
   if (good)
      return 0;
   give_back((struct piece){ at, whole, 0 });
   errno = ENOMEM;
   return -1;
}

int os_create_anonymous_file(int64_t bytes, const char *name)
{
   const int fd = memfd_create(name, 0);
   if (fd >= 0 && anyos_ftruncate(fd, bytes)) {
      anyos_close(fd);
      return -1;
   }
   return fd;
}

void *mmap(void *at, size_t bytes, int protection, int flags, int fd, int64_t offset)
{
   (void)at, (void)protection, (void)flags;
   void *found = MAP_FAILED;
   AcquireSRWLockExclusive(&lock);
   struct piece *piece = of(fd);
   if (piece && piece->at && bytes <= piece->bytes && !offset)
      piece->uses++, found = (void *)piece->at;
   ReleaseSRWLockExclusive(&lock);
   if (found == MAP_FAILED)
      errno = EINVAL;
   return found;
}

int munmap(void *at, size_t bytes)
{
   (void)bytes;
   struct piece last = { 0 };
   bool found = false;
   AcquireSRWLockExclusive(&lock);
   for (uint32_t i = 0; i < count && !found; i++)
      if (pieces[i].uses && pieces[i].at == (uint64_t)at)
         found = true, last = let_go(&pieces[i]);
   ReleaseSRWLockExclusive(&lock);
   give_back(last);
   return found ? 0 : -1;
}

int anyos_close(int fd)
{
   struct piece last = { 0 };
   AcquireSRWLockExclusive(&lock);
   struct piece *piece = of(fd);
   if (piece)
      last = let_go(piece);
   ReleaseSRWLockExclusive(&lock);
   give_back(last);
   return piece ? 0 : -1;
}

int os_dupfd_cloexec(int fd)
{
   AcquireSRWLockExclusive(&lock);
   struct piece *piece = of(fd);
   if (piece)
      piece->uses++;
   ReleaseSRWLockExclusive(&lock);
   return piece ? fd : -1;
}

uint64_t shared_address(int fd)
{
   AcquireSRWLockExclusive(&lock);
   struct piece *piece = of(fd);
   const uint64_t at = piece ? piece->at : 0;
   ReleaseSRWLockExclusive(&lock);
   return at;
}

long anyos_word(const volatile void *word, int op, uint32_t value, const struct timespec *limit)
{
   if (op == FUTEX_WAKE)
      return door(WAKE, (uint64_t)word, value, 0), 0;
   door(WAIT, (uint64_t)word, value, limit ? limit->tv_sec * 1000 + limit->tv_nsec / 1000000 : 1000);
   return 0;
}

/* The end of a wait is compared with TIME_UTC of c11/threads_win32.h, which
 * counts whole seconds. All others only measure how long something takes. */
int anyos_clock(int clock, struct timespec *now)
{
   if (clock == CLOCK_REALTIME)
      return now->tv_sec = time(NULL), now->tv_nsec = 0, 0;
   LARGE_INTEGER ticks, each;
   QueryPerformanceCounter(&ticks);
   QueryPerformanceFrequency(&each);
   now->tv_sec = ticks.QuadPart / each.QuadPart;
   now->tv_nsec = ticks.QuadPart % each.QuadPart * 1000000000 / each.QuadPart;
   return 0;
}

/* Only the parts of virglrenderer that this program leaves out have contexts. */
struct virgl_context *virgl_context_lookup(uint32_t number)
{
   (void)number;
   return NULL;
}
