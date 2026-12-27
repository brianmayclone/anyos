// The rest of libSystem that needs nothing from the host: written in terms of
// other functions of it. Loaded when a program asks for one of these names.
#include <wchar.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <fnmatch.h>
#include <fts.h>
#include <glob.h>
#include <ifaddrs.h>
#include <inttypes.h>
#include <mach/machine.h>
#include <mach/message.h>
#include <mach-o/arch.h>
#include <mach-o/loader.h>
#include <libproc.h>
#include <net/if.h>
#include <netinet/in.h>
#include <pwd.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/event.h>
#include <sys/mount.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

// ---- atomics, which newer headers have as macros only
#define ATOMIC(T, N, S) \
  T OSAtomicAdd##N##S(T n, volatile T *p) { return __atomic_add_fetch(p, n, __ATOMIC_SEQ_CST); } \
  T OSAtomicIncrement##N##S(volatile T *p) { return __atomic_add_fetch(p, 1, __ATOMIC_SEQ_CST); } \
  T OSAtomicDecrement##N##S(volatile T *p) { return __atomic_sub_fetch(p, 1, __ATOMIC_SEQ_CST); }
#define SWAP(T, N, S) \
  bool OSAtomicCompareAndSwap##N##S(T a, T b, T volatile *p) { return __atomic_compare_exchange_n(p, &a, b, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST); }
ATOMIC(int32_t, 32, ) ATOMIC(int32_t, 32, Barrier) ATOMIC(int64_t, 64, ) ATOMIC(int64_t, 64, Barrier)
SWAP(int32_t, 32, ) SWAP(int32_t, 32, Barrier) SWAP(int64_t, 64, ) SWAP(int64_t, 64, Barrier)
SWAP(int, Int, ) SWAP(int, Int, Barrier) SWAP(long, Long, ) SWAP(long, Long, Barrier) SWAP(void *, Ptr, ) SWAP(void *, Ptr, Barrier)
#define BITS(N, OP, S, R, ...) int32_t N##S(uint32_t m, volatile uint32_t *p) { return (int32_t)R(p, m, __ATOMIC_SEQ_CST); }
BITS(OSAtomicAnd32Orig, &, , __atomic_fetch_and) BITS(OSAtomicAnd32Orig, &, Barrier, __atomic_fetch_and)
BITS(OSAtomicOr32Orig, |, , __atomic_fetch_or) BITS(OSAtomicOr32Orig, |, Barrier, __atomic_fetch_or)
BITS(OSAtomicXor32, ^, , __atomic_xor_fetch) BITS(OSAtomicXor32, ^, Barrier, __atomic_xor_fetch)
BITS(OSAtomicXor32Orig, ^, , __atomic_fetch_xor) BITS(OSAtomicXor32Orig, ^, Barrier, __atomic_fetch_xor)
// Bit 0 is the highest one of the first byte.
static bool bit(uint32_t n, volatile void *p, int to) {
  volatile uint8_t *at = (volatile uint8_t *)p + n / 8; uint8_t mask = 0x80 >> n % 8;
  return (to ? __atomic_fetch_or(at, mask, __ATOMIC_SEQ_CST) : __atomic_fetch_and(at, (uint8_t)~mask, __ATOMIC_SEQ_CST)) & mask;
}
bool OSAtomicTestAndSet(uint32_t n, volatile void *p) { return bit(n, p, 1); }
bool OSAtomicTestAndSetBarrier(uint32_t n, volatile void *p) { return bit(n, p, 1); }
bool OSAtomicTestAndClear(uint32_t n, volatile void *p) { return bit(n, p, 0); }
bool OSAtomicTestAndClearBarrier(uint32_t n, volatile void *p) { return bit(n, p, 0); }

// ---- programs
extern char ***_NSGetEnviron(void);
#define ARGUMENTS(first, after) \
  va_list l; va_start(l, first); size_t n = 1; while (va_arg(l, char *)) n++; va_end(l); \
  char *v[n + 1]; v[0] = (char *)first; va_start(l, first); for (size_t i = 1; i <= n; i++) v[i] = va_arg(l, char *); after; va_end(l);
int execl(const char *path, const char *first, ...) { ARGUMENTS(first, ) return execv(path, v); }
int execlp(const char *file, const char *first, ...) { ARGUMENTS(first, ) return execvp(file, v); }
int execle(const char *path, const char *first, ...) { ARGUMENTS(first, char **e = va_arg(l, char **)) return execve(path, v, e); }

