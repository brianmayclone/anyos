/* Checks the files of the run before, then writes, renames and deletes until the computer is cut off. */
#define _GNU_SOURCE
#include <dirent.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#define DIRS 4
#define SLOTS 24
static unsigned char want[300000], have[300000];
struct head { unsigned magic, slot, gen, size; };
static unsigned next(unsigned *s) { *s ^= *s << 13; *s ^= *s >> 17; *s ^= *s << 5; return *s; }
static void make(unsigned slot, unsigned gen, unsigned size) {
  unsigned s = slot * 7919 + gen * 104729 + 1;
  for (unsigned i = 0; i + 4 <= sizeof want; i += 4) { unsigned v = next(&s); memcpy(want + i, &v, 4); }
  struct head h = { 0xc4a54, slot, gen, size }; memcpy(want, &h, sizeof h);
}
static unsigned check(void) {
  unsigned most = 0; int files = 0, shorter = 0, empty = 0, bad = 0, temporary = 0; char p[300];
  for (int d = 0; d < DIRS; d++) {
    snprintf(p, sizeof p, "/data/d%d", d); DIR *dir = opendir(p); if (!dir) continue;
    for (struct dirent *e; (e = readdir(dir));) {
      if (e->d_name[0] == '.') continue;
      snprintf(p, sizeof p, "/data/d%d/%s", d, e->d_name);
      int f = open(p, O_RDONLY); struct stat st; if (f < 0 || fstat(f, &st)) { printf("CRASH BAD open %s\n", p); bad++; continue; }
      long n = 0, r; while (n < (long)sizeof have && (r = read(f, have + n, sizeof have - n)) > 0) n += r;
      close(f); files++; int tmp = strstr(e->d_name, ".tmp") != 0; temporary += tmp;
      if (n != st.st_size) { printf("CRASH BAD size %s %ld of %ld\n", p, n, (long)st.st_size); bad++; continue; }
      if (n < 16) { empty++; if (!tmp) printf("CRASH EMPTY %s %ld\n", p, n); continue; }
      struct head h; memcpy(&h, have, sizeof h);
      if (h.magic != 0xc4a54 || h.slot >= DIRS * SLOTS || h.size > sizeof want || n > h.size) { printf("CRASH BAD content %s magic %x\n", p, h.magic); bad++; continue; }
      make(h.slot, h.gen, h.size);
      if (memcmp(have, want, n)) { long i = 0; while (have[i] == want[i]) i++; printf("CRASH BAD content %s gen %u at %ld of %ld\n", p, h.gen, i, n); bad++; continue; }
      if (n < h.size) { shorter++; if (!tmp) printf("CRASH SHORT %s %ld of %u\n", p, n, h.size); }
      if (!tmp) printf("CRASH HAVE %u %u\n", h.slot, h.gen);
      if (h.gen > most) most = h.gen;
    }
    closedir(dir);
  }
  printf("CRASH checked files %d temporary %d short %d empty %d bad %d newest %u\n", files, temporary, shorter, empty, bad, most); fflush(stdout);
  return most;
}
int main(void) {
  char a[100], b[100]; unsigned gen = check() + 1, s = gen * 31 + 7, list[8][2];
  mkdir("/data", 0755); for (int d = 0; d < DIRS; d++) { snprintf(a, sizeof a, "/data/d%d", d); mkdir(a, 0755); }
  for (unsigned n = 0;; n++, gen++) {
    unsigned slot = next(&s) % (DIRS * SLOTS), size = 16 + next(&s) % (next(&s) % 4 ? 20000 : 280000);
    snprintf(a, sizeof a, "/data/d%u/f%u.tmp", slot % DIRS, slot); snprintf(b, sizeof b, "/data/d%u/f%u", slot % DIRS, slot);
    make(slot, gen, size); int f = open(a, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (f < 0) { printf("CRASH BAD create %s\n", a); return 1; }
    for (unsigned at = 0; at < size;) { unsigned k = 1 + next(&s) % 40000; if (k > size - at) k = size - at; if (write(f, want + at, k) != (long)k) { printf("CRASH BAD write\n"); return 1; } at += k; }
    if (n % 3 == 0) fsync(f);
    close(f); if (rename(a, b)) { printf("CRASH BAD rename\n"); return 1; }
    list[n % 8][0] = slot; list[n % 8][1] = gen;
    if (n % 8 == 7) { sync(); for (int i = 0; i < 8; i++) printf("CRASH ACK %u %u\n", list[i][0], list[i][1]); fflush(stdout); }
    if (n % 5 == 4) { snprintf(a, sizeof a, "/data/d0/gone%u.tmp", n); f = open(a, O_WRONLY | O_CREAT, 0644); make(0, gen, 60000); if (write(f, want, 60000)) {} close(f); unlink(a); }
  }
}
