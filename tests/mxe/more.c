/* The rarer functions of libSystem, and streams that a program reads and
 * writes with the `getc` and `putc` it brings along. */
#include <dlfcn.h>
#include <regex.h>
#include <dirent.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/uio.h>
#include <time.h>
#include <errno.h>
#include <fts.h>
#include <glob.h>
#include <grp.h>
#include <mach-o/arch.h>
#include <net/if.h>
#include <stdbool.h>
#include <stdint.h>
#include <libproc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#include <util.h>
#include <wchar.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

/* The beginning of FILE as programs know it. */
struct stream { unsigned char *p; int r, w; short flags, file; unsigned char *base; int size, pad, lbfsize; };
extern int __srget(FILE *), __swbuf(int, FILE *);
static int own_getc(FILE *f) { struct stream *s = (struct stream *)f; return --s->r < 0 ? __srget(f) : *s->p++; }
static int own_putc(int c, FILE *f) { struct stream *s = (struct stream *)f; return --s->w >= 0 || (s->w >= s->lbfsize && (char)c != '\n') ? (*s->p++ = (unsigned char)c) : __swbuf(c, f); }

/* What the library fmt does: it writes to the buffer itself if the stream says that it has one. */
static void own_write(FILE *f, const char *text) {
  struct stream *s = (struct stream *)f; size_t n = strlen(text); if (s->flags & 2) { fwrite(text, 1, n, f); return; }
  if (!s->p) { putc_unlocked(0, f); --s->p; ++s->w; } if (n > (size_t)(s->base + s->size - s->p)) { fflush(f); } memcpy(s->p, text, n); s->p += n; s->w -= (int)n;
}
static char folder[] = "/tmp/mxe-more-XXXXXX";
static void put(const char *name, const char *text) {
  char path[256]; snprintf(path, sizeof path, "%s/%s", folder, name); FILE *f = fopen(path, "w"); if (!f) { CHECK(f); return; }
  for (; *text; text++) if (own_putc(*text, f) != *text) { CHECK(!"putc"); break; }
  CHECK(!fclose(f));
}
static void streams(void) {
  /* Many at once, so the buffers lie at many places. */
  FILE *open[40]; char path[256]; int bad = 0;
  for (int i = 0; i < 40; i++) {
    snprintf(path, sizeof path, "%s/s%d", folder, i); FILE *f = fopen(path, "w"); if (!f) { bad++; open[i] = NULL; continue; }
    for (int n = 0; n < 20000; n++) if (own_putc(n * 7 + i & 255, f) != (n * 7 + i & 255)) bad++;
    fclose(f); open[i] = fopen(path, "r"); if (!open[i]) bad++;
  }
  for (int n = 0; n < 20000; n++) for (int i = 0; i < 40; i++) if (open[i] && own_getc(open[i]) != (n * 7 + i & 255)) bad++;
  for (int i = 0; i < 40; i++) if (open[i]) { if (own_getc(open[i]) != EOF || !feof(open[i])) bad++; rewind(open[i]); if (getc(open[i]) != i) bad++; fclose(open[i]); snprintf(path, sizeof path, "%s/s%d", folder, i); unlink(path); }
  CHECK(bad == 0);
  { put("look", ""); char path[256], text[32] = ""; snprintf(path, sizeof path, "%s/look", folder); FILE *f = fopen(path, "w"); struct stream *s = (struct stream *)f; CHECK(f && s->file == fileno(f)); own_write(f, "seen"); fprintf(f, " %d", 7); own_write(f, "\n"); fclose(f);
    f = fopen(path, "r"); s = (struct stream *)f; CHECK(f && fgets(text, sizeof text, f) && !strcmp(text, "seen 7\n") && !(s->flags & 0x20)); CHECK(getc(f) == EOF && s->flags & 0x20 && !(s->flags & 0x40)); rewind(f); CHECK(!(s->flags & 0x20)); int d = 0; CHECK(fscanf(f, "seen %d", &d) == 1 && d == 7); CHECK(s->p != s->base); fclose(f); unlink(path); }
  FILE *p = popen("echo one; echo two", "r"); char text[32] = ""; int n = 0, c; while (p && (c = own_getc(p)) != EOF && n < 31) text[n++] = (char)c;
  CHECK(!strcmp(text, "one\ntwo\n")); CHECK(p && pclose(p) == 0); CHECK(system("exit 3") == 3 << 8 && system("kill -9 $$") == 9 && system(NULL)); p = popen("read a; exit $a", "w"); CHECK(p && fputs("7\n", p) >= 0 && pclose(p) == 7 << 8);
  char mine[64]; put("b", "0123456789"); snprintf(path, sizeof path, "%s/b", folder); FILE *f = fopen(path, "r");
  CHECK(!setvbuf(f, mine, _IOFBF, sizeof mine) && own_getc(f) == '0'); setvbuf(f, NULL, _IONBF, 0); CHECK(own_getc(f) == '1' && fgets(text, 4, f) && !strcmp(text, "234")); fclose(f); unlink(path);
}

