// The C interface of XPC. Objects can be put together and read. A service of another program cannot be reached this way yet:
// a connection tells so at once, as macOS does for a service that is not there.
#import <Foundation/Foundation.h>
#include <dispatch/dispatch.h>
#include <sys/mman.h>
#include <mach/mach.h>
extern kern_return_t mach_vm_remap(mach_port_t, uint64_t *, uint64_t, uint64_t, int, mach_port_t, uint64_t, boolean_t, vm_prot_t *, vm_prot_t *, unsigned);
enum { SHARED = 0 }; // VM_INHERIT_SHARE
@interface MXEXPCObject : NSObject { @public id value; void *memory; size_t length; void (^told)(id); dispatch_queue_t queue; } @end
@interface MXEXPCDictionary : MXEXPCObject @end @interface MXEXPCArray : MXEXPCObject @end @interface MXEXPCData : MXEXPCObject @end @interface MXEXPCString : MXEXPCObject @end @interface MXEXPCInteger : MXEXPCObject @end @interface MXEXPCUnsigned : MXEXPCObject @end
@interface MXEXPCDouble : MXEXPCObject @end @interface MXEXPCBool : MXEXPCObject @end @interface MXEXPCNull : MXEXPCObject @end @interface MXEXPCMemory : MXEXPCObject @end @interface MXEXPCError : MXEXPCDictionary @end @interface MXEXPCConnection : MXEXPCObject @end
typedef MXEXPCObject *Object;
@implementation MXEXPCObject
- (void)dealloc { if (memory) munmap(memory, length); [value release]; [told release]; if (queue) dispatch_release(queue); [super dealloc]; }
- (BOOL)isEqual:(id)o { return o == self || ([o class] == [self class] && value && [value isEqual:((Object)o)->value]); } - (NSUInteger)hash { return [value hash]; }
- (NSString *)description { return [NSString stringWithFormat:@"<%@: %@>", [self class], value]; }
@end
@implementation MXEXPCDictionary @end @implementation MXEXPCArray @end @implementation MXEXPCData @end @implementation MXEXPCString @end @implementation MXEXPCInteger @end @implementation MXEXPCUnsigned @end
@implementation MXEXPCDouble @end @implementation MXEXPCBool @end @implementation MXEXPCNull @end @implementation MXEXPCMemory @end @implementation MXEXPCError @end @implementation MXEXPCConnection @end
static Object make(Class c, id v) { Object o = [[c alloc] init]; o->value = [v retain]; return o; }
#define NEW(n, v) make([MXEXPC##n class], v)
#define IS(o, n) [(id)(o) isKindOfClass:[MXEXPC##n class]]

