/* Counts the memory that a program asks for, by the place that asks.
 *
 * anyOS Studio compiles this for "Record Memory" and loads it into the program
 * before all other libraries. The numbers are in a file next to this library
 * that the program shares and brings up to date several times a second, so they
 * survive any end of the program: a head and entries of 256 bytes each. src/logic/memory_use.rs reads them. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <unistd.h>

enum { ENTRIES = 16384, FRAMES = 26, SKIPPED = 4 };

struct entry {
	uint64_t hash;                      /* 0 if unused */
	uint64_t blocks, bytes;             /* ever asked for */
	uint64_t left_blocks, left_bytes;   /* not freed so far */
	uint64_t frames_used;
	uint64_t frames[FRAMES];            /* return addresses, the innermost first */
};
struct head {
	char magic[16];
	uint64_t now, most;                 /* bytes in use, and the most at once */
	uint64_t other;                     /* blocks that found no entry any more */
	uint64_t unused[27];
};
_Static_assert(sizeof(struct entry) == 256 && sizeof(struct head) == 256, "Studio reads this");

struct block {
	void *address;                      /* 0 if unused */
	size_t size;
	uint32_t entry;
};

extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
extern void *__libc_memalign(size_t, size_t);
extern void __libc_free(void *);

static struct head *head;               /* 0 while nothing is counted */
static struct entry *entries;
static struct block *blocks;
static size_t room, used;               /* of blocks, room is a power of two */
static volatile uint64_t changes;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
/* What the stack walk asks for itself does not count. */
static __thread int inside __attribute__((tls_model("initial-exec")));

static size_t slot(void *address, size_t size)
{
	return ((uintptr_t)address >> 4) * 0x9E3779B97F4A7C15ull >> 20 & (size - 1);
}

