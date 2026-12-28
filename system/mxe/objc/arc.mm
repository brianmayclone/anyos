// Reference counts, weak references, autorelease pools, properties, locks,
// exceptions and the root class.
#include "runtime.h"
#include <Block_private.h>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cxxabi.h>
#include <dlfcn.h>
#include <exception>
#include <memory>
#include <objc/NSObject.h>
#include <objc/message.h>
#include <objc/objc-exception.h>
#include <objc/objc-sync.h>
#include <pthread.h>
#include <typeinfo>
#include <unwind.h>
using namespace mxe;
// A lock that its thread may take again. Free, it costs one atomic step, much
// less than the recursive kind of libSystem.
class Again {
  std::mutex mutex; std::atomic<pthread_t> owner{}; int depth = 0;
 public:
  void lock() {
    const pthread_t self = pthread_self();
    if (owner.load(std::memory_order_relaxed) != self) { mutex.lock(); owner.store(self, std::memory_order_relaxed); }
    depth++;
  }
  // False if this thread does not have it.
  bool unlock() {
    if (owner.load(std::memory_order_relaxed) != pthread_self()) return false;
    if (--depth == 0) { owner.store(nullptr, std::memory_order_relaxed); mutex.unlock(); }
    return true;
  }
};
using Guard = std::lock_guard<Again>;

// Selectors by name: the compiler would turn some of these messages into
// calls of the functions below.
#define SEL_OF(name) ([] { static const SEL s = selector(name); return s; }())
template <class R, class... A> static R send(id o, SEL s, A... a) { return ((R (*)(id, SEL, A...))objc_msgSend)(o, s, a...); }

// ---- tables beside the objects, divided to keep threads apart

namespace {
struct Part {
  Again lock;
  std::unordered_map<void *, size_t> counts;
  std::unordered_map<void *, std::vector<void **>> weak;
  std::unordered_map<void *, std::unordered_map<const void *, std::pair<void *, uintptr_t>>> associated;
  struct Monitor { Again mutex; int users = 0; };
  std::unordered_map<void *, std::unique_ptr<Monitor>> monitors;
  decltype(monitors)::node_type spare;  // the last one given back, for the next object

};
}
static Part &part(const void *o) { static Part *all = new Part[64]; return all[((uintptr_t)o >> 4 ^ (uintptr_t)o >> 10) & 63]; }

// ---- counting

constexpr uintptr_t LIMIT = UINTPTR_MAX >> COUNT_SHIFT, HALF = (LIMIT + 1) / 2;
// Small values are counted as little as classes are.
static bool simple(const void *o, bool *meta) { if (__builtin_expect(small(o), 0)) return !(*meta = true); State *s = state(class_of(o)); *meta = s->meta; return !s->custom_counting; }

static void retain_plain(void *o) {
  auto &isa = ((Object *)o)->isa;
  uintptr_t old = isa.load(std::memory_order_relaxed);
  for (;;) {
    if (old >> COUNT_SHIFT == LIMIT) {
      auto &p = part(o); Guard g(p.lock);
      if (isa.compare_exchange_weak(old, (old - HALF * ONE + ONE) | MORE)) { p.counts[o] += HALF; return; }
    } else if (isa.compare_exchange_weak(old, old + ONE, std::memory_order_relaxed)) return;
  }
}
// Says whether the last reference is gone.
static bool release_plain(void *o) {
  auto &isa = ((Object *)o)->isa;
  uintptr_t old = isa.load(std::memory_order_relaxed);
  for (;;) {
    if (old >> COUNT_SHIFT) {
      if (isa.compare_exchange_weak(old, old - ONE, std::memory_order_release, std::memory_order_relaxed)) return false;
    } else if (old & MORE) {
      auto &p = part(o); Guard g(p.lock);
      old = isa.load();
      if (old >> COUNT_SHIFT || !(old & MORE)) continue;
      auto f = p.counts.find(o); bool last = f->second == HALF;
      if (!isa.compare_exchange_strong(old, (last ? old & ~MORE : old) + (HALF - 1) * ONE)) continue;
      if (last) p.counts.erase(f); else f->second -= HALF;
      return false;
    } else if (old & DEALLOCATING) {
      return false;
    } else if (isa.compare_exchange_weak(old, old | DEALLOCATING, std::memory_order_acq_rel, std::memory_order_relaxed)) return true;
  }
}
bool mxe::try_retain(id x) {
  void *o = (__bridge void *)x;
  auto &isa = ((Object *)o)->isa;
  uintptr_t old = isa.load();
  for (;;) {
    if (old & DEALLOCATING) return false;
    if (old >> COUNT_SHIFT == LIMIT) { retain_plain(o); return true; }
    if (isa.compare_exchange_weak(old, old + ONE)) return true;
  }
}
static void release_root(void *o) { if (release_plain(o)) send<void>(object(o), SEL_OF("dealloc")); }

