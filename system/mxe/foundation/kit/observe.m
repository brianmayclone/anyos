// Observers of values (key-value observing).
//
// An observed object gets a hidden subclass whose setters tell the observers.
// A path is a tree of links: one for each object on the way and for each value
// that the wanted one depends on.
#import "keys.h"
#include <pthread.h>

NSKeyValueChangeKey const NSKeyValueChangeKindKey = @"kind", NSKeyValueChangeNewKey = @"new", NSKeyValueChangeOldKey = @"old", NSKeyValueChangeIndexesKey = @"indexes", NSKeyValueChangeNotificationIsPriorKey = @"notificationIsPrior";

@class MXEWatch;
@interface MXELink : NSObject { @public id object; NSString *key; MXEWatch *watch; }
@end
@interface MXEWatch : NSObject { @public id target; const void *address; id weak; NSString *path; NSUInteger options; void *context; NSMutableArray *links; BOOL deep, gone; }
@end
// The links that end at an object, kept as long as it lives.
@interface MXELinks : NSObject { @public NSMutableArray *links, *watches; }
@end
@implementation MXELink
- (void)dealloc { [key release]; [super dealloc]; }
@end
@implementation MXEWatch
- (void)dealloc { objc_destroyWeak(&weak); [path release]; [links release]; [super dealloc]; }
@end
static void detach(MXEWatch *w);
static pthread_mutex_t lock; static pthread_key_t open_changes; static char tag;
static void drop(void *a) { [(id)a release]; }
__attribute__((constructor)) static void begin(void) { pthread_mutexattr_t a; pthread_mutexattr_init(&a); pthread_mutexattr_settype(&a, PTHREAD_MUTEX_RECURSIVE); pthread_mutex_init(&lock, &a); pthread_key_create(&open_changes, drop); }
#define LOCK pthread_mutex_lock(&lock)
#define UNLOCK pthread_mutex_unlock(&lock)
@implementation MXELinks
- (id)init { if ((self = [super init])) { links = [[NSMutableArray alloc] init]; watches = [[NSMutableArray alloc] init]; } return self; }
- (void)dealloc { LOCK; for (MXELink *l in links) l->object = nil; for (MXEWatch *w in watches) { w->gone = YES; w->target = nil; detach(w); } UNLOCK; [links release]; [watches release]; [super dealloc]; }
@end
static BOOL used; // whether any object was ever observed
static MXELinks *links_of(id o, BOOL make) {
  MXELinks *l = objc_getAssociatedObject(o, &tag);
  if (!l && make) { l = [[MXELinks alloc] init]; objc_setAssociatedObject(o, &tag, l, OBJC_ASSOCIATION_RETAIN); [l release]; }
  return l;
}

// ---- The hidden subclass

static __thread struct { id object; NSString *key; } quiet;
void _MXEQuietly(id o, NSString *k, void (^b)(void)) { typeof(quiet) old = quiet; quiet.object = o; quiet.key = k; @try { b(); } @finally { quiet = old; } }
static BOOL is_quiet(id o, NSString *k) { return quiet.object == o && [quiet.key isEqualToString:k]; }
static Class original(Class c) { Class k = c; while (k && !class_respondsToSelector(object_getClass(k), @selector(_mxeObserved))) k = class_getSuperclass(k); return k ? class_getSuperclass(k) : c; }
static Class hidden(id o) {
  Class c = object_getClass(o); if (original(c) != c) return c;
  // Objects of CoreFoundation are known by their class.
  if (class_getMethodImplementation(c, @selector(_cfTypeID)) != class_getMethodImplementation([NSObject class], @selector(_cfTypeID))) return Nil;
  NSString *name = [@"NSKVONotifying_" stringByAppendingString:NSStringFromClass(c)]; Class k = objc_getClass([name UTF8String]);
  if (!k) {
    k = objc_allocateClassPair(c, [name UTF8String], 0); if (!k) return Nil;
    class_addMethod(object_getClass(k), @selector(_mxeObserved), imp_implementationWithBlock(^BOOL(id s) { return YES; }), "c@:");
    class_addMethod(k, @selector(class), imp_implementationWithBlock(^Class(id s) { return original(object_getClass(s)); }), "#@:");
    objc_registerClassPair(k);
  }
  object_setClass(o, k); return k;
}
#define SETTER(type, ...) imp_implementationWithBlock(^(id o, type v) { \
    IMP f = class_getMethodImplementation(above, s); if (is_quiet(o, k)) { ((void (*)(id, SEL, type))f)(o, s, v); return; } \
    [o willChangeValueForKey:k]; ((void (*)(id, SEL, type))f)(o, s, v); [o didChangeValueForKey:k]; })