static int reversed(const FTSENT **a, const FTSENT **b) { return strcmp((*b)->fts_name, (*a)->fts_name); }
static void walk(void) {
  char path[256]; snprintf(path, sizeof path, "%s/d", folder); mkdir(path, 0755); snprintf(path, sizeof path, "%s/d/e", folder); mkdir(path, 0755); snprintf(path, sizeof path, "%s/skip", folder); mkdir(path, 0755);
  put("a", "a"); put("d/f", "ff"); put("d/e/g", "ggg"); put("skip/x", "x"); snprintf(path, sizeof path, "%s/l", folder); symlink("d", path);
  char *roots[] = {folder, NULL}, seen[256] = ""; FTS *t = fts_open(roots, FTS_PHYSICAL | FTS_NOCHDIR, reversed); CHECK(t); if (!t) return;
  long bytes = 0; FTSENT *e; int children = 0;
  while ((e = fts_read(t))) {
    char one[32]; snprintf(one, sizeof one, "%s%d%d ", e->fts_level ? e->fts_name : "/", e->fts_info, e->fts_level); strlcat(seen, one, sizeof seen);
    if (e->fts_info == FTS_F) bytes += e->fts_statp->st_size;
    if (!strcmp(e->fts_name, "skip")) fts_set(t, e, FTS_SKIP);
    if (!strcmp(e->fts_name, "d") && e->fts_info == FTS_D) for (FTSENT *c = fts_children(t, 0); c; c = c->fts_link) children++;
    CHECK(access(e->fts_accpath, F_OK) == 0 && e->fts_pathlen == strlen(e->fts_path));
  }
  CHECK(errno == 0); CHECK(!fts_close(t)); CHECK(children == 2); CHECK(bytes == 6);
  if (strcmp(seen, "/10 skip11 skip61 l121 d11 f82 e12 g83 e62 d61 a81 /60 ")) { CHECK(!"order"); puts(seen); }
  t = fts_open(roots, FTS_LOGICAL, NULL); int files = 0; e = fts_read(t); while ((e = fts_read(t))) files += e->fts_info == FTS_F; CHECK(files == 6); fts_close(t);
  char *none[] = {"/tmp/mxe-not-there", NULL}; t = fts_open(none, FTS_PHYSICAL, NULL); e = fts_read(t); CHECK(e && e->fts_info == FTS_NS && e->fts_errno == ENOENT); CHECK(!fts_read(t)); fts_close(t);
  t = fts_open(roots, FTS_PHYSICAL, NULL); fts_read(t); fts_read(t); fts_read(t); CHECK(!fts_close(t)); errno = 0; CHECK(!fts_open(roots, 0, NULL) && errno == EINVAL);
}
static void patterns(void) {
  glob_t g; char p[256]; size_t n = strlen(folder) + 1;
  snprintf(p, sizeof p, "%s/*", folder); CHECK(glob(p, 0, NULL, &g) == 0 && g.gl_pathc == 4 && g.gl_flags & GLOB_MAGCHAR && !strcmp(g.gl_pathv[0] + n, "a") && !strcmp(g.gl_pathv[3] + n, "skip") && !g.gl_pathv[4]);
  snprintf(p, sizeof p, "%s/*/[ef]", folder); CHECK(glob(p, GLOB_APPEND | GLOB_MARK, NULL, &g) == 0 && g.gl_pathc == 8 && g.gl_matchc == 4 && !strcmp(g.gl_pathv[4] + n, "d/e/")); globfree(&g);
  snprintf(p, sizeof p, "%s/{a,{l,zz}/f}", folder); CHECK(glob(p, GLOB_BRACE, NULL, &g) == 0 && g.gl_pathc == 2 && !strcmp(g.gl_pathv[1] + n, "l/f")); globfree(&g);
  CHECK(glob("/nowhere/*", 0, NULL, &g) == GLOB_NOMATCH && g.gl_pathc == 0); globfree(&g);
  CHECK(glob("/nowhere/*", GLOB_NOCHECK, NULL, &g) == 0 && !strcmp(g.gl_pathv[0], "/nowhere/*")); globfree(&g);
  g.gl_offs = 2; CHECK(glob("~", GLOB_TILDE | GLOB_DOOFFS, NULL, &g) == 0 && !g.gl_pathv[0] && !g.gl_pathv[1] && !strcmp(g.gl_pathv[2], getenv("HOME"))); globfree(&g);
}