extern "C" {
id objc_retain(id x) {
  void *o = (__bridge void *)x; bool meta;
  if (!o) return x;
  if (!simple(o, &meta)) return meta ? x : send<id>(x, SEL_OF("retain"));
  if (!meta) retain_plain(o);
  return x;
}
void objc_release(id x) {
  void *o = (__bridge void *)x; bool meta;
  if (!o) return;
  if (!simple(o, &meta)) { if (!meta) send<void>(x, SEL_OF("release")); } else if (!meta) release_root(o);
}

// ---- autorelease pools: one stack per thread, zero separates two pools

struct Pool { std::vector<void *> objects; };
static thread_local Pool *pool;
static pthread_key_t pool_key;
static void drain(size_t size) {
  // An object may autorelease others while it goes.
  while (pool->objects.size() > size) {
    void *o = pool->objects.back(); pool->objects.pop_back();
    objc_release(object(o));
  }
}
static Pool &own_pool() {
  static int once = pthread_key_create(&pool_key, [](void *p) { pool = (Pool *)p; drain(0); pool = nullptr; delete (Pool *)p; });
  (void)once;
  if (!pool) { pool = new Pool; pthread_setspecific(pool_key, pool); }
  return *pool;
}
void *objc_autoreleasePoolPush(void) { auto &p = own_pool().objects; p.push_back(nullptr); return (void *)p.size(); }
void objc_autoreleasePoolPop(void *token) { own_pool(); if (token) drain((size_t)token - 1); }
void *_objc_autoreleasePoolPush(void) { return objc_autoreleasePoolPush(); }
void _objc_autoreleasePoolPop(void *t) { objc_autoreleasePoolPop(t); }
static id autorelease_root(id x) { own_pool().objects.push_back((__bridge void *)x); return x; }
id _objc_rootAutorelease(id x) { return x ? autorelease_root(x) : x; }
id objc_autorelease(id x) {
  void *o = (__bridge void *)x; bool meta;
  if (!o) return x;
  if (!simple(o, &meta)) return meta ? x : send<id>(x, SEL_OF("autorelease"));
  return meta ? x : autorelease_root(x);
}
id objc_autoreleaseReturnValue(id x) { return objc_autorelease(x); }
id objc_retainAutorelease(id x) { return objc_autorelease(objc_retain(x)); }
id objc_retainAutoreleaseReturnValue(id x) { return objc_autorelease(objc_retain(x)); }
id objc_retainAutoreleasedReturnValue(id x) { return objc_retain(x); }
id objc_claimAutoreleasedReturnValue(id x) { return objc_retain(x); }
id objc_unsafeClaimAutoreleasedReturnValue(id x) { return x; }
id objc_retainedObject(const void *o) { return object(o); }
id objc_unretainedObject(const void *o) { return object(o); }
const void *objc_unretainedPointer(id o) { return (__bridge void *)o; }

void objc_storeStrong(id *at, id x) { id old = *at; if (old == x) return; objc_retain(x); *at = x; objc_release(old); }
id objc_retainBlock(id b) { return object(_Block_copy((__bridge void *)b)); }

id objc_alloc(Class c) { return c ? send<id>((id)c, SEL_OF("alloc")) : nil; }
id objc_allocWithZone(Class c) { return c ? send<id>((id)c, SEL_OF("allocWithZone:"), (void *)nullptr) : nil; }
id objc_alloc_init(Class c) { return send<id>(objc_alloc(c), SEL_OF("init")); }
id objc_opt_new(Class c) { return send<id>((id)c, SEL_OF("new")); }
id objc_opt_self(id x) { return send<id>(x, SEL_OF("self")); }
Class objc_opt_class(id x) { return send<Class>(x, SEL_OF("class")); }
BOOL objc_opt_isKindOfClass(id x, Class c) { return x && send<BOOL>(x, SEL_OF("isKindOfClass:"), c); }
BOOL objc_opt_respondsToSelector(id x, SEL s) { return x && send<BOOL>(x, SEL_OF("respondsToSelector:"), s); }

// ---- weak references
}  // extern "C"

