// A program with an allocator of its own, which it puts before that of the
// system the way Firefox and others with jemalloc do.
#include <errno.h>
#include <mach/mach.h>
#include <malloc/malloc.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/sysctl.h>
#include <unistd.h>
#include <wchar.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
extern kern_return_t malloc_get_all_zones(task_t, void *, vm_address_t **, unsigned *);
extern void malloc_zone_register(malloc_zone_t *), malloc_zone_unregister(malloc_zone_t *);
extern malloc_zone_t *malloc_default_purgeable_zone(void);
extern char **backtrace_symbols(void *const *, int);

// Blocks from one piece of memory, with their size before them.
enum { ROOM = 64 << 20 };
static char *room; static atomic_size_t used; static atomic_int taken, given;
static int mine(const void *p) { return (char *)p >= room && (char *)p < room + ROOM; }
static size_t size_of(malloc_zone_t *z, const void *p) { return mine(p) ? ((size_t *)p)[-1] : 0; }
static void *aligned(malloc_zone_t *z, size_t align, size_t size) {
    size_t at = atomic_fetch_add(&used, size + 2 * align + 16); if (at + size + 2 * align + 16 > ROOM) return NULL;
    char *p = (char *)(((size_t)room + at + 16 + align - 1) & ~(align - 1)); ((size_t *)p)[-1] = size; atomic_fetch_add(&taken, 1); return p;
}
static void *take(malloc_zone_t *z, size_t size) { return aligned(z, 16, size); }
static void *zeros(malloc_zone_t *z, size_t n, size_t size) { return take(z, n * size); }
static void *page(malloc_zone_t *z, size_t size) { return aligned(z, 16384, size); }
static void give(malloc_zone_t *z, void *p) { if (p) { if (!mine(p)) abort(); atomic_fetch_add(&given, 1); } }
static void *again(malloc_zone_t *z, void *p, size_t size) { void *n = take(z, size); if (n && p) { size_t old = size_of(z, p); memcpy(n, p, old < size ? old : size); give(z, p); } return n; }
static struct malloc_introspection_t inside; static malloc_zone_t zone = {.size = size_of, .malloc = take, .calloc = zeros, .valloc = page, .free = give, .realloc = again, .zone_name = "own", .introspect = &inside, .version = 5, .memalign = aligned};
static malloc_zone_t *front(void) { vm_address_t *all = NULL; unsigned n = 0; return malloc_get_all_zones(0, NULL, &all, &n) == 0 && n ? (malloc_zone_t *)all[0] : malloc_default_zone(); }
static void *work(void *a) { long good = 1; for (int i = 1; i < 2000; i++) { char *p = malloc((size_t)i % 300 + 1); good &= mine(p); memset(p, i, (size_t)i % 300 + 1); p = realloc(p, 400); good &= p[0] == (char)i; free(p); } return (void *)good; }

