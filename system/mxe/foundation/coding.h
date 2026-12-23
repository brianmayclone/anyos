// How the basic classes write themselves into archives. The keys are those
// that macOS uses.
#pragma once
#import <Foundation/NSCoder.h>
@interface NSCoder (MXECoding)
- (void)_encodeObjects:(id<NSFastEnumeration>)a forKey:(NSString *)k;
- (NSArray *)_decodeObjectsForKey:(NSString *)k;
- (void)_plain:(id)v forKey:(NSString *)k;
- (id)_plainForKey:(NSString *)k;
@end
// Reads an object of one class, whatever else the caller allows.
#define DECODE(c, class_, key) [c decodeObjectOfClass:[class_ class] forKey:key]
#define NOTHING do { [self release]; return nil; } while (0)