void mxe::attach(id x) { raw(x)->isa.fetch_or(ATTACHED); }
static void forget(void **at, void *o) {
  auto &weak = part(o).weak;
  auto f = weak.find(o);
  if (f == weak.end()) return;
  std::erase(f->second, at);
  if (f->second.empty()) weak.erase(f);
}
static bool may_be_weak(id x) {
  bool meta;
  if (simple((__bridge void *)x, &meta) || meta) return true;
  return send<BOOL>(x, SEL_OF("allowsWeakReference"));
}
static id store_weak(id *place, id x, bool has_old) {
  void **at = (void **)(void *)place, *o = (__bridge void *)x;
  bool meta = false;
  if (o && !may_be_weak(x)) o = nullptr;
  if (o) simple(o, &meta);
  for (;;) {
    void *old = has_old ? __atomic_load_n(at, __ATOMIC_ACQUIRE) : nullptr;
    // Both parts at once, always in the same order.
    Part *a = old ? &part(old) : nullptr, *b = o ? &part(o) : nullptr;
    if (a > b) std::swap(a, b);
    std::unique_lock<Again> first, second;
    if (a) first = std::unique_lock(a->lock);
    if (b && b != a) second = std::unique_lock(b->lock);
    if (has_old && __atomic_load_n(at, __ATOMIC_ACQUIRE) != old) continue;
    if (old) forget(at, old);
    if (o && !meta) {
      if (raw(x)->isa & DEALLOCATING) o = nullptr; else { attach(x); part(o).weak[o].push_back(at); }
    }
    __atomic_store_n(at, o, __ATOMIC_RELEASE);
    return object(o);
  }
}
extern "C" {
id objc_initWeak(id *at, id x) { return store_weak(at, x, false); }
id objc_storeWeak(id *at, id x) { return store_weak(at, x, true); }
id objc_storeWeakOrNil(id *at, id x) { return store_weak(at, x, true); }
id objc_initWeakOrNil(id *at, id x) { return store_weak(at, x, false); }
void objc_destroyWeak(id *at) { store_weak(at, nil, true); }
id objc_loadWeakRetained(id *place) {
  void **at = (void **)(void *)place;
  for (;;) {
    void *o = __atomic_load_n(at, __ATOMIC_ACQUIRE);
    if (!o) return nil;
    Guard g(part(o).lock);
    // The object cannot go while its part is locked and refers to this place.
    if (__atomic_load_n(at, __ATOMIC_ACQUIRE) != o) continue;
    bool meta;
    if (simple(o, &meta)) return meta || try_retain(object(o)) ? object(o) : nil;
    return meta || send<BOOL>(object(o), SEL_OF("retainWeakReference")) ? object(o) : nil;
  }
}
id objc_loadWeak(id *at) { return objc_autorelease(objc_loadWeakRetained(at)); }
void objc_copyWeak(id *to, id *from) { id x = objc_loadWeakRetained(from); objc_initWeak(to, x); objc_release(x); }
void objc_moveWeak(id *to, id *from) { objc_copyWeak(to, from); objc_destroyWeak(from); }

// ---- associated objects

void objc_setAssociatedObject(id x, const void *key, id value, objc_AssociationPolicy policy) {
  if (!x) return;
  if ((policy & 3) == 1) objc_retain(value); else if ((policy & 3) == 3) value = send<id>(value, SEL_OF("copy"));
  void *o = (__bridge void *)x; std::pair<void *, uintptr_t> old{};
  {
    auto &p = part(o); Guard g(p.lock);
    if (value) {
      if (!small(o) && !object_isClass(x)) attach(x);
      old = std::exchange(p.associated[o][key], {(__bridge void *)value, policy});
    } else if (auto f = p.associated.find(o); f != p.associated.end()) {
      if (auto e = f->second.find(key); e != f->second.end()) { old = e->second; f->second.erase(e); }
    }
  }
  if (old.second & 1) objc_release(object(old.first));
}
id objc_getAssociatedObject(id x, const void *key) {
  void *o = (__bridge void *)x; id value; uintptr_t policy;
  {
    auto &p = part(o); Guard g(p.lock);
    auto f = p.associated.find(o);
    if (!x || f == p.associated.end()) return nil;
    auto e = f->second.find(key);
    if (e == f->second.end()) return nil;
    value = object(e->second.first); policy = e->second.second;
    if (policy & 0x100) objc_retain(value);
  }
  return policy & 0x100 ? objc_autorelease(value) : value;
}
void objc_removeAssociatedObjects(id x) {
  void *o = (__bridge void *)x; std::unordered_map<const void *, std::pair<void *, uintptr_t>> all;
  if (!x) return;
  { auto &p = part(o); Guard g(p.lock); if (auto f = p.associated.find(o); f != p.associated.end()) { all = std::move(f->second); p.associated.erase(f); } }
  for (auto &e : all) if (e.second.second & 1) objc_release(object(e.second.first));
}
}
void mxe::remove_attached(id x) {
  void *o = (__bridge void *)x;
  objc_removeAssociatedObjects(x);
  auto &p = part(o); Guard g(p.lock);
  if (auto f = p.weak.find(o); f != p.weak.end()) {
    for (void **at : f->second) { void *expected = o; __atomic_compare_exchange_n(at, &expected, nullptr, false, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE); }
    p.weak.erase(f);
  }
}

