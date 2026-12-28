// Classes, methods, protocols and images of the Objective-C runtime.
#include "runtime.h"
#include <mach-o/loader.h>
#include <objc/NSObject.h>
#include <objc/message.h>
#include <algorithm>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string_view>
#include <sys/mman.h>
#include <Block_private.h>

@interface Protocol : NSObject
@end

// The compiler uses the plain name for its own declaration.
extern "C" mxe::Cache empty_cache __asm("__objc_empty_cache");
extern "C" mxe::ClassObject OBJC_CLASS_$_Protocol __asm("_OBJC_CLASS_$_Protocol");

namespace mxe {
constinit Lock lock;
using Guard = std::lock_guard<Lock>;
template <class T> T &forever() { static T *t = new T; return *t; }  // never destroyed at exit

void fatal(const char *format, ...) {
  va_list args;
  va_start(args, format);
  std::fputs("objc: ", stderr); std::vfprintf(stderr, format, args); std::fputc('\n', stderr);
  std::abort();
}

// Selectors: one address per name.
struct Selectors { std::unordered_map<std::string_view, const char *> names; };
static SEL intern(const char *name, bool copy) {
  Guard g(lock);
  auto &names = forever<Selectors>().names;
  auto found = names.find(name);
  if (found != names.end()) return (SEL)found->second;
  if (copy) name = strdup(name);
  names.emplace(name, name);
  return (SEL)name;
}
SEL selector(const char *name) { return intern(name, true); }

struct Tables {
  std::unordered_map<std::string_view, ClassObject *> classes;
  std::unordered_map<std::string_view, ProtocolData *> protocols;
  // Categories of classes that Swift has not completed yet.
  struct Later { const struct CategoryData *category; bool class_properties; };
  std::unordered_map<ClassObject *, std::vector<Later>> later;
};
static Tables &tables() { return forever<Tables>(); }

// Methods of a list. New ones are addresses relative to their own place.
template <class F> static void each_method(const MethodList *list, F f) {
  if (!list) return;
  const uint32_t RELATIVE = 0x80000000, DIRECT = 0x40000000, FLAGS = 0xffff0003;
  uint32_t size = list->entry & ~FLAGS;
  const char *at = (const char *)(list + 1);
  for (uint32_t i = 0; i < list->count; i++, at += size) {
    if (list->entry & RELATIVE) {
      auto target = [&](int n) { auto p = (const int32_t *)at + n; return *p ? (const char *)p + *p : nullptr; };
      const char *name = target(0);
      f(intern(list->entry & DIRECT ? name : *(const char *const *)name, false), target(1), (IMP)target(2));
    } else {
      auto m = (const objc_method *)at;
      f(intern((const char *)m->name, false), m->types, m->imp);
    }
  }
}

// ---- method cache

static void flush(ClassObject *c) {
  c->cache.store(&empty_cache, std::memory_order_release);
  if (State *s = c->state) for (auto sub : s->subclasses) flush(sub);
}
static void fill(ClassObject *c, SEL name, IMP imp) {
  Guard g(lock);
  Cache *cache = c->cache.load(std::memory_order_relaxed);
  auto put = [](Cache *to, SEL name, IMP imp) {
    auto e = (CacheEntry *)((char *)to->entries + ((uintptr_t)name & to->mask));
    for (; e->name.load(std::memory_order_relaxed); e++) if (e->name == name) return;
    // Another thread that sees the name must see the function too.
    e->imp.store(imp, std::memory_order_release); e->name.store(name, std::memory_order_release);
    to->used++;
  };
  uintptr_t count = (cache->mask >> 4) + 1;
  if (cache == &empty_cache || cache->used * 2 >= count) {
    count = cache == &empty_cache ? 8 : count * 2;
    // A chain may run past the last index, so there is room for all entries.
    auto larger = (Cache *)calloc(1, sizeof(Cache) + (count + count / 2 + 2) * sizeof(CacheEntry));
    larger->mask = (count - 1) << 4;
    if (cache != &empty_cache) {
      uintptr_t all = count / 2 + count / 4 + 2;
      for (uintptr_t i = 0; i < all; i++) if (SEL s = cache->entries[i].name) put(larger, s, cache->entries[i].imp);
    }
    put(larger, name, imp);
    // Other threads may still read the old one, so it stays allocated.
    c->cache.store(larger, std::memory_order_release);
  } else {
    put(cache, name, imp);
  }
}

// ---- classes

static void set_custom_counting(ClassObject *c) {
  State *s = c->state;
  if (!s || s->custom_counting) return;
  s->custom_counting = true;
  for (auto sub : s->subclasses) set_custom_counting(sub);
}
static bool counts_references(SEL name) {
  static const SEL names[] = {selector("retain"), selector("release"), selector("autorelease"), selector("retainCount"),
                              selector("allowsWeakReference"), selector("retainWeakReference")};
  for (SEL s : names) if (s == name) return true;
  return false;
}
static void add_method(State *s, SEL name, const char *types, IMP imp) {
  auto m = new objc_method{name, types, imp};
  s->methods[name] = m;  // The newest one hides the others.
  s->own_methods.push_back(m);
  // The methods of NSObject itself are what the fast path does.
  if (counts_references(name) && !(s->instance_class->superclass == nullptr && s->name == "NSObject")) set_custom_counting(s->cls);
}
static ProtocolData *canonical(ProtocolData *p) {
  auto found = tables().protocols.find(p->name);
  return found == tables().protocols.end() ? p : found->second;
}
static void add_protocols(State *s, const ProtocolList *list) {
  if (list) for (uintptr_t i = 0; i < list->count; i++) if (list->first[i]) s->protocols.push_back(canonical(list->first[i]));
}
static void add_properties(State *s, PropertyList *list) {
  if (list) for (uint32_t i = 0; i < list->count; i++) s->properties.push_back(&list->first[i]);
}

// A class and its metaclass refer to each other. Other threads see them when both are filled in,
// at the end of the outermost call.
static int realizing;
static State *filled;
static void attach_category(ClassObject *, const CategoryData *, bool);
static void attach_later(ClassObject *c) {
  auto found = tables().later.find(c); if (found == tables().later.end()) return;
  auto list = std::move(found->second); tables().later.erase(found);
  for (auto &l : list) attach_category(c, l.category, l.class_properties);
}
ClassObject *class_named(const char *name) {
  if (!name) return nullptr;
  Guard g(lock); auto f = tables().classes.find(name); return f == tables().classes.end() ? nullptr : f->second;
}
void move_categories(ClassObject *from, ClassObject *to) {
  Guard g(lock); auto found = tables().later.find(from); if (found == tables().later.end()) return;
  auto list = std::move(found->second); tables().later.erase(found);
  auto &all = tables().later[to]; all.insert(all.end(), list.begin(), list.end());
}
State *realize(ClassObject *c) { prepare(c); return realize_now(c); }
State *realize_now(ClassObject *c) {
  Guard g(lock);
  if (State *s = c->state) return s;
  struct Depth { Depth() { realizing++; } ~Depth() { if (--realizing) return; while (State *s = filled) { filled = s->next; s->complete.store(true, std::memory_order_release); } } } depth;
  auto data = c->image_data();
  State *parent = c->superclass ? realize(c->superclass) : nullptr;
  auto s = new State;
  s->cls = c; s->data = data; s->meta = data->flags & RO_META;
  // Swift names a generic class only when it is asked. Then the metaclass knows its class here.
  const char *name = data->name ? data->name : swift_name(s->meta ? (ClassObject *)data->layout : c);
  s->name = name ? swift_shown(name) : "";
  s->instance_class = c;
  s->start = data->start; s->size = data->size; s->layout = data->layout; s->weak_layout = data->weak_layout;
  if (parent) {
    s->custom_counting = parent->custom_counting; s->constructs = parent->constructs; s->destructs = parent->destructs;
    parent->subclasses.push_back(c);
  }
  if (auto list = data->ivars) {
    // The superclass may have grown since this class was compiled.
    uint32_t moved = 0;
    if (parent && !s->meta && s->start < parent->size) {
      uint32_t align = 7;
      for (uint32_t i = 0; i < list->count; i++) if (list->first[i].alignment < 16) align = std::max(align, (1u << list->first[i].alignment) - 1);
      moved = (parent->size - s->start + align) & ~align;
    }
    for (uint32_t i = 0; i < list->count; i++) {
      objc_ivar *v = &list->first[i];
      if (moved && v->offset) *v->offset += moved;
      s->ivars.push_back(v);
    }
    s->start += moved; s->size += moved;
  }
  if (parent && !s->meta && s->size < parent->size) s->start = s->size = parent->size;
  if (!c->cache.load()) c->cache = &empty_cache;
  c->state.store(s, std::memory_order_release);
  s->next = filled; filled = s;
  if (!s->meta) realize(class_of(c))->instance_class = c;
  each_method(data->methods, [&](SEL n, const char *t, IMP i) { add_method(s, n, t, i); });
  static const SEL construct = selector(".cxx_construct"), destruct = selector(".cxx_destruct");
  if (s->methods.count(construct)) s->constructs = true;
  if (s->methods.count(destruct)) s->destructs = true;
  add_protocols(s, data->protocols); add_properties(s, data->properties);
  attach_later(c);
  if (s->meta && s->instance_class == c && data->name) {
    // A message to a class arrives here first. The class has the same name.
    auto found = tables().classes.find(data->name);
    if (found != tables().classes.end() && class_of(found->second) == c) realize(found->second);
  }
  return s;
}

objc_method *find_method(ClassObject *c, SEL name) {
  for (; c; c = c->superclass) {
    auto &methods = state(c)->methods;
    if (auto m = methods.find(name); m != methods.end()) return m->second;
  }
  return nullptr;
}

static constinit pthread_cond_t initialized = PTHREAD_COND_INITIALIZER;
void initialize(ClassObject *c) {
  c = state(c)->instance_class;
  State *s = state(c);
  if (s->initialized.load(std::memory_order_acquire) == State::DONE) return;
  if (c->superclass) initialize(c->superclass);
  {
    Guard g(lock);
    if (s->initialized == State::RUNNING) {
      if (pthread_equal(s->initializer, pthread_self())) return;
      while (s->initialized != State::DONE) pthread_cond_wait(&initialized, &lock.mutex);
    }
    if (s->initialized == State::DONE) return;
    s->initializer = pthread_self(); s->initialized = State::RUNNING;
  }
  struct Finish { State *s; ~Finish() { { Guard g(lock); s->initialized = State::DONE; } pthread_cond_broadcast(&initialized); } } finish{s};
  ((void (*)(Class, SEL))objc_msgSend)(cls(c), @selector(initialize));
}

static bool resolve(ClassObject *c, SEL name) {
  State *s = state(c);
  static const SEL instance = selector("resolveInstanceMethod:"), klass = selector("resolveClassMethod:");
  if (name == instance || name == klass || !find_method(class_of(s->instance_class), instance)) return false;
  auto ask = (BOOL (*)(Class, SEL, SEL))objc_msgSend;
  return ask(cls(s->instance_class), s->meta ? klass : instance, name);
}

// Called by the messenger. Returns null for a method that does not exist.
static IMP lookup(void *receiver, ClassObject *c, SEL name) {
  State *s = state(c);
  if (s->meta && receiver && class_of(receiver) == c) state((ClassObject *)receiver);
  bool ready = state(s->instance_class)->initialized.load(std::memory_order_acquire) == State::DONE;
  if (!ready) {
    initialize(c);
    ready = state(s->instance_class)->initialized.load(std::memory_order_acquire) == State::DONE;
  }
  objc_method *m;
  for (int attempt = 0; attempt < 2; attempt++) {
    {
      Guard g(lock);
      if ((m = find_method(c, name))) {
        // Other threads wait for a running +initialize only without a cache.
        if (ready) fill(c, name, m->imp);
        return m->imp;
      }
    }
    if (attempt == 0) resolve(c, name);
  }
  return nullptr;
}

static void unknown(id receiver, SEL name) {
  ClassObject *c = class_of((__bridge void *)receiver);
  fatal("%c[%s %s]: unrecognized selector sent to %p", state(c)->meta ? '+' : '-', state(c)->name.c_str(), sel_getName(name), (__bridge void *)receiver);
}
static void *forward_handler = (void *)unknown, *forward_stret_handler = (void *)unknown;

extern "C" IMP mxe_objc_lookup(void **receiver, SEL name, ClassObject *c) {
  IMP imp = lookup(*receiver, c, name);
  if (imp) return imp;
#if defined(__x86_64__)
  // The place of the receiver tells which registers the message uses.
  return ((uintptr_t)receiver & 15) == 8 ? (IMP)_objc_msgForward : (IMP)_objc_msgForward_stret;
#else
  return (IMP)_objc_msgForward;
#endif
}
static void *forward(void **receiver, SEL name, void *send, void *handler) {
  static const SEL target = selector("forwardingTargetForSelector:");
  ClassObject *c = class_of(*receiver);
  if (name != target && find_method(c, target)) {
    id other = ((id (*)(id, SEL, SEL))objc_msgSend)(object(*receiver), target, name);
    if (other && (__bridge void *)other != *receiver) { *receiver = (__bridge void *)other; return send; }
  }
  return handler;
}
extern "C" void *mxe_objc_forward(void **receiver, SEL name) { return forward(receiver, name, (void *)objc_msgSend, forward_handler); }
#if defined(__x86_64__)
extern "C" void *mxe_objc_forward_stret(void **receiver, SEL name) { return forward(receiver, name, (void *)objc_msgSend_stret, forward_stret_handler); }
#endif

// ---- images

template <class T, class F> static void each_section(const mach_header_64 *header, intptr_t slide, const char *name, F f) {
  auto at = (const char *)(header + 1);
  for (uint32_t i = 0; i < header->ncmds; i++) {
    auto command = (const uint32_t *)at;
    if (command[0] == 0x19) {  // LC_SEGMENT_64
      uint32_t count = *(const uint32_t *)(at + 64);
      for (uint32_t k = 0; k < count; k++) {
        const char *s = at + 72 + k * 80;
        if (std::strncmp(s, name, 16)) continue;
        auto data = (T *)(*(const uint64_t *)(s + 32) + slide);
        f(data, *(const uint64_t *)(s + 40) / sizeof(T));
      }
    }
    at += command[1];
  }
}
template <class T, class F> static void each_entry(const mach_header_64 *header, intptr_t slide, const char *name, F f) {
  each_section<T>(header, slide, name, [&](T *list, size_t count) { for (size_t i = 0; i < count; i++) f(list[i]); });
}

struct Image { const mach_header_64 *header; intptr_t slide; };
static bool waits_for_swift(ClassObject *c) {
  // Small numbers in the first word are stubs, see swift.mm.
  uintptr_t first = c->isa.load(std::memory_order_relaxed); if (first && first < 16) return true;
  for (; c && !c->state; c = c->superclass) if (c->image_data()->flags & RO_SWIFT_COMPLETES) return true;
  return false;
}
static void attach_category(const CategoryData *category, bool class_properties) {
  ClassObject *c = category->cls;
  if (!c) return;  // of a class that this system does not have
  if (waits_for_swift(c)) tables().later[c].push_back({category, class_properties}); else attach_category(c, category, class_properties);
}
static void attach_category(ClassObject *c, const CategoryData *category, bool class_properties) {
  State *s = realize(c), *meta = realize(class_of(c));
  each_method(category->instance, [&](SEL n, const char *t, IMP i) { add_method(s, n, t, i); });
  each_method(category->meta, [&](SEL n, const char *t, IMP i) { add_method(meta, n, t, i); });
  add_protocols(s, category->protocols); add_properties(s, category->properties);
  if (class_properties) add_properties(meta, category->class_properties);
  flush(c); flush(class_of(c));
}
extern "C" void _dyld_register_func_for_add_image(void (*)(const mach_header *, intptr_t));
extern "C" void _mxe_register_func_for_start_image(void (*)(const mach_header *, intptr_t));

static void add_image(const mach_header *h, intptr_t slide) {
  Guard g(lock);
  auto header = (const mach_header_64 *)h;
  each_entry<const char *>(header, slide, "__objc_selrefs", [](const char *&ref) {
    SEL s = intern(ref, false);
    if ((const char *)s != ref) ref = (const char *)s;
  });
  each_entry<ProtocolData *>(header, slide, "__objc_protolist", [](ProtocolData *&p) {
    if (tables().protocols.emplace(p->name, p).second) p->isa = cls(&OBJC_CLASS_$_Protocol);
  });
  each_entry<ProtocolData *>(header, slide, "__objc_protorefs", [](ProtocolData *&p) {
    if (ProtocolData *first = canonical(p); first != p) p = first;
  });
  each_entry<ClassObject *>(header, slide, "__objc_classlist", [](ClassObject *&c) {
    const char *name = c->image_data()->name;
    if (!tables().classes.emplace(name, c).second) std::fprintf(stderr, "objc: class %s exists twice, one of them is used\n", name);
  });
  uint32_t flags = 0;
  each_section<uint32_t>(header, slide, "__objc_imageinfo", [&](uint32_t *info, size_t count) { if (count > 1) flags = info[1]; });
  each_entry<CategoryData *>(header, slide, "__objc_catlist", [&](CategoryData *&c) { attach_category(c, flags & 0x40); });
  each_entry<CategoryData *>(header, slide, "__objc_catlist2", [&](CategoryData *&c) { attach_category(c, flags & 0x40); });
  // These have a +load method and must exist before it runs.
  each_entry<ClassObject *>(header, slide, "__objc_nlclslist", [](ClassObject *&c) { realize(c); });
}

static void load(ClassObject *c) {
  static std::unordered_map<ClassObject *, bool> &loaded = forever<std::unordered_map<ClassObject *, bool>>();
  if (!c || std::exchange(loaded[c], true)) return;
  load(c->superclass);
  Class k = cls(c);
  bool found = false;
  // Only the method of the class itself, not one of a category.
  each_method(class_of(c)->image_data()->methods, [&](SEL n, const char *, IMP imp) {
    if (n == @selector(load) && !std::exchange(found, true)) ((void (*)(Class, SEL))imp)(k, n);
  });
}
// Runs the +load methods of an image before its other constructors.
static void start_image(const mach_header *h, intptr_t slide) {
  auto header = (const mach_header_64 *)h;
  each_entry<ClassObject *>(header, slide, "__objc_nlclslist", [](ClassObject *&c) { load(c); });
  each_entry<CategoryData *>(header, slide, "__objc_nlcatlist", [](CategoryData *&c) {
    if (c->cls) each_method(c->meta, [&](SEL n, const char *, IMP imp) { if (n == @selector(load)) ((void (*)(Class, SEL))imp)(cls(c->cls), n); });
  });
}
__attribute__((constructor)) static void start() {
  _dyld_register_func_for_add_image(add_image);
  start_blocks();
  _mxe_register_func_for_start_image(start_image);
}

static State *known(Class c) { return c ? state(raw(c)) : nullptr; }
template <class T> static T *copy_list(const std::vector<T> &list, unsigned *count) {
  if (count) *count = (unsigned)list.size();
  if (list.empty()) return nullptr;
  auto out = (T *)calloc(list.size() + 1, sizeof(T));
  std::copy(list.begin(), list.end(), out);
  return out;
}
static ProtocolData *raw(Protocol *p) { return (ProtocolData *)(__bridge void *)p; }
static Protocol *protocol(ProtocolData *p) { return (__bridge Protocol *)(void *)p; }
static bool conforms(ProtocolData *p, const char *name) {
  if (!std::strcmp(p->name, name)) return true;
  if (p->protocols) for (uintptr_t i = 0; i < p->protocols->count; i++) if (conforms(canonical(p->protocols->first[i]), name)) return true;
  return false;
}
static const MethodList *protocol_methods(ProtocolData *p, bool required, bool instance) {
  return required ? (instance ? p->instance : p->cls) : (instance ? p->optional_instance : p->optional_class);
}
static ClassObject *make_class(ClassObject *c, const char *name, bool meta) {
  auto data = new ClassData{};
  data->flags = meta ? RO_META : 0; data->name = strdup(name);
  c->data = (uintptr_t)data; c->cache = &empty_cache;
  return c;
}
static const char *encode(const objc_property_attribute_t *list, unsigned count) {
  std::string s;
  for (unsigned i = 0; i < count; i++) {
    if (!list[i].name || !*list[i].name) continue;
    if (!s.empty()) s += ',';
    if (std::strlen(list[i].name) > 1) s += '"' + std::string(list[i].name) + '"'; else s += list[i].name;
    s += list[i].value ? list[i].value : "";
  }
  return strdup(s.c_str());
}
// Skips one type of a method description, with its qualifiers.
static const char *skip_type(const char *t) {
  while (*t && std::strchr("rnNoORVAj", *t)) t++;
  switch (*t) {
    case 0: return t;
    case '^': return skip_type(t + 1);
    case '@':
      if (t[1] == '?') { t += 2; if (*t != '<') return t; } else if (t[1] == '"') { return std::strchr(t + 2, '"') + 1; } else return t + 1;
      [[fallthrough]];
    case '{': case '(': case '[': {
      int depth = 0;
      do {
        if (*t == '"') { t = std::strchr(t + 1, '"'); if (!t) return ""; }
        else if (std::strchr("{([<", *t)) depth++; else if (std::strchr("})]>", *t)) depth--;
        t++;
      } while (depth && *t);
      return t;
    }
    case 'b': t++; while (std::isdigit(*t)) t++; return t;
    default: return t + 1;
  }
}
static std::vector<std::string> split_types(const char *t) {
  std::vector<std::string> all;
  while (t && *t) {
    const char *end = skip_type(t);
    all.emplace_back(t, end);
    while (*end == '-' || *end == '+' || std::isdigit(*end)) end++;
    if (end == t) break;
    t = end;
  }
  return all;
}
}  // namespace mxe
namespace mxe { extern "C" __attribute__((visibility("default"))) ClassObject *mxe_small_classes[16] = {}; }
using namespace mxe;

