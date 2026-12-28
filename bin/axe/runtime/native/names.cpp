#include "services.h"

#include <dlfcn.h>
#include <netdb.h>

#include <chrono>
#include <condition_variable>
#include <mutex>
#include <set>
#include <string>

// Names of the Internet. On a device a service asks for them. Here Android's C
// library does it in the app, and that has an error: when two threads want the
// same name, the second waits for the first, which wakes it and at once frees
// what it waits on. The second then counts down in memory that belongs to
// somebody else. So only one thread at a time asks for a name, the next one
// finds the answer in the cache of the library.
namespace {
struct Names {
  std::mutex lock;
  std::condition_variable answered;
  std::set<std::string> asked;
};
Names &names() { static auto &n = *new Names; return n; }

class Asking {
 public:
  explicit Asking(const char *wanted) {
    if (inside++ || !wanted) return;
    for (const char *c = wanted; *c; c++) name += *c >= 'A' && *c <= 'Z' ? *c + 32 : *c;
    std::unique_lock g(names().lock);
    // Not for ever: after a fork the thread that asked may be missing.
    mine = names().answered.wait_for(g, std::chrono::seconds(30), [&] { return !names().asked.contains(name); });
    if (mine) names().asked.insert(name);
  }
  ~Asking() {
    inside--;
    if (!mine) return;
    { std::lock_guard g(names().lock); names().asked.erase(name); }
    names().answered.notify_all();
  }
  Asking(const Asking &) = delete;

 private:
  static thread_local int inside;  // The library calls its own functions, too.
  std::string name;
  bool mine = false;
};
thread_local int Asking::inside;

template <class F> F original(F, const char *name) { return (F)dlsym(RTLD_NEXT, name); }
}  // namespace

#define ORIGINAL(name) static const auto ask = original(&name, #name)

using info = addrinfo;
EXPORT int getaddrinfo(const char *name, const char *service, const info *hints, info **out) {
  ORIGINAL(getaddrinfo);
  Asking one(name);
  return ask(name, service, hints, out);
}
EXPORT int android_getaddrinfofornet(const char *name, const char *service, const info *hints, unsigned net, unsigned mark, info **out) {
  ORIGINAL(android_getaddrinfofornet);
  Asking one(name);
  return ask(name, service, hints, net, mark, out);
}
EXPORT hostent *gethostbyname(const char *name) {
  ORIGINAL(gethostbyname);
  Asking one(name);
  return ask(name);
}
EXPORT hostent *gethostbyname2(const char *name, int family) {
  ORIGINAL(gethostbyname2);
  Asking one(name);
  return ask(name, family);
}
EXPORT int gethostbyname_r(const char *name, hostent *host, char *space, size_t size, hostent **out, int *error) {
  ORIGINAL(gethostbyname_r);
  Asking one(name);
  return ask(name, host, space, size, out, error);
}
EXPORT int gethostbyname2_r(const char *name, int family, hostent *host, char *space, size_t size, hostent **out, int *error) {
  ORIGINAL(gethostbyname2_r);
  Asking one(name);
  return ask(name, family, host, space, size, out, error);
}