// ---- properties

static std::mutex &property_lock(const void *at) { static std::mutex *all = new std::mutex[64]; return all[(uintptr_t)at >> 3 & 63]; }
static void set_property(id x, ptrdiff_t offset, id value, bool atomic, int copy) {
  if (!x) return;
  if (offset == 0) { object_setClass(x, (Class)value); return; }
  id *at = (id *)((char *)(__bridge void *)x + offset);
  if (copy) value = send<id>(value, copy == 2 ? SEL_OF("mutableCopy") : SEL_OF("copy")); else { if (*at == value) return; objc_retain(value); }
  id old;
  if (atomic) { std::lock_guard g(property_lock(at)); old = *at; *at = value; } else { old = *at; *at = value; }
  objc_release(old);
}
extern "C" {
id objc_getProperty(id x, SEL, ptrdiff_t offset, BOOL atomic) {
  if (offset == 0) return (id)object_getClass(x);
  id *at = (id *)((char *)(__bridge void *)x + offset);
  if (!atomic) return *at;
  id value;
  { std::lock_guard g(property_lock(at)); value = objc_retain(*at); }
  return objc_autorelease(value);
}
void objc_setProperty(id x, SEL, ptrdiff_t offset, id v, BOOL atomic, signed char copy) { set_property(x, offset, v, atomic, copy); }
void objc_setProperty_atomic(id x, SEL, id v, ptrdiff_t offset) { set_property(x, offset, v, true, 0); }
void objc_setProperty_nonatomic(id x, SEL, id v, ptrdiff_t offset) { set_property(x, offset, v, false, 0); }
void objc_setProperty_atomic_copy(id x, SEL, id v, ptrdiff_t offset) { set_property(x, offset, v, true, 1); }
void objc_setProperty_nonatomic_copy(id x, SEL, id v, ptrdiff_t offset) { set_property(x, offset, v, false, 1); }
void objc_copyStruct(void *to, const void *from, ptrdiff_t size, BOOL atomic, BOOL) {
  if (!atomic) { std::memmove(to, from, size); return; }
  std::mutex *a = &property_lock(to), *b = &property_lock(from);
  if (a > b) std::swap(a, b);
  std::lock_guard g(*a); std::unique_lock<std::mutex> h; if (a != b) h = std::unique_lock(*b);
  std::memmove(to, from, size);
}
void objc_copyCppObjectAtomic(void *to, const void *from, void (*copy)(void *, const void *)) {
  std::mutex *a = &property_lock(to), *b = &property_lock(from);
  if (a > b) std::swap(a, b);
  std::lock_guard g(*a); std::unique_lock<std::mutex> h; if (a != b) h = std::unique_lock(*b);
  copy(to, from);
}

// ---- @synchronized

int objc_sync_enter(id x) {
  if (!x) return 0;
  void *o = (__bridge void *)x; Part::Monitor *m;
  { auto &p = part(o); Guard g(p.lock); auto f = p.monitors.find(o);
    if (f == p.monitors.end()) {
      if (p.spare) { p.spare.key() = o; f = p.monitors.insert(std::move(p.spare)).position; }
      else f = p.monitors.emplace(o, std::make_unique<Part::Monitor>()).first;
    }
    m = f->second.get(); m->users++; }
  m->mutex.lock();
  return 0;
}
int objc_sync_exit(id x) {
  if (!x) return 0;
  void *o = (__bridge void *)x; auto &p = part(o); Guard g(p.lock);
  auto f = p.monitors.find(o);
  if (f == p.monitors.end()) return -1;
  if (!f->second->mutex.unlock()) return -1;
  if (--f->second->users == 0) { if (p.spare) p.monitors.erase(f); else p.spare = p.monitors.extract(f); }
  return 0;
}

// ---- exceptions: C++ exceptions whose type information names a class

struct objc_typeinfo { const void *const *vtable; const char *name; Class cls; };
struct Thrown { id object; objc_typeinfo type; };
static void nothing(void) {}
static bool can_catch(const objc_typeinfo *wanted, const objc_typeinfo *thrown, void **object);
// `dynamic_cast` of the C++ runtime looks at the type of the type information.
extern "C" const void *const type_info_type[] __asm("__ZTISt9type_info");
// In the order of type_info in libc++abi: destructors, two markers, can_catch.
OBJC_EXPORT const void *const objc_ehtype_vtable[] = {
    nullptr, type_info_type, (const void *)nothing, (const void *)nothing, (const void *)nothing, (const void *)nothing, (const void *)can_catch};
OBJC_EXPORT const objc_typeinfo OBJC_EHTYPE_id = {objc_ehtype_vtable + 2, "id", nil};
extern "C" ClassObject NSObject_class __asm("_OBJC_CLASS_$_NSObject");
OBJC_EXPORT const objc_typeinfo NSObject_type __asm("_OBJC_EHTYPE_$_NSObject") = {objc_ehtype_vtable + 2, "NSObject", (__bridge Class)(void *)&NSObject_class};

static bool can_catch(const objc_typeinfo *wanted, const objc_typeinfo *thrown, void **object) {
  if (thrown->vtable != objc_ehtype_vtable + 2) return false;
  id o = *(id *)*object;
  if (wanted != &OBJC_EHTYPE_id) {
    Class c = object_getClass(o);
    // A class of the same name may come from another image.
    while (c && c != wanted->cls && (!wanted->name || std::strcmp(class_getName(c), wanted->name))) c = class_getSuperclass(c);
    if (!c) return false;
  }
  *object = (__bridge void *)o;
  return true;
}
extern "C" int backtrace(void **, int);
static objc_exception_preprocessor preprocessor;
static objc_uncaught_exception_handler uncaught;
objc_exception_preprocessor objc_setExceptionPreprocessor(objc_exception_preprocessor f) { return std::exchange(preprocessor, f); }
objc_uncaught_exception_handler objc_setUncaughtExceptionHandler(objc_uncaught_exception_handler f) { return std::exchange(uncaught, f); }

void objc_exception_throw(id o) {
  if (preprocessor) o = preprocessor(o);
  // Programs catch some of them and only say that something went wrong.
  if (getenv("MXE_DEBUG")) {
    SEL reason = sel_registerName("reason"), utf8 = sel_registerName("UTF8String"); const char *text = nullptr; void *calls[24]; int n = backtrace(calls, 24);
    if (class_respondsToSelector(object_getClass(o), reason)) if (id r = ((id (*)(id, SEL))objc_msgSend)(o, reason)) text = ((const char *(*)(id, SEL))objc_msgSend)(r, utf8);
    fprintf(stderr, "mxe: thrown %s: %s\n", object_getClassName(o), text ? text : "");
    for (int i = 1; i < n; i++) { Dl_info d; if (dladdr(calls[i], &d) && d.dli_sname) fprintf(stderr, "mxe:   %s+%zu\n", d.dli_sname, (size_t)calls[i] - (size_t)d.dli_saddr); else fprintf(stderr, "mxe:   %p\n", calls[i]); }
  }
  auto e = (Thrown *)abi::__cxa_allocate_exception(sizeof(Thrown));
  e->object = objc_retain(o);
  e->type = {objc_ehtype_vtable + 2, object_getClassName(o), object_getClass(o)};
  abi::__cxa_throw(e, (std::type_info *)&e->type, [](void *e) { objc_release(((Thrown *)e)->object); });
}
void objc_exception_rethrow(void) { abi::__cxa_rethrow(); }
id objc_begin_catch(void *e) { return object(abi::__cxa_begin_catch(e)); }
void objc_end_catch(void) { abi::__cxa_end_catch(); }
void objc_terminate(void) { std::terminate(); }
_Unwind_Reason_Code __gxx_personality_v0(int, _Unwind_Action, _Unwind_Exception_Class, _Unwind_Exception *, _Unwind_Context *);
_Unwind_Reason_Code __objc_personality_v0(int version, _Unwind_Action actions, _Unwind_Exception_Class c, _Unwind_Exception *e, _Unwind_Context *context) {
  return __gxx_personality_v0(version, actions, c, e, context);
}
}
static std::terminate_handler other_terminate;
static void terminate() {
  if (std::current_exception()) {
    try { std::rethrow_exception(std::current_exception()); }
    catch (id o) {
      if (uncaught) uncaught(o);
      else std::fprintf(stderr, "objc: uncaught exception of class %s\n", object_getClassName(o));
      std::abort();
    } catch (...) {}
  }
  other_terminate();
}