extern int32_t OSAtomicAdd32Barrier(int32_t, volatile int32_t *); extern int64_t OSAtomicIncrement64(volatile int64_t *); extern bool OSAtomicCompareAndSwapPtr(void *, void *, void *volatile *), OSAtomicTestAndSet(uint32_t, volatile void *), OSAtomicTestAndClearBarrier(uint32_t, volatile void *);
extern void CCHmacInit(void *, uint32_t, const void *, size_t), CCHmacUpdate(void *, const void *, size_t), CCHmacFinal(void *, void *), CCHmac(uint32_t, const void *, size_t, const void *, size_t, void *);
extern int CCKeyDerivationPBKDF(uint32_t, const char *, size_t, const uint8_t *, size_t, uint32_t, unsigned, uint8_t *, size_t);
static void others(void) {
  volatile int32_t a = 5; CHECK(OSAtomicAdd32Barrier(-7, &a) == -2 && a == -2); volatile int64_t b = 1ll << 40; CHECK(OSAtomicIncrement64(&b) == (1ll << 40) + 1);
  void *volatile q = NULL; CHECK(OSAtomicCompareAndSwapPtr(NULL, (void *)&q, &q) && !OSAtomicCompareAndSwapPtr(NULL, NULL, &q) && q == (void *)&q);
  uint8_t bits[2] = {0, 0}; CHECK(!OSAtomicTestAndSet(9, bits) && bits[1] == 0x40 && OSAtomicTestAndSet(9, bits) && OSAtomicTestAndClearBarrier(9, bits) && !bits[1]);
  /* RFC 4231, cases 2 and 6, and RFC 6070. */
  uint32_t h[96]; uint8_t out[64], whole[64]; CCHmacInit(h, 2, "Jefe", 4); CCHmacUpdate(h, "what do ya want ", 16); CCHmacUpdate(h, "for nothing?", 12); CCHmacFinal(h, out);
  CHECK(!memcmp(out, "\x5b\xdc\xc1\x46\xbf\x60\x75\x4e\x6a\x04\x24\x26\x08\x95\x75\xc7", 16));
  uint8_t key[131]; memset(key, 0xaa, sizeof key); const char *text = "Test Using Larger Than Block-Size Key - Hash Key First"; CCHmacInit(h, 4, key, sizeof key); CCHmacUpdate(h, text, 54); CCHmacFinal(h, out); CCHmac(4, key, sizeof key, text, 54, whole);
  CHECK(!memcmp(out, "\x80\xb2\x42\x63\xc7\xc1\xa3\xeb", 8) && !memcmp(out, whole, 64));
  CHECK(!CCKeyDerivationPBKDF(2, "passwordPASSWORDpassword", 24, (const uint8_t *)"saltSALTsaltSALTsaltSALTsaltSALTsalt", 36, 1, 4096, out, 25));
  CHECK(!memcmp(out, "\x3d\x2e\xec\x4f\xe4\x1c\x84\x9b\x80\xc8\xd8\x36\x62\xc0\xe4\x4a\x8b\x29\x1a\x96\x4c\xf2\xf0\x70\x38", 25));
  struct statfs *all, one; int n = getmntinfo(&all, MNT_NOWAIT); CHECK(n > 0 && getfsstat(NULL, 0, MNT_NOWAIT) == n && getfsstat(&one, sizeof one, MNT_NOWAIT) == 1 && !strcmp(one.f_mntonname, all->f_mntonname));
  struct if_nameindex *names = if_nameindex(); int lo = 0; for (int i = 0; names && names[i].if_name; i++) lo += !strcmp(names[i].if_name, "lo") || !strcmp(names[i].if_name, "lo0"); CHECK(lo == 1); if_freenameindex(names);
  const NXArchInfo *x = NXGetArchInfoFromName("arm64"); CHECK(x && x->cputype == CPU_TYPE_ARM64 && NXGetArchInfoFromCpuType(CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64E) != x && !NXGetArchInfoFromName("z80"));
  const char *utc = "/usr/share/zoneinfo/UTC";
  CHECK(access(utc, R_OK) == 0);
  FILE *zone = fopen(utc, "rb");
  char magic[4];
  CHECK(zone && fread(magic, 1, sizeof magic, zone) == sizeof magic && !memcmp(magic, "TZif", 4));
  if (zone) fclose(zone);
  int st = -1; pid_t c = fork(); if (!c) { execl("/bin/sh", "sh", "-c", "exit $1", "x", "7", (char *)NULL); _exit(1); } waitpid(c, &st, 0); CHECK(WIFEXITED(st) && WEXITSTATUS(st) == 7);
}

// AES: the examples of NIST SP 800-38A, then what programs do with buffers.
extern int CCCrypt(uint32_t, uint32_t, uint32_t, const void *, size_t, const void *, const void *, size_t, void *, size_t, size_t *);
extern int CCCryptorCreateWithMode(uint32_t, uint32_t, uint32_t, uint32_t, const void *, const void *, size_t, const void *, size_t, int, uint32_t, void **);
extern int CCCryptorCreate(uint32_t, uint32_t, uint32_t, const void *, size_t, const void *, void **), CCCryptorUpdate(void *, const void *, size_t, void *, size_t, size_t *), CCCryptorFinal(void *, void *, size_t, size_t *), CCCryptorRelease(void *);
static void ciphers(void) {
  const uint8_t key[] = {0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c};
  const uint8_t text[] = {0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93, 0x17, 0x2a};
  static const char *want[] = {"", "\x3a\xd7\x7b\xb4\x0d\x7a\x36\x60\xa8\x9e\xca\xf3\x24\x66\xef\x97", "\x76\x49\xab\xac\x81\x19\xb2\x46\xce\xe9\x8e\x9b\x12\xe9\x19\x7d",
                               "\x3b\x3f\xd9\x2e\xb7\x2d\xad\x20\x33\x34\x49\xf8\xe8\x3c\xfb\x4a", "\x87\x4d\x61\x91\xb6\x20\xe3\x26\x1b\xef\x68\x64\x99\x0d\xb6\xce"};
  uint8_t iv[16], out[64], back[64]; void *c; size_t n = 0, m = 0;
  for (uint32_t mode = 1; mode <= 4; mode++) {
    for (int i = 0; i < 16; i++) iv[i] = (uint8_t)(mode == 4 ? 0xf0 + i : i);
    CHECK(!CCCryptorCreateWithMode(0, mode, 0, 0, iv, key, 16, NULL, 0, 0, 0, &c) && !CCCryptorUpdate(c, text, 16, out, 16, &n) && n == 16 && !memcmp(out, want[mode], 16)); CCCryptorRelease(c);
    CHECK(!CCCryptorCreateWithMode(1, mode, 0, 0, iv, key, 16, NULL, 0, 0, 0, &c) && !CCCryptorUpdate(c, out, 7, back, 64, &n) && !CCCryptorUpdate(c, out + 7, 9, back + n, 64 - n, &m) && n + m == 16 && !memcmp(back, text, 16)); CCCryptorRelease(c);
  }
  // Every length, one buffer for both, and in uneven pieces.
  static uint8_t plain[5000], whole[5016], same[5016]; for (int i = 0; i < 5000; i++) plain[i] = (uint8_t)(i * 7 + (i >> 8));
  int bad = 0;
  for (size_t len = 0; len <= 5000; len += len < 40 ? 1 : 991) {
    size_t full = 0, got = 0; bad += CCCrypt(0, 0, 1, key, 16, iv, plain, len, whole, sizeof whole, &full) != 0 || full != (len / 16 + 1) * 16;
    memcpy(same, plain, len); bad += CCCrypt(0, 0, 1, key, 16, iv, same, len, same, sizeof same, &got) != 0 || got != full || memcmp(same, whole, full);
    bad += CCCryptorCreate(1, 0, 1, key, 16, iv, &c) != 0; size_t in = 0, to = 0;
    for (size_t step = 1; in < full; step = step * 3 + 1) { size_t part = step < full - in ? step : full - in; bad += CCCryptorUpdate(c, same + in, part, same + to, sizeof same - to, &got) != 0; in += part; to += got; }
    bad += CCCryptorFinal(c, same + to, sizeof same - to, &got) != 0 || to + got != len || memcmp(same, plain, len); CCCryptorRelease(c);
  }
  CHECK(!bad);
  CHECK(CCCrypt(0, 0, 1, key, 16, iv, plain, 16, out, 16, &n) == -4301 && n == 32); CHECK(CCCrypt(0, 0, 0, key, 16, iv, plain, 15, out, 64, &n) == -4303);
  CHECK(CCCrypt(0, 0, 0, key, 15, iv, plain, 16, out, 64, &n) == -4300); CHECK(CCCrypt(0, 1, 0, key, 8, iv, plain, 16, out, 64, &n) == -4305); // no DES
  CHECK(!CCCrypt(0, 0, 0, key, 16, iv, plain, 16, out, 64, &n) && CCCrypt(1, 0, 1, key, 16, iv, out, 16, back, 64, &n) == -4304); // no padding in it
}