// ---- walking through folders. The working directory never changes.
struct _fts { int options; int (*order)(const FTSENT **, const FTSENT **); FTSENT *now, *roots; bool ended; };
// What nobody outside sees of an entry stands before it.
struct item { FTSENT *children; FTSENT e; };
#define ITEM(x) ((struct item *)((char *)(x) - offsetof(struct item, e)))
static FTSENT *entry(FTS *f, FTSENT *parent, const char *name, size_t start) {
  size_t len = strlen(name), before = parent ? strlen(parent->fts_path) : 0; bool slash = before && parent->fts_path[before - 1] != '/';
  struct item *i = calloc(1, sizeof *i + len + 1); struct stat *s = calloc(1, sizeof *s); char *path = malloc(before + slash + len + 1);
  if (!i || !s || !path) { free(i); free(s); free(path); return NULL; }
  FTSENT *e = &i->e;
  if (before) memcpy(path, parent->fts_path, before);
  if (slash) path[before] = '/';
  strcpy(path + before + slash, name); strcpy(e->fts_name, name + start);
  e->fts_path = e->fts_accpath = path; e->fts_pathlen = (unsigned short)(before + slash + len); e->fts_namelen = (unsigned short)(len - start);
  e->fts_statp = s; e->fts_parent = parent; e->fts_level = parent ? parent->fts_level + 1 : FTS_ROOTLEVEL; e->fts_symfd = -1; e->fts_instr = FTS_NOINSTR;
  return e;
}
static void drop(FTSENT *e) { if (e) { free(e->fts_path); free(e->fts_statp); free(ITEM(e)); } }
static void look(FTS *f, FTSENT *e, bool follow) {
  struct stat *s = e->fts_statp; e->fts_errno = 0; e->fts_cycle = NULL;
  if (follow || f->options & FTS_LOGICAL || (e->fts_level == 0 && f->options & FTS_COMFOLLOW)) {
    if (stat(e->fts_path, s)) { int why = errno; if (!lstat(e->fts_path, s)) { e->fts_info = FTS_SLNONE; return; } e->fts_errno = why; e->fts_info = FTS_NS; memset(s, 0, sizeof *s); return; }
  } else if (lstat(e->fts_path, s)) { e->fts_errno = errno; e->fts_info = FTS_NS; memset(s, 0, sizeof *s); return; }
  e->fts_ino = s->st_ino; e->fts_dev = s->st_dev; e->fts_nlink = s->st_nlink;
  if (S_ISDIR(s->st_mode)) {
    bool dot = !strcmp(e->fts_name, ".") || !strcmp(e->fts_name, ".."); e->fts_info = dot && e->fts_level > 0 ? FTS_DOT : FTS_D;
    if (e->fts_info == FTS_D) for (FTSENT *p = e->fts_parent; p; p = p->fts_parent) if (p->fts_ino == e->fts_ino && p->fts_dev == e->fts_dev) { e->fts_cycle = p; e->fts_info = FTS_DC; }
  } else e->fts_info = S_ISLNK(s->st_mode) ? FTS_SL : S_ISREG(s->st_mode) ? FTS_F : FTS_DEFAULT;
}
static FTSENT *sorted(FTS *f, FTSENT *list, size_t n) {
  if (!f->order || n < 2) return list;
  FTSENT **a = malloc(n * sizeof *a); if (!a) return list;
  size_t i = 0; for (FTSENT *e = list; e; e = e->fts_link) a[i++] = e;
  qsort(a, n, sizeof *a, (int (*)(const void *, const void *))f->order);
  for (i = 0; i < n; i++) a[i]->fts_link = i + 1 < n ? a[i + 1] : NULL;
  list = a[0]; free(a); return list;
}
// NULL with errno 0 for an empty folder.
static FTSENT *inside(FTS *f, FTSENT *e) {
  DIR *d = opendir(e->fts_path); if (!d) return NULL;
  FTSENT *first = NULL, **last = &first; size_t n = 0; struct dirent *x;
  while ((x = readdir(d))) {
    if (!(f->options & FTS_SEEDOT) && (!strcmp(x->d_name, ".") || !strcmp(x->d_name, ".."))) continue;
    FTSENT *c = entry(f, e, x->d_name, 0); if (!c) break;
    look(f, c, false); *last = c; last = &c->fts_link; n++;
  }
  closedir(d); errno = 0; return sorted(f, first, n);
}
static void drop_all(FTSENT *e) { while (e) { FTSENT *next = e->fts_link; drop(e); e = next; } }
FTS *fts_open(char *const *paths, int options, int (*order)(const FTSENT **, const FTSENT **)) {
  if (options & ~FTS_OPTIONMASK || !(options & (FTS_LOGICAL | FTS_PHYSICAL))) { errno = EINVAL; return NULL; }
  FTS *f = calloc(1, sizeof *f); if (!f) return NULL;
  f->options = options; f->order = order; FTSENT **last = &f->roots; size_t n = 0;
  for (; *paths; paths++) {
    if (!**paths) { drop_all(f->roots); free(f); errno = ENOENT; return NULL; }
    const char *name = strrchr(*paths, '/'); FTSENT *e = entry(f, NULL, *paths, name && name[1] ? (size_t)(name + 1 - *paths) : 0);
    if (!e) { drop_all(f->roots); free(f); return NULL; }
    look(f, e, false); if (e->fts_info == FTS_DOT) e->fts_info = FTS_D;
    *last = e; last = &e->fts_link; n++;
  }
  f->roots = sorted(f, f->roots, n); return f;
}
FTSENT *fts_read(FTS *f) {
  if (f->ended) { errno = 0; return NULL; }
  FTSENT *e = f->now;
  if (!e) { e = f->roots; f->roots = NULL; if (!e) { f->ended = true; errno = 0; return NULL; } return f->now = e; }
  int how = e->fts_instr; e->fts_instr = FTS_NOINSTR;
  if (how == FTS_AGAIN) { look(f, e, false); return e; }
  if (how == FTS_FOLLOW && (e->fts_info == FTS_SL || e->fts_info == FTS_SLNONE)) { look(f, e, true); return e; }
  if (e->fts_info == FTS_D) {
    FTSENT *children = ITEM(e)->children; ITEM(e)->children = NULL;
    FTSENT *top = e; while (top->fts_parent) top = top->fts_parent;
    if (how == FTS_SKIP || (f->options & FTS_XDEV && e->fts_dev != top->fts_dev)) { drop_all(children); e->fts_info = FTS_DP; return e; }
    errno = 0; if (!children) children = inside(f, e);
    if (children) return f->now = children;
    if (errno) { e->fts_errno = errno; e->fts_info = FTS_DNR; return e; }
    e->fts_info = FTS_DP; return e;
  }
  FTSENT *next = e->fts_link, *parent = e->fts_parent; drop(e);
  if (next) return f->now = next;
  if (parent) { parent->fts_info = FTS_DP; return f->now = parent; }
  f->now = NULL; f->ended = true; errno = 0; return NULL;
}
int fts_set(FTS *f, FTSENT *e, int how) { (void)f; if (how < 0 || how > FTS_SKIP) { errno = EINVAL; return 1; } e->fts_instr = (unsigned short)(how ? how : FTS_NOINSTR); return 0; }
FTSENT *fts_children(FTS *f, int how) {
  if (how && how != FTS_NAMEONLY) { errno = EINVAL; return NULL; }
  errno = 0; if (f->ended) return NULL;
  if (!f->now) return f->roots;
  if (f->now->fts_info != FTS_D) return NULL;
  if (!ITEM(f->now)->children) ITEM(f->now)->children = inside(f, f->now);
  return ITEM(f->now)->children;
}
int fts_close(FTS *f) {
  drop_all(f->roots);
  for (FTSENT *e = f->now; e;) { FTSENT *parent = e->fts_parent; drop_all(ITEM(e)->children); drop_all(e); e = parent; }
  free(f); return 0;
}

