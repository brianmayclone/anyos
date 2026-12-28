// Translated code stays in memory until the app ends. Only a bridge that was
// built with AXE_KEEP_CODE keeps it in a file for the next start. That is for
// measurements on the development computer, never for an image.
#include "bridge.h"

#include <cerrno>
#include <csignal>
#include <cstring>
#include <fcntl.h>
#include <mutex>
#include <pthread.h>
#include <sys/file.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

namespace {

// In the private folder of the app. Whoever can write here already decides
// what the app does.
constexpr char kFolder[] = "/data/.translated";
constexpr char kCode[] = "/data/.translated/code", kNew[] = "/data/.translated/new", kPlaces[] = "/data/.translated/places";
[[maybe_unused]] constexpr off_t kLimit = 256 << 20;

a64_cache* cache;
u64 seed;

u64 mix(u64 a, u64 b) {
  const auto r = static_cast<unsigned __int128>(a ^ 0x9e3779b97f4a7c15) * (b ^ 0xd1b54a32d192ed03);
  return static_cast<u64>(r) ^ static_cast<u64>(r >> 64);
}

#ifdef AXE_KEEP_CODE
// Decides where the libraries go. Different for every installed app.
bool read_seed() {
  int fd = open(kPlaces, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
  if (fd >= 0) {
    const bool good = getrandom(&seed, sizeof seed, 0) == sizeof seed && write(fd, &seed, sizeof seed) == sizeof seed;
    close(fd);
    if (!good) unlink(kPlaces);
    return good;
  }
  fd = open(kPlaces, O_RDONLY | O_CLOEXEC);
  const bool good = fd >= 0 && read(fd, &seed, sizeof seed) == sizeof seed;
  if (fd >= 0) close(fd);
  return good;
}

bool lock(int fd) { return !flock(fd, LOCK_EX | LOCK_NB) || errno != EWOULDBLOCK; }

void* keep_saving(void* file) {
  const int fd = static_cast<int>(reinterpret_cast<intptr_t>(file));
  setpriority(PRIO_PROCESS, gettid(), 19);
  u64 reused, added, saved = 0;
  for (;;) {
    sleep(2);
    a64_cache_counts(cache, &reused, &added);
    if (added == saved) continue;
    saved = added;
    const int64_t size = a64_cache_save(cache, fd);
    note("translations: %llu taken over, %llu new, file %lld", (unsigned long long)reused, (unsigned long long)added, (long long)size);
    if (size < 0 || size > kLimit) break;
  }
  close(fd);
  return nullptr;
}
#endif  // AXE_KEEP_CODE

void open_cache() {
  cache = a64_cache_create();
  if (!cache) return;
#ifndef AXE_KEEP_CODE
  a64_cache_only_read(cache);
  // Left by earlier versions. No other file is in this folder.
  for (const char* path : {kCode, kNew, kPlaces}) unlink(path);
  rmdir(kFolder);
#else
  if ((mkdir(kFolder, 0700) && errno != EEXIST) || !read_seed()) return note("no folder for translations: %s", strerror(errno));
  // An update of the app has other code at the same places.
  struct stat s;
  const u64 owner = stat("/app/base.apk", &s) ? 0 : mix(mix(s.st_size, s.st_mtim.tv_sec), mix(s.st_mtim.tv_nsec, seed));
  int fd = open(kCode, O_RDWR | O_CREAT | O_CLOEXEC, 0600);
  if (fd < 0) return note("no file for translations: %s", strerror(errno));
  // Another process of the app may be the one that writes.
  bool writer = lock(fd);
  if (!a64_cache_open(cache, fd, owner)) {
    close(fd);
    if (!writer) return;
    // Others may still use the old file.
    fd = open(kNew, O_RDWR | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (fd < 0) return;
    if (!lock(fd) || rename(kNew, kCode)) {
      note("no new file for translations: %s", strerror(errno));
      close(fd);
      return;
    }
  }
  if (!fstat(fd, &s) && s.st_size > kLimit) writer = false;  // full
  pthread_t thread;
  sigset_t all, before;
  sigfillset(&all);
  pthread_sigmask(SIG_SETMASK, &all, &before);
  if (!writer || pthread_create(&thread, nullptr, keep_saving, reinterpret_cast<void*>(static_cast<intptr_t>(fd)))) close(fd);
  else pthread_detach(thread);
  pthread_sigmask(SIG_SETMASK, &before, nullptr);
#endif
}

void prepare() {
  static std::once_flag once;
  std::call_once(once, open_cache);
}

}  // namespace

a64_cache* code_cache() {
  prepare();
  return cache;
}

// Translated code contains addresses. It fits again if the library is where
// it was before.
u64 usual_place(const std::string& name, u64 size) {
  prepare();
  if (!seed) return 0;
  u64 h = mix(seed, size);
  for (const char c : name) h = mix(h, static_cast<unsigned char>(c));
  // Away from what Linux maps by itself, and below the end of memory in anyOS,
  // which is 0x400000000000. A library is smaller than 4 GiB.
  return 0x200000000000 + (h % (0x1f0000000000 >> 24) << 24);
}
