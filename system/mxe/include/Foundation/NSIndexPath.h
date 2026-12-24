/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSBase.h>
@interface NSIndexPath : NSObject <NSCopying, NSSecureCoding> { NSUInteger *_places, _length; }
+ (instancetype)indexPathWithIndex:(NSUInteger)i;
+ (instancetype)indexPathWithIndexes:(const NSUInteger [])i length:(NSUInteger)n;
- (instancetype)initWithIndex:(NSUInteger)i;
- (instancetype)initWithIndexes:(const NSUInteger [])i length:(NSUInteger)n;
- (NSIndexPath *)indexPathByAddingIndex:(NSUInteger)i;
- (NSIndexPath *)indexPathByRemovingLastIndex;
- (NSUInteger)indexAtPosition:(NSUInteger)p;
@property (readonly) NSUInteger length;
- (void)getIndexes:(NSUInteger *)to;
- (void)getIndexes:(NSUInteger *)to range:(NSRange)r;
- (NSComparisonResult)compare:(NSIndexPath *)o;
@end