@implementation Protocol
- (BOOL)isEqual:(id)other { return [other isKindOfClass:[Protocol class]] && protocol_isEqual(self, other); }
- (NSUInteger)hash { return std::hash<std::string_view>()(protocol_getName(self)); }
- (const char *)name { return protocol_getName(self); }
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
@end

const char *sel_getName(SEL s) { return s ? (const char *)s : "<null selector>"; }
SEL sel_registerName(const char *n) { return n ? selector(n) : nullptr; }
SEL sel_getUid(const char *n) { return sel_registerName(n); }
BOOL sel_isEqual(SEL a, SEL b) { return a == b; }
BOOL sel_isMapped(SEL s) { Guard g(lock); auto &n = forever<Selectors>().names; auto f = s ? n.find((const char *)s) : n.end(); return f != n.end() && f->second == (const char *)s; }

Class object_getClass(id o) { return o ? cls(class_of((__bridge void *)o)) : nil; }
const char *object_getClassName(id o) { return class_getName(object_getClass(o)); }
BOOL object_isClass(id o) { return o && !!(class_of((__bridge void *)o)->image_data()->flags & RO_META); }
Class object_setClass(id o, Class c) {
  if (!o) return nil;
  initialize(raw(c));
  auto &isa = raw(o)->isa;
  uintptr_t old = isa.load();
  while (!isa.compare_exchange_weak(old, (old & ~CLASS_MASK) | (uintptr_t)raw(c))) {}
  return cls((ClassObject *)(old & CLASS_MASK));
}
void *object_getIndexedIvars(id o) { return o ? (char *)(__bridge void *)o + ((class_getInstanceSize(object_getClass(o)) + 7) & ~7ul) : nullptr; }
static id *slot(id o, Ivar v) { return (id *)((char *)(__bridge void *)o + ivar_getOffset(v)); }
static bool is_weak(id o, Ivar v) {
  // The layout lists pairs of words to skip and words that are weak.
  for (ClassObject *c = class_of((__bridge void *)o); c; c = c->superclass) {
    State *s = state(c);
    if (std::find(s->ivars.begin(), s->ivars.end(), v) == s->ivars.end()) continue;
    size_t word = (ivar_getOffset(v) - s->start) / 8, at = 0;
    for (auto p = s->weak_layout; p && *p; p++) {
      at += *p >> 4;
      if (word >= at && word < at + (*p & 15)) return true;
      at += *p & 15;
    }
  }
  return false;
}
id object_getIvar(id o, Ivar v) { return !o || !v ? nil : is_weak(o, v) ? objc_loadWeak(slot(o, v)) : *slot(o, v); }
void object_setIvar(id o, Ivar v, id x) {
  if (!o || !v) return;
  if (is_weak(o, v)) objc_storeWeak(slot(o, v), x); else *slot(o, v) = x;
}
OBJC_EXPORT void objc_storeStrong(id *, id);
void object_setIvarWithStrongDefault(id o, Ivar v, id x) {
  if (!o || !v) return;
  if (is_weak(o, v)) objc_storeWeak(slot(o, v), x); else objc_storeStrong(slot(o, v), x);
}
Ivar object_getInstanceVariable(id o, const char *n, void **out) { Ivar v = o ? class_getInstanceVariable(object_getClass(o), n) : nullptr; if (out) *out = v ? (__bridge void *)object_getIvar(o, v) : nullptr; return v; }
Ivar object_setInstanceVariable(id o, const char *n, void *x) { Ivar v = o ? class_getInstanceVariable(object_getClass(o), n) : nullptr; if (v) object_setIvar(o, v, object(x)); return v; }