// Programs for Apple processors have pages of 16 KB built in: each mapping begins at one and has its last one for itself.
static void pages(void) {
#ifdef __arm64__
    const size_t page = 16384;
#else
    const size_t page = 4096;
#endif
    size_t told = 0, n = sizeof told; CHECK(getpagesize() == (int)page && vm_page_size == page && sysconf(_SC_PAGESIZE) == (long)page && !sysctlbyname("hw.pagesize", &told, &n, NULL, 0) && told == page);
    char *all[24]; int right = 0; const size_t lengths[] = {100, 5000, 20000, 4096}; for (int i = 0; i < 24; i++) { const size_t want = lengths[i % 4]; all[i] = mmap(NULL, want, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0); right += all[i] != MAP_FAILED && !((size_t)all[i] % page); memset(all[i], i, (want + page - 1) / page * page); }
    CHECK(right == 24); for (int i = 0; i < 24; i += 2) munmap(all[i], lengths[i % 4]); right = 0; for (int i = 1; i < 24; i += 2) { right += all[i][0] == i && all[i][(lengths[i % 4] + page - 1) / page * page - 1] == i; munmap(all[i], lengths[i % 4]); } CHECK(right == 12);
    // As V8 does it: more than needed, then what lies beyond goes back.
    const size_t part = 7 * page, align = 1 << 18, span = part + align - page;
    char *room = mmap(NULL, span, PROT_NONE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (room == MAP_FAILED) { CHECK(0); return; }
    char *at = (char *)(((size_t)room + align - 1) & -align);
    size_t prefix = at - room, suffix = span - prefix - part;
    // Either end can already be aligned. Never unmap an empty range.
    int ready = (!prefix || !munmap(room, prefix)) && (!suffix || !munmap(at + part, suffix))
                && !mprotect(at, part, PROT_READ | PROT_WRITE);
    CHECK(ready);
    if (!ready) return;
    at[part - 1] = 1;
    CHECK(!munmap(at, part));
    char name[] = "/tmp/mxe-pages.XXXXXX"; int f = mkstemp(name); CHECK(write(f, "file", 4) == 4); char *m = mmap(NULL, 4, PROT_READ, MAP_SHARED, f, 0); CHECK(m != MAP_FAILED && !((size_t)m % page) && !memcmp(m, "file", 5) && !m[page - 1]); CHECK(!munmap(m, 4)); close(f); unlink(name);
    vm_address_t v = 0; CHECK(!vm_allocate(mach_task_self(), &v, 100, VM_FLAGS_ANYWHERE) && v && !(v % page)); if (v) { ((char *)v)[page - 1] = 1; CHECK(!vm_deallocate(mach_task_self(), v, 100)); }
}

int main(void) {
    pages();
    room = mmap(NULL, ROOM, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    char *before = malloc(100); strcpy(before, "from the system"); malloc_zone_t *system = malloc_default_zone(); CHECK(front() == system && !strcmp(system->zone_name, "DefaultMallocZone") && system->version >= 5 && system->introspect);
    CHECK(malloc_zone_from_ptr(before) == system && malloc_size(before) >= 100 && system->size(system, before) == malloc_size(before)); int local = 0; CHECK(!malloc_zone_from_ptr(&local) && !malloc_size(&local));
    struct malloc_introspection_t *in = system->introspect; CHECK(in->enumerator && in->good_size && in->check && in->print && in->log && in->force_lock && in->force_unlock && in->statistics);
    if (in->good_size && in->check) { CHECK(in->good_size(system, 100) >= 100 && in->good_size(system, 100) == malloc_good_size(100) && in->check(system)); in->force_lock(system); in->force_unlock(system); }
    malloc_zone_t *purgeable = malloc_default_purgeable_zone(); CHECK(purgeable && purgeable != system);
    malloc_zone_register(&zone); CHECK(front() == system); char *p = malloc(10); CHECK(!mine(p)); free(p);
    p = malloc_zone_malloc(&zone, 10); CHECK(mine(p) && malloc_zone_from_ptr(p) == &zone && malloc_size(p) == 10); free(p); CHECK(given == 1);
    int turns = 0; malloc_zone_t *first = system; do { malloc_zone_unregister(first); malloc_zone_register(first); malloc_zone_unregister(purgeable); malloc_zone_register(purgeable); first = front(); } while (first != &zone && ++turns < 9);
    CHECK(first == &zone && malloc_default_zone() == &zone);
    p = malloc(33); CHECK(mine(p) && malloc_size(p) == 33); p = realloc(p, 5000); CHECK(mine(p) && malloc_size(p) == 5000); free(p); CHECK(taken == given);
    CHECK(mine(p = calloc(3, 7)) && malloc_size(p) == 21); free(p); CHECK(mine(p = valloc(9)) && !((size_t)p & 4095)); free(p); CHECK(mine(p = reallocf(NULL, 9))); free(p);
    void *q = NULL; CHECK(!posix_memalign(&q, 256, 40) && mine(q) && !((size_t)q & 255)); free(q); CHECK(posix_memalign(&q, 24, 40) == EINVAL); CHECK(mine(q = aligned_alloc(64, 128)) && !((size_t)q & 63)); free(q);
    CHECK(taken == given); errno = 0; void *volatile none = malloc((size_t)ROOM * 2); CHECK(!none && errno == ENOMEM); atomic_store(&used, 1 << 20);
    // What was there before stays where it is and goes back there.
    before = realloc(before, 9000); CHECK(!mine(before) && !strcmp(before, "from the system") && malloc_zone_from_ptr(before) == system); int g = given; free(before); CHECK(given == g);
    // The system frees and grows what the program got from its own allocator.
    FILE *f = tmpfile(); for (int i = 0; i < 3000; i++) fputc('x', f); fputc('\n', f); rewind(f); size_t cap = 4; char *line = malloc(cap); CHECK(getline(&line, &cap, f) == 3001 && line[2999] == 'x'); free(line); fclose(f);
    char *copy = strdup("copied"); CHECK(!strcmp(copy, "copied") && malloc_size(copy) >= 7);
    // A program may give these back to its allocator without asking the system.
    CHECK(mine(copy)); free(copy); CHECK(asprintf(&copy, "%d %s", 77, "x") == 4 && !strcmp(copy, "77 x") && mine(copy)); free(copy);
    CHECK(mine(copy = strndup("abcdef", 3)) && !strcmp(copy, "abc")); free(copy); CHECK(mine(copy = realpath("/", NULL)) && !strcmp(copy, "/")); free(copy); CHECK(mine(copy = getcwd(NULL, 0)) && *copy == '/'); free(copy);
    wchar_t *wide = wcsdup(L"wide"); CHECK(mine(wide) && wide[3] == L'e' && !wide[4]); free(wide); void *here[1] = {(void *)main}; char **names = backtrace_symbols(here, 1); CHECK(mine(names) && *names[0]); free(names);
    f = tmpfile(); fputs("one\ntwo", f); rewind(f); line = NULL; cap = 0; CHECK(getline(&line, &cap, f) == 4 && mine(line)); CHECK(getline(&line, &cap, f) == 3 && !strcmp(line, "two")); free(line); fclose(f);
    pthread_t t[4]; for (int i = 0; i < 4; i++) pthread_create(&t[i], NULL, work, NULL); for (int i = 0; i < 4; i++) { void *good = NULL; pthread_join(t[i], &good); CHECK(good); }
    malloc_zone_unregister(&zone); CHECK(front() != &zone && !mine(p = malloc(5))); free(p);
    printf("zones: %d checks, %d failures\n", checks, failures); return failures != 0;
}
