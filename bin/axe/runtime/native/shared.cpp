// Files that the app puts into Pictures, Download and the like are in the real
// folders of the user. The app cannot reach those. In its own storage there is
// an empty file for each, so that folders look right to every program. What the
// app does with such a file is sent to src/own.rs, which owns the real one.
//
// A file that is not empty is one that only the app has, as before.
#include "shared.h"
#include "protocol.h"
#include "stream.h"

#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <unistd.h>

#include <atomic>
#include <mutex>
#include <vector>

namespace {
constexpr char STORAGE[] = "/data/media/";
enum { OPEN = 1, RENAME = 2, REMOVE = 3, LIST = 4 };
enum { WRITE = 1, APPEND = 2, CREATE = 4, TRUNCATE = 8, EXCLUSIVE = 16 };
enum { TREE = 1 };

std::mutex &lock = *new std::mutex;
std::atomic<int> channel = -1;

struct Answer { int error = EIO, file = -1; std::string text; };

bool whole(int fd, void *to, size_t size, int *file) {
  for (size_t n = 0; n < size;) {
    iovec io = {(char *)to + n, size - n};
    alignas(cmsghdr) char control[CMSG_SPACE(sizeof(int))] = {};
    msghdr m = {};
    m.msg_iov = &io;
    m.msg_iovlen = 1;
    m.msg_control = control;
    m.msg_controllen = sizeof control;
    const ssize_t r = recvmsg(fd, &m, MSG_CMSG_CLOEXEC);
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return false;
    for (cmsghdr *c = CMSG_FIRSTHDR(&m); c; c = CMSG_NXTHDR(&m, c)) {
      if (c->cmsg_level != SOL_SOCKET || c->cmsg_type != SCM_RIGHTS || c->cmsg_len < CMSG_LEN(sizeof(int))) continue;
      int got;
      memcpy(&got, CMSG_DATA(c), sizeof got);
      if (file && *file < 0) *file = got;
      else close(got);
    }
    n += r;
  }
  return true;
}

Answer ask(uint32_t operation, uint32_t flags, const std::string &one, const std::string &two = "") {
  const uint32_t head[] = {operation, flags, (uint32_t)one.size(), (uint32_t)two.size()};
  std::string out((const char *)head, sizeof head);
  out += one + two;
  Answer a;
  std::lock_guard g(lock);
  const int fd = channel;
  for (size_t n = 0; n < out.size();) {
    const ssize_t r = send(fd, out.data() + n, out.size() - n, MSG_NOSIGNAL);
    if (r < 0 && errno == EINTR) continue;
    if (r <= 0) return a;
    n += r;
  }
  int32_t back[2];
  if (!whole(fd, back, sizeof back, &a.file)) return a;
  a.text.resize((uint32_t)back[1]);
  if (!whole(fd, a.text.data(), a.text.size(), nullptr)) return a;
  a.error = -back[0];
  return a;
}

// "0/Pictures/a.jpg" for the file at this path, whatever it is called there.
// Empty if it is not below one of the folders of the user.
std::string name_of(const char *path) {
  if (channel < 0 || !path || *path != '/') return {};
  static constexpr const char *ROOTS[] = {"/data/media/0/", "/sdcard/", "/storage/emulated/0/", "/storage/self/primary/"};
  static constexpr const char *FOLDERS[] = {"DCIM/", "Documents/", "Download/", "Movies/", "Music/", "Pictures/"};
  // Most paths of a program are elsewhere, so look at the start first.
  if (strncmp(path, "/data/media", 11) && strncmp(path, "/s", 2) && !strstr(path, "//") && !strstr(path, "/.")) return {};
  std::string clean;
  for (const char *p = path; *p;) {
    while (*p == '/') p++;
    const char *end = strchrnul(p, '/');
    const std::string part(p, end);
    p = end;
    if (part.empty() || part == ".") continue;
    if (part == "..") clean.erase(clean.empty() ? 0 : clean.rfind('/'));
    else clean += "/" + part;
  }
  for (const char *root : ROOTS) {
    if (clean.compare(0, strlen(root), root)) continue;
    const std::string rest = clean.substr(strlen(root));
    for (const char *folder : FOLDERS) if (!rest.compare(0, strlen(folder), folder)) return "0/" + rest;
    return {};
  }
  // Downloads from before they went into the folder of the user
  if (!clean.compare(0, 22, "/data/media/downloads/")) return clean.substr(sizeof STORAGE - 1);
  return {};
}

int look(const char *path, struct stat *s) { return syscall(__NR_newfstatat, AT_FDCWD, path, s, AT_SYMLINK_NOFOLLOW); }
int drop(const char *path) { return syscall(__NR_unlinkat, AT_FDCWD, path, 0); }
int move(const char *from, const char *to) { return syscall(__NR_renameat2, AT_FDCWD, from, AT_FDCWD, to, 0); }
// An empty file that may stand for a real one.
bool stands_in(const struct stat &s) { return S_ISREG(s.st_mode) && !s.st_size; }
bool make(const char *path) {
  const int fd = syscall(__NR_openat, AT_FDCWD, path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
  if (fd >= 0) close(fd);
  return fd >= 0;
}
int fail(int error) { errno = error; return -1; }

bool copy(int from, int to) {
  std::vector<char> part(1 << 17);
  for (;;) {
    ssize_t n = read(from, part.data(), part.size());
    if (n < 0 && errno == EINTR) continue;
    if (n <= 0) return !n;
    for (ssize_t done = 0; done < n;) {
      const ssize_t w = write(to, part.data() + done, n - done);
      if (w < 0 && errno == EINTR) continue;
      if (w <= 0) return false;
      done += w;
    }
  }
}
// The time of the last change moves along.
bool copy_file(int from, int to) {
  struct stat s;
  if (from < 0 || to < 0 || fstat(from, &s) || !copy(from, to)) return false;
  const timespec times[] = {s.st_atim, s.st_mtim};
  futimens(to, times);
  return true;
}
// Next to the file, for as long as it is not complete.
std::string beside(const std::string &path) {
  const size_t slash = path.rfind('/') + 1;
  return path.substr(0, slash) + ".axe-" + std::to_string(getpid()) + "-" + path.substr(slash);
}

// From the storage of the app into a folder of the user.
int hand_over(const char *from, const char *to, const std::string &name) {
  const std::string part = beside(to), part_name = beside(name);
  Answer a = ask(OPEN, WRITE | CREATE | TRUNCATE, part_name);
  if (a.error) return fail(a.error);
  const int in = syscall(__NR_openat, AT_FDCWD, from, O_RDONLY | O_CLOEXEC | O_NOFOLLOW, 0);
  const bool good = copy_file(in, a.file);
  int error = good ? 0 : errno;
  if (in >= 0) close(in);
  close(a.file);
  if (good) error = ask(RENAME, 0, part_name, name).error;
  if (error) {
    ask(REMOVE, 0, part_name);
    return fail(error);
  }
  drop(to);
  make(to);
  return drop(from);
}
// And back, for example when an app hides a picture.
int take_back(const char *from, const char *to, const std::string &name) {
  const std::string part = beside(to);
  Answer a = ask(OPEN, 0, name);
  if (a.error) return fail(a.error);
  const int out = syscall(__NR_openat, AT_FDCWD, part.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
  const bool good = copy_file(a.file, out);
  const int error = errno;
  if (out >= 0) close(out);
  close(a.file);
  if (!good || move(part.c_str(), to)) {
    const int why = good ? errno : error;
    drop(part.c_str());
    return fail(why);
  }
  ask(REMOVE, 0, name);
  return drop(from);
}
}  // namespace

void axe_shared_start() {
  if (const char *fd = getenv("AXE_FILES_FD")) {
    channel = fcntl(atoi(fd), F_DUPFD_CLOEXEC, 210);
    close(atoi(fd));
    unsetenv("AXE_FILES_FD");
    return;
  }
  int pair[2];
  if (channel >= 0 || socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair)) return;
  const bool passed = axe_pass(AXE_OWN_FILES, pair[1]);
  close(pair[1]);
  channel = pair[0];
  const Answer a = passed ? ask(LIST, 0, "") : Answer();
  
  if (a.error) {
    // This desktop does not offer it. All files stay with the app.
    channel = -1;
    close(pair[0]);
    return;
  }
  for (const char *p = a.text.data(), *end = p + a.text.size(); p < end; p += strlen(p) + 1) {
    const std::string path = std::string(STORAGE) + (p + 1);
    struct stat s;
    const bool there = !look(path.c_str(), &s);
    if (*p == '-') {
      if (there && stands_in(s)) drop(path.c_str());
      continue;
    }
    if (there) continue;
    for (size_t slash = sizeof STORAGE; (slash = path.find('/', slash)) != std::string::npos; slash++)
      mkdir(path.substr(0, slash).c_str(), 0700);
    make(path.c_str());
  }
}

int axe_shared_for_child() {
  int pair[2];
  if (channel < 0 || socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair)) return -1;
  const bool passed = axe_pass(AXE_OWN_FILES, pair[1]);
  close(pair[1]);
  if (passed) return pair[0];
  close(pair[0]);
  return -1;
}