// ---- file names by pattern
struct names { char **v; size_t n, room; bool full; };
static void add(struct names *l, const char *s) {
  if (l->n == l->room) { size_t room = l->room ? l->room * 2 : 16; char **v = realloc(l->v, room * sizeof *v); if (!v) { l->full = true; return; } l->v = v; l->room = room; }
  if (!(l->v[l->n] = strdup(s))) l->full = true; else l->n++;
}
static void forget(struct names *l) { for (size_t i = 0; i < l->n; i++) free(l->v[i]); free(l->v); }
static bool magic(const char *s, const char *end) { for (; s < end; s++) if (*s == '*' || *s == '?' || *s == '[') return true; return false; }
static void plain(char *s, int flags) { if (flags & GLOB_NOESCAPE) return; char *o = s; for (; *s; s++) { if (*s == '\\' && s[1]) s++; *o++ = *s; } *o = 0; }
static int names_of(struct names *l, const char *before, const char *rest, int flags, int (*wrong)(const char *, int)) {
  size_t have = strlen(before); const char *slashes = rest; while (*rest == '/') rest++;
  char path[4096]; size_t gap = (size_t)(rest - slashes); if (have + gap + 1 > sizeof path) return 0;
  memcpy(path, before, have); memcpy(path + have, slashes, gap); have += gap; path[have] = 0;
  if (!*rest) { struct stat s; if (!lstat(path, &s)) add(l, path); return 0; }
  const char *end = strchr(rest, '/'); if (!end) end = rest + strlen(rest);
  char part[1024]; if ((size_t)(end - rest) >= sizeof part) return 0;
  memcpy(part, rest, (size_t)(end - rest)); part[end - rest] = 0;
  if (!magic(rest, end)) {
    plain(part, flags); if (have + strlen(part) >= sizeof path) return 0;
    strcpy(path + have, part); struct stat s; if (*end) return names_of(l, path, end, flags, wrong); if (!lstat(path, &s)) add(l, path); return 0;
  }
  DIR *d = opendir(have ? path : ".");
  if (!d) return (wrong && wrong(have ? path : ".", errno)) || flags & GLOB_ERR ? GLOB_ABORTED : 0;
  int r = 0; struct dirent *x;
  while (!r && (x = readdir(d))) {
    if (fnmatch(part, x->d_name, FNM_PERIOD | (flags & GLOB_NOESCAPE ? FNM_NOESCAPE : 0)) || have + strlen(x->d_name) >= sizeof path) continue;
    strcpy(path + have, x->d_name); struct stat s;
    if (!*end) add(l, path); else if (!stat(path, &s) && S_ISDIR(s.st_mode)) r = names_of(l, path, end, flags, wrong);
  }
  closedir(d); return r;
}
static int by_name(const void *a, const void *b) { return strcoll(*(char *const *)a, *(char *const *)b); }
// One pattern for each choice in braces.
static void choices(struct names *l, const char *p, int flags) {
  const char *open = NULL, *close = NULL; int deep = 0;
  if (flags & GLOB_BRACE && strcmp(p, "{}")) for (const char *s = p; *s && !close; s++) {
    if (*s == '\\' && s[1] && !(flags & GLOB_NOESCAPE)) s++;
    else if (*s == '{') { if (!deep++) open = s; } else if (*s == '}' && deep && !--deep) close = s;
  }
  if (!close) { add(l, p); return; }
  const char *from = open + 1; deep = 0;
  for (const char *s = from; s <= close; s++) {
    if (*s == '{') deep++; else if (*s == '}' && s < close) deep--;
    else if ((*s == ',' && !deep) || s == close) { char *one; if (asprintf(&one, "%.*s%.*s%s", (int)(open - p), p, (int)(s - from), from, close + 1) < 0) return; choices(l, one, flags); free(one); from = s + 1; }
  }
}
int glob(const char *pattern, int flags, int (*wrong)(const char *, int), glob_t *g) {
  if (!(flags & GLOB_APPEND)) { g->gl_pathc = 0; g->gl_pathv = NULL; if (!(flags & GLOB_DOOFFS)) g->gl_offs = 0; }
  g->gl_flags = flags & ~GLOB_MAGCHAR; g->gl_errfunc = wrong; g->gl_matchc = 0;
  struct names patterns = {0}, all = {0}; choices(&patterns, pattern, flags); int r = 0;
  for (size_t i = 0; !r && i < patterns.n; i++) {
    char *p = patterns.v[i], *home = NULL, *own = NULL; size_t first = all.n;
    if (flags & GLOB_TILDE && *p == '~') {
      char *end = strchr(p, '/'); size_t len = end ? (size_t)(end - p) : strlen(p); struct passwd *u = NULL;
      if (len == 1) { home = getenv("HOME"); if (!home && (u = getpwuid(getuid()))) home = u->pw_dir; }
      else { char *name = strndup(p + 1, len - 1); if (name && (u = getpwnam(name))) home = u->pw_dir; free(name); }
      if (home && asprintf(&own, "%s%s", home, p + len) > 0) p = own;
    }
    bool is = magic(p, p + strlen(p)); if (is) g->gl_flags |= GLOB_MAGCHAR;
    r = names_of(&all, "", p, flags, wrong); g->gl_matchc += (int)(all.n - first);
    if (!r && all.n == first && (flags & GLOB_NOCHECK || (flags & GLOB_NOMAGIC && !is))) { char *s = strdup(p); if (s) { plain(s, flags); add(&all, s); free(s); } }
    else if (!(flags & GLOB_NOSORT)) qsort(all.v + first, all.n - first, sizeof *all.v, by_name);
    free(own);
  }
  if (flags & GLOB_MARK) for (size_t i = 0; i < all.n; i++) {
    struct stat s; size_t len = strlen(all.v[i]); char *longer;
    if (len && all.v[i][len - 1] != '/' && !stat(all.v[i], &s) && S_ISDIR(s.st_mode) && (longer = realloc(all.v[i], len + 2))) { strcpy(longer + len, "/"); all.v[i] = longer; }
  }
  bool full = all.full || patterns.full; forget(&patterns);
  char **v = full ? NULL : realloc(g->gl_pathv, (g->gl_offs + g->gl_pathc + all.n + 1) * sizeof *v);
  if (!v) { forget(&all); return GLOB_NOSPACE; }
  if (!g->gl_pathv) memset(v, 0, g->gl_offs * sizeof *v);
  if (all.n) memcpy(v + g->gl_offs + g->gl_pathc, all.v, all.n * sizeof *v);
  g->gl_pathv = v; g->gl_pathc += all.n; v[g->gl_offs + g->gl_pathc] = NULL; size_t found = all.n; free(all.v);
  return r ? r : found ? 0 : GLOB_NOMATCH;
}
void globfree(glob_t *g) { if (g->gl_pathv) for (size_t i = 0; i < g->gl_pathc; i++) free(g->gl_pathv[g->gl_offs + i]); free(g->gl_pathv); g->gl_pathv = NULL; g->gl_pathc = 0; }

// ---- volumes, network, processors
int getfsstat(struct statfs *out, int size, int flags) {
  struct statfs *all; int n = getmntinfo(&all, flags); if (!out) return n;
  int room = size / (int)sizeof *all; if (n > room) n = room;
  if (n > 0) memcpy(out, all, (size_t)n * sizeof *all);
  return n;
}
struct if_nameindex *if_nameindex(void) {
  struct ifaddrs *all, *a; if (getifaddrs(&all)) return NULL;
  size_t n = 0; for (a = all; a; a = a->ifa_next) n++;
  struct if_nameindex *list = calloc(n + 1, sizeof *list); n = 0;
  for (a = all; a && list; a = a->ifa_next) {
    bool known = false; for (size_t i = 0; i < n; i++) known |= !strcmp(list[i].if_name, a->ifa_name);
    if (!known && (list[n].if_name = strdup(a->ifa_name))) { list[n].if_index = if_nametoindex(a->ifa_name); n++; }
  }
  freeifaddrs(all); return list;
}
void if_freenameindex(struct if_nameindex *list) { if (!list) return; for (struct if_nameindex *i = list; i->if_name; i++) free(i->if_name); free(list); }
const struct in6_addr in6addr_loopback = {{{0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1}}};
void sethostent(int stay) { (void)stay; }
void endhostent(void) { }
static const NXArchInfo processors[] = {
  {"x86_64", CPU_TYPE_X86_64, CPU_SUBTYPE_X86_64_ALL, 1, "Intel x86-64"}, {"x86_64h", CPU_TYPE_X86_64, CPU_SUBTYPE_X86_64_H, 1, "Intel x86-64h Haswell"},
  {"arm64", CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64_ALL, 1, "ARM64"}, {"arm64e", CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64E, 1, "ARM64E"},
  {"i386", CPU_TYPE_I386, 3, 1, "Intel 80x86"}, {"ppc", CPU_TYPE_POWERPC, 0, 2, "PowerPC"}, {"ppc64", CPU_TYPE_POWERPC64, 0, 2, "PowerPC 64-bit"}};