static struct block *map(size_t count)
{
	void *new = mmap(0, count * sizeof(struct block), PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	return new == MAP_FAILED ? 0 : new;
}

static void insert(struct block *table, size_t size, struct block block)
{
	size_t i = slot(block.address, size);
	while (table[i].address)
		i = (i + 1) & (size - 1);
	table[i] = block;
}

static int grow(void)
{
	struct block *larger = map(room * 2);
	if (!larger)
		return 0;
	for (size_t i = 0; i < room; i++)
		if (blocks[i].address)
			insert(larger, room * 2, blocks[i]);
	munmap(blocks, room * sizeof *blocks);
	blocks = larger;
	room *= 2;
	return 1;
}

static struct entry *find(void **frames, int count)
{
	uint64_t hash = 14695981039346656037ull;
	for (int i = 0; i < count; i++)
		hash = (hash ^ (uintptr_t)frames[i]) * 1099511628211ull;
	hash |= 1;
	size_t i = (hash >> 20) % ENTRIES;
	for (int tries = 0; tries < 64; tries++, i = (i + 1) % ENTRIES) {
		if (entries[i].hash == hash)
			return entries + i;
		if (!entries[i].hash) {
			entries[i].hash = hash;
			entries[i].frames_used = count;
			memcpy(entries[i].frames, frames, count * sizeof *frames);
			return entries + i;
		}
	}
	return 0;
}

static void add(void *address, size_t size, void *caller)
{
	void *stack[FRAMES + SKIPPED], **frames = stack;
	if (!address || !head || inside)
		return;
	int saved = errno;
	inside = 1;
	int count = backtrace(stack, FRAMES + SKIPPED);
	/* Without the functions of this file. */
	while (count > 0 && *frames != caller)
		frames++, count--;
	if (!count) {
		stack[0] = caller;
		frames = stack;
		count = 1;
	}
	if (count > FRAMES)
		count = FRAMES;
	pthread_mutex_lock(&lock);
	struct entry *entry = head ? find(frames, count) : 0;
	if (entry && (used * 2 < room || grow())) {
		insert(blocks, room, (struct block){address, size, entry - entries});
		used++;
		entry->blocks++;
		entry->bytes += size;
		entry->left_blocks++;
		entry->left_bytes += size;
		head->now += size;
		changes++;
		if (head->now > head->most)
			head->most = head->now;
	} else if (head) {
		head->other++;
	}
	pthread_mutex_unlock(&lock);
	inside = 0;
	errno = saved;
}

/* Before the block is really freed, another thread could get it at once. */
static void drop(void *address)
{
	if (!address || !head || inside)
		return;
	inside = 1;
	pthread_mutex_lock(&lock);
	size_t i = slot(address, room);
	while (head && blocks[i].address && blocks[i].address != address)
		i = (i + 1) & (room - 1);
	if (head && blocks[i].address) {
		struct entry *entry = entries + blocks[i].entry;
		entry->left_blocks--;
		entry->left_bytes -= blocks[i].size;
		head->now -= blocks[i].size;
		changes++;
		used--;
		/* Later blocks move up, so that searches do not end too early. */
		for (size_t next = (i + 1) & (room - 1); blocks[next].address; next = (next + 1) & (room - 1)) {
			size_t home = slot(blocks[next].address, room);
			if (((next - home) & (room - 1)) >= ((next - i) & (room - 1))) {
				blocks[i] = blocks[next];
				i = next;
			}
		}
		blocks[i].address = 0;
	}
	pthread_mutex_unlock(&lock);
	inside = 0;
}

#define CALLER __builtin_extract_return_addr(__builtin_return_address(0))

void *malloc(size_t size)
{
	void *address = __libc_malloc(size);
	add(address, size, CALLER);
	return address;
}

void *calloc(size_t count, size_t size)
{
	void *address = __libc_calloc(count, size);
	add(address, count * size, CALLER);
	return address;
}

static void *resize(void *old, size_t size, void *caller)
{
	/* If this fails the old block stays, but then the program has other worries. */
	drop(old);
	void *address = __libc_realloc(old, size);
	add(address, size, caller);
	return address;
}

void *realloc(void *old, size_t size)
{
	return resize(old, size, CALLER);
}

void *reallocarray(void *old, size_t count, size_t size)
{
	size_t bytes;
	if (__builtin_mul_overflow(count, size, &bytes)) {
		errno = ENOMEM;
		return 0;
	}
	return resize(old, bytes, CALLER);
}

void *memalign(size_t alignment, size_t size)
{
	void *address = __libc_memalign(alignment, size);
	add(address, size, CALLER);
	return address;
}

void *aligned_alloc(size_t alignment, size_t size)
{
	void *address = __libc_memalign(alignment, size);
	add(address, size, CALLER);
	return address;
}

int posix_memalign(void **result, size_t alignment, size_t size)
{
	if (alignment % sizeof(void *) || !alignment || alignment & (alignment - 1))
		return EINVAL;
	int saved = errno;
	void *address = __libc_memalign(alignment, size);
	errno = saved;
	if (!address)
		return ENOMEM;
	add(address, size, CALLER);
	*result = address;
	return 0;
}

void free(void *address)
{
	int saved = errno;
	drop(address);
	__libc_free(address);
	errno = saved;
}

/* A child would count into the same file. */
static void before(void) { pthread_mutex_lock(&lock); }
static void parent(void) { pthread_mutex_unlock(&lock); }
static void child(void)
{
	head = 0;
	pthread_mutex_init(&lock, 0);
}

enum { BYTES = sizeof(struct head) + ENTRIES * sizeof(struct entry) };

/* When Studio stops the program, the file keeps only what was written. */
static void *write_often(void *file)
{
	uint64_t written = 0;
	prctl(PR_SET_NAME, "memory recorder");
	for (;;) {
		usleep(250000);
		if (written != changes) {
			written = changes;
			msync(file, BYTES, MS_ASYNC);
		}
	}
	return 0;
}

/* The signals of the program are not for this thread. */
static void start_writing(void *file)
{
	sigset_t all, old;
	pthread_attr_t small;
	pthread_t thread;
	sigfillset(&all);
	pthread_sigmask(SIG_SETMASK, &all, &old);
	pthread_attr_init(&small);
	pthread_attr_setdetachstate(&small, PTHREAD_CREATE_DETACHED);
	pthread_attr_setstacksize(&small, 65536);
	pthread_create(&thread, &small, write_often, file);
	pthread_attr_destroy(&small);
	pthread_sigmask(SIG_SETMASK, &old, 0);
}

__attribute__((constructor)) static void start(void)
{
	Dl_info self;
	char name[512];
	void *warm[2];
	/* The programs that this one starts are not meant. */
	unsetenv("LD_PRELOAD");
	if (!dladdr(&head, &self) || snprintf(name, sizeof name, "%s.data", self.dli_fname) >= (int)sizeof name)
		return;
	int fd = open(name, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
	if (fd < 0)
		return;
	void *file = ftruncate(fd, BYTES) ? MAP_FAILED : mmap(0, BYTES, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
	close(fd);
	room = 1 << 14;
	blocks = map(room);
	if (file == MAP_FAILED || !blocks)
		return;
	/* The first call loads a library. */
	backtrace(warm, 2);
	pthread_atfork(before, parent, child);
	entries = (struct entry *)((struct head *)file + 1);
	memcpy(((struct head *)file)->magic, "anyOSmemory 1\n", 15);
	start_writing(file);
	head = file;
}
