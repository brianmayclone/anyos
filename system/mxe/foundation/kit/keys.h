// Shared by key-value coding and key-value observing.
#pragma once
#import "../private.h"
#import <Foundation/NSKeys.h>
#include <objc/message.h>
#include <objc/runtime.h>
// The method `before` + key + `after`, with the key in capitals if wanted.
PRIVATE SEL _MXEKeySelector(const char *before, NSString *k, const char *after, BOOL capital);
PRIVATE const char *_MXEPlainType(const char *t);
// Runs a block in which the setter of a key does not tell the observers.
PRIVATE void _MXEQuietly(id o, NSString *k, void (^b)(void));
PRIVATE @interface MXEKeyArray : NSMutableArray { id _object; NSString *_key; SEL _insert, _remove; }
- (id)initWithObject:(id)o key:(NSString *)k;
@end
PRIVATE @interface MXEKeySet : NSMutableSet { id _object; NSString *_key; SEL _add, _remove; }
- (id)initWithObject:(id)o key:(NSString *)k;
@end