// ---- NSObject

@implementation NSObject
+ (void)load {}
+ (void)initialize {}
+ (id)alloc { return send<id>(self, SEL_OF("allocWithZone:"), (void *)nullptr); }
+ (id)allocWithZone:(NSZone *)zone { return class_createInstance(self, 0); }
+ (id)new { return send<id>(objc_alloc(self), SEL_OF("init")); }
- (id)init { return self; }
- (void)dealloc { object_dispose(self); }
- (void)finalize {}
+ (id)self { return self; }
- (id)self { return self; }
+ (Class)class { return self; }
- (Class)class { return object_getClass(self); }
+ (Class)superclass { return class_getSuperclass(self); }
- (Class)superclass { return class_getSuperclass(object_getClass(self)); }
+ (id)retain { return self; }
+ (oneway void)release {}
+ (id)autorelease { return self; }
+ (NSUInteger)retainCount { return NSUIntegerMax; }
- (id)retain { retain_plain((__bridge void *)self); return self; }
- (oneway void)release { release_root((__bridge void *)self); }
- (id)autorelease { return autorelease_root(self); }
- (NSUInteger)retainCount {
  void *o = (__bridge void *)self; auto &p = part(o); Guard g(p.lock);
  uintptr_t isa = raw(self)->isa; auto f = p.counts.find(o);
  return isa & DEALLOCATING ? 0 : (isa >> COUNT_SHIFT) + 1 + (f == p.counts.end() ? 0 : f->second);
}
- (BOOL)allowsWeakReference { return !(raw(self)->isa & DEALLOCATING); }
- (BOOL)retainWeakReference { return try_retain(self); }
- (NSZone *)zone { return nullptr; }
+ (id)copyWithZone:(NSZone *)zone { return self; }
+ (id)mutableCopyWithZone:(NSZone *)zone { return self; }
- (id)copy { return send<id>(self, SEL_OF("copyWithZone:"), (void *)nullptr); }
- (id)mutableCopy { return send<id>(self, SEL_OF("mutableCopyWithZone:"), (void *)nullptr); }
+ (id)copy { return self; }
+ (id)mutableCopy { return self; }
+ (BOOL)isEqual:(id)other { return self == other; }
- (BOOL)isEqual:(id)other { return self == other; }
+ (NSUInteger)hash { return (NSUInteger)self; }
- (NSUInteger)hash { return (NSUInteger)self; }
- (BOOL)isProxy { return NO; }
- (BOOL)isKindOfClass:(Class)c { for (Class k = object_getClass(self); k; k = class_getSuperclass(k)) if (k == c) return YES; return NO; }
- (BOOL)isMemberOfClass:(Class)c { return [self class] == c; }
+ (BOOL)isKindOfClass:(Class)c { for (Class k = object_getClass(self); k; k = class_getSuperclass(k)) if (k == c) return YES; return NO; }
+ (BOOL)isMemberOfClass:(Class)c { return object_getClass(self) == c; }
+ (BOOL)isSubclassOfClass:(Class)c { for (Class k = self; k; k = class_getSuperclass(k)) if (k == c) return YES; return NO; }
+ (BOOL)conformsToProtocol:(Protocol *)p { for (Class k = self; k; k = class_getSuperclass(k)) if (class_conformsToProtocol(k, p)) return YES; return NO; }
- (BOOL)conformsToProtocol:(Protocol *)p { return send<BOOL>((id)[self class], SEL_OF("conformsToProtocol:"), p); }
+ (BOOL)respondsToSelector:(SEL)s { return class_respondsToSelector(object_getClass(self), s); }
- (BOOL)respondsToSelector:(SEL)s { return class_respondsToSelector(object_getClass(self), s); }
+ (BOOL)instancesRespondToSelector:(SEL)s { return class_respondsToSelector(self, s); }
+ (IMP)instanceMethodForSelector:(SEL)s { return class_getMethodImplementation(self, s); }
+ (IMP)methodForSelector:(SEL)s { return class_getMethodImplementation(object_getClass(self), s); }
- (IMP)methodForSelector:(SEL)s { return class_getMethodImplementation(object_getClass(self), s); }
+ (BOOL)resolveClassMethod:(SEL)s { return NO; }
+ (BOOL)resolveInstanceMethod:(SEL)s { return NO; }
+ (id)forwardingTargetForSelector:(SEL)s { return nil; }
- (id)forwardingTargetForSelector:(SEL)s { return nil; }
+ (void)doesNotRecognizeSelector:(SEL)s { fatal("+[%s %s]: unrecognized selector", class_getName(self), sel_getName(s)); }
- (void)doesNotRecognizeSelector:(SEL)s { fatal("-[%s %s]: unrecognized selector", object_getClassName(self), sel_getName(s)); }
- (void)forwardInvocation:(NSInvocation *)i { [self doesNotRecognizeSelector:_cmd]; }
// Foundation replaces the methods that return its objects.
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { return nil; }
+ (NSMethodSignature *)instanceMethodSignatureForSelector:(SEL)s { return nil; }
+ (NSString *)description { return nil; }
- (NSString *)description { return nil; }
- (NSString *)debugDescription { return [self description]; }
+ (id)performSelector:(SEL)s { return send<id>(self, s); }
+ (id)performSelector:(SEL)s withObject:(id)a { return send<id>(self, s, a); }
+ (id)performSelector:(SEL)s withObject:(id)a withObject:(id)b { return send<id>(self, s, a, b); }
- (id)performSelector:(SEL)s { return send<id>(self, s); }
- (id)performSelector:(SEL)s withObject:(id)a { return send<id>(self, s, a); }
- (id)performSelector:(SEL)s withObject:(id)a withObject:(id)b { return send<id>(self, s, a, b); }
@end

