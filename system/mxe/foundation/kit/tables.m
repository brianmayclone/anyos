// Tables whose keys and values may also be weak references or plain pointers.
#import "../private.h"
#import "pointers.h"

typedef struct slot { struct slot *next; NSUInteger hash; void *key, *value; } Slot;
struct mxe_table { Slot **rows; NSUInteger size, used; NSPointerFunctionsOptions keys, values; };
typedef struct mxe_table Table;
#define MEMORY(o) ((o) & 255)
#define KIND(o) ((o) & 0xff00)

static BOOL weak(NSPointerFunctionsOptions o) { return MEMORY(o) == NSPointerFunctionsWeakMemory || MEMORY(o) == NSPointerFunctionsZeroingWeakMemory; }
static BOOL object(NSPointerFunctionsOptions o) { return MEMORY(o) != NSPointerFunctionsOpaqueMemory && KIND(o) <= NSPointerFunctionsObjectPointerPersonality && KIND(o) != NSPointerFunctionsOpaquePersonality; }
static NSUInteger hash(NSPointerFunctionsOptions o, const void *p) {
    if (KIND(o) == NSPointerFunctionsObjectPersonality) return [(id)p hash];
    if (KIND(o) == NSPointerFunctionsCStringPersonality) { NSUInteger h = 5381; for (const char *s = p; s && *s; s++) h = h * 33 + (unsigned char)*s; return h; }
    return (NSUInteger)p >> (KIND(o) == NSPointerFunctionsIntegerPersonality ? 0 : 4);
}
static BOOL same(NSPointerFunctionsOptions o, const void *a, const void *b) {
    if (a == b) return YES;
    if (!a || !b) return NO;
    if (KIND(o) == NSPointerFunctionsObjectPersonality) return [(id)a isEqual:(id)b];
    return KIND(o) == NSPointerFunctionsCStringPersonality && !strcmp(a, b);
}
void pointer_put(NSPointerFunctionsOptions o, void **to, const void *p) {
    if (weak(o)) objc_initWeak((id *)to, (id)p);
    else if (object(o)) *to = o & NSPointerFunctionsCopyIn ? [(id)p copy] : [(id)p retain];
    else *to = (void *)p;
}
void *pointer_take(NSPointerFunctionsOptions o, void **from) {
    return weak(o) ? [objc_loadWeakRetained((id *)from) autorelease] : object(o) ? [[(id)*from retain] autorelease] : *from;
}
void pointer_drop(NSPointerFunctionsOptions o, void **at) {
    if (weak(o)) objc_destroyWeak((id *)at);
    else if (object(o)) [(id)*at release];
}