#define PROCESSORS (sizeof processors / sizeof *processors)
const NXArchInfo *NXGetArchInfoFromName(const char *name) { for (size_t i = 0; i < PROCESSORS; i++) if (!strcmp(processors[i].name, name)) return processors + i; return NULL; }
const NXArchInfo *NXGetArchInfoFromCpuType(cpu_type_t type, cpu_subtype_t sub) {
  sub &= (cpu_subtype_t)~CPU_SUBTYPE_MASK; const NXArchInfo *any = NULL;
  for (size_t i = 0; i < PROCESSORS; i++) if (processors[i].cputype == type) { if (processors[i].cpusubtype == sub) return processors + i; if (!any) any = processors + i; }
  return any;
}
int pthread_condattr_setpshared(pthread_condattr_t *a, int shared) { (void)a; return shared == 1 || shared == 2 ? 0 : EINVAL; }
int __isfinited(double x) { return __builtin_isfinite(x); }
int __isfinitef(float x) { return __builtin_isfinite(x); }
extern char **backtrace_symbols(void *const *, int);
void backtrace_symbols_fd(void *const *calls, int n, int fd) { char **s = backtrace_symbols(calls, n); for (int i = 0; s && i < n; i++) dprintf(fd, "%s\n", s[i]); free(s); }

// ---- codes with a key, from the digests of the host
struct digest { int (*start)(void *), (*update)(void *, const void *, uint32_t), (*finish)(unsigned char *, void *); uint32_t block, size; };
#define DIGEST(N) extern int CC_##N##_Init(void *), CC_##N##_Update(void *, const void *, uint32_t), CC_##N##_Final(unsigned char *, void *);
DIGEST(SHA1) DIGEST(MD5) DIGEST(SHA256) DIGEST(SHA384) DIGEST(SHA512) DIGEST(SHA224)
#define D(N, B, S) {CC_##N##_Init, CC_##N##_Update, CC_##N##_Final, B, S}
static const struct digest digests[] = {D(SHA1, 64, 20), D(MD5, 64, 16), D(SHA256, 64, 32), D(SHA384, 128, 48), D(SHA512, 128, 64), D(SHA224, 64, 28)};
// CCHmacContext has 384 bytes.
struct hmac { uint64_t inner[26]; uint8_t outer[128]; const struct digest *how; };
_Static_assert(sizeof(struct hmac) <= 384, "CCHmacContext");
static void all_of(const struct digest *d, void *c, const uint8_t *p, size_t n) { while (n) { uint32_t part = n > 1u << 30 ? 1u << 30 : (uint32_t)n; d->update(c, p, part); p += part; n -= part; } }
void CCHmacInit(struct hmac *h, uint32_t kind, const void *key, size_t len) {
  memset(h, 0, sizeof *h); if (kind >= sizeof digests / sizeof *digests) return;
  const struct digest *d = h->how = digests + kind;
  if (len > d->block) { d->start(h->inner); all_of(d, h->inner, key, len); d->finish(h->outer, h->inner); } else if (len) memcpy(h->outer, key, len);
  uint8_t inner[128]; for (uint32_t i = 0; i < d->block; i++) { inner[i] = h->outer[i] ^ 0x36; h->outer[i] ^= 0x5c; }
  d->start(h->inner); d->update(h->inner, inner, d->block);
}
void CCHmacUpdate(struct hmac *h, const void *p, size_t n) { if (h->how) all_of(h->how, h->inner, p, n); }
void CCHmacFinal(struct hmac *h, void *out) {
  const struct digest *d = h->how; if (!d) return;
  uint8_t first[64]; d->finish(first, h->inner); d->start(h->inner); d->update(h->inner, h->outer, d->block); d->update(h->inner, first, d->size); d->finish(out, h->inner);
}
int CCKeyDerivationPBKDF(uint32_t algorithm, const char *password, size_t len, const uint8_t *salt, size_t salt_len, uint32_t kind, uint32_t rounds, uint8_t *out, size_t want) {
  static const uint8_t to[] = {0, 0, 5, 2, 3, 4}; // SHA1, SHA224, SHA256, SHA384, SHA512
  if (algorithm != 2 || kind < 1 || kind > 5 || !rounds || !out || !want || (!password && len) || (!salt && salt_len)) return -4300;
  struct hmac keyed, h; CCHmacInit(&keyed, to[kind], password, len); size_t size = keyed.how->size;
  for (uint32_t n = 1; want; n++) {
    uint8_t u[64], t[64], number[4] = {n >> 24, n >> 16, n >> 8, n};
    h = keyed; CCHmacUpdate(&h, salt, salt_len); CCHmacUpdate(&h, number, 4); CCHmacFinal(&h, u); memcpy(t, u, size);
    for (uint32_t r = 1; r < rounds; r++) { h = keyed; CCHmacUpdate(&h, u, size); CCHmacFinal(&h, u); for (size_t i = 0; i < size; i++) t[i] ^= u[i]; }
    size_t part = want < size ? want : size; memcpy(out, t, part); out += part; want -= part;
  }
  return 0;
}