int axe_shared_open(const char *path, int flags) {
  if (flags & (O_DIRECTORY | O_PATH)) return -2;
  const std::string name = name_of(path);
  if (name.empty()) return -2;
  struct stat s;
  const bool there = !look(path, &s), writes = (flags & O_ACCMODE) != O_RDONLY;
  if (there ? !stands_in(s) : !(flags & O_CREAT)) return -2;
  // The kernel knows best why there can be no file here.
  if (!there && !make(path)) return -2;
  const uint32_t wanted = (writes ? WRITE : 0) | (flags & O_APPEND ? APPEND : 0) | (flags & O_CREAT ? CREATE : 0) |
                          (writes && flags & O_TRUNC ? TRUNCATE : 0) | (flags & O_EXCL ? EXCLUSIVE : 0);
  // Without a file of the user it is an empty one of the app itself.
  Answer a = ask(OPEN, there ? wanted & ~CREATE : wanted, name);
  if (there && !a.error && flags & O_CREAT && flags & O_EXCL) { close(a.file); return fail(EEXIST); }
  if (there && a.error == ESTALE) {
    if (!(flags & O_CREAT)) { drop(path); return fail(ENOENT); }
    a = ask(OPEN, wanted, name);
  }
  if (a.error == EXDEV || (there && a.error == ENOENT)) {
    if (!there) drop(path);
    return -2;
  }
  if (a.error) {
    if (!there) drop(path);
    return fail(a.error);
  }
  if (!(flags & O_CLOEXEC)) fcntl(a.file, F_SETFD, 0);
  return a.file;
}