static void override(Class c, Class above, NSString *key) {
  NSString *k = [[key copy] autorelease]; const char *forms[] = {"set", "_set"};
  for (int i = 0; i < 2; i++) {
    SEL s = _MXEKeySelector(forms[i], k, ":", YES); Method m = class_getInstanceMethod(above, s); if (!m || method_getNumberOfArguments(m) != 3) continue;
    char *full = method_copyArgumentType(m, 2); const char *t = _MXEPlainType(full); IMP f = NULL;
    switch (*t) {
      case '@': case '#': f = SETTER(id); break; case 'c': f = SETTER(char); break; case 'C': f = SETTER(unsigned char); break; case 'B': f = SETTER(bool); break;
      case 's': f = SETTER(short); break; case 'S': f = SETTER(unsigned short); break; case 'i': f = SETTER(int); break; case 'I': f = SETTER(unsigned); break;
      case 'l': case 'q': f = SETTER(long long); break; case 'L': case 'Q': f = SETTER(unsigned long long); break; case 'f': f = SETTER(float); break; case 'd': f = SETTER(double); break;
      case '^': case '*': case ':': f = SETTER(void *); break;
      case '{':
        if (!strcmp(t, @encode(NSPoint))) f = SETTER(NSPoint);
        else if (!strcmp(t, @encode(NSSize))) f = SETTER(NSSize);
        else if (!strcmp(t, @encode(NSRect))) f = SETTER(NSRect);
        else if (!strcmp(t, @encode(NSRange))) f = SETTER(NSRange);
        else if (!strcmp(t, @encode(NSEdgeInsets))) f = SETTER(NSEdgeInsets);
        else if (!strcmp(t, @encode(CGAffineTransform))) f = SETTER(CGAffineTransform);
    }
    free(full); if (f && !class_addMethod(c, s, f, method_getTypeEncoding(m))) imp_removeBlock(f);
  }
  struct { SEL s; NSKeyValueChange kind; } one[] = {{_MXEKeySelector("insertObject:in", k, "AtIndex:", YES), NSKeyValueChangeInsertion}, {_MXEKeySelector("replaceObjectIn", k, "AtIndex:withObject:", YES), NSKeyValueChangeReplacement}, {_MXEKeySelector("removeObjectFrom", k, "AtIndex:", YES), NSKeyValueChangeRemoval}};
  for (int i = 0; i < 3; i++) {
    SEL s = one[i].s; NSKeyValueChange kind = one[i].kind; Method m = class_getInstanceMethod(above, s); if (!m) continue;
    IMP f = kind == NSKeyValueChangeInsertion ? imp_implementationWithBlock(^(id o, id v, NSUInteger at) { NSIndexSet *x = [NSIndexSet indexSetWithIndex:at]; [o willChange:kind valuesAtIndexes:x forKey:k]; ((void (*)(id, SEL, id, NSUInteger))class_getMethodImplementation(above, s))(o, s, v, at); [o didChange:kind valuesAtIndexes:x forKey:k]; })
      : imp_implementationWithBlock(^(id o, NSUInteger at, id v) { NSIndexSet *x = [NSIndexSet indexSetWithIndex:at]; [o willChange:kind valuesAtIndexes:x forKey:k]; ((void (*)(id, SEL, NSUInteger, id))class_getMethodImplementation(above, s))(o, s, at, kind == NSKeyValueChangeReplacement ? v : nil); [o didChange:kind valuesAtIndexes:x forKey:k]; });
    if (!class_addMethod(c, s, f, method_getTypeEncoding(m))) imp_removeBlock(f);
  }
  struct { SEL s; NSKeyValueSetMutationKind kind; } member[] = {{_MXEKeySelector("add", k, "Object:", YES), NSKeyValueUnionSetMutation}, {_MXEKeySelector("remove", k, "Object:", YES), NSKeyValueMinusSetMutation}};
  for (int i = 0; i < 2; i++) {
    SEL s = member[i].s; NSKeyValueSetMutationKind kind = member[i].kind; Method m = class_getInstanceMethod(above, s); if (!m) continue;
    IMP f = imp_implementationWithBlock(^(id o, id v) { NSSet *x = [NSSet setWithObject:v]; [o willChangeValueForKey:k withSetMutation:kind usingObjects:x]; ((void (*)(id, SEL, id))class_getMethodImplementation(above, s))(o, s, v); [o didChangeValueForKey:k withSetMutation:kind usingObjects:x]; });
    if (!class_addMethod(c, s, f, method_getTypeEncoding(m))) imp_removeBlock(f);
  }
}

