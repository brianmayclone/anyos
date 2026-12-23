// Shared by the files of CoreFoundation and Foundation that MXE adds.
// They count references by hand: many objects are made by C functions.
#pragma once
#import <Foundation/Foundation.h>
#include <ForFoundationOnly.h>
#include <stdlib.h>
#include <string.h>

#define PRIVATE __attribute__((visibility("hidden")))
#define DEFAULT kCFAllocatorSystemDefault
FOUNDATION_EXPORT void _MXERaise(NSString *name, NSString *format, ...) __attribute__((noreturn));
FOUNDATION_EXPORT void _MXEAbstract(id self, SEL s) __attribute__((noreturn));
FOUNDATION_EXPORT CFTypeRef _CFNonObjCRetain(CFTypeRef), _CFTryRetain(CFTypeRef);
FOUNDATION_EXPORT void _CFNonObjCRelease(CFTypeRef);
FOUNDATION_EXPORT Boolean _CFNonObjCEqual(CFTypeRef, CFTypeRef), _CFIsDeallocating(CFTypeRef);
FOUNDATION_EXPORT CFHashCode _CFNonObjCHash(CFTypeRef);
PRIVATE CFTypeID _CFGetNonObjCTypeID(CFTypeRef);
FOUNDATION_EXPORT NSString *_MXEName(Class c, SEL s, id self);

static inline CFRange cf_range(NSRange r) { return CFRangeMake((CFIndex)r.location, (CFIndex)r.length); }
static inline NSRange ns_range(CFRange r) { return r.location == kCFNotFound ? NSMakeRange(NSNotFound, 0) : NSMakeRange((NSUInteger)r.location, (NSUInteger)r.length); }
#define OUT_OF_RANGE(index, count) _MXERaise(NSRangeException, @"*** -[%@ %s]: index %lu beyond bounds [0 .. %ld]", [self class], sel_getName(_cmd), (unsigned long)(index), (long)(count) - 1)
#define CHECK_RANGE(r, count) do { NSUInteger n_ = (count); if ((r).location > n_ || (r).length > n_ - (r).location) \
    _MXERaise(NSRangeException, @"*** -[%@ %s]: range {%lu, %lu} extends beyond bounds [0 .. %ld]", [self class], sel_getName(_cmd), (unsigned long)(r).location, (unsigned long)(r).length, (long)n_ - 1); } while (0)
#define CHECK_NIL(o) do { if (!(o)) _MXERaise(NSInvalidArgumentException, @"*** -[%@ %s]: object cannot be nil", [self class], sel_getName(_cmd)); } while (0)

// The methods of objects that CoreFoundation allocates and counts.
#define CF_OBJECT \
  - (id)retain { return (id)_CFNonObjCRetain((CFTypeRef)self); } \
  - (oneway void)release { _CFNonObjCRelease((CFTypeRef)self); } \
  - (NSUInteger)retainCount { return (NSUInteger)CFGetRetainCount((CFTypeRef)self); } \
  - (BOOL)allowsWeakReference { return !_CFIsDeallocating((CFTypeRef)self); } \
  - (BOOL)retainWeakReference { return _CFTryRetain((CFTypeRef)self) != NULL; } \
  - (void)dealloc { if (0) [super dealloc]; } \
  - (CFTypeID)_cfTypeID { return _CFGetNonObjCTypeID((CFTypeRef)self); }

// A class cluster: `alloc` returns an object that only knows how to begin.
#define PLACEHOLDER(cluster, mutable_cluster, placeholder) \
  + (id)allocWithZone:(NSZone *)zone { \
    static struct { Class isa; long mutable; long unused[2]; } objects[2]; \
    if (self != [cluster class] && self != [mutable_cluster class]) return [super allocWithZone:zone]; \
    int m = self == [mutable_cluster class]; \
    if (!objects[m].isa) { objects[m].mutable = m; __atomic_store_n((void **)&objects[m].isa, (void *)[placeholder class], __ATOMIC_RELEASE); } \
    return (id)&objects[m]; \
  }
#define PLACEHOLDER_OBJECT \
  - (id)retain { return self; } \
  - (oneway void)release {} \
  - (id)autorelease { return self; } \
  - (NSUInteger)retainCount { return NSUIntegerMax; } \
  - (void)dealloc { if (0) [super dealloc]; }
// Collects the arguments up to nil: `first` and those after it.
#define COLLECT(first, n, list) \
  NSUInteger n = 0; va_list args_, again_; va_start(args_, first); va_copy(again_, args_); \
  if (first) { n = 1; while (va_arg(args_, id)) n++; } va_end(args_); \
  id small_[32], *list = n > 32 ? malloc(n * sizeof(id)) : small_; \
  if (n) { list[0] = first; for (NSUInteger i_ = 1; i_ < n; i_++) list[i_] = va_arg(again_, id); } va_end(again_);
#define COLLECTED(list) do { if (list != small_) free(list); } while (0)
#define COLLECT_FORMAT(format, text) \
  va_list args_; va_start(args_, format); NSString *text = [[[NSString alloc] initWithFormat:format arguments:args_] autorelease]; va_end(args_);
#include <CFNumber_Private.h>
#include <CFLogUtilities.h>
#include <CoreFoundation/CFCharacterSet.h>
#include <dispatch/dispatch.h>
FOUNDATION_EXPORT void *objc_autoreleasePoolPush(void);
FOUNDATION_EXPORT void objc_autoreleasePoolPop(void *);
FOUNDATION_EXPORT Boolean CFDictionaryGetKeyIfPresent(CFDictionaryRef, const void *key, const void **actual);
FOUNDATION_EXPORT id objc_initWeak(id *at, id o), objc_loadWeakRetained(id *at);
FOUNDATION_EXPORT void objc_destroyWeak(id *at);