bool axe_shared_status(const char *path, struct stat *out) {
  if (!stands_in(*out)) return true;
  const std::string name = name_of(path);
  if (name.empty()) return true;
  Answer a = ask(OPEN, 0, name);
  if (a.error == ESTALE) { drop(path); errno = ENOENT; return false; }
  if (a.error) return true;
  struct stat real;
  if (!fstat(a.file, &real)) {
    // The rights and the owner are those that the app expects.
    real.st_mode = out->st_mode;
    real.st_uid = out->st_uid;
    real.st_gid = out->st_gid;
    *out = real;
  }
  close(a.file);
  return true;
}

int axe_shared_unlink(const char *path) {
  const std::string name = name_of(path);
  struct stat s;
  if (name.empty() || look(path, &s) || !stands_in(s)) return -2;
  const int error = ask(REMOVE, 0, name).error;
  if (error && error != ENOENT && error != ESTALE) return fail(error);
  return drop(path);
}

int axe_shared_rename(const char *from, const char *to) {
  const std::string a = name_of(from), b = name_of(to);
  struct stat s;
  if ((a.empty() && b.empty()) || look(from, &s)) return -2;
  if (S_ISDIR(s.st_mode)) {
    // Programs copy the files one by one after this answer.
    if (a.empty() != b.empty()) return fail(EXDEV);
    const int error = ask(RENAME, TREE, a, b).error;
    return error ? fail(error) : move(from, to);
  }
  if (!S_ISREG(s.st_mode)) return -2;
  if (!a.empty() && stands_in(s)) {
    const int error = b.empty() ? EXDEV : ask(RENAME, 0, a, b).error;
    if (!error) return move(from, to);
    if (error == ESTALE) { drop(from); return fail(ENOENT); }
    if (error == EXDEV) {
      const int moved = take_back(from, to, a);
      if (!moved || errno != ENOENT) return moved;
    } else if (error != ENOENT) return fail(error);
  }
  return b.empty() ? -2 : hand_over(from, to, b);
}
