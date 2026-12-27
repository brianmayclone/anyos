// Internal interface of the runtime. The structures that images contain are
// those that Clang generates for macOS (lib/CodeGen/CGObjCMac.cpp).
#pragma once
#include <atomic>
#include <mutex>
#include <objc/runtime.h>
#include <pthread.h>
#include <string>
#include <unordered_map>
#include <vector>

struct objc_method { SEL name; const char *types; IMP imp; };
struct objc_ivar { int32_t *offset; const char *name, *type; uint32_t alignment, size; };
struct objc_property { const char *name, *attributes; };

namespace mxe {
struct MethodList { uint32_t entry, count; };
struct IvarList { uint32_t entry, count; objc_ivar first[1]; };
struct PropertyList { uint32_t entry, count; objc_property first[1]; };
struct ProtocolData;
struct ProtocolList { uintptr_t count; ProtocolData *first[1]; };
struct ProtocolData {
  Class isa; const char *name; ProtocolList *protocols;
  MethodList *instance, *cls, *optional_instance, *optional_class;
  PropertyList *properties; uint32_t size, flags;
  // Present if `size` covers them.
  const char **extended_types; const char *demangled; PropertyList *class_properties;
};
enum { RO_META = 1, RO_ROOT = 2, RO_HAS_CXX = 4 };
struct ClassData {
  uint32_t flags, start, size, reserved; const uint8_t *layout; const char *name; MethodList *methods; ProtocolList *protocols;
  IvarList *ivars; const uint8_t *weak_layout; PropertyList *properties;
};
struct CategoryData { const char *name; struct ClassObject *cls; MethodList *instance, *meta; ProtocolList *protocols; PropertyList *properties, *class_properties; };

struct CacheEntry { std::atomic<SEL> name; std::atomic<IMP> imp; };
struct Cache { uintptr_t mask, used; CacheEntry entries[1]; };

// What the runtime knows about a class besides its image.
struct State {
  struct ClassObject *cls, *instance_class;  // `instance_class`: the class that a metaclass belongs to
  const ClassData *data;
  bool meta, custom_counting = false, constructs = false, destructs = false, dynamic = false, registered = true;
  uint32_t start, size; int version = 0;
  std::unordered_map<SEL, objc_method *> methods;
  std::vector<objc_method *> own_methods;
  std::vector<objc_ivar *> ivars; std::vector<objc_property *> properties; std::vector<ProtocolData *> protocols;
  std::vector<struct ClassObject *> subclasses;
  const uint8_t *layout, *weak_layout; std::string name;
  enum { NEW, RUNNING, DONE }; std::atomic<int> initialized{NEW}; pthread_t initializer;
  std::atomic<bool> complete{false};  // Before, only the thread that holds the lock may use it.
  State *next = nullptr;  // among those that are not complete
};
struct ClassObject {
  std::atomic<uintptr_t> isa; ClassObject *superclass; std::atomic<Cache *> cache; std::atomic<State *> state; uintptr_t data;
  const ClassData *image_data() const { return (const ClassData *)(data & ~(uintptr_t)7); }
};
struct Object { std::atomic<uintptr_t> isa; };

// ARM64 Linux maps classes throughout the low 48 bits. Keep the class
// mask in sync with messenger-arm64.S. Three flags precede the refcount.
#if defined(__aarch64__)
constexpr unsigned CLASS_BITS = 48;
#else
constexpr unsigned CLASS_BITS = 47;
#endif
constexpr uintptr_t ATTACHED = 1ull << CLASS_BITS, CLASS_MASK = ATTACHED - 1;
constexpr uintptr_t DEALLOCATING = ATTACHED << 1, MORE = ATTACHED << 2, ONE = ATTACHED << 3;
constexpr unsigned COUNT_SHIFT = CLASS_BITS + 3;

inline Object *raw(id o) { return (Object *)(__bridge void *)o; }
inline ClassObject *raw(Class c) { return (ClassObject *)(__bridge void *)c; }
inline Class cls(ClassObject *c) { return (__bridge Class)(void *)c; }
inline id object(const void *o) { return (__bridge id)(void *)o; }
inline ClassObject *class_of(const void *o) { return (ClassObject *)(((Object *)o)->isa.load(std::memory_order_relaxed) & CLASS_MASK); }

// Usable before any constructor has run.
struct Lock {
  pthread_mutex_t mutex = PTHREAD_RECURSIVE_MUTEX_INITIALIZER;
  void lock() { pthread_mutex_lock(&mutex); }
  void unlock() { pthread_mutex_unlock(&mutex); }
};
extern constinit Lock lock;  // protects classes, selectors and protocols
State *realize(ClassObject *);
inline State *state(ClassObject *c) {
  State *s = c->state.load(std::memory_order_acquire);
  return __builtin_expect(s && s->complete.load(std::memory_order_acquire), 1) ? s : realize(c);
}
void initialize(ClassObject *);
void start_blocks();
void attach(id);              // sets ATTACHED
void remove_attached(id);     // weak references and associated objects
bool try_retain(id);
SEL selector(const char *);
objc_method *find_method(ClassObject *, SEL);
[[noreturn]] void fatal(const char *, ...);
}  // namespace mxe