Class objc_lookUpClass(const char *n) {
  if (!n) return nil;
  ClassObject *c = class_named(n); if (!c) c = class_named(swift_stored(n, false).c_str());
  return c ? (realize(c), cls(c)) : swift_class(n);
}
Class objc_getClass(const char *n) { return objc_lookUpClass(n); }
Class objc_getRequiredClass(const char *n) { Class c = objc_lookUpClass(n); if (!c) fatal("class %s is required", n); return c; }
Class objc_getMetaClass(const char *n) { return object_getClass((id)objc_lookUpClass(n)); }
static std::vector<Class> all_classes() {
  std::vector<Class> v; { Guard g(lock); for (auto &c : tables().classes) v.push_back(cls(c.second)); }
  for (Class c : v) realize(raw(c));
  return v;
}
int objc_getClassList(Class *out, int room) { auto v = all_classes(); if (out) for (int i = 0; i < room && i < (int)v.size(); i++) out[i] = v[i]; return (int)v.size(); }
Class *objc_copyClassList(unsigned *n) { return copy_list(all_classes(), n); }
extern "C" int dladdr(const void *, void *);
const char *class_getImageName(Class c) { return image_of(c); }
const char **objc_copyClassNamesForImage(const char *image, unsigned *n) {
  std::vector<const char *> v;
  for (Class c : all_classes()) if (const char *i = class_getImageName(c); i && !std::strcmp(i, image)) v.push_back(class_getName(c));
  return copy_list(v, n);
}
extern "C" uint32_t _dyld_image_count(void); extern "C" const char *_dyld_get_image_name(uint32_t);
const char **objc_copyImageNames(unsigned *n) { std::vector<const char *> v; for (uint32_t i = 0; i < _dyld_image_count(); i++) v.push_back(_dyld_get_image_name(i)); return copy_list(v, n); }