// ---- small functions that command line tools and toolkits use
#include <sys/ioctl.h>
#include <sys/time.h>
#include <sys/uio.h>
extern int getgroups(int, gid_t *), setsid(void), openpty(int *, int *, char *, void *, void *), ptsname_r(int, char *, size_t); extern char *ptsname(int); extern int _NSGetExecutablePath(char *, uint32_t *);
int getgrouplist(const char *name, int base, int *out, int *count) {
  gid_t all[256]; int have = getgroups(256, all), n = 0, room = *count; if (have < 0) have = 0;
#define ADD(g) { if (n < room) out[n] = (g); n++; }
  ADD(base) struct passwd *p = getpwnam(name); if (p && p->pw_uid == getuid()) for (int i = 0; i < have; i++) if ((int)all[i] != base) ADD((int)all[i])
#undef ADD
  *count = n < room ? n : room; return n > room ? -1 : 0;
}
char *ctermid_r(char *b) { if (b) strcpy(b, "/dev/tty"); return b; }
int ptsname_r(int fd, char *b, size_t n) { char *s = ptsname(fd); if (!s) return -1; if (strlen(s) >= n) { errno = ERANGE; return -1; } strcpy(b, s); return 0; }
int login_tty(int fd) { if (setsid() < 0 || ioctl(fd, 0x20007461 /* TIOCSCTTY */, 0) < 0) return -1; for (int i = 0; i < 3; i++) dup2(fd, i); if (fd > 2) close(fd); return 0; }
int forkpty(int *master, char *name, void *t, void *w) {
  int m, s; if (openpty(&m, &s, name, t, w) < 0) return -1; int p = fork(); if (p < 0) { close(m); close(s); return -1; }
  if (!p) { close(m); if (login_tty(s)) _exit(1); return 0; } *master = m; close(s); return p;
}
ssize_t preadv(int fd, const struct iovec *v, int n, off_t at) { ssize_t all = 0; for (int i = 0; i < n; i++) { ssize_t k = pread(fd, v[i].iov_base, v[i].iov_len, at + all); if (k < 0) return all ? all : -1; all += k; if ((size_t)k < v[i].iov_len) break; } return all; }
ssize_t pwritev(int fd, const struct iovec *v, int n, off_t at) { ssize_t all = 0; for (int i = 0; i < n; i++) { ssize_t k = pwrite(fd, v[i].iov_base, v[i].iov_len, at + all); if (k < 0) return all ? all : -1; all += k; if ((size_t)k < v[i].iov_len) break; } return all; }
int creat(const char *p, mode_t m) { return open(p, O_CREAT | O_TRUNC | O_WRONLY, m); }
int lutimes(const char *p, const struct timeval *t) { struct timespec s[2]; if (t) for (int i = 0; i < 2; i++) { s[i].tv_sec = t[i].tv_sec; s[i].tv_nsec = t[i].tv_usec * 1000; } return utimensat(AT_FDCWD, p, t ? s : NULL, AT_SYMLINK_NOFOLLOW); }
// Files have no flags here. To clear them all is done already.
int chflags(const char *p, uint32_t f) { if (!f) return access(p, F_OK); errno = ENOTSUP; return -1; } int lchflags(const char *p, uint32_t f) { return chflags(p, f); } int fchflags(int fd, uint32_t f) { if (!f) return 0; errno = ENOTSUP; return -1; }
int mknod(const char *p, mode_t m, dev_t d) { errno = EPERM; return -1; } int mknodat(int at, const char *p, mode_t m, dev_t d) { errno = EPERM; return -1; }
int sethostname(const char *s, int n) { errno = EPERM; return -1; } int clock_settime(int c, const struct timespec *t) { errno = EPERM; return -1; }
void *getfsent(void) { return NULL; } int setfsent(void) { return 0; } void endfsent(void) { } void endservent(void) { }
int proc_pidpath(int pid, void *b, uint32_t n) { uint32_t k = n; if (pid != getpid()) { errno = ESRCH; return 0; } return _NSGetExecutablePath(b, &k) ? 0 : (int)strlen(b); }
int timingsafe_bcmp(const void *a, const void *b, size_t n) { unsigned char d = 0; for (size_t i = 0; i < n; i++) d |= ((const unsigned char *)a)[i] ^ ((const unsigned char *)b)[i]; return d != 0; }
bool _dyld_shared_cache_contains_path(const char *p) { return false; }
int posix_spawnattr_setbinpref_np(void *a, size_t n, int *c, size_t *done) { if (done) *done = n; return 0; }
int pthread_getconcurrency(void) { return 0; } int pthread_setconcurrency(int n) { return n < 0 ? EINVAL : 0; }
// No access lists: files have the plain permissions only.
#define NO_LIST(R, N) R N(void) { errno = ENOTSUP; return (R)-1; }
NO_LIST(int, acl_add_flag_np) NO_LIST(int, acl_add_perm) NO_LIST(int, acl_clear_flags_np) NO_LIST(int, acl_clear_perms) NO_LIST(int, acl_create_entry) NO_LIST(int, acl_get_entry) NO_LIST(int, acl_get_flag_np) NO_LIST(int, acl_get_flagset_np) NO_LIST(int, acl_get_perm_np) NO_LIST(int, acl_get_permset) NO_LIST(int, acl_get_tag_type)
NO_LIST(int, acl_set_fd) NO_LIST(int, acl_set_fd_np) NO_LIST(int, acl_set_link_np) NO_LIST(int, acl_set_qualifier) NO_LIST(int, acl_set_tag_type) NO_LIST(int, mbr_gid_to_uuid) NO_LIST(int, mbr_uid_to_uuid) NO_LIST(int, mbr_uuid_to_id)
#define NO_ENTRY(N) void *N(void) { errno = ENOENT; return NULL; }
NO_ENTRY(acl_get_fd) NO_ENTRY(acl_get_fd_np) NO_ENTRY(acl_get_link_np) NO_ENTRY(acl_get_qualifier) NO_ENTRY(acl_dup) NO_ENTRY(acl_init)
double _Complex __muldc3(double a, double b, double c, double d) { double _Complex r; __real__ r = a * c - b * d; __imag__ r = a * d + b * c; return r; }
// No records of who is logged in.
void *getutxent(void) { return NULL; } void setutxent(void) { } void endutxent(void) { }
// Files cannot share their contents. Programs copy them then.
int clonefile(const char *from, const char *to, uint32_t f) { errno = ENOTSUP; return -1; } int clonefileat(int a, const char *from, int b, const char *to, uint32_t f) { errno = ENOTSUP; return -1; } int fclonefileat(int fd, int at, const char *to, uint32_t f) { errno = ENOTSUP; return -1; }
int copyfile_state_get(void *s, uint32_t what, void *v) { errno = EINVAL; return -1; }
int copyfile_state_set(void *s, uint32_t what, const void *v) { return 0; } // who wants to hear of the progress hears nothing
// Times are the only attributes that can be set. The time of creation is accepted without effect.
struct attributes { unsigned short count, reserved; uint32_t common, volume, directory, file, fork; };
static int times_of(const struct attributes *a, const void *b, size_t n, struct timespec *t) {
  enum { CREATED = 0x200, CHANGED = 0x400, USED = 0x1000 }; const char *p = b, *end = p + n; if (a->common & ~(uint32_t)(CREATED | CHANGED | USED) || a->volume || a->directory || a->file || a->fork) { errno = ENOTSUP; return -1; }
  t[0].tv_nsec = t[1].tv_nsec = UTIME_OMIT; t[0].tv_sec = t[1].tv_sec = 0; for (uint32_t k = CREATED; k <= USED; k <<= 1) if (a->common & k) { struct timespec v; if ((size_t)(end - p) < sizeof v) { errno = EINVAL; return -1; } memcpy(&v, p, sizeof v); p += sizeof v; if (k == USED) t[0] = v; else if (k == CHANGED) t[1] = v; } return 0;
}
int setattrlist(const char *path, void *a, void *b, size_t n, uint32_t f) { struct timespec t[2]; return times_of(a, b, n, t) ? -1 : utimensat(AT_FDCWD, path, t, f & 1 ? AT_SYMLINK_NOFOLLOW : 0); }
int fsetattrlist(int fd, void *a, void *b, size_t n, uint32_t f) { struct timespec t[2]; return times_of(a, b, n, t) ? -1 : futimens(fd, t); }
#if defined(__aarch64__)
typedef struct { uint64_t status, control; } Arithmetic;
int fegetenv(Arithmetic *e) { __asm__ volatile("mrs %0, fpsr" : "=r"(e->status)); __asm__ volatile("mrs %0, fpcr" : "=r"(e->control)); return 0; }
int fesetenv(const Arithmetic *e) { __asm__ volatile("msr fpsr, %0" :: "r"(e->status)); __asm__ volatile("msr fpcr, %0" :: "r"(e->control)); return 0; }
const Arithmetic _FE_DFL_ENV = {0, 0};
#else
typedef struct { unsigned short control, status; unsigned mxcsr; char reserved[8]; } Arithmetic;
int fegetenv(Arithmetic *e) { struct { unsigned v[7]; } x; __asm__ volatile("fnstenv %0\n\tfldenv %0" : "+m"(x)); *e = (Arithmetic){.control = (unsigned short)x.v[0], .status = (unsigned short)x.v[1]}; __asm__ volatile("stmxcsr %0" : "=m"(e->mxcsr)); return 0; }
int fesetenv(const Arithmetic *e) { struct { unsigned v[7]; } x; __asm__ volatile("fnstenv %0" : "=m"(x)); x.v[0] = (x.v[0] & 0xffff0000u) | e->control; x.v[1] = (x.v[1] & 0xffff0000u) | e->status; __asm__ volatile("fldenv %0" :: "m"(x)); __asm__ volatile("ldmxcsr %0" :: "m"(e->mxcsr)); return 0; }
const Arithmetic _FE_DFL_ENV = {0x37f, 0, 0x1f80, {0}};
#endif
#if defined(__aarch64__)
// The state of the arithmetic unit. Rounding has the same numbers as in the register.
static uint64_t fpcr(void) { uint64_t v; __asm__ volatile("mrs %0, fpcr" : "=r"(v)); return v; } static uint64_t fpsr(void) { uint64_t v; __asm__ volatile("mrs %0, fpsr" : "=r"(v)); return v; }
int fegetround(void) { return (int)(fpcr() & 0xc00000); } int fesetround(int r) { if (r & ~0xc00000) return -1; __asm__ volatile("msr fpcr, %0" :: "r"((fpcr() & ~0xc00000ull) | (uint64_t)r)); return 0; }
int fetestexcept(int e) { return (int)fpsr() & e & 0x9f; } int feclearexcept(int e) { __asm__ volatile("msr fpsr, %0" :: "r"(fpsr() & ~(uint64_t)(e & 0x9f))); return 0; }
#else
static unsigned mxcsr(void) { unsigned v; __asm__ volatile("stmxcsr %0" : "=m"(v)); return v; } static void set_mxcsr(unsigned v) { __asm__ volatile("ldmxcsr %0" :: "m"(v)); }
int fegetround(void) { return (int)(mxcsr() >> 3 & 0xc00); } int fesetround(int r) { if (r & ~0xc00) return -1; unsigned short c; __asm__ volatile("fnstcw %0" : "=m"(c)); c = (unsigned short)((c & ~0xc00) | r); __asm__ volatile("fldcw %0" :: "m"(c)); set_mxcsr((mxcsr() & ~0x6000u) | (unsigned)r << 3); return 0; }
int fetestexcept(int e) { unsigned short w; __asm__ volatile("fnstsw %0" : "=m"(w)); return (int)(mxcsr() | w) & e & 0x3f; } int feclearexcept(int e) { __asm__ volatile("fnclex"); set_mxcsr(mxcsr() & ~(unsigned)(e & 0x3f)); return 0; }
#endif
int feraiseexcept(int e) {
#if defined(__arm64__)
  __asm__ volatile("msr fpsr, %0" :: "r"(fpsr() | (uint64_t)(e & 0x9f)));
#else
  set_mxcsr(mxcsr() | (unsigned)(e & 0x3f));
#endif
  return 0;
}
int feholdexcept(Arithmetic *e) { fegetenv(e); return feclearexcept(0xff); }
int feupdateenv(const Arithmetic *e) { const int raised = fetestexcept(0xff); fesetenv(e); return feraiseexcept(raised); }

