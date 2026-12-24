// Copying files by their names, and taking names apart. Written in terms of
// other functions of libSystem.
#include <copyfile.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int copy_link(const char *from, const char *to) {
  char text[PATH_MAX];
  ssize_t n = readlink(from, text, sizeof text - 1);
  if (n < 0) return -1;
  text[n] = 0;
  return symlink(text, to);
}

// The parts of a copy that fcopyfile knows. Folders are not walked through.
int copyfile(const char *from, const char *to, copyfile_state_t state, copyfile_flags_t flags) {
  if (!from || !to || flags & COPYFILE_RECURSIVE) { errno = from && to ? ENOTSUP : EINVAL; return -1; }
  if (flags & COPYFILE_CHECK) return 0; // neither access lists nor attributes to copy
  if (flags & COPYFILE_CLONE_FORCE) { errno = ENOTSUP; return -1; }
  if (flags & COPYFILE_CLONE) flags |= COPYFILE_ALL | COPYFILE_EXCL | COPYFILE_NOFOLLOW_SRC;
  struct stat s, there;
  if (flags & COPYFILE_NOFOLLOW_SRC ? lstat(from, &s) : stat(from, &s)) return -1;
  if (!stat(to, &there) && there.st_dev == s.st_dev && there.st_ino == s.st_ino) return 0;
  if (flags & COPYFILE_UNLINK && unlink(to) && errno != ENOENT) return -1;
  int r = -1;
  if (S_ISLNK(s.st_mode)) r = copy_link(from, to);
  else if (S_ISDIR(s.st_mode)) r = mkdir(to, s.st_mode & 07777) && (errno != EEXIST || flags & COPYFILE_EXCL) ? -1 : 0;
  else {
    int in = open(from, O_RDONLY | O_CLOEXEC);
    if (in < 0) return -1;
    int how = O_WRONLY | O_CREAT | O_CLOEXEC | (flags & COPYFILE_DATA ? O_TRUNC : 0) | (flags & COPYFILE_EXCL ? O_EXCL : 0) | (flags & COPYFILE_NOFOLLOW_DST ? O_NOFOLLOW : 0);
    int out = open(to, how, (s.st_mode & 0777) | S_IWUSR);
    if (out >= 0) {
      r = fcopyfile(in, out, state, flags);
      if (close(out)) r = -1;
    }
    int why = errno;
    close(in);
    errno = why;
  }
  if (!r && flags & COPYFILE_MOVE) r = S_ISDIR(s.st_mode) ? rmdir(from) : unlink(from);
  return r;
}

int exchangedata(const char *a, const char *b, unsigned options) { errno = ENOTSUP; return -1; }
int64_t strtoq(const char *s, char **end, int base) { return strtoll(s, end, base); }
uint64_t strtouq(const char *s, char **end, int base) { return strtoull(s, end, base); }

static char *keep(const char *at, size_t n, char *to) {
  if (n >= PATH_MAX) { errno = ENAMETOOLONG; return NULL; }
  memmove(to, at, n);
  to[n] = 0;
  return to;
}
char *basename_r(const char *path, char *to) {
  if (!path || !*path) return keep(".", 1, to);
  const char *end = path + strlen(path);
  while (end > path + 1 && end[-1] == '/') end--;
  const char *at = end;
  while (at > path && at[-1] != '/') at--;
  if (at == end) at--; // only slashes
  return keep(at, (size_t)(end - at), to);
}
char *dirname_r(const char *path, char *to) {
  if (!path || !*path) return keep(".", 1, to);
  const char *end = path + strlen(path);
  while (end > path && end[-1] == '/') end--;
  while (end > path && end[-1] != '/') end--;
  if (end == path) return keep(*path == '/' ? "/" : ".", 1, to);
  while (end > path + 1 && end[-1] == '/') end--;
  return keep(path, (size_t)(end - path), to);
}

// The host has entries of another layout, so the list is made here.
int alphasort(const struct dirent **a, const struct dirent **b) { return strcoll((*a)->d_name, (*b)->d_name); }
int scandir(const char *path, struct dirent ***to, int (*wanted)(const struct dirent *), int (*order)(const struct dirent **, const struct dirent **)) {
  DIR *d = opendir(path);
  if (!d) return -1;
  struct dirent **list = NULL, *e;
  size_t n = 0, room = 0;
  while ((e = readdir(d))) {
    if (wanted && !wanted(e)) continue;
    size_t size = offsetof(struct dirent, d_name) + strlen(e->d_name) + 1;
    if (n == room) {
      void *more = realloc(list, (room = room ? 2 * room : 32) * sizeof *list);
      if (!more) goto failed;
      list = more;
    }
    if (!(list[n] = malloc((size + 7) & ~(size_t)7))) goto failed;
    memcpy(list[n++], e, size);
  }
  closedir(d);
  if (order && n) qsort(list, n, sizeof *list, (int (*)(const void *, const void *))order);
  if (!list && !(list = malloc(sizeof *list))) return -1;
  *to = list;
  return (int)n;
failed:
  while (n) free(list[--n]);
  free(list);
  closedir(d);
  errno = ENOMEM;
  return -1;
}

int settimeofday(const struct timeval *t, const struct timezone *z) { errno = EPERM; return -1; } // only root may