typedef struct { unsigned interface; const struct sockaddr *from; socklen_t from_size; const struct sockaddr *to; socklen_t to_size; } Ends;
extern int host_get_clock_service(unsigned, int, unsigned *), clock_get_time(unsigned, unsigned *), host_info(unsigned, int, int *, unsigned *), task_for_pid(unsigned, int, unsigned *), getitimer(int, struct itimerval *), connectx(int, const Ends *, unsigned, unsigned, const struct iovec *, unsigned, size_t *, unsigned *);
extern FILE *fmemopen(void *, size_t, const char *);
static void *asks(void *p) {
  char name[16]; long n = (long)p, bad = 0; snprintf(name, sizeof name, "127.0.0.%ld", n);
  for (int i = 0; i < 300; i++) { struct hostent *h = gethostbyname(name); bad += !h || h->h_addr_list[0][3] != n || strcmp(h->h_name, name); }
  return (void *)bad;
}
static void machine(void) {
  // Compilers call it before large stack frames, by one of two names.
  CHECK(dlsym(RTLD_DEFAULT, "__chkstk_darwin") && dlsym(RTLD_DEFAULT, "___chkstk_darwin"));
  unsigned p = 0, t[2] = {0, 0}, n = 12; int facts[12]; CHECK(!host_get_clock_service(0, 1, &p) && p && !clock_get_time(p, t) && labs((long)t[0] - time(NULL)) < 2 && t[1] < 1000000000); CHECK(host_get_clock_service(0, 9, &p)); CHECK(!host_info(0, 1, facts, &n) && n == 12 && facts[0] > 0 && facts[3] && facts[11] | facts[10]); CHECK(task_for_pid(0, 1, &p) && !p);
  struct itimerval i; CHECK(!getitimer(ITIMER_REAL, &i) && !i.it_value.tv_sec); char text[] = "one two"; char a[8], b[8]; FILE *f = fmemopen(text, 7, "r"); CHECK(f && fscanf(f, "%7s %7s", a, b) == 2 && !strcmp(b, "two") && fgetc(f) == EOF); fclose(f);
  struct hostent *h = gethostbyname2("127.0.0.1", AF_INET); CHECK(h && h->h_length == 4 && !memcmp(h->h_addr_list[0], "\x7f\0\0\1", 4) && !h->h_addr_list[1] && !h->h_aliases[0]); h = gethostbyname2("::1", AF_INET6); CHECK(h && h->h_length == 16 && h->h_addr_list[0][15] == 1);
  pthread_t ask[8]; long wrong = 0; for (long i = 0; i < 8; i++) pthread_create(&ask[i], NULL, asks, (void *)(i + 1)); for (int i = 0; i < 8; i++) { void *r; pthread_join(ask[i], &r); wrong += (long)r; } CHECK(!wrong); // names asked for by several threads
  int s = socket(AF_INET, SOCK_STREAM, 0), c = socket(AF_INET, SOCK_STREAM, 0); struct sockaddr_in at = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; socklen_t z = sizeof at; CHECK(!bind(s, (void *)&at, z) && !listen(s, 1) && !getsockname(s, (void *)&at, &z));
  struct iovec v = {"hi", 2}; size_t sent = 0; Ends e = {0, NULL, 0, (void *)&at, z}; CHECK(!connectx(c, &e, 0, 0, &v, 1, &sent, NULL) && sent == 2); int d = accept(s, NULL, NULL); CHECK(read(d, a, 2) == 2 && a[0] == 'h'); close(d); close(c); close(s);
}

