// Files of the user that the app may read, seen from code that wants a path.
// An empty file stands for each of them in the storage of the app. Its size is
// told here, and opening it asks anyOS for the real one.
#include "library.h"
#include "shared.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <mutex>
#include <string>
#include <unordered_map>

#define EXPORT extern "C" __attribute__((visibility("default")))

namespace {
constexpr char FOLDER[] = "/data/media/0/anyOS/";
std::mutex &lock = *new std::mutex;
auto &sizes = *new std::unordered_map<std::string, int64_t>;
JavaVM *vm;
jclass gallery;
jmethodID opens;

int status(const char *path, struct stat *out, int flags) {
  int r = syscall(__NR_newfstatat, AT_FDCWD, path, out, flags);
  if (r == 0 && axe_of_user(path) && S_ISREG(out->st_mode)) {
    std::lock_guard g(lock);
    if (auto f = sizes.find(path); f != sizes.end()) {
      out->st_size = f->second;
      out->st_blocks = (f->second + 511) / 512;
    }
  }
  if (r == 0 && !axe_shared_status(path, out)) return -1;
  return r;
}
bool shown(const char *path) {
  if (!axe_of_user(path)) return false;
  std::lock_guard g(lock);
  return sizes.count(path);
}
void show(JNIEnv *e, jclass, jstring path, jlong size) {
  const char *p = e->GetStringUTFChars(path, nullptr);
  std::lock_guard g(lock);
  if (size < 0) sizes.erase(p);
  else sizes[p] = size;
  e->ReleaseStringUTFChars(path, p);
}
}  // namespace

bool axe_of_user(const char *path) { return path && !strncmp(path, FOLDER, sizeof FOLDER - 1); }

int axe_open_of_user(const char *path, int flags) {
  if (!shown(path)) return -2;
  JNIEnv *e;
  if ((flags & O_ACCMODE) != O_RDONLY || !vm || vm->AttachCurrentThreadAsDaemon(&e, nullptr) || e->ExceptionCheck()) {
    errno = EACCES;
    return -1;
  }
  jstring name = e->NewStringUTF(path);
  int fd = name ? e->CallStaticIntMethod(gallery, opens, name) : -1;
  if (e->ExceptionCheck()) e->ExceptionClear(), fd = -1;
  if (name) e->DeleteLocalRef(name);
  if (fd < 0) errno = EACCES;
  else if (flags & O_CLOEXEC) fcntl(fd, F_SETFD, FD_CLOEXEC);
  return fd;
}

void axe_library(JNIEnv *e) {
  jclass c = e->FindClass("org/anyos/axe/Gallery");
  JNINativeMethod m = {"show", "(Ljava/lang/String;J)V", (void *)show};
  if (!c || e->RegisterNatives(c, &m, 1)) return e->ExceptionClear();
  gallery = (jclass)e->NewGlobalRef(c);
  opens = e->GetStaticMethodID(c, "open", "(Ljava/lang/String;)I");
  e->GetJavaVM(&vm);
  if (getenv("AXE_FILES_FD")) axe_shared_start();
}

EXPORT int stat(const char *path, struct stat *out) { return status(path, out, 0); }
EXPORT int lstat(const char *path, struct stat *out) { return status(path, out, AT_SYMLINK_NOFOLLOW); }
EXPORT int stat64(const char *path, struct stat64 *out) { return status(path, (struct stat *)out, 0); }
EXPORT int lstat64(const char *path, struct stat64 *out) { return status(path, (struct stat *)out, AT_SYMLINK_NOFOLLOW); }
EXPORT int access(const char *path, int mode) {
  if ((mode & W_OK) && axe_of_user(path)) return errno = EACCES, -1;
  if (int r = syscall(__NR_faccessat, AT_FDCWD, path, mode)) return r;
  // The user may have removed the real one.
  struct stat s;
  return status(path, &s, 0);
}
EXPORT int open(const char *, int, ...);
EXPORT int open64(const char *path, int flags, ...) {
  va_list a;
  va_start(a, flags);
  const mode_t mode = flags & (O_CREAT | O_TMPFILE) ? va_arg(a, int) : 0;
  va_end(a);
  return open(path, flags, mode);
}
EXPORT FILE *fopen(const char *path, const char *mode) {
  static const auto next = (FILE * (*)(const char *, const char *)) dlsym(RTLD_NEXT, "fopen");
  if (axe_of_user(path) && mode && mode[0] == 'r' && !strchr(mode, '+')) {
    int fd = axe_open_of_user(path, O_RDONLY | (strchr(mode, 'e') ? O_CLOEXEC : 0));
    if (fd != -2) return fd < 0 ? nullptr : fdopen(fd, mode);
  }
  if (path && mode) {
    int flags = strchr(mode, '+') ? O_RDWR : mode[0] == 'r' ? O_RDONLY : O_WRONLY;
    flags |= mode[0] == 'w' ? O_CREAT | O_TRUNC : mode[0] == 'a' ? O_CREAT | O_APPEND : 0;
    flags |= (strchr(mode, 'x') ? O_EXCL : 0) | (strchr(mode, 'e') ? O_CLOEXEC : 0);
    if (int fd = axe_shared_open(path, flags); fd != -2) return fd < 0 ? nullptr : fdopen(fd, mode);
  }
  return next(path, mode);
}
EXPORT FILE *fopen64(const char *path, const char *mode) { return fopen(path, mode); }