// ---- Links

static void attach(MXEWatch *w, id o, NSString *path, NSMutableSet *seen) {
  if (!o || o == [NSNull null]) return;
  NSRange dot = [path rangeOfString:@"."]; NSString *k = dot.length ? [path substringToIndex:dot.location] : path; if ([k hasPrefix:@"@"]) return;
  // Values may depend on each other in a circle.
  NSString *mark = [NSString stringWithFormat:@"%p.%@", o, path]; if ([seen containsObject:mark]) return; [seen addObject:mark];
  Class c = hidden(o), above = c ? original(c) : object_getClass(o); if (c && [above automaticallyNotifiesObserversForKey:k]) override(c, above, k);
  MXELink *l = [[MXELink alloc] init]; l->object = o; l->key = [k copy]; l->watch = w; [w->links addObject:l]; [links_of(o, YES)->links addObject:l]; [l release];
  if (dot.length) { w->deep = YES; attach(w, [o valueForKey:k], [path substringFromIndex:dot.location + 1], seen); }
  for (NSString *p in [above keyPathsForValuesAffectingValueForKey:k]) attach(w, o, p, seen);
}
static void detach(MXEWatch *w) { for (MXELink *l in w->links) { MXELinks *all = l->object ? links_of(l->object, NO) : nil; if (all) [all->links removeObjectIdenticalTo:l]; } [w->links removeAllObjects]; }

// ---- Changes