// A type is the address of its class. Programs compare it with these names.
#define TYPES(X) X(dictionary, Dictionary) X(array, Array) X(data, Data) X(string, String) X(int64, Integer) X(uint64, Unsigned) X(double, Double) X(bool, Bool) X(null, Null) X(shmem, Memory) X(error, Error) X(connection, Connection)
struct type { const char *name; };
#define X(n, c) const struct type _xpc_type_##n = {#n};
TYPES(X)
#undef X
const struct type *xpc_get_type(id o) {
  Class c = [o class];
#define X(n, k) if (c == [MXEXPC##k class]) return &_xpc_type_##n;
  TYPES(X)
#undef X
  return NULL;
}
const char *xpc_type_get_name(const struct type *t) { return t ? t->name : ""; }
#define NAME(n, s) const char *const n = s;
NAME(_xpc_error_key_description, "XPCErrorDescription") NAME(_xpc_event_key_name, "XPCEventName")
// These are objects that live in the program's data: their address is what `XPC_ERROR_CONNECTION_INVALID` stands for.
extern void *OBJC_CLASS_$_MXEXPCError[];
struct fixed { void *isa; id value; void *memory; size_t length; void *told, *queue; };
struct fixed _xpc_error_connection_invalid = {OBJC_CLASS_$_MXEXPCError}, _xpc_error_connection_interrupted = {OBJC_CLASS_$_MXEXPCError}, _xpc_error_termination_imminent = {OBJC_CLASS_$_MXEXPCError};
#define FIXED(o) ((void *)(o) == &_xpc_error_connection_invalid || (void *)(o) == &_xpc_error_connection_interrupted || (void *)(o) == &_xpc_error_termination_imminent)
@implementation MXEXPCError (MXEFixed) - (id)retain { return FIXED(self) ? self : [super retain]; } - (oneway void)release { if (!FIXED(self)) [super release]; } - (id)autorelease { return FIXED(self) ? self : [super autorelease]; } @end
__attribute__((constructor)) static void texts(void) {
  _xpc_error_connection_invalid.value = [@{@"XPCErrorDescription": [NEW(String, @"Connection invalid") autorelease]} mutableCopy]; _xpc_error_connection_interrupted.value = [@{@"XPCErrorDescription": [NEW(String, @"Connection interrupted") autorelease]} mutableCopy];
  _xpc_error_termination_imminent.value = [@{@"XPCErrorDescription": [NEW(String, @"Process termination imminent") autorelease]} mutableCopy];
}
id xpc_retain(id o) { return [o retain]; } void xpc_release(id o) { [o release]; } bool xpc_equal(id a, id b) { return a == b || [a isEqual:b]; } size_t xpc_hash(id o) { return [o hash]; }
char *xpc_copy_description(id o) { return strdup([[o description] UTF8String] ?: ""); } id xpc_copy(id o) { return IS(o, Dictionary) || IS(o, Array) ? make([o class], [[((Object)o)->value mutableCopy] autorelease]) : [o retain]; }

// ---- Simple values
id xpc_null_create(void) { return NEW(Null, nil); } id xpc_bool_create(bool v) { return NEW(Bool, @(v)); } id xpc_int64_create(int64_t v) { return NEW(Integer, @(v)); } id xpc_uint64_create(uint64_t v) { return NEW(Unsigned, @(v)); } id xpc_double_create(double v) { return NEW(Double, @(v)); }
id xpc_string_create(const char *s) { return NEW(String, s ? @(s) : @""); } id xpc_data_create(const void *p, size_t n) { return NEW(Data, [NSData dataWithBytes:p length:n]); }
bool xpc_bool_get_value(Object o) { return IS(o, Bool) && [o->value boolValue]; } int64_t xpc_int64_get_value(Object o) { return IS(o, Integer) ? [o->value longLongValue] : 0; } uint64_t xpc_uint64_get_value(Object o) { return IS(o, Unsigned) ? [o->value unsignedLongLongValue] : 0; }
double xpc_double_get_value(Object o) { return IS(o, Double) ? [o->value doubleValue] : 0; } const char *xpc_string_get_string_ptr(Object o) { return IS(o, String) ? [o->value UTF8String] : NULL; } size_t xpc_string_get_length(Object o) { return IS(o, String) ? strlen([o->value UTF8String]) : 0; }
const void *xpc_data_get_bytes_ptr(Object o) { return IS(o, Data) ? [o->value bytes] : NULL; } size_t xpc_data_get_length(Object o) { return IS(o, Data) ? [o->value length] : 0; }
size_t xpc_data_get_bytes(Object o, void *to, size_t from, size_t n) { size_t all = xpc_data_get_length(o); if (from >= all) return 0; if (n > all - from) n = all - from; memcpy(to, (const char *)[o->value bytes] + from, n); return n; }
// The same pages a second time.
id xpc_shmem_create(void *p, size_t n) { Object o = NEW(Memory, nil); void *q = NULL; vm_prot_t now, most; if (!mach_vm_remap(mach_task_self(), (uint64_t *)&q, n, 0, VM_FLAGS_ANYWHERE, mach_task_self(), (uint64_t)p, false, &now, &most, SHARED)) { o->memory = q; o->length = n; } return o; }
size_t xpc_shmem_map(Object o, void **out) { if (!IS(o, Memory) || !o->memory) return 0; vm_prot_t now, most; if (mach_vm_remap(mach_task_self(), (uint64_t *)out, o->length, 0, VM_FLAGS_ANYWHERE, mach_task_self(), (uint64_t)o->memory, false, &now, &most, SHARED)) return 0; return o->length; }