// Only an empty file would go. The app shall learn that the one of the user
// stays. The kernel is called directly: the C library could come back here.
EXPORT int unlink(const char *path) {
  if (int r = axe_shared_unlink(path); r != -2) return r;
  if (shown(path)) return errno = EACCES, -1;
  return syscall(__NR_unlinkat, AT_FDCWD, path, 0);
}
EXPORT int remove(const char *path) {
  const int r = unlink(path);
  return r && errno == EISDIR ? syscall(__NR_unlinkat, AT_FDCWD, path, AT_REMOVEDIR) : r;
}
EXPORT int rename(const char *from, const char *to) {
  if (shown(from) || shown(to)) return errno = EACCES, -1;
  if (int r = axe_shared_rename(from, to); r != -2) return r;
  return syscall(__NR_renameat2, AT_FDCWD, from, AT_FDCWD, to, 0);
}

EXPORT int truncate(const char *path, off_t size) {
  if (int fd = axe_shared_open(path, O_WRONLY | O_CLOEXEC); fd != -2) {
    const int r = fd < 0 ? -1 : ftruncate(fd, size), e = errno;
    if (fd >= 0) close(fd);
    return errno = e, r;
  }
  return syscall(__NR_truncate, path, size);
}
EXPORT int truncate64(const char *path, off64_t size) { return truncate(path, size); }
EXPORT int utimensat(int dir, const char *path, const timespec times[2], int flags) {
  if (int fd = path ? axe_shared_open(path, O_WRONLY | O_CLOEXEC) : -2; fd != -2) {
    const int r = fd < 0 ? -1 : futimens(fd, times), e = errno;
    if (fd >= 0) close(fd);
    return errno = e, r;
  }
  return syscall(__NR_utimensat, dir, path, times, flags);
}

// Calls that name a folder as well. Only complete paths matter here.
static bool complete(int dir, const char *path) { return path && (*path == '/' || dir == AT_FDCWD); }
EXPORT int openat(int dir, const char *path, int flags, ...) {
  va_list a;
  va_start(a, flags);
  const mode_t mode = flags & (O_CREAT | O_TMPFILE) ? va_arg(a, int) : 0;
  va_end(a);
  return complete(dir, path) ? open(path, flags, mode) : syscall(__NR_openat, dir, path, flags, mode);
}
EXPORT int openat64(int dir, const char *path, int flags, ...) {
  va_list a;
  va_start(a, flags);
  const mode_t mode = flags & (O_CREAT | O_TMPFILE) ? va_arg(a, int) : 0;
  va_end(a);
  return openat(dir, path, flags, mode);
}
EXPORT int fstatat(int dir, const char *path, struct stat *out, int flags) {
  return complete(dir, path) ? status(path, out, flags) : syscall(__NR_newfstatat, dir, path, out, flags);
}
EXPORT int fstatat64(int dir, const char *path, struct stat64 *out, int flags) { return fstatat(dir, path, (struct stat *)out, flags); }
EXPORT int faccessat(int dir, const char *path, int mode, int) {
  return complete(dir, path) ? access(path, mode) : syscall(__NR_faccessat, dir, path, mode);
}
EXPORT int unlinkat(int dir, const char *path, int flags) {
  return complete(dir, path) && !(flags & AT_REMOVEDIR) ? unlink(path) : syscall(__NR_unlinkat, dir, path, flags);
}
EXPORT int renameat(int dir, const char *from, int other, const char *to) {
  return complete(dir, from) && complete(other, to) ? rename(from, to) : syscall(__NR_renameat2, dir, from, other, to, 0);
}