// A change that began and has not ended yet.
@interface MXEChange : NSObject { @public id object; NSString *key; NSUInteger kind; id indexes, objects; NSMutableArray *watches, *old; }
@end
@implementation MXEChange
- (void)dealloc { [key release]; [indexes release]; [objects release]; [watches release]; [old release]; [super dealloc]; }
@end
static id or_null(id v) { return v ? v : [NSNull null]; }
static void tell(MXEWatch *w, NSMutableDictionary *change) {
  if (w->gone) return;
  id o = objc_loadWeakRetained(&w->weak); if (!o) return;
  @try { [o observeValueForKeyPath:w->path ofObject:w->target change:change context:w->context]; } @finally { [o release]; }
}
static id part(MXEWatch *w, MXEChange *c, BOOL after) {
  id v = [w->target valueForKeyPath:w->path]; if (!c->indexes && !c->objects) return or_null(v);
  if (c->indexes) return c->kind == (after ? NSKeyValueChangeRemoval : NSKeyValueChangeInsertion) ? nil : [v objectsAtIndexes:c->indexes];
  return nil;
}
static NSMutableDictionary *describe(MXEWatch *w, MXEChange *c) { NSMutableDictionary *d = [NSMutableDictionary dictionaryWithObject:[NSNumber numberWithUnsignedInteger:c->kind] forKey:NSKeyValueChangeKindKey]; if (c->indexes) [d setObject:c->indexes forKey:NSKeyValueChangeIndexesKey]; return d; }
static void will(id o, NSString *k, NSUInteger kind, id indexes, id objects) {
  if (!used || !k) return;
  LOCK; NSMutableArray *found = nil; MXELinks *all = links_of(o, NO);
  if (all) for (MXELink *l in all->links) if ([l->key isEqualToString:k] && !l->watch->gone) { if (!found) found = [[NSMutableArray alloc] init]; if ([found indexOfObjectIdenticalTo:l->watch] == NSNotFound) [found addObject:l->watch]; }
  UNLOCK; if (!found) return;
  MXEChange *c = [[MXEChange alloc] init]; c->object = o; c->key = [k copy]; c->kind = kind; c->indexes = [indexes copy]; c->objects = [objects retain]; c->watches = found; c->old = [[NSMutableArray alloc] init];
  NSMutableArray *open = pthread_getspecific(open_changes); if (!open) pthread_setspecific(open_changes, open = [[NSMutableArray alloc] init]);
  [open addObject:c]; [c release];
  for (MXEWatch *w in found) {
    id old = w->options & NSKeyValueObservingOptionOld ? objects && kind == NSKeyValueChangeRemoval ? objects : part(w, c, NO) : nil; [c->old addObject:old ? old : (id)c];
    if (w->options & NSKeyValueObservingOptionPrior) { NSMutableDictionary *d = describe(w, c); [d setObject:[NSNumber numberWithBool:YES] forKey:NSKeyValueChangeNotificationIsPriorKey]; if (old) [d setObject:old forKey:NSKeyValueChangeOldKey]; tell(w, d); }
  }
}
static void did(id o, NSString *k) {
  if (!used || !k) return;
  NSMutableArray *open = pthread_getspecific(open_changes); MXEChange *c = nil; NSUInteger i = [open count];
  while (i--) { MXEChange *x = [open objectAtIndex:i]; if (x->object == o && [x->key isEqualToString:k]) { c = [[x retain] autorelease]; [open removeObjectAtIndex:i]; break; } }
  if (!c) return;
  NSUInteger n = 0;
  for (MXEWatch *w in c->watches) {
    id old = [c->old objectAtIndex:n++]; if (w->gone) continue;
    if (w->deep) { LOCK; detach(w); w->deep = NO; if (!w->gone) attach(w, w->target, w->path, [NSMutableSet set]); UNLOCK; }
    NSMutableDictionary *d = describe(w, c); if (old != c) [d setObject:old forKey:NSKeyValueChangeOldKey];
    if (w->options & NSKeyValueObservingOptionNew) { id v = c->objects && c->kind == NSKeyValueChangeInsertion ? c->objects : part(w, c, YES); if (v) [d setObject:v forKey:NSKeyValueChangeNewKey]; }
    tell(w, d);
  }
  // The changed objects must not contain themselves in place of a missing value.
  [c->old removeAllObjects];
}