// ---- clocks and facts about the machine, as programs of Mach ask for them
#include <mach/mach.h>
#include <netdb.h>
#include <sys/socket.h>
#include <sys/sysctl.h>
#include <time.h>
#ifndef SYSTEM_CLOCK
#define SYSTEM_CLOCK 0
#endif
enum { CLOCK_PORT = 0x7c10, BAD_ARGUMENT = 4, NOT_ALLOWED = 5 };
int host_get_clock_service(mach_port_t host, int id, mach_port_t *out) { if (id != 0 && id != 1) return BAD_ARGUMENT; *out = CLOCK_PORT + (mach_port_t)id; return 0; }
int clock_get_time(mach_port_t p, struct { unsigned s; int ns; } *out) { if (p != CLOCK_PORT && p != CLOCK_PORT + 1) return BAD_ARGUMENT; struct timespec t; clock_gettime(p == CLOCK_PORT ? CLOCK_MONOTONIC : CLOCK_REALTIME, &t); out->s = (unsigned)t.tv_sec; out->ns = (int)t.tv_nsec; return 0; }
// Only the basic facts, flavor 1.
int host_info(mach_port_t host, int flavor, int *out, unsigned *count) {
  if (flavor != 1 || *count < 5) return BAD_ARGUMENT; int n = 1, type = 0, sub = 0; uint64_t memory = 0; size_t z = sizeof n; sysctlbyname("hw.logicalcpu", &n, &z, NULL, 0); z = sizeof type; sysctlbyname("hw.cputype", &type, &z, NULL, 0); z = sizeof sub; sysctlbyname("hw.cpusubtype", &sub, &z, NULL, 0); z = sizeof memory; sysctlbyname("hw.memsize", &memory, &z, NULL, 0);
  int all[12] = {n, n, (int)(memory > 0x7fffffff ? 0x7fffffff : memory), type, sub, 0, n, n, n, n}; memcpy(all + 10, &memory, 8); if (*count > 12) *count = 12; memcpy(out, all, *count * 4); return 0;
}
// A program may look into itself only.
int task_for_pid(mach_port_t me, int pid, mach_port_t *out) { if (pid != getpid()) { *out = 0; return NOT_ALLOWED; } *out = mach_task_self(); return 0; }
extern int task_info(mach_port_t, unsigned, void *, unsigned *), getdtablesize(void);
// What a program learns of itself: 1 open files, 4 use of the processor, 13 names and users.
int proc_listpids(uint32_t kind, uint32_t about, void *b, int n) { if (!b) return 4; if (n < 4) return 0; int me = getpid(); memcpy(b, &me, 4); return 4; }
int proc_pidinfo(int pid, int kind, uint64_t arg, void *b, int n) {
  if (pid != getpid()) { errno = ESRCH; return 0; }
  if (kind == 1) { int most = getdtablesize(), k = 0; if (most > 4096) most = 4096; for (int fd = 0; fd < most; fd++) { struct stat s; if (fstat(fd, &s)) continue; if (b && (k + 1) * 8 > n) break; if (b) ((int *)b)[k * 2] = fd, ((int *)b)[k * 2 + 1] = S_ISSOCK(s.st_mode) ? 2 : S_ISFIFO(s.st_mode) ? 6 : 1; k++; } return k * 8; }
  if (kind == 4) {
    struct { uint64_t virtual_size, resident, user, system, threads_user, threads_system; int policy, faults, pageins, copied, sent, received, mach, bsd, switches, threads, running, priority; } t = {0}; if (n < (int)sizeof t) { errno = ENOMEM; return 0; }
    uint64_t m[6] = {0}; unsigned c = 12; if (!task_info(mach_task_self(), 20, m, &c)) t.virtual_size = m[0], t.resident = m[1]; struct rusage u; getrusage(0, &u); t.user = (uint64_t)u.ru_utime.tv_sec * 1000000000 + (uint64_t)u.ru_utime.tv_usec * 1000; t.system = (uint64_t)u.ru_stime.tv_sec * 1000000000 + (uint64_t)u.ru_stime.tv_usec * 1000;
    t.policy = 1; t.faults = (int)(u.ru_minflt + u.ru_majflt); t.pageins = (int)u.ru_majflt; t.switches = (int)(u.ru_nvcsw + u.ru_nivcsw); t.threads = t.running = 1; memcpy(b, &t, sizeof t); return sizeof t;
  }
  if (kind == PROC_PIDT_SHORTBSDINFO) { struct proc_bsdshortinfo i = {.pbsi_pid = (uint32_t)pid, .pbsi_ppid = (uint32_t)getppid(), .pbsi_pgid = (uint32_t)getpgrp(), .pbsi_status = 2, .pbsi_uid = geteuid(), .pbsi_gid = getegid(), .pbsi_ruid = getuid(), .pbsi_rgid = getgid(), .pbsi_svuid = geteuid(), .pbsi_svgid = getegid()}; if (n < (int)sizeof i) { errno = ENOMEM; return 0; } strncpy(i.pbsi_comm, getprogname(), sizeof i.pbsi_comm - 1); memcpy(b, &i, sizeof i); return sizeof i; }
  errno = EINVAL; return 0;
}
int __math_errhandling(void) { return 2; } // exceptions, not errno