// ---- Lists
#define ALL (~(size_t)0)
id xpc_array_create(id const *v, size_t n) { NSMutableArray *a = [NSMutableArray array]; for (size_t i = 0; v && i < n; i++) [a addObject:v[i]]; return NEW(Array, a); } id xpc_array_create_empty(void) { return xpc_array_create(NULL, 0); }
size_t xpc_array_get_count(Object o) { return IS(o, Array) ? [o->value count] : 0; } id xpc_array_get_value(Object o, size_t i) { return i < xpc_array_get_count(o) ? [o->value objectAtIndex:i] : nil; }
void xpc_array_append_value(Object o, id v) { if (IS(o, Array) && v) [o->value addObject:v]; } void xpc_array_set_value(Object o, size_t i, id v) { if (i == ALL) xpc_array_append_value(o, v); else if (v && i < xpc_array_get_count(o)) [o->value replaceObjectAtIndex:i withObject:v]; }
bool xpc_array_apply(Object o, bool (^b)(size_t, id)) { if (IS(o, Array)) { size_t i = 0; for (id v in o->value) if (!b(i++, v)) return false; } return true; }

// ---- Dictionaries
id xpc_dictionary_create(const char *const *k, id const *v, size_t n) { NSMutableDictionary *d = [NSMutableDictionary dictionary]; for (size_t i = 0; k && v && i < n; i++) if (v[i]) [d setObject:v[i] forKey:@(k[i])]; return NEW(Dictionary, d); }
id xpc_dictionary_create_empty(void) { return xpc_dictionary_create(NULL, NULL, 0); } id xpc_dictionary_create_reply(id o) { return IS(o, Dictionary) && !IS(o, Error) ? xpc_dictionary_create_empty() : nil; }
id xpc_dictionary_get_value(Object o, const char *k) { return IS(o, Dictionary) && k ? [o->value objectForKey:@(k)] : nil; } void xpc_dictionary_set_value(Object o, const char *k, id v) { if (!IS(o, Dictionary) || !k) return; if (v) [o->value setObject:v forKey:@(k)]; else [o->value removeObjectForKey:@(k)]; }
size_t xpc_dictionary_get_count(Object o) { return IS(o, Dictionary) ? [o->value count] : 0; } bool xpc_dictionary_apply(Object o, bool (^b)(const char *, id)) { if (IS(o, Dictionary)) for (NSString *k in [o->value allKeys]) if (!b([k UTF8String], [o->value objectForKey:k])) return false; return true; }
id xpc_dictionary_get_array(id o, const char *k) { id v = xpc_dictionary_get_value(o, k); return IS(v, Array) ? v : nil; } id xpc_dictionary_get_dictionary(id o, const char *k) { id v = xpc_dictionary_get_value(o, k); return IS(v, Dictionary) ? v : nil; }