static Table *make(NSPointerFunctionsOptions k, NSPointerFunctionsOptions v) {
    Table *t = calloc(1, sizeof *t);
    t->keys = k; t->values = v; t->size = 16; t->rows = calloc(t->size, sizeof *t->rows);
    return t;
}
static void discard(Table *t, Slot *s) { pointer_drop(t->keys, &s->key); pointer_drop(t->values, &s->value); free(s); }
static Slot **find(Table *t, const void *key) {
    NSUInteger h = hash(t->keys, key);
    Slot **at = &t->rows[h & (t->size - 1)];
    for (; *at; at = &(*at)->next) if ((*at)->hash == h && same(t->keys, pointer_take(t->keys, &(*at)->key), key)) break;
    return at;
}
static void *get(Table *t, const void *key) { Slot *s = key || !object(t->keys) ? *find(t, key) : NULL; return s ? pointer_take(t->values, &s->value) : NULL; }
static void erase(Table *t, const void *key) {
    Slot **at = find(t, key), *s = *at;
    if (s) { *at = s->next; t->used--; discard(t, s); }
}
// Entries whose key or value is gone.
static BOOL gone(Table *t, Slot *s) { return (weak(t->keys) && !pointer_take(t->keys, &s->key)) || (weak(t->values) && !pointer_take(t->values, &s->value)); }
static void sweep(Table *t) {
    if (!weak(t->keys) && !weak(t->values)) return;
    @autoreleasepool {
        for (NSUInteger i = 0; i < t->size; i++) for (Slot **at = &t->rows[i]; *at;) {
            Slot *s = *at;
            if (gone(t, s)) { *at = s->next; t->used--; discard(t, s); } else at = &s->next;
        }
    }
}
static void grow(Table *t) {
    sweep(t);
    if (t->used < t->size) return;
    NSUInteger size = t->size * 2;
    Slot **rows = calloc(size, sizeof *rows);
    for (NSUInteger i = 0; i < t->size; i++) for (Slot *s = t->rows[i], *next; s; s = next) {
        next = s->next;
        s->next = rows[s->hash & (size - 1)];
        rows[s->hash & (size - 1)] = s;
    }
    free(t->rows);
    t->rows = rows; t->size = size;
}
static void set(Table *t, const void *key, const void *value) {
    if (t->used >= t->size) grow(t);
    Slot **at = find(t, key), *s = *at;
    if (s) {
        void *old = s->value;
        if (weak(t->values)) { objc_destroyWeak((id *)&s->value); objc_initWeak((id *)&s->value, (id)value); }
        else { pointer_put(t->values, &s->value, value); pointer_drop(t->values, &old); }
        return;
    }
    s = calloc(1, sizeof *s);
    s->hash = hash(t->keys, key);
    pointer_put(t->keys, &s->key, key);
    pointer_put(t->values, &s->value, value);
    *at = s;
    t->used++;
}
static void clear(Table *t) {
    for (NSUInteger i = 0; i < t->size; i++) { Slot *s = t->rows[i], *next; t->rows[i] = NULL; for (; s; s = next) { next = s->next; discard(t, s); } }
    t->used = 0;
}
static void destroy(Table *t) { if (t) { clear(t); free(t->rows); free(t); } }
static void each(Table *t, void (^b)(void *key, void *value)) {
    for (NSUInteger i = 0; i < t->size; i++) for (Slot *s = t->rows[i]; s; s = s->next) {
        void *k = pointer_take(t->keys, &s->key), *v = pointer_take(t->values, &s->value);
        if ((k || !weak(t->keys)) && (v || !weak(t->values))) b(k, v);
    }
}
static Table *copy(Table *t) { Table *n = make(t->keys, t->values); each(t, ^(void *k, void *v) { set(n, k, v); }); return n; }
static NSUInteger number(Table *t) { sweep(t); return t->used; }
static NSArray *list(Table *t, BOOL values) {
    NSMutableArray *a = [NSMutableArray array];
    if (object(values ? t->values : t->keys)) each(t, ^(void *k, void *v) { if (values ? v : k) [a addObject:(id)(values ? v : k)]; });
    return a;
}
// The state keeps a list of the objects, so the table may change meanwhile.
static NSUInteger next(Table *t, NSFastEnumerationState *s, id __unsafe_unretained *o, NSUInteger n) {
    if (!s->state) { s->extra[0] = (unsigned long)list(t, NO); s->state = 1; s->mutationsPtr = &s->extra[1]; }
    NSArray *a = (NSArray *)s->extra[0];
    NSUInteger from = s->state - 1, count = MIN(n, [a count] - from);
    [a getObjects:o range:NSMakeRange(from, count)];
    s->itemsPtr = o; s->state += count;
    return count;
}