const char *class_getName(Class c) { return c ? known(c)->name.c_str() : "nil"; }
BOOL class_isMetaClass(Class c) { return c && known(c)->meta; }
Class class_getSuperclass(Class c) { return c ? cls(raw(c)->superclass) : nil; }
Class class_setSuperclass(Class c, Class to) {
  Guard g(lock);
  State *s = known(c); ClassObject *old = raw(c)->superclass;
  auto move = [](ClassObject *c, ClassObject *from, ClassObject *to) { if (from) std::erase(state(from)->subclasses, c); if (to) state(to)->subclasses.push_back(c); c->superclass = to; flush(c); if (to && state(to)->custom_counting) set_custom_counting(c); };
  move(raw(c), old, raw(to));
  if (!s->meta) move(class_of(raw(c)), old ? class_of(old) : nullptr, class_of(raw(to)));
  return cls(old);
}
int class_getVersion(Class c) { return c ? known(c)->version : 0; }
void class_setVersion(Class c, int v) { if (c) known(c)->version = v; }
size_t class_getInstanceSize(Class c) { return c ? (known(c)->size + 7) & ~7ul : 0; }
Ivar class_getInstanceVariable(Class c, const char *n) { Guard g(lock); for (auto o = raw(c); o; o = o->superclass) for (auto v : state(o)->ivars) if (v->name && !std::strcmp(v->name, n)) return v; return nullptr; }
Ivar class_getClassVariable(Class c, const char *n) { return c ? class_getInstanceVariable(object_getClass((id)c), n) : nullptr; }
Ivar *class_copyIvarList(Class c, unsigned *n) { Guard g(lock); return copy_list(c ? known(c)->ivars : std::vector<Ivar>(), n); }
Method class_getInstanceMethod(Class c, SEL s) {
  if (!c || !s) return nullptr;
  { Guard g(lock); if (auto m = find_method(raw(c), s)) return m; }
  resolve(raw(c), s);
  Guard g(lock); return find_method(raw(c), s);
}
Method class_getClassMethod(Class c, SEL s) { return c ? class_getInstanceMethod(class_isMetaClass(c) ? c : object_getClass((id)c), s) : nullptr; }
IMP class_getMethodImplementation(Class c, SEL s) { if (!c || !s) return nullptr; IMP i = lookup(nullptr, raw(c), s); return i ? i : (IMP)_objc_msgForward; }
#if defined(__x86_64__)
IMP class_getMethodImplementation_stret(Class c, SEL s) { if (!c || !s) return nullptr; IMP i = lookup(nullptr, raw(c), s); return i ? i : (IMP)_objc_msgForward_stret; }
#endif
BOOL class_respondsToSelector(Class c, SEL s) { return c && s && class_getInstanceMethod(c, s); }
Method *class_copyMethodList(Class c, unsigned *n) { Guard g(lock); std::vector<Method> v; if (c) for (auto m : known(c)->own_methods) v.push_back(m); std::reverse(v.begin(), v.end()); return copy_list(v, n); }
BOOL class_conformsToProtocol(Class c, Protocol *p) { Guard g(lock); if (c && p) for (auto x : known(c)->protocols) if (conforms(x, raw(p)->name)) return YES; return NO; }
Protocol *__unsafe_unretained *class_copyProtocolList(Class c, unsigned *n) { Guard g(lock); return (Protocol **)copy_list(c ? known(c)->protocols : std::vector<ProtocolData *>(), n); }
objc_property_t class_getProperty(Class c, const char *n) { Guard g(lock); for (auto o = raw(c); o && n; o = o->superclass) for (auto p : state(o)->properties) if (!std::strcmp(p->name, n)) return p; return nullptr; }
objc_property_t *class_copyPropertyList(Class c, unsigned *n) { Guard g(lock); return copy_list(c ? known(c)->properties : std::vector<objc_property_t>(), n); }
const uint8_t *class_getIvarLayout(Class c) { return c ? known(c)->layout : nullptr; }
const uint8_t *class_getWeakIvarLayout(Class c) { return c ? known(c)->weak_layout : nullptr; }
void class_setIvarLayout(Class c, const uint8_t *l) { if (c) known(c)->layout = l ? (uint8_t *)strdup((const char *)l) : nullptr; }
void class_setWeakIvarLayout(Class c, const uint8_t *l) { if (c) known(c)->weak_layout = l ? (uint8_t *)strdup((const char *)l) : nullptr; }

