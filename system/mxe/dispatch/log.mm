// The unified log. Messages appear on the error output if MXE_DEBUG is set.
#include <cstdio>
#include <cstdlib>
#include <objc/NSObject.h>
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
void _os_log_impl(void *, id, uint8_t, const char *format, uint8_t *, uint32_t) { if (shown()) std::fprintf(stderr, "log: %s\n", format); }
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