@implementation NSMapTable
- (id)initWithKeyOptions:(NSPointerFunctionsOptions)k valueOptions:(NSPointerFunctionsOptions)v capacity:(NSUInteger)n { if ((self = [super init])) _table = make(k, v); return self; }
- (id)init { return [self initWithKeyOptions:0 valueOptions:0 capacity:0]; }
- (void)dealloc { destroy(_table); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSMapTable *t = [[[self class] alloc] init]; destroy(t->_table); t->_table = copy(_table); return t; }
+ (id)mapTableWithKeyOptions:(NSPointerFunctionsOptions)k valueOptions:(NSPointerFunctionsOptions)v { return [[[self alloc] initWithKeyOptions:k valueOptions:v capacity:0] autorelease]; }
+ (id)strongToStrongObjectsMapTable { return [self mapTableWithKeyOptions:0 valueOptions:0]; }
+ (id)weakToStrongObjectsMapTable { return [self mapTableWithKeyOptions:NSMapTableWeakMemory valueOptions:0]; }
+ (id)strongToWeakObjectsMapTable { return [self mapTableWithKeyOptions:0 valueOptions:NSMapTableWeakMemory]; }
+ (id)weakToWeakObjectsMapTable { return [self mapTableWithKeyOptions:NSMapTableWeakMemory valueOptions:NSMapTableWeakMemory]; }
- (id)objectForKey:(id)k { return get(_table, k); }
- (void)setObject:(id)o forKey:(id)k {
    if (!k && object(_table->keys)) CHECK_NIL(k);
    if (!o && object(_table->values)) erase(_table, k); else set(_table, k, o);
}
- (void)removeObjectForKey:(id)k { if (k || !object(_table->keys)) erase(_table, k); }
- (void)removeAllObjects { clear(_table); }
- (NSUInteger)count { return number(_table); }
- (NSEnumerator *)keyEnumerator { return [list(_table, NO) objectEnumerator]; }
- (NSEnumerator *)objectEnumerator { return [list(_table, YES) objectEnumerator]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id __unsafe_unretained [])o count:(NSUInteger)n { return next(_table, s, o, n); }
- (NSDictionary *)dictionaryRepresentation { NSMutableDictionary *d = [NSMutableDictionary dictionary]; each(_table, ^(void *k, void *v) { [d setObject:(id)v forKey:(id)k]; }); return d; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSMapTable class]] && [[self dictionaryRepresentation] isEqual:[o dictionaryRepresentation]]); }
- (NSUInteger)hash { return [self count]; }
- (NSString *)description { return [[self dictionaryRepresentation] description]; }
@end

@implementation NSHashTable
- (id)initWithOptions:(NSPointerFunctionsOptions)o capacity:(NSUInteger)n { if ((self = [super init])) _table = make(o, NSPointerFunctionsOpaqueMemory | NSPointerFunctionsOpaquePersonality); return self; }
- (id)init { return [self initWithOptions:0 capacity:0]; }
- (void)dealloc { destroy(_table); [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSHashTable *t = [[[self class] alloc] init]; destroy(t->_table); t->_table = copy(_table); return t; }
+ (id)hashTableWithOptions:(NSPointerFunctionsOptions)o { return [[[self alloc] initWithOptions:o capacity:0] autorelease]; }
+ (id)weakObjectsHashTable { return [self hashTableWithOptions:NSHashTableWeakMemory]; }
- (id)member:(id)o { Slot *s = o ? *find(_table, o) : NULL; return s ? pointer_take(_table->keys, &s->key) : nil; }
- (BOOL)containsObject:(id)o { return [self member:o] != nil; }
- (void)addObject:(id)o { if (o && !*find(_table, o)) set(_table, o, NULL); }
- (void)removeObject:(id)o { if (o) erase(_table, o); }
- (void)removeAllObjects { clear(_table); }
- (NSUInteger)count { return number(_table); }
- (NSArray *)allObjects { return list(_table, NO); }
- (id)anyObject { return [[self allObjects] firstObject]; }
- (NSSet *)setRepresentation { return [NSSet setWithArray:[self allObjects]]; }
- (NSEnumerator *)objectEnumerator { return [[self allObjects] objectEnumerator]; }
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id __unsafe_unretained [])o count:(NSUInteger)n { return next(_table, s, o, n); }
- (void)unionHashTable:(NSHashTable *)t { for (id o in t) [self addObject:o]; }
- (void)minusHashTable:(NSHashTable *)t { for (id o in t) [self removeObject:o]; }
- (void)intersectHashTable:(NSHashTable *)t { for (id o in self) if (![t containsObject:o]) [self removeObject:o]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSHashTable class]] && [[self setRepresentation] isEqual:[o setRepresentation]]); }
- (NSUInteger)hash { return [self count]; }
- (NSString *)description { return [[self allObjects] description]; }
@end
