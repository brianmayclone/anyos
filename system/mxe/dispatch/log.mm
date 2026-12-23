// The unified log. Messages appear on the error output if MXE_DEBUG is set.
#include <cerrno>
#include <cstdio>
#include <cstring>
#include <string>
#include <cstdlib>
#include <objc/NSObject.h>
#include <objc/message.h>
#include <objc/runtime.h>
#include <stdint.h>
@interface OS_os_log : NSObject
@end
@implementation OS_os_log
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
@end
@interface OS_os_activity : OS_os_log
@end
@implementation OS_os_activity
@end
// The compiler packs the values of a message: two bytes in front, then for
// each value its kind, its size and its bytes.
static std::string filled(const char *f, const uint8_t *b, uint32_t n) {
  std::string out; uint32_t at = 2;
  auto next = [&](uint8_t &kind, uint8_t &size, uint64_t &v) { if (!b || at + 2 > n) return false; kind = b[at] >> 4; size = b[at + 1]; at += 2; if (size > n - at || size > 8) return false; v = 0; std::memcpy(&v, b + at, size); at += size; return true; };
  while (*f) {
    if (*f != '%') { out += *f++; continue; }
    if (f[1] == '%') { out += '%'; f += 2; continue; }
    std::string spec = "%"; f++; if (*f == '{') { while (*f && *f != '}') f++; if (*f) f++; }
    while (*f && !std::strchr("diouxXcCsS@pPfFeEgGaAm", *f)) { if (!std::strchr("hlqjzt", *f)) spec += *f; f++; }
    char c = *f; if (!c) break; f++; if (c == 'm') { out += std::strerror(errno); continue; }
    uint8_t kind, size; uint64_t v; int extra[2], used = 0; bool good = true;
    for (;;) { good = next(kind, size, v); if (!good || (kind != 1 && !(spec.find('*') != std::string::npos && kind == 0 && size == 4 && used == 0 && c != 's'))) break; if (used < 2) extra[used++] = static_cast<int>(v); if (kind != 1) { good = next(kind, size, v); break; } }
    if (!good) { out += "<?>"; continue; }
    char text[64]; if (c == '@') { id o = reinterpret_cast<id>(v); const char *t = o ? reinterpret_cast<const char *(*)(id, SEL)>(objc_msgSend)(reinterpret_cast<id (*)(id, SEL)>(objc_msgSend)(o, sel_registerName("description")), sel_registerName("UTF8String")) : "(null)"; out += t ? t : ""; continue; }
    if (c == 's') { const char *t = reinterpret_cast<const char *>(v); if (!t) out += "(null)"; else if (used) out.append(t, strnlen(t, extra[0] < 0 ? 0 : static_cast<size_t>(extra[0]))); else out += t; continue; }
    if (std::strchr("SCPp", c)) { std::snprintf(text, sizeof text, "%#llx", static_cast<unsigned long long>(v)); out += text; continue; }
    if (spec.find('*') != std::string::npos || spec.size() > 12) spec = "%";
    if (std::strchr("fFeEgGaA", c)) { double d; std::memcpy(&d, &v, sizeof d); std::snprintf(text, sizeof text, (spec + c).c_str(), d); }
    else { if (std::strchr("di", c) && size < 8) v = static_cast<uint64_t>(static_cast<int64_t>(v << (64 - 8 * size)) >> (64 - 8 * size)); std::snprintf(text, sizeof text, (spec + (c == 'c' ? "" : "ll") + c).c_str(), v); }
    out += text;
  }
  return out;
}
extern "C" {
extern char log_class[] __asm("_OBJC_CLASS_$_OS_os_log"), activity_class[] __asm("_OBJC_CLASS_$_OS_os_activity");
struct Static { void *isa; long rest[7]; };
Static _os_log_default = {log_class}, _os_log_disabled = {log_class}, _os_activity_none = {activity_class}, _os_activity_current = {activity_class};
static bool shown() { static bool s = std::getenv("MXE_DEBUG"); return s; }
id os_log_create(const char *, const char *) { return (id)&_os_log_default; }
id _os_log_create(void *, const char *, const char *) { return (id)&_os_log_default; }
bool os_log_type_enabled(id, uint8_t) { return shown(); }
bool os_log_is_enabled(id) { return shown(); }
bool os_log_is_debug_enabled(id) { return shown(); }
void _os_log_impl(void *, id, uint8_t, const char *format, uint8_t *b, uint32_t n) { if (shown()) std::fprintf(stderr, "log: %s\n", filled(format, b, n).c_str()); }
void _os_log_error_impl(void *d, id l, uint8_t t, const char *f, uint8_t *b, uint32_t n) { _os_log_impl(d, l, t, f, b, n); }
void _os_log_fault_impl(void *d, id l, uint8_t t, const char *f, uint8_t *b, uint32_t n) { _os_log_impl(d, l, t, f, b, n); }
void _os_log_debug_impl(void *d, id l, uint8_t t, const char *f, uint8_t *b, uint32_t n) { _os_log_impl(d, l, t, f, b, n); }
void _os_log_internal(void *d, id l, uint8_t t, const char *f, ...) { _os_log_impl(d, l, t, f, nullptr, 0); }
bool os_signpost_enabled(id) { return false; }
uint64_t os_signpost_id_generate(id) { static uint64_t n; return ++n; }
uint64_t os_signpost_id_make_with_pointer(id, const void *p) { return (uint64_t)p; }
void _os_signpost_emit_with_name_impl(void *, id, uint8_t, uint64_t, const char *, const char *, uint8_t *, uint32_t) {}
id _os_activity_create(void *, const char *, id, uint32_t) { return (id)&_os_activity_none; }
void os_activity_scope_enter(id, void *) {}
void os_activity_scope_leave(void *) {}
void os_activity_apply(id, void (^b)(void)) { b(); }
void os_activity_apply_f(id, void *c, void (*f)(void *)) { f(c); }
void _os_activity_initiate(void *, const char *, uint32_t, void (^b)(void)) { b(); }
}