// ---- network
int h_errno;
static struct hostent *answer(const char *name, int family, const void *data, int size) {
  static _Thread_local struct { struct hostent h; char name[256], bytes[16][16]; char *list[17], *none[1]; } e; e.h = (struct hostent){e.name, e.none, family, size, e.list}; if (name) snprintf(e.name, sizeof e.name, "%s", name); if (data) { memcpy(e.bytes[0], data, (size_t)size); e.list[0] = e.bytes[0]; e.list[1] = NULL; } return &e.h;
}
#define ROOM(h, n) ((h)->h_name + 256 + 16 * (n)) // the addresses follow the name
struct hostent *gethostbyname2(const char *name, int family) {
  struct addrinfo want = {.ai_family = family, .ai_socktype = SOCK_STREAM}, *all = NULL; if ((family != AF_INET && family != AF_INET6) || getaddrinfo(name, NULL, &want, &all)) { h_errno = 1; return NULL; }
  struct hostent *h = answer(name, family, NULL, family == AF_INET ? 4 : 16); int n = 0; for (struct addrinfo *a = all; a && n < 16; a = a->ai_next) memcpy(h->h_addr_list[n] = ROOM(h, n), family == AF_INET ? (void *)&((struct sockaddr_in *)a->ai_addr)->sin_addr : (void *)&((struct sockaddr_in6 *)a->ai_addr)->sin6_addr, (size_t)h->h_length), h->h_addr_list[++n] = NULL; freeaddrinfo(all); return n ? h : NULL;
}
// Each thread has its own answer. That of the C library of the host is shared.
struct hostent *gethostbyname(const char *name) { return gethostbyname2(name, AF_INET); }
struct hostent *gethostbyaddr(const void *data, socklen_t size, int family) {
  struct sockaddr_storage s = {0}; char name[256]; s.ss_family = (sa_family_t)family; if (family == AF_INET && size == 4) { s.ss_len = sizeof(struct sockaddr_in); memcpy(&((struct sockaddr_in *)&s)->sin_addr, data, 4); } else if (family == AF_INET6 && size == 16) { s.ss_len = sizeof(struct sockaddr_in6); memcpy(&((struct sockaddr_in6 *)&s)->sin6_addr, data, 16); } else { h_errno = 3; return NULL; }
  if (getnameinfo((struct sockaddr *)&s, s.ss_len, name, sizeof name, NULL, 0, 8)) { h_errno = 1; return NULL; } return answer(name, family, data, (int)size); // 8: only real names
}
typedef struct { unsigned from_interface; const struct sockaddr *from; socklen_t from_size; const struct sockaddr *to; socklen_t to_size; } Ends;
int connectx(int s, const Ends *e, unsigned association, unsigned flags, const struct iovec *v, unsigned n, size_t *sent, unsigned *id) {
  if (!e || !e->to) { errno = EINVAL; return -1; } if (sent) *sent = 0; if (e->from && bind(s, e->from, e->from_size)) return -1; if (connect(s, e->to, e->to_size)) return -1;
  if (v && n) { ssize_t r = writev(s, v, (int)n); if (r < 0) return -1; if (sent) *sent = (size_t)r; } return 0;
}

int disconnectx(int s, unsigned association, unsigned id) { struct sockaddr none = {.sa_len = sizeof none, .sa_family = AF_UNSPEC}; return connect(s, &none, sizeof none); }
// No service that announces and finds others in the network: all say that it does not run.
#define NO_SERVICE(N) int N(void) { return -65563; }
NO_SERVICE(DNSServiceAddRecord) NO_SERVICE(DNSServiceBrowse) NO_SERVICE(DNSServiceCreateConnection) NO_SERVICE(DNSServiceEnumerateDomains) NO_SERVICE(DNSServiceProcessResult) NO_SERVICE(DNSServiceQueryRecord) NO_SERVICE(DNSServiceReconfirmRecord) NO_SERVICE(DNSServiceRegister) NO_SERVICE(DNSServiceRegisterRecord) NO_SERVICE(DNSServiceRemoveRecord) NO_SERVICE(DNSServiceResolve) NO_SERVICE(DNSServiceUpdateRecord) NO_SERVICE(DNSServiceConstructFullName)
void DNSServiceRefDeallocate(void *s) { } int DNSServiceRefSockFD(void *s) { return -1; }

