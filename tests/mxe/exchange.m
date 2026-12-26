// Memory of a program that a graphics card uses in place: exchange [SECONDS].
// Two processes with one surface, then threads that write to memory and give it
// back while others share it with the card. This program starts itself for both.
#import <Foundation/Foundation.h>
#include <IOSurface/IOSurface.h>
#include <crt_externs.h>
#include <mach/mach.h>
#include <pthread.h>
#include <spawn.h>
#include <stdatomic.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
static atomic_int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { if (failures++ < 20) printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
extern id MTLCreateSystemDefaultDevice(void);
@protocol Metal
- (id)newCommandQueue; - (id)commandBuffer; - (id)blitCommandEncoder; - (void)endEncoding; - (void)commit; - (void)waitUntilCompleted; - (NSError *)error;
- (id)newBufferWithBytesNoCopy:(void *)p length:(NSUInteger)n options:(NSUInteger)o deallocator:(void (^)(void *, NSUInteger))f;
- (void)copyFromBuffer:(id)a sourceOffset:(NSUInteger)s toBuffer:(id)b destinationOffset:(NSUInteger)d size:(NSUInteger)n;
@end
typedef struct { mach_msg_header_t head; mach_msg_body_t body; mach_msg_port_descriptor_t port; } Message;
extern kern_return_t bootstrap_look_up(mach_port_t, const char *, mach_port_t *), bootstrap_check_in(mach_port_t, const char *, mach_port_t *); extern mach_port_t bootstrap_port;
typedef _Atomic uint32_t Word;

// The card copies one word of the memory to another place in it.
static bool copy_word(id<Metal> queue, id b, unsigned from, unsigned to) { @autoreleasepool {
  id<Metal> c = [queue commandBuffer], x = [c blitCommandEncoder]; [x copyFromBuffer:b sourceOffset:from * 4 toBuffer:b destinationOffset:to * 4 size:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; return ![c error];
} }
static bool becomes(Word *w, uint32_t value) { for (int i = 0; i < 10000 && *w != value; i++) usleep(1000); return *w == value; }
static pid_t start(char **argv, char *what, char *more) { pid_t child = 0; char *args[] = {argv[0], what, more, NULL}; return posix_spawn(&child, argv[0], NULL, NULL, args, *_NSGetEnviron()) ? 0 : child; }
static int result(pid_t child) { int state = 0; waitpid(child, &state, 0); return WIFEXITED(state) ? WEXITSTATUS(state) : -WTERMSIG(state); }

// ---- One surface, two processes. Word 0 counts the steps, so each step also shows that both see the same memory.
static int other(const char *name) {
  mach_port_t service = 0; if (bootstrap_check_in(bootstrap_port, name, &service)) return 1; union { Message m; char room[256]; } u = {}; if (mach_msg(&u.m.head, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof u, service, 15000, 0)) return 2;
  IOSurfaceRef s = IOSurfaceLookupFromMachPort(u.m.port.name); if (!s) return 3; Word *w = IOSurfaceGetBaseAddress(s);
  if (w[1] != 11 || w[2] != 11) return 4; w[3] = 33; w[0] = 1; // what the card wrote before the surface was passed on
  if (!becomes(w, 2)) return 5; if (w[4] != 33) return 6; w[5] = 55; w[0] = 3; // what it wrote afterwards
  if (!becomes(w, 4)) return 7; return w[6] == 55 && w[7] == 77 ? 40 : 8;
}
static void surface(char **argv, id<Metal> d) {
  IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @128, (id)kIOSurfaceHeight: @128, (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfaceBytesPerRow: @512}); CHECK(s != NULL); if (!s) return;
  Word *w = IOSurfaceGetBaseAddress(s); id<Metal> queue = [d newCommandQueue]; id b = [d newBufferWithBytesNoCopy:(void *)w length:65536 options:0 deallocator:nil]; CHECK(b != nil); w[1] = 11; CHECK(copy_word(queue, b, 1, 2) && w[2] == 11);
  char name[64]; snprintf(name, sizeof name, "org.anyos.test.exchange.%d", getpid()); pid_t child = start(argv, "other", name); CHECK(child != 0); mach_port_t to = 0; for (int i = 0; i < 10000 && bootstrap_look_up(bootstrap_port, name, &to); i++) usleep(1000); CHECK(to != 0);
  Message m = {.head = {.msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSG_TYPE_COPY_SEND, .msgh_size = sizeof m, .msgh_remote_port = to}, .body = {1}, .port = {.name = IOSurfaceCreateMachPort(s), .disposition = MACH_MSG_TYPE_MOVE_SEND, .type = MACH_MSG_PORT_DESCRIPTOR}};
  CHECK(!mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0)); CHECK(becomes(w, 1) && w[3] == 33); CHECK(copy_word(queue, b, 3, 4) && w[4] == 33); w[0] = 2; CHECK(becomes(w, 3));
  // The first buffer goes, a second one uses the same memory.
  b = nil; b = [d newBufferWithBytesNoCopy:(void *)w length:65536 options:0 deallocator:nil]; w[7] = 77; CHECK(b && copy_word(queue, b, 5, 6) && w[6] == 55); w[0] = 4; CHECK(result(child) == 40); b = nil; CHECK(w[7] == 77); CFRelease(s);
}