// What the machine of Java asks for.
extern int fegetenv(void *), fesetenv(const void *), fegetround(void), fesetround(int), host_statistics(unsigned, int, int *, unsigned *), host_statistics64(unsigned, int, int *, unsigned *), thread_info(unsigned, int, int *, unsigned *), proc_listpids(unsigned, unsigned, void *, int), proc_pidinfo(int, int, uint64_t, void *, int), mincore(const void *, size_t, char *);
extern int disconnectx(int, unsigned, unsigned), clonefile(const char *, const char *, unsigned), setattrlist(const char *, void *, void *, size_t, unsigned), pthread_attr_getdetachstate(const pthread_attr_t *, int *); extern ssize_t flistxattr(int, char *, size_t, int); extern int fremovexattr(int, const char *, int), fsetxattr(int, const char *, const void *, size_t, unsigned, int); extern unsigned mach_thread_self(void); extern void *getutxent(void);
static void java(void) {
  uint64_t env[2]; int first = fegetround(), other = 0x400; if (fesetround(other)) other = 0x400000, fesetround(other); fesetround(first); CHECK(!fegetenv(env) && !fesetround(other) && fegetround() == other && first != other); CHECK(!fesetenv(env) && fegetround() == first);
  int v[38]; unsigned n = 38; CHECK(!host_statistics64(0x203, 4, v, &n) && n == 38 && v[0] > 0 && v[3] > 0); n = 4; CHECK(!host_statistics(0x203, 3, v, &n) && n == 4 && v[0] + v[1] + v[2] > 0); n = 2; CHECK(host_statistics(0x203, 3, v, &n));
  n = 6; uint64_t id = 0; CHECK(!thread_info(mach_thread_self(), 4, v, &n) && (memcpy(&id, v, 8), id)); n = 10; CHECK(!thread_info(mach_thread_self(), 3, v, &n) && v[6] == 1);
  int me = 0; CHECK(proc_listpids(1, 0, &me, 4) == 4 && me == getpid());
  int all[4] = {0}; CHECK(proc_listallpids(NULL, 0) >= 1 && proc_listallpids(all, sizeof all) == 1 && all[0] == getpid());
  union { struct rusage_info_v2 r; uint8_t room[480]; } used; memset(&used, 0xee, sizeof used); CHECK(!proc_pid_rusage(getpid(), 0, (rusage_info_t *)&used) && used.r.ri_resident_size > 4096 && used.room[95] != 0xee && used.room[96] == 0xee);
  CHECK(!proc_pid_rusage(getpid(), 6, (rusage_info_t *)&used) && !used.room[463] && used.room[464] == 0xee); CHECK(proc_pid_rusage(1, 2, (rusage_info_t *)&used) == -1 && errno == ESRCH);
 uint64_t use[12]; CHECK(proc_pidinfo(me, 4, 0, use, sizeof use) == 96 && use[1] > 4096 && use[0] >= use[1]);
  int open_now = proc_pidinfo(me, 1, 0, NULL, 0) / 8, two[2]; CHECK(open_now >= 3 && !pipe(two) && proc_pidinfo(me, 1, 0, NULL, 0) / 8 == open_now + 2); close(two[0]); close(two[1]);
  size_t page = (size_t)getpagesize(); char *room, in[8]; memset(in, 77, sizeof in); CHECK(!posix_memalign((void **)&room, page, 2 * page)); room[0] = room[page] = 1; CHECK(!mincore(room, 2 * page, in) && in[0] & 1 && in[1] & 1 && in[2] == 77 && in[7] == 77); free(room);
  struct group *team = getgrgid(getgid()), copy, *same = NULL; char room2[200]; CHECK(team && *team->gr_name && !getgrgid_r(0, &copy, room2, sizeof room2, &same) && same == &copy && copy.gr_gid == 0 && getgrnam(copy.gr_name) && !getgrnam("nobody has this"));
  pthread_attr_t a; int how = 0; pthread_attr_init(&a); CHECK(!pthread_attr_getdetachstate(&a, &how) && how == PTHREAD_CREATE_JOINABLE && !pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED) && !pthread_attr_getdetachstate(&a, &how) && how == PTHREAD_CREATE_DETACHED);
  char path[80], names[64]; snprintf(path, sizeof path, "%s/java", folder); int fd = open(path, O_CREAT | O_RDWR, 0600); CHECK(fd >= 0 && clonefile(path, "x", 0) == -1 && errno == ENOTSUP);
  if (!fsetxattr(fd, "mark", "1", 1, 0, 0)) { CHECK(flistxattr(fd, names, sizeof names, 0) == 5 && !strcmp(names, "mark")); CHECK(!fremovexattr(fd, "mark", 0) && !flistxattr(fd, names, sizeof names, 0)); } else CHECK(errno == ENOTSUP);
  struct { unsigned short count, none; unsigned common, rest[4]; } want = {5, 0, 0x400, {0}}; struct timespec when = {1000000000, 0}; struct stat s; CHECK(!setattrlist(path, &want, &when, sizeof when, 0) && !fstat(fd, &s) && s.st_mtime == 1000000000); want.common = 1; CHECK(setattrlist(path, &want, &when, sizeof when, 0) == -1 && errno == ENOTSUP); close(fd);
  int u = socket(AF_INET, SOCK_DGRAM, 0); struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons(9), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}, peer; socklen_t z = sizeof peer; CHECK(!connect(u, (void *)&to, sizeof to) && !getpeername(u, (void *)&peer, &z) && !disconnectx(u, 0, 0)); z = sizeof peer; CHECK(getpeername(u, (void *)&peer, &z) == -1); close(u);
  CHECK(!getutxent());
}