BOOL class_addMethod(Class c, SEL s, IMP i, const char *t) {
  if (!c || !s) return NO;
  Guard g(lock); State *k = known(c);
  if (k->methods.count(s)) return NO;
  add_method(k, s, t ? strdup(t) : "", i); flush(raw(c)); return YES;
}
IMP method_setImplementation(Method m, IMP i) {
  // Qt puts back methods that it never replaced, and has no function for them.
  if (!m || !i) return nullptr;
  Guard g(lock); IMP old = std::exchange(m->imp, i);
  // The method does not know its class, so every cache that has it goes.
  for (auto &c : tables().classes) if (c.second->state.load() && !c.second->superclass) { flush(c.second); flush(class_of(c.second)); }
  if (counts_references(m->name)) for (auto &c : tables().classes) if (State *s = c.second->state) if (auto f = s->methods.find(m->name); f != s->methods.end() && f->second == m) set_custom_counting(c.second);
  return old;
}
IMP class_replaceMethod(Class c, SEL s, IMP i, const char *t) {
  if (!c || !s) return nullptr;
  Guard g(lock); auto &m = known(c)->methods;
  if (auto f = m.find(s); f != m.end()) { IMP old = method_setImplementation(f->second, i); flush(raw(c)); return old; }
  class_addMethod(c, s, i, t); return nullptr;
}
void method_exchangeImplementations(Method a, Method b) { if (!a || !b) return; Guard g(lock); IMP i = a->imp; method_setImplementation(a, method_setImplementation(b, i)); }
BOOL class_addIvar(Class c, const char *n, size_t size, uint8_t align, const char *t) {
  if (!c) return NO;
  Guard g(lock); State *s = known(c);
  if (s->registered || s->meta || (n && class_getInstanceVariable(c, n))) return NO;
  uint32_t mask = (1u << align) - 1, at = (s->size + mask) & ~mask;
  s->ivars.push_back(new objc_ivar{(int32_t *)new int64_t(at), n ? strdup(n) : nullptr, t ? strdup(t) : nullptr, align, (uint32_t)size});
  s->size = at + (uint32_t)size; return YES;
}
BOOL class_addProtocol(Class c, Protocol *p) { if (!c || !p || class_conformsToProtocol(c, p)) return NO; Guard g(lock); known(c)->protocols.push_back(raw(p)); return YES; }
BOOL class_addProperty(Class c, const char *n, const objc_property_attribute_t *a, unsigned k) {
  if (!c || !n) return NO;
  Guard g(lock); for (auto p : known(c)->properties) if (!std::strcmp(p->name, n)) return NO;
  known(c)->properties.push_back(new objc_property{strdup(n), encode(a, k)}); return YES;
}
void class_replaceProperty(Class c, const char *n, const objc_property_attribute_t *a, unsigned k) {
  if (!c || !n) return;
  Guard g(lock); for (auto &p : known(c)->properties) if (!std::strcmp(p->name, n)) { p = new objc_property{p->name, encode(a, k)}; return; }
  class_addProperty(c, n, a, k);
}