// The same calls for places in lists and names in dictionaries.
#define SET(kind, type) void xpc_dictionary_set_##kind(id o, const char *k, type v) { id x = xpc_##kind##_create(v); xpc_dictionary_set_value(o, k, x); [x release]; } void xpc_array_set_##kind(id o, size_t i, type v) { id x = xpc_##kind##_create(v); xpc_array_set_value(o, i, x); [x release]; }
#define GET(kind, type) type xpc_dictionary_get_##kind(id o, const char *k) { return xpc_##kind##_get_value(xpc_dictionary_get_value(o, k)); } type xpc_array_get_##kind(id o, size_t i) { return xpc_##kind##_get_value(xpc_array_get_value(o, i)); }
SET(bool, bool) GET(bool, bool) SET(int64, int64_t) GET(int64, int64_t) SET(uint64, uint64_t) GET(uint64, uint64_t) SET(double, double) GET(double, double) SET(string, const char *)
const char *xpc_dictionary_get_string(id o, const char *k) { return xpc_string_get_string_ptr(xpc_dictionary_get_value(o, k)); } const char *xpc_array_get_string(id o, size_t i) { return xpc_string_get_string_ptr(xpc_array_get_value(o, i)); }
void xpc_dictionary_set_data(id o, const char *k, const void *p, size_t n) { id x = xpc_data_create(p, n); xpc_dictionary_set_value(o, k, x); [x release]; } void xpc_array_set_data(id o, size_t i, const void *p, size_t n) { id x = xpc_data_create(p, n); xpc_array_set_value(o, i, x); [x release]; }
const void *xpc_dictionary_get_data(id o, const char *k, size_t *n) { id v = xpc_dictionary_get_value(o, k); if (n) *n = xpc_data_get_length(v); return xpc_data_get_bytes_ptr(v); } const void *xpc_array_get_data(id o, size_t i, size_t *n) { id v = xpc_array_get_value(o, i); if (n) *n = xpc_data_get_length(v); return xpc_data_get_bytes_ptr(v); }

// ---- Connections
#define INVALID ((id)&_xpc_error_connection_invalid)
id xpc_connection_create(const char *name, dispatch_queue_t q) { Object o = NEW(Connection, name ? @(name) : @""); if (q) { dispatch_retain(q); o->queue = q; } return o; }
id xpc_connection_create_mach_service(const char *name, dispatch_queue_t q, uint64_t flags) { return xpc_connection_create(name, q); }
void xpc_connection_set_event_handler(Object o, void (^b)(id)) { [o->told autorelease]; o->told = [b copy]; } void xpc_connection_set_target_queue(Object o, dispatch_queue_t q) { if (q) dispatch_retain(q); if (o->queue) dispatch_release(o->queue); o->queue = q; }
static void tell(Object o, dispatch_queue_t q, void (^b)(id)) { if (!b) return; b = [[b copy] autorelease]; dispatch_async(q ? q : o->queue ? o->queue : dispatch_get_global_queue(0, 0), ^{ @autoreleasepool { b(INVALID); } }); }
void xpc_connection_resume(Object o) { tell(o, NULL, o->told); } void xpc_connection_activate(Object o) { xpc_connection_resume(o); } void xpc_connection_suspend(Object o) { } void xpc_connection_cancel(Object o) { }
void xpc_connection_send_message(Object o, id m) { } void xpc_connection_send_barrier(Object o, dispatch_block_t b) { dispatch_async(o->queue ? o->queue : dispatch_get_global_queue(0, 0), b); }
void xpc_connection_send_message_with_reply(Object o, id m, dispatch_queue_t q, void (^b)(id)) { tell(o, q, b); } id xpc_connection_send_message_with_reply_sync(Object o, id m) { return INVALID; }
const char *xpc_connection_get_name(Object o) { return [o->value UTF8String]; } pid_t xpc_connection_get_pid(Object o) { return 0; } void xpc_connection_set_context(Object o, void *p) { } void *xpc_connection_get_context(Object o) { return NULL; } void xpc_connection_set_finalizer_f(Object o, void (*f)(void *)) { }

// ---- Groups of threads with a common deadline. All threads of anyOS are planned alone.
int os_workgroup_join(id g, void *token) { return 0; } void os_workgroup_leave(id g, void *token) { } int os_workgroup_interval_start(id g, uint64_t from, uint64_t to, void *data) { return 0; } int os_workgroup_interval_finish(id g, void *data) { return 0; } int os_workgroup_interval_update(id g, uint64_t to, void *data) { return 0; }