extern int sysctl(int *, unsigned, void *, size_t *, void *, size_t), copyfile(const char *, const char *, void *, unsigned); extern char *basename_r(const char *, char *), *dirname_r(const char *, char *);
static bool named(const char *path, const char *folder_, const char *name) { static char a[1024], b[1024]; return dirname_r(path, a) && basename_r(path, b) && !strcmp(a, folder_) && !strcmp(b, name); }
static void files(void) {
  CHECK(named("/usr/lib/x", "/usr/lib", "x") && named("/usr//lib/", "/usr", "lib") && named("/", "/", "/") && named("x", ".", "x") && named("", ".", ".") && named("/x", "/", "x"));
  // Names by number: one with a number of its own, one without, one that does not exist.
  int number[8]; size_t most = sizeof number, room = 64; char value[64] = ""; int by_name[] = {0, 3}, cores = 0;
  CHECK(!sysctl(by_name, 2, number, &most, "kern.osrelease", 14) && most == 8 && !sysctl(number, 2, value, &room, NULL, 0) && strchr(value, '.')); most = sizeof number; room = sizeof cores;
  CHECK(!sysctl(by_name, 2, number, &most, "hw.physicalcpu", 14) && !sysctl(number, 2, &cores, &room, NULL, 0) && cores > 0); most = sizeof number;
  CHECK(sysctl(by_name, 2, number, &most, "kern.nothing", 12) == -1 && errno == ENOENT); FILE *version = popen("sw_vers -productVersion", "r"); CHECK(version && fgets(value, sizeof value, version) && atoi(value) >= 11 && !pclose(version));
  int ask[] = {8, 1}; size_t n = 0; char list[200]; CHECK(!sysctl(ask, 2, NULL, &n, NULL, 0) && n > 4 && n < sizeof list && !sysctl(ask, 2, list, &n, NULL, 0) && strlen(list) == n - 1 && strstr(list, "/usr/bin"));
  char a[80], b[80], got[8] = ""; snprintf(a, sizeof a, "%s/from", folder); snprintf(b, sizeof b, "%s/to", folder); FILE *f = fopen(a, "w"); fputs("text", f); fclose(f); chmod(a, 0640);
  struct stat s; CHECK(!copyfile(a, b, NULL, 15) && !stat(b, &s) && s.st_size == 4 && (s.st_mode & 0777) == 0640); CHECK(copyfile(a, b, NULL, 8 | 1 << 17) == -1 && errno == EEXIST);
  // A copy with a report: as a clone if possible, with the time of the file.
  extern void *copyfile_state_alloc(void); extern int copyfile_state_free(void *), copyfile_state_get(void *, unsigned, void *); void *state = copyfile_state_alloc(); off_t bytes = 0; bool cloned = true;
  struct timeval old[2] = {{1000000000, 0}, {1200000000, 0}}; utimes(a, old); unlink(b); CHECK(!copyfile(a, b, state, 1 << 24) && !stat(b, &s) && s.st_size == 4 && s.st_mtimespec.tv_sec == 1200000000);
  CHECK(!copyfile_state_get(state, 8, &bytes) && bytes == 4 && !copyfile_state_get(state, 10, &cloned) && !cloned && copyfile_state_get(state, 99, &bytes) == -1 && errno == EINVAL); copyfile_state_free(state);
  CHECK(!copyfile(a, a, NULL, 8) && !stat(a, &s) && s.st_size == 4); CHECK(!copyfile(a, b, NULL, 8 | 1 << 20 | 1 << 21) && access(a, F_OK) && (f = fopen(b, "r")) && fread(got, 1, 8, f) == 4 && !strcmp(got, "text")); if (f) fclose(f);
  struct dirent **all; int count = scandir(folder, &all, NULL, alphasort), seen = 0, sorted = 1; for (int i = 0; i < count; i++) { seen += !strcmp(all[i]->d_name, "to") || !strcmp(all[i]->d_name, "."); sorted &= !i || strcoll(all[i - 1]->d_name, all[i]->d_name) <= 0; free(all[i]); } CHECK(count > 2 && seen == 2 && sorted); free(all);
}

/* Expressions of the C library, whose structures and flags differ between the systems. */
static void expressions(void) {
  regex_t r; regmatch_t m[3];
  CHECK(sizeof r == 32 && sizeof m[0] == 16);
  CHECK(!regcomp(&r, "([a-z]+)([0-9]+)", REG_EXTENDED | REG_ICASE) && r.re_nsub == 2);
  CHECK(!regexec(&r, "--Ab12", 3, m, 0) && m[0].rm_so == 2 && m[0].rm_eo == 6 && m[2].rm_so == 4);
  m[0].rm_so = 1; m[0].rm_eo = 5; CHECK(!regexec(&r, "x1Ab123", 3, m, REG_STARTEND) && m[0].rm_so == 2 && m[0].rm_eo == 5);
  CHECK(regexec(&r, "none", 3, m, 0) == REG_NOMATCH); regfree(&r);
  CHECK(!regcomp(&r, "a.c", REG_LITERAL) && !regexec(&r, "xa.c", 1, m, 0) && regexec(&r, "abc", 1, m, 0) == REG_NOMATCH); regfree(&r);
  CHECK(!regcomp(&r, "^b$", REG_NEWLINE) && !regexec(&r, "a\nb\nc", 1, m, 0) && m[0].rm_so == 2); regfree(&r);
  CHECK(regcomp(&r, "(", REG_EXTENDED) == REG_EPAREN);
}