@interface NSObject (MXEObserved)
+ (BOOL)_mxeObserved;
@end
@implementation NSObject (NSKeyValueObserving)
- (void)addObserver:(NSObject *)o forKeyPath:(NSString *)p options:(NSKeyValueObservingOptions)options context:(void *)context {
  CHECK_NIL(p); if (!o) return;
  used = YES; MXEWatch *w = [[MXEWatch alloc] init]; w->target = self; w->address = o; objc_initWeak(&w->weak, o); w->path = [p copy]; w->options = options; w->context = context; w->links = [[NSMutableArray alloc] init];
  LOCK; [links_of(self, YES)->watches addObject:w]; attach(w, self, p, [NSMutableSet set]); UNLOCK;
  if (options & NSKeyValueObservingOptionInitial) { NSMutableDictionary *d = [NSMutableDictionary dictionaryWithObject:[NSNumber numberWithInt:NSKeyValueChangeSetting] forKey:NSKeyValueChangeKindKey]; if (options & NSKeyValueObservingOptionNew) [d setObject:or_null([self valueForKeyPath:p]) forKey:NSKeyValueChangeNewKey]; tell(w, d); }
  [w release];
}
- (void)_mxeRemove:(id)o path:(NSString *)p context:(void *)context any:(BOOL)any {
  LOCK; MXELinks *mine = used ? links_of(self, NO) : nil; NSMutableArray *all = mine ? mine->watches : nil; NSUInteger i = [all count]; BOOL found = NO;
  while (i--) { MXEWatch *w = [all objectAtIndex:i]; if (w->address == o && (any || w->context == context) && [w->path isEqualToString:p]) { w->gone = YES; detach(w); [all removeObjectAtIndex:i]; found = YES; break; } }
  UNLOCK; if (!found) _MXERaise(NSRangeException, @"Cannot remove an observer <%s %p> for the key path \"%@\" from <%@ %p> because it is not registered as an observer.", object_getClassName(o), o, p, [self class], self);
}
- (void)removeObserver:(NSObject *)o forKeyPath:(NSString *)p { [self _mxeRemove:o path:p context:NULL any:YES]; }
- (void)removeObserver:(NSObject *)o forKeyPath:(NSString *)p context:(void *)c { [self _mxeRemove:o path:p context:c any:NO]; }
- (void)observeValueForKeyPath:(NSString *)p ofObject:(id)o change:(NSDictionary *)d context:(void *)c { _MXERaise(NSInternalInconsistencyException, @"%@: An -observeValueForKeyPath:ofObject:change:context: message was received but not handled.\nKey path: %@\nObserved object: %@\nChange: %@\nContext: %p", self, p, o, d, c); }
- (void)willChangeValueForKey:(NSString *)k { will(self, k, NSKeyValueChangeSetting, nil, nil); }
- (void)didChangeValueForKey:(NSString *)k { did(self, k); }
- (void)willChange:(NSKeyValueChange)kind valuesAtIndexes:(NSIndexSet *)i forKey:(NSString *)k { will(self, k, kind, i, nil); }
- (void)didChange:(NSKeyValueChange)kind valuesAtIndexes:(NSIndexSet *)i forKey:(NSString *)k { did(self, k); }
- (void)willChangeValueForKey:(NSString *)k withSetMutation:(NSKeyValueSetMutationKind)m usingObjects:(NSSet *)s { will(self, k, m == NSKeyValueUnionSetMutation ? NSKeyValueChangeInsertion : m == NSKeyValueSetSetMutation ? NSKeyValueChangeReplacement : NSKeyValueChangeRemoval, nil, s); }
- (void)didChangeValueForKey:(NSString *)k withSetMutation:(NSKeyValueSetMutationKind)m usingObjects:(NSSet *)s { did(self, k); }
+ (NSSet *)keyPathsForValuesAffectingValueForKey:(NSString *)k { SEL s = _MXEKeySelector("keyPathsForValuesAffecting", k, "", YES); return s && [self respondsToSelector:s] ? ((id (*)(id, SEL))objc_msgSend)(self, s) : [NSSet set]; }
+ (BOOL)automaticallyNotifiesObserversForKey:(NSString *)k { SEL s = _MXEKeySelector("automaticallyNotifiesObserversOf", k, "", YES); return s && [self respondsToSelector:s] ? ((BOOL (*)(id, SEL))objc_msgSend)(self, s) : YES; }
- (void *)observationInfo { if (!used) return NULL; MXELinks *l = links_of(self, NO); return [l->watches count] ? l : NULL; }
- (void)setObservationInfo:(void *)i {}
@end