// ---- streams with functions of the program behind them. The host cannot call those.
FILE *funopen(const void *x, int (*r)(void *, char *, int), int (*w)(void *, const char *, int), fpos_t (*s)(void *, fpos_t, int), int (*c)(void *)) { errno = ENOTSUP; return NULL; }

char *getsectdatafromheader_64(const struct mach_header_64 *h, const char *segment, const char *section, uint64_t *size) {
  // The address without the place of the image, as in the file.
  for (const struct load_command *c = (const void *)(h + 1), *end = (const void *)((const char *)c + h->sizeofcmds); c < end; c = (const void *)((const char *)c + c->cmdsize)) {
    const struct segment_command_64 *g = (const void *)c; if (c->cmd != LC_SEGMENT_64 || strncmp(g->segname, segment, 16)) continue;
    const struct section_64 *s = (const void *)(g + 1); for (uint32_t i = 0; i < g->nsects; i++) if (!strncmp(s[i].sectname, section, 16)) { *size = s[i].size; return (char *)s[i].addr; }
  }
  *size = 0; return NULL;
}
imaxdiv_t imaxdiv(intmax_t a, intmax_t b) { return (imaxdiv_t){a / b, a % b}; }
// Threads have no classes of urgency.
void *pthread_override_qos_class_start_np(pthread_t t, unsigned c, int p) { static char one; return &one; } int pthread_override_qos_class_end_np(void *o) { return 0; }
void sandbox_free_error(char *error) { free(error); }

// The character set of the locale, from the companion library of iconv.
const char *locale_charset(void) { return "UTF-8"; }
// The protection of the system is on, as on every Mac by default.
int csr_get_active_config(unsigned *flags) { *flags = 0; return 0; }
// Messages carry no vouchers: 0 says that none was set.
int voucher_mach_msg_set(mach_msg_header_t *m) { return 0; }
// How often a process may wake the processor: no limit is kept.
int proc_get_wakemon_params(pid_t p, int *rate, int *flags) { *rate = 0; *flags = 0; return 0; }

// ---- Small functions of the C library
ldiv_t ldiv(long a, long b) { return (ldiv_t){a / b, a % b}; }
char *rindex(const char *s, int c) { return strrchr(s, c); }
char *index(const char *s, int c) { return strchr(s, c); }
int __isnanf(float x) { return x != x; }
// The format of a program's translation if it asks for the same values as the original, else the original.
const char *fmtcheck(const char *given, const char *known) {
  if (!given) return known;
  const char *a = given, *b = known;
  for (;;) {
    char x[8], y[8]; int n[2] = {0, 0};
    for (int k = 0; k < 2; k++) {
      const char **p = k ? &b : &a; char *to = k ? y : x;
      for (; **p; ++*p) { if (**p != '%') continue; if ((*p)[1] == '%') { ++*p; continue; } break; }
      if (!**p) continue;
      for (++*p; **p && strchr("#0- +'123456789.*$", **p); ++*p) if (**p == '*' && n[k] < 6) to[n[k]++] = '*';
      while (**p && strchr("hlqjztL", **p)) { if (n[k] < 6) to[n[k]++] = **p; ++*p; }
      char c = **p; if (c) ++*p; if (n[k] < 7) to[n[k]++] = strchr("dioxXuc", c) && c ? 'd' : strchr("aAeEfFgG", c) && c ? 'f' : c;
    }
    if (n[0] != n[1] || memcmp(x, y, (size_t)n[0])) return known;
    if (!n[0]) return given;
  }
}
size_t wcslcpy(wchar_t *to, const wchar_t *from, size_t room) { const size_t n = wcslen(from); if (room) { const size_t k = n < room ? n : room - 1; wmemcpy(to, from, k); to[k] = 0; } return n; }
size_t wcslcat(wchar_t *to, const wchar_t *from, size_t room) { const size_t n = wcsnlen(to, room); return n == room ? n + wcslen(from) : n + wcslcpy(to + n, from, room - n); }
int timespec_get(struct timespec *t, int base) { return base == 1 && !clock_gettime(CLOCK_REALTIME, t) ? 1 : 0; }
// Memory stays where the system puts it. Only root may ask for this.
int mlockall(int how) { errno = EPERM; return -1; } int munlockall(void) { return 0; }
void *voucher_adopt(void *v) { return NULL; }
// A thread that has nothing to do lets others run. The time is in milliseconds.
int thread_switch(mach_port_t to, int how, unsigned ms) { if (how == 2 && ms) usleep(ms * 1000); else sched_yield(); return 0; }
mach_port_t task_self_trap(void) { return mach_task_self(); }
// Values without an own instruction, as the compiler asks for them. `asm`: the names belong to the compiler.
static _Atomic unsigned char wide[64];
static _Atomic unsigned char *wide_begin(const volatile void *at) { _Atomic unsigned char *l = &wide[(uintptr_t)at / 64 % 64]; while (atomic_exchange_explicit(l, 1, memory_order_acquire)) sched_yield(); return l; }
static void wide_end(_Atomic unsigned char *l) { atomic_store_explicit(l, 0, memory_order_release); }
void mxe_atomic_load(size_t n, const volatile void *from, void *to, int order) __asm("___atomic_load");
void mxe_atomic_load(size_t n, const volatile void *from, void *to, int order) { _Atomic unsigned char *l = wide_begin(from); memcpy(to, (const void *)from, n); wide_end(l); }
void mxe_atomic_store(size_t n, volatile void *to, const void *from, int order) __asm("___atomic_store");
void mxe_atomic_store(size_t n, volatile void *to, const void *from, int order) { _Atomic unsigned char *l = wide_begin(to); memcpy((void *)to, from, n); wide_end(l); }
static int by_block(void *f, const void *a, const void *b) { return ((int (^)(const void *, const void *))f)(a, b); }
void qsort_b(void *base, size_t count, size_t width, int (^f)(const void *, const void *)) { qsort_r(base, count, width, (void *)f, by_block); }
// The caller's frame and the address to go back to. Nothing is signed or split here.
uintptr_t pthread_stack_frame_decode_np(uintptr_t frame, uintptr_t *back) { if (back) *back = ((uintptr_t *)frame)[1]; return *(uintptr_t *)frame; }
// The text goes into the report of a crash there, here to the error output.
int abort_report_np(const char *format, ...) { va_list a; va_start(a, format); vfprintf(stderr, format, a); va_end(a); fputc('\n', stderr); return 0; }
struct mstats { size_t bytes_total, chunks_used, bytes_used, chunks_free, bytes_free; };
struct mstats mstats(void) { struct { unsigned blocks; size_t in_use, most, allocated; } s = {}; extern void malloc_zone_statistics(void *, void *); malloc_zone_statistics(NULL, &s); return (struct mstats){s.allocated, s.blocks, s.in_use, 0, s.allocated - s.in_use}; }