static void call_constructors(ClassObject *c, void *o) {
  if (!c || !state(c)->constructs) return;
  call_constructors(c->superclass, o);
  auto &m = state(c)->methods; static const SEL s = selector(".cxx_construct");
  if (auto f = m.find(s); f != m.end()) ((id (*)(id, SEL))f->second->imp)(object(o), s);
}
id objc_constructInstance(Class c, void *bytes) {
  if (!c || !bytes) return nil;
  State *s = known(c); raw(object(bytes))->isa = (uintptr_t)raw(c);
  if (s->constructs) call_constructors(raw(c), bytes);
  return object(bytes);
}
id class_createInstance(Class c, size_t extra) {
  if (!c) return nil;
  void *o = calloc(1, std::max<size_t>(class_getInstanceSize(c) + extra, 16));
  return o ? objc_constructInstance(c, o) : nil;
}
void *objc_destructInstance(id o) {
  if (!o) return nullptr;
  ClassObject *c = class_of((__bridge void *)o);
  static const SEL s = selector(".cxx_destruct");
  for (; c && state(c)->destructs; c = c->superclass) if (auto f = state(c)->methods.find(s); f != state(c)->methods.end()) ((void (*)(id, SEL))f->second->imp)(o, s);
  if (raw(o)->isa & ATTACHED) remove_attached(o);
  return (__bridge void *)o;
}
id object_dispose(id o) { free(objc_destructInstance(o)); return nil; }
id object_copy(id o, size_t extra) {
  if (!o) return nil;
  id n = class_createInstance(object_getClass(o), extra);
  std::memcpy((char *)(__bridge void *)n + 8, (char *)(__bridge void *)o + 8, class_getInstanceSize(object_getClass(o)) - 8 + extra);
  return n;
}