// ---- Threads: one shares an area with the card, the other gives pieces of its second half back and maps new ones there
enum { PIECE = 65536, PIECES = 8, WORDS = PIECE / 4, PAIRS = 4 };
typedef struct { Word *at; __unsafe_unretained id<Metal> device; atomic_bool end; unsigned shared, mapped, lost; pthread_t sharer, mapper, writer; } Pair;
static void *share(void *v) {
  Pair *p = v; id<Metal> queue = [p->device newCommandQueue];
  for (uint32_t i = 1; !p->end; i++) @autoreleasepool {
    id b = [p->device newBufferWithBytesNoCopy:(void *)p->at length:PIECE * PIECES options:0 deallocator:nil]; if (!b) continue; // there may be a hole just now
    const unsigned from = i * 257 % (2 * WORDS), to = (from + WORDS + 1) % (3 * WORDS); p->at[from] = i; p->at[to] = 0; CHECK(copy_word(queue, b, from, to) && p->at[to] == i); b = nil; CHECK(p->at[from] == i && p->at[to] == i); p->shared++;
  }
  return NULL;
}
// Writes all the time to words that nobody else uses. None of it may be lost while the memory changes places.
static void *write_on(void *v) {
  Pair *p = v; Word *w = p->at + 4 * WORDS - 64; uint32_t i = 0; for (; !p->end; i++) { for (int n = 0; n < 4; n++) { if (w[n] != i) { CHECK(w[n] == i); w[n] = i; } w[n] = i + 1; } } return NULL;
}
static void *map(void *v) {
  Pair *p = v; bool gone[PIECES] = {false};
  for (uint32_t i = 1; !p->end; i++) {
    const unsigned n = PIECES / 2 + i % (PIECES / 2); if (gone[n]) { usleep(100); continue; } Word *w = p->at + n * WORDS; void *got;
    if (i & 8) got = mmap((void *)w, PIECE, 3, MAP_ANON | MAP_PRIVATE | MAP_FIXED, -1, 0); // in one step
    else { munmap((void *)w, PIECE); got = mmap((void *)w, PIECE, 3, MAP_ANON | MAP_PRIVATE, -1, 0); } // with a hole, that others may take
    if (got != (void *)w) { if (got != MAP_FAILED) munmap(got, PIECE); gone[n] = true; p->lost++; continue; }
    CHECK(w[0] == 0 && w[WORDS - 1] == 0); w[0] = i; w[WORDS - 1] = ~i; if (i % 3 == 0) usleep(i % 700); CHECK(w[0] == i && w[WORDS - 1] == ~i); p->mapped++;
  }
  return NULL;
}
static int churn(int seconds, id<Metal> d) {
  static Pair pairs[PAIRS]; unsigned shared = 0, mapped = 0, lost = 0;
  for (int i = 0; i < PAIRS; i++) { Pair *p = pairs + i; p->device = d; p->at = mmap(NULL, PIECE * PIECES, 3, MAP_ANON | MAP_PRIVATE, -1, 0); pthread_create(&p->sharer, NULL, share, p); pthread_create(&p->mapper, NULL, map, p); pthread_create(&p->writer, NULL, write_on, p); }
  sleep((unsigned)seconds); for (int i = 0; i < PAIRS; i++) pairs[i].end = true;
  for (int i = 0; i < PAIRS; i++) { Pair *p = pairs + i; pthread_join(p->sharer, NULL); pthread_join(p->mapper, NULL); pthread_join(p->writer, NULL); shared += p->shared; mapped += p->mapped; lost += p->lost; }
  CHECK(shared > 100 && mapped > 100); printf("shared %u times, mapped %u times, %u places taken by others\n", shared, mapped, lost); return failures != 0;
}
extern int host_statistics64(mach_port_t, int, uint32_t *, uint32_t *), host_page_size(mach_port_t, vm_size_t *);
static long free_memory(void) { uint32_t s[38] = {0}, n = 38; vm_size_t page = 0; host_page_size(mach_host_self(), &page); return host_statistics64(mach_host_self(), 4, s, &n) ? -1 : (long)(s[0] * (uint64_t)page >> 20); } // the first is what is free