// ---- blocks are objects

__attribute__((visibility("hidden"))) @interface NSBlock : NSObject
@end
@implementation NSBlock
- (id)copy { return object(_Block_copy((__bridge void *)self)); }
- (id)copyWithZone:(NSZone *)zone { return object(_Block_copy((__bridge void *)self)); }
- (void)invoke { ((Block_layout *)(__bridge void *)self)->invoke((__bridge void *)self); }
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (NSUInteger)retainCount { return 1; }
- (BOOL)allowsWeakReference { return NO; }
- (BOOL)retainWeakReference { return NO; }
- (void)dealloc { [super dealloc]; }
@end
@interface MXEHeapBlock : NSBlock
@end
@implementation MXEHeapBlock
- (id)retain { _Block_copy((__bridge void *)self); return self; }
- (oneway void)release { _Block_release((__bridge void *)self); }
- (id)autorelease { return autorelease_root(self); }
@end

void mxe::start_blocks() {
  // Blocks that images contain have these addresses as their class.
  static void *metas[3][32];
  auto make = [](Class super, const char *name, void **at, void **meta) {
    objc_registerClassPair(objc_initializeClassPair(super, name, (__bridge Class)(void *)at, (__bridge Class)(void *)meta));
  };
  make([NSBlock class], "__NSStackBlock__", _NSConcreteStackBlock, metas[0]);
  make([NSBlock class], "__NSGlobalBlock__", _NSConcreteGlobalBlock, metas[1]);
  make([MXEHeapBlock class], "__NSMallocBlock__", _NSConcreteMallocBlock, metas[2]);
  _Block_use_objects([](const void *o) { objc_retain(object(o)); }, [](const void *o) { objc_release(object(o)); });
  other_terminate = std::set_terminate(terminate);
}