#include <complex.h>
#include <math.h>
static int near(double complex a, double complex b) { return cabs(a - b) < 1e-12 * (1 + cabs(b)); }
static void numbers(void) {
  const double complex z = 1.5 - 0.75 * I;
  // Known values in all four quarters, and the functions of which they are the inverse.
  int right = 0; for (int i = 0; i < 4; i++) { const double complex q = (i & 1 ? -1 : 1) * 0.6 + (i & 2 ? -1 : 1) * 0.35 * I; right += near(csin(casin(q)), q) && near(ccos(cacos(q)), q) && near(ctan(catan(q)), q) && near(csinh(casinh(q)), q) && near(ccosh(cacosh(q)), q) && near(ctanh(catanh(q)), q); }
  CHECK(right == 4 && near(cacos(2 + 0 * I), 0 - 1.3169578969248166 * I) && near(casin(1 + I), 0.66623943249251526 + 1.0612750619050357 * I) && near(catanh(2 + I), 0.40235947810852507 + 1.3389725222944935 * I));
  CHECK(cabsf(casinf(0.5f) - 0.5235988f) < 1e-6f);
  CHECK(near(csqrt(z) * csqrt(z), z) && near(csqrt(-4), 2 * I) && near(clog(cexp(z)), z) && near(cpow(z, 2), z * z));
  CHECK(near(ccos(z) * ccos(z) + csin(z) * csin(z), 1) && near(ctan(z) * ccos(z), csin(z)) && near(ctanh(z) * ccosh(z), csinh(z)) && near(cexp(3.14159265358979323846 * I), -1));
  volatile float complex top = 3 + 4 * I, low = 1 - 2 * I; volatile double complex huge = 1e300 + 1e300 * I, zero = 0;
  const float complex quotient = top / low; CHECK(cabsf(quotient - (-1 + 2 * I)) < 1e-6);
  CHECK(near(huge / huge, 1) && isinf(creal(huge / zero)) && creal((double complex)top / (INFINITY + 0 * I)) == 0);
  CHECK(fabsl(log1pl(1e-12L) - (1e-12L - 0.5e-24L)) < 1e-30L && llroundl(-2.5L) == -3 && nexttowardf(1, 2) == 1 + 0x1p-23f && nexttowardf(0, -1) < 0 && fabsf(erfcf(0.5f) - 0.4795001f) < 1e-6f);
  CHECK(cabsf(3 - 4 * I) == 5 && fabs(cargf(-1 + 0 * I) - 3.1415927) < 1e-6 && cabsf(cexpf(z) * cexpf(-z) - 1) < 1e-5 && cabs(cexp(710 + I)) > 1e308);
}
// A new name only if nothing has it yet, as Qt renames files.
static void renaming(void) {
  extern int renamex_np(const char *, const char *, unsigned); char a[80], b[80]; snprintf(a, sizeof a, "%s/one", folder); snprintf(b, sizeof b, "%s/two", folder);
  close(open(a, O_CREAT | O_RDWR, 0600)); close(open(b, O_CREAT | O_RDWR, 0600));
  CHECK(renamex_np(a, b, 4) == -1 && errno == EEXIST && !access(a, F_OK)); CHECK(!unlink(b) && !renamex_np(a, b, 4) && access(a, F_OK) && !access(b, F_OK));
}
// Room for what may never be used, as the Haskell runtime asks for.
#include <sys/mman.h>
extern int __ulock_wait2(unsigned operation, void *address, unsigned long long value, unsigned long long nanoseconds, unsigned long long second);
static void large(void) {
  const size_t size = (size_t)1 << 40; char *p = mmap((void *)0x4200000000, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
  CHECK(p != MAP_FAILED); if (p == MAP_FAILED) return;
  p[size / 2] = 1; CHECK(p[size / 2] == 1 && p[size - 1] == 0 && !munmap(p, size));
  unsigned word = 1; CHECK(__ulock_wait2(1, &word, 2, 0, 0) == 0 && __ulock_wait2(1, &word, 1, 2000000, 0) == -1 && errno == ETIMEDOUT);
}

/* Unnamed arguments of the functions for wide text. */
static void wide(void) {
    int number = 0; float part = 0; wchar_t word[16] = {0}, all[64];
    CHECK(swscanf(L"17 2.5 track", L"%d %f %15ls", &number, &part, word) == 3 && number == 17 && part == 2.5f && word[0] == 't' && word[4] == 'k' && !word[5]);
    CHECK(swprintf(all, 64, L"%d %ls %.1f", 4, word, 1.5) == 11 && all[2] == 't' && all[10] == '5');
}

// What macOS says of ports and of connections that do not exist, unlike Linux.
static int stream_at(in_addr_t ip, in_port_t port, int share) {
  struct sockaddr_in a = {.sin_len = sizeof a, .sin_family = AF_INET, .sin_port = port, .sin_addr.s_addr = htonl(ip)};
  int fd = socket(AF_INET, SOCK_STREAM, 0);
  if (share) CHECK(!setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &share, sizeof share));
  if (bind(fd, (struct sockaddr *)&a, sizeof a)) { int e = errno; close(fd); errno = e; return -1; }
  return fd;
}
static void ports(void) {
  struct sockaddr_in a; socklen_t size = sizeof a;
  int all = stream_at(INADDR_ANY, 0, 0); CHECK(all >= 0 && !getsockname(all, (struct sockaddr *)&a, &size));
  CHECK(stream_at(INADDR_LOOPBACK, a.sin_port, 0) == -1 && errno == EADDRINUSE);
  CHECK(stream_at(INADDR_ANY, a.sin_port, 1) == -1 && errno == EADDRINUSE);
  int one = stream_at(INADDR_LOOPBACK, a.sin_port, 1); CHECK(one >= 0 && !listen(one, 4)); close(all);
  int fd = socket(AF_INET, SOCK_STREAM, 0); struct pollfd wait[] = {{fd, POLLIN | POLLOUT, 0}, {one, POLLIN, 0}};
  struct timeval from, to; gettimeofday(&from, NULL); CHECK(poll(wait, 1, 60) == 0 && !wait[0].revents); gettimeofday(&to, NULL);
  long took = (to.tv_sec - from.tv_sec) * 1000 + (to.tv_usec - from.tv_usec) / 1000; CHECK(took >= 55 && took < 1000);
  a.sin_addr.s_addr = htonl(INADDR_LOOPBACK); CHECK(!connect(fd, (struct sockaddr *)&a, sizeof a));
  CHECK(poll(wait, 2, 2000) >= 1 && wait[0].revents == POLLOUT); CHECK(poll(wait + 1, 1, 2000) == 1 && wait[1].revents == POLLIN);
  int peer = accept(one, NULL, NULL); CHECK(peer >= 0); close(peer); wait[0].events = POLLIN; CHECK(poll(wait, 1, 2000) == 1 && wait[0].revents & POLLIN);
  close(fd); close(one); fd = socket(AF_INET, SOCK_STREAM, 0); CHECK(connect(fd, (struct sockaddr *)&a, sizeof a) == -1 && errno == ECONNREFUSED);
  close(fd);
}