// Memory that the program may only read, as a file that it has mapped.
static void readable(id<Metal> d) {
  uint32_t *w = mmap(NULL, 65536, 3, MAP_ANON | MAP_PRIVATE, -1, 0); w[5] = 99; mprotect(w, 65536, PROT_READ); id<Metal> queue = [d newCommandQueue]; id a = [d newBufferWithBytesNoCopy:w length:65536 options:0 deallocator:nil]; CHECK(a != nil);
  uint32_t *t = mmap(NULL, 65536, 3, MAP_ANON | MAP_PRIVATE, -1, 0); id b = [d newBufferWithBytesNoCopy:t length:65536 options:0 deallocator:nil]; id<Metal> c = [queue commandBuffer], x = [c blitCommandEncoder]; [x copyFromBuffer:a sourceOffset:20 toBuffer:b destinationOffset:28 size:4]; [x endEncoding]; [c commit]; [c waitUntilCompleted]; CHECK(t[7] == 99); a = b = nil; munmap(w, 65536); munmap(t, 65536);
  char *hole = mmap(NULL, 65536, 3, MAP_ANON | MAP_PRIVATE, -1, 0); munmap(hole + 16384, 16384); (void)[d newBufferWithBytesNoCopy:hole length:65536 options:0 deallocator:nil]; /* refused, or taken if the driver does not look */ munmap(hole, 65536);
}

int main(int argc, char **argv) { @autoreleasepool {
  setvbuf(stdout, NULL, _IOLBF, 0); if (argc > 2 && !strcmp(argv[1], "other")) return other(argv[2]); id<Metal> d = MTLCreateSystemDefaultDevice(); if (!d) { puts("no device"); return 1; } if (argc > 2 && !strcmp(argv[1], "churn")) return churn(atoi(argv[2]), d);
  surface(argv, d); readable(d); int seconds = argc > 1 ? atoi(argv[1]) : 3; char each[16]; snprintf(each, sizeof each, "%d", seconds < 3 ? 1 : seconds / 3);
  // What stays taken after the first round is kept by the system, a loss would grow.
  long left[3]; for (int i = 0; i < 3; i++) { CHECK(result(start(argv, "churn", each)) == 0); usleep(500000); left[i] = free_memory(); } printf("free after each round: %ld, %ld, %ld MB\n", left[0], left[1], left[2]);
  if (argc > 1) CHECK(left[0] > 0 && left[0] - left[2] < 48); // only where nothing else runs
  printf("exchange: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