Class objc_initializeClassPair(Class super, const char *name, Class c, Class m) {
  Guard g(lock);
  ClassObject *k = make_class(raw(c), name, false), *meta = make_class(raw(m), name, true), *parent = raw(super);
  k->isa = (uintptr_t)meta; k->superclass = parent;
  meta->isa = parent ? (uintptr_t)class_of(class_of(parent)) : (uintptr_t)meta;
  meta->superclass = parent ? class_of(parent) : k;
  auto start = parent ? state(parent)->size : 8;
  auto data = (ClassData *)k->data; data->start = data->size = start;
  auto meta_data = (ClassData *)meta->data; meta_data->start = meta_data->size = sizeof(ClassObject);
  State *s = realize(k); s->dynamic = true; s->registered = false;
  state(meta)->dynamic = true;
  return c;
}
Class objc_allocateClassPair(Class super, const char *name, size_t extra) {
  if (!name || objc_lookUpClass(name)) return nil;
  return objc_initializeClassPair(super, name, cls((ClassObject *)calloc(1, sizeof(ClassObject) + extra)), cls((ClassObject *)calloc(1, sizeof(ClassObject) + extra)));
}
void objc_registerClassPair(Class c) { if (!c) return; Guard g(lock); known(c)->registered = true; tables().classes.emplace(known(c)->data->name, raw(c)); }
Class objc_readClassPair(Class c, const objc_image_info *) { if (c) { Guard g(lock); realize_now(raw(c)); if (auto n = known(c)->data->name) tables().classes.emplace(n, raw(c)); } return c; }
void objc_disposeClassPair(Class c) {
  if (!c) return;
  Guard g(lock); State *s = known(c);
  if (!s->dynamic) return;
  if (auto f = tables().classes.find(s->data->name); f != tables().classes.end() && f->second == raw(c)) tables().classes.erase(f);
  if (raw(c)->superclass) { std::erase(state(raw(c)->superclass)->subclasses, raw(c)); std::erase(state(class_of(raw(c))->superclass)->subclasses, class_of(raw(c))); }
}
Class objc_duplicateClass(Class c, const char *name, size_t extra) {
  Class n = objc_allocateClassPair(class_getSuperclass(c), name, extra);
  if (!n) return nil;
  Guard g(lock); State *from = known(c), *to = known(n);
  to->ivars = from->ivars; to->properties = from->properties; to->protocols = from->protocols; to->size = from->size; to->start = from->start;
  to->layout = from->layout; to->weak_layout = from->weak_layout; to->constructs = from->constructs; to->destructs = from->destructs;
  for (auto m : from->own_methods) add_method(to, m->name, m->types, m->imp);
  objc_registerClassPair(n); copied(c, n); return n;
}

SEL method_getName(Method m) { return m ? m->name : nullptr; }
IMP method_getImplementation(Method m) { return m ? m->imp : nullptr; }
const char *method_getTypeEncoding(Method m) { return m ? m->types : nullptr; }
unsigned method_getNumberOfArguments(Method m) { auto n = split_types(m ? m->types : "").size(); return n ? (unsigned)n - 1 : 0; }
char *method_copyReturnType(Method m) { return method_copyArgumentType(m, -1u); }
char *method_copyArgumentType(Method m, unsigned i) { auto t = split_types(m ? m->types : ""); return i + 1 < t.size() ? strdup(t[i + 1].c_str()) : nullptr; }
void method_getArgumentType(Method m, unsigned i, char *out, size_t room) { char *t = method_copyArgumentType(m, i); if (room) strncpy(out, t ? t : "", room); free(t); }
void method_getReturnType(Method m, char *out, size_t room) { method_getArgumentType(m, -1u, out, room); }
objc_method_description *method_getDescription(Method m) { return (objc_method_description *)m; }
const char *ivar_getName(Ivar v) { return v ? v->name : nullptr; }
const char *ivar_getTypeEncoding(Ivar v) { return v ? v->type : nullptr; }
ptrdiff_t ivar_getOffset(Ivar v) { return v && v->offset ? *v->offset : 0; }

const char *property_getName(objc_property_t p) { return p->name; }
const char *property_getAttributes(objc_property_t p) { return p ? p->attributes : ""; }
objc_property_attribute_t *property_copyAttributeList(objc_property_t p, unsigned *n) {
  // One block of memory: the list, then the strings.
  std::vector<std::pair<std::string, std::string>> all;
  for (const char *a = p ? p->attributes : ""; *a;) {
    std::string name;
    if (*a == '"') { const char *e = std::strchr(++a, '"'); if (!e) break; name.assign(a, e); a = e + 1; } else name = *a++;
    const char *e = a; int depth = 0; bool quoted = false;
    for (; *e && (*e != ',' || depth || quoted); e++) { if (*e == '"') quoted = !quoted; else if (std::strchr("{(<[", *e)) depth++; else if (std::strchr("})>]", *e)) depth--; }
    all.emplace_back(name, std::string(a, e)); a = *e ? e + 1 : e;
  }
  if (n) *n = (unsigned)all.size();
  if (all.empty()) return nullptr;
  size_t size = (all.size() + 1) * sizeof(objc_property_attribute_t), at = size;
  for (auto &x : all) size += x.first.size() + x.second.size() + 2;
  auto out = (objc_property_attribute_t *)calloc(1, size);
  auto put = [&](const std::string &s) { char *t = (char *)out + at; std::memcpy(t, s.c_str(), s.size() + 1); at += s.size() + 1; return t; };
  for (size_t i = 0; i < all.size(); i++) { out[i].name = put(all[i].first); out[i].value = put(all[i].second); }
  return out;
}
char *property_copyAttributeValue(objc_property_t p, const char *n) {
  unsigned count = 0; auto list = property_copyAttributeList(p, &count); char *out = nullptr;
  for (unsigned i = 0; i < count && !out; i++) if (!std::strcmp(list[i].name, n)) out = strdup(list[i].value);
  free(list); return out;
}

