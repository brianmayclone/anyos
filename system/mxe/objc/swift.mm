// What the Swift runtime asks of this one: names in Swift's spelling, classes whose names or
// contents it makes up at run time, and stubs that stand for such classes until then.
#include "runtime.h"
#include <cstring>
#include <dlfcn.h>
#include <string_view>

using namespace mxe;

using ClassHook = objc_hook_getClass; using ImageHook = objc_hook_getImageName; using NameHook = objc_hook_lazyClassNamer;
using CopyHook = void (*)(Class from, Class to);
static BOOL no_class(const char *, Class *out) { *out = nil; return NO; }
static BOOL own_image(Class c, const char **out) {
  Dl_info info = {};
  if (!c || !dladdr((__bridge void *)c, &info)) return NO;
  *out = info.dli_fname;
  return YES;
}
static const char *no_name(Class) { return nullptr; }
static constinit std::atomic<ClassHook> class_hook{no_class};
static constinit std::atomic<ImageHook> image_hook{own_image};
static constinit std::atomic<NameHook> name_hook{no_name};
static constinit std::atomic<CopyHook> copy_hook{nullptr};

namespace mxe {
// Swift's old names of classes on the top level: _TtC6Module5Class is Module.Class, and "s" is the module Swift.
static bool part(std::string_view &text, std::string &out) {
  size_t length = 0, digits = 0;
  while (digits < text.size() && text[digits] >= '0' && text[digits] <= '9' && length < 10000) length = length * 10 + (text[digits++] - '0');
  if (!digits || text[0] == '0' || length > text.size() - digits) return false;
  out = text.substr(digits, length); text.remove_prefix(digits + length);
  return true;
}
std::string swift_shown(const char *name) {
  std::string_view text = name; std::string module, own;
  if (!text.starts_with("_TtC") && !text.starts_with("_TtP")) return name;
  bool protocol = text[3] == 'P'; text.remove_prefix(4);
  if (text.starts_with("s")) { module = "Swift"; text.remove_prefix(1); } else if (!part(text, module)) return name;
  if (!part(text, own) || text != (protocol ? "_" : "")) return name;
  return module + "." + own;
}
std::string swift_stored(const char *name, bool protocol) {
  std::string_view text = name; size_t dot = text.find('.');
  if (dot == text.npos || !dot || dot + 1 == text.size() || text.find('.', dot + 1) != text.npos) return "";
  auto module = text.substr(0, dot), own = text.substr(dot + 1);
  auto counted = [](std::string_view s) { return std::to_string(s.size()) + std::string(s); };
  return (protocol ? "_TtP" : "_TtC") + (module == "Swift" ? "s" : counted(module)) + counted(own) + (protocol ? "_" : "");
}
Class swift_class(const char *name) { Class c = nil; return class_hook.load()(name, &c) ? c : nil; }
const char *swift_name(ClassObject *c) { return name_hook.load()(cls(c)); }
const char *image_of(Class c) { const char *name = nullptr; return image_hook.load()(c, &name) ? name : nullptr; }
void copied(Class from, Class to) { if (auto f = copy_hook.load()) f(from, to); }

// Swift completes such a class, and has it realized with _objc_realizeClassFromSwift. That may take
// Swift's own locks, so the lock of this runtime must be free.
void prepare(ClassObject *c) {
  static thread_local std::vector<ClassObject *> *running;
  if (c->state.load(std::memory_order_acquire)) return;
  auto data = c->image_data();
  if (data->flags & RO_META) { if (ClassObject *k = class_named(data->name); k && class_of(k) == c) prepare(k); return; }
  if (c->superclass) prepare(c->superclass);
  if (!(data->flags & RO_SWIFT_COMPLETES) || c->state.load(std::memory_order_acquire)) return;
  if (!running) running = new std::vector<ClassObject *>;
  for (auto r : *running) if (r == c) return;
  running->push_back(c);
  // The function follows what other classes have.
  (*(Class (*const *)(Class, void *))(data + 1))(cls(c), nullptr);
  running->pop_back();
}
}  // namespace mxe

extern "C" {
OBJC_EXPORT void objc_setHook_getClass(ClassHook f, ClassHook *old) { *old = class_hook.exchange(f); }
OBJC_EXPORT void objc_setHook_getImageName(ImageHook f, ImageHook *old) { *old = image_hook.exchange(f); }
OBJC_EXPORT void objc_setHook_lazyClassNamer(NameHook f, NameHook *old) { *old = name_hook.exchange(f); }
OBJC_EXPORT void _objc_setClassCopyFixupHandler(CopyHook f) { copy_hook = f; }

// `before` is the class itself, or the stub that stood for it.
OBJC_EXPORT Class _objc_realizeClassFromSwift(Class c, void *before) {
  if (!c) return nil;
  if (before && before != (__bridge void *)c) move_categories((ClassObject *)before, raw(c));
  realize_now(raw(c));
  return c;
}
// A reference to a class. The lowest bit says that it is to a stub: a word, and the function that makes the class.
OBJC_EXPORT Class objc_loadClassref(Class *ref) {
  auto at = (std::atomic<uintptr_t> *)ref; uintptr_t value = at->load(std::memory_order_relaxed);
  if (!(value & 1)) return cls((ClassObject *)value);
  struct Stub { uintptr_t isa; Class (*make)(Class, void *); } *stub = (Stub *)(value & ~(uintptr_t)1);
  Class c = stub->make(cls((ClassObject *)stub), nullptr);
  at->store((uintptr_t)(__bridge void *)c, std::memory_order_relaxed);
  return c;
}
}
// Its address is the mask of the class in the first word of an object.
#if defined(__aarch64__)
#define PACKED_MASK 0xfffffffffff8
#else
#define PACKED_MASK 0x7ffffffffff8
#endif
#define TEXT_OF(value) #value
#define TEXT(value) TEXT_OF(value)
__asm__(".globl _objc_absolute_packed_isa_class_mask\n.set _objc_absolute_packed_isa_class_mask, " TEXT(PACKED_MASK) "\n");
static_assert((CLASS_MASK & ~7ull) == PACKED_MASK);