// Programs for Apple processors read the time without a call.
static void counters(void) {
#ifdef __aarch64__
  uint64_t rate, a, b, c;
  __asm__("mrs %0, cntfrq_el0\n isb\n mrs %1, cntvct_el0" : "=r"(rate), "=r"(a));
  usleep(20000);
  __asm__("mrs %0, cntvct_el0\n mrs %1, S3_3_C14_C0_6" : "=r"(b), "=r"(c));
  CHECK(b > a && c >= b && (b - a) * 1000 / rate >= 20 && (b - a) * 1000 / rate < 5000);
#endif
}
// Go asks for the place of the error number once and then only reads it.
static void *error_number(void *unused) {
  int *place = __error(); char byte; struct stat st;
  CHECK(open("/no/such/file", O_RDONLY) == -1 && *place == ENOENT);
  CHECK(close(-1) == -1 && *place == EBADF); CHECK(stat("/no/such/file", &st) == -1 && *place == ENOENT);
  CHECK(read(-1, &byte, 1) == -1 && *place == EBADF);
  int p[2]; CHECK(!pipe(p)); fcntl(p[0], F_SETFL, O_NONBLOCK); CHECK(read(p[0], &byte, 1) == -1 && *place == EAGAIN && errno == EAGAIN);
  close(p[0]); close(p[1]); errno = 0; CHECK(!*place && __error() == place); return NULL;
}
static void error_numbers(void) { pthread_t t; error_number(NULL); pthread_create(&t, NULL, error_number, NULL); pthread_join(t, NULL); }
// Terminal emulators make both sides of a terminal in one call.
static void terminals(void) {
  extern char *ptsname(int);
  int one = -1, other = -1; char name[128] = "", byte = 0;
  CHECK(!openpty(&one, &other, name, NULL, NULL) && isatty(other) && !strcmp(name, ptsname(one)));
  CHECK(write(other, "x", 1) == 1 && read(one, &byte, 1) == 1 && byte == 'x');
  close(other); CHECK(read(one, &byte, 1) == 0); // the end, not an error
  close(one);
}
// Chromium asks for the state of the system's own rules and takes a refusal for an answer.
static void rules(void) {
  extern int __sandbox_ms(const char *, int, void *);
  errno = 0; CHECK(__sandbox_ms("AMFI", 0x60, NULL) == -1 && errno == ENOSYS);
}

int main(void) {
  counters(); error_numbers(); terminals(); rules();
  CHECK(mkdtemp(folder)); streams(); walk(); patterns(); others(); ciphers(); machine(); java(); files(); expressions(); numbers(); large(); renaming(); wide(); ports();
  char command[64]; snprintf(command, sizeof command, "%s", folder); char *roots[] = {command, NULL}; FTS *t = fts_open(roots, FTS_PHYSICAL, NULL); FTSENT *e;
  while ((e = fts_read(t))) if (e->fts_info != FTS_D) remove(e->fts_path);
  fts_close(t); CHECK(access(folder, F_OK));
  for (const char *s = "more: written by putc\n"; *s; s++) own_putc(*s, stdout);
  printf("more: %d checks, %d failures\n", checks, failures);
  return failures != 0;
}