Protocol *objc_getProtocol(const char *n) { if (!n) return nil; Guard g(lock); auto f = tables().protocols.find(n); if (f == tables().protocols.end()) f = tables().protocols.find(swift_stored(n, true)); return f == tables().protocols.end() ? nil : protocol(f->second); }
Protocol *__unsafe_unretained *objc_copyProtocolList(unsigned *n) { Guard g(lock); std::vector<ProtocolData *> v; for (auto &p : tables().protocols) v.push_back(p.second); return (Protocol **)copy_list(v, n); }
BOOL protocol_conformsToProtocol(Protocol *a, Protocol *b) { Guard g(lock); return a && b && conforms(raw(a), raw(b)->name); }
BOOL protocol_isEqual(Protocol *a, Protocol *b) { return a == b || (a && b && !std::strcmp(raw(a)->name, raw(b)->name)); }
const char *protocol_getName(Protocol *p) { return !p ? "nil" : std::strncmp(raw(p)->name, "_TtP", 4) ? raw(p)->name : (const char *)selector(swift_shown(raw(p)->name).c_str()); }
objc_method_description protocol_getMethodDescription(Protocol *p, SEL s, BOOL required, BOOL instance) {
  objc_method_description out{};
  if (!p) return out;
  Guard g(lock);
  each_method(protocol_methods(raw(p), required, instance), [&](SEL n, const char *t, IMP) { if (n == s) out = {n, (char *)t}; });
  if (auto l = raw(p)->protocols) for (uintptr_t i = 0; i < l->count && !out.name; i++) out = protocol_getMethodDescription(protocol(canonical(l->first[i])), s, required, instance);
  return out;
}
objc_method_description *protocol_copyMethodDescriptionList(Protocol *p, BOOL required, BOOL instance, unsigned *n) {
  std::vector<objc_method_description> v; Guard g(lock);
  if (p) each_method(protocol_methods(raw(p), required, instance), [&](SEL s, const char *t, IMP) { v.push_back({s, (char *)t}); });
  return copy_list(v, n);
}
objc_property_t *protocol_copyPropertyList(Protocol *p, unsigned *n) { std::vector<objc_property_t> v; if (p && raw(p)->properties) for (uint32_t i = 0; i < raw(p)->properties->count; i++) v.push_back(&raw(p)->properties->first[i]); return copy_list(v, n); }
objc_property_t protocol_getProperty(Protocol *p, const char *n, BOOL, BOOL) { if (p && raw(p)->properties) for (uint32_t i = 0; i < raw(p)->properties->count; i++) if (!std::strcmp(raw(p)->properties->first[i].name, n)) return &raw(p)->properties->first[i]; return nullptr; }
Protocol *__unsafe_unretained *protocol_copyProtocolList(Protocol *p, unsigned *n) { Guard g(lock); std::vector<ProtocolData *> v; if (p && raw(p)->protocols) for (uintptr_t i = 0; i < raw(p)->protocols->count; i++) v.push_back(canonical(raw(p)->protocols->first[i])); return (Protocol **)copy_list(v, n); }

void objc_setForwardHandler(void *f, void *stret) { forward_handler = f; forward_stret_handler = stret; }
static void (*mutation_handler)(id);
void objc_setEnumerationMutationHandler(void (*f)(id)) { mutation_handler = f; }
void objc_enumerationMutation(id o) { if (mutation_handler) mutation_handler(o); else fatal("a collection changed during its enumeration"); }

// ---- blocks as methods

// A page of code follows a page of data. Each piece of code takes its block
// from the same place of the page before and jumps to the function there.
namespace {
struct Trampoline { void *block; void *invoke; void *unused[2]; };
struct Trampolines { std::vector<Trampoline *> normal, indirect; };
}
#if defined(__x86_64__)
static void write_code(uint8_t *at, bool stret) {
  // The arguments (object, selector, ...) become (block, object, ...).
  static const uint8_t normal[] = {0x48, 0x89, 0xfe, 0x48, 0x8b, 0x3d}, indirect[] = {0x48, 0x89, 0xf2, 0x48, 0x8b, 0x35};
  std::memcpy(at, stret ? indirect : normal, 6);
  int32_t to_block = -4096 - 10; std::memcpy(at + 6, &to_block, 4);
  static const uint8_t jump[] = {0xff, 0x25}; std::memcpy(at + 10, jump, 2);
  int32_t to_invoke = -4096 + 8 - 16; std::memcpy(at + 12, &to_invoke, 4);
}
#elif defined(__aarch64__)
static void write_code(uint8_t *at, bool) {
  // mov x1, x0; ldr x0, block; ldr x16, invoke; br x16
  auto load = [](int reg, int distance) { return 0x58000000u | (uint32_t(distance / 4) & 0x7ffff) << 5 | uint32_t(reg); };
  const uint32_t code[] = {0xaa0003e1, load(0, -4096 - 4), load(16, -4096 + 8 - 8), 0xd61f0200};
  std::memcpy(at, code, sizeof code); __builtin___clear_cache((char *)at, (char *)at + sizeof code);
}
#endif
static Trampoline *trampoline(bool stret) {
  auto &all = forever<Trampolines>(); auto &list = stret ? all.indirect : all.normal;
  if (list.empty()) {
    auto page = (uint8_t *)mmap(nullptr, 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (page == MAP_FAILED) fatal("no memory for a method");
    for (int i = 0; i < 4096; i += 32) { write_code(page + 4096 + i, stret); list.push_back((Trampoline *)(page + i)); }
    if (mprotect(page + 4096, 4096, PROT_READ | PROT_EXEC)) fatal("no memory for a method");
  }
  auto t = list.back(); list.pop_back(); return t;
}
static std::unordered_map<IMP, Trampoline *> &block_methods() { return forever<std::unordered_map<IMP, Trampoline *>>(); }
IMP imp_implementationWithBlock(id block) {
  auto b = (Block_layout *)_Block_copy((__bridge void *)block);
  Guard g(lock);
  auto t = trampoline(b->flags & BLOCK_USE_STRET);
  t->block = b; t->invoke = (void *)b->invoke;
  IMP imp = (IMP)((char *)t + 4096); block_methods()[imp] = t; return imp;
}
id imp_getBlock(IMP i) { Guard g(lock); auto f = block_methods().find(i); return f == block_methods().end() ? nil : object(f->second->block); }
BOOL imp_removeBlock(IMP i) {
  void *block;
  { Guard g(lock); auto f = block_methods().find(i); if (f == block_methods().end()) return NO; block = f->second->block; f->second->block = nullptr; block_methods().erase(f); }
  _Block_release(block); return YES;
}
