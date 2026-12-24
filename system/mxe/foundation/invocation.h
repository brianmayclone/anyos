// What other files need of the messages and signatures in object.m.
#pragma once
#import <Foundation/Foundation.h>
@interface NSInvocation (MXEFrame)
- (id)_initWithSignature:(NSMethodSignature *)s frame:(void *)f;
- (void)_returnTo:(void *)f;
// Calls a function with these arguments, without a result. `block` is the first.
- (void)_callFunction:(void *)f of:(id)block;
@end
// The class of the blocks that `_MXEMakeBlock` makes, once there is one, and
// what they do. The frame is that of the call. object.m is in CoreFoundation,
// the blocks are in Foundation, which sets both.
FOUNDATION_EXPORT Class _MXEAnswerBlock;
FOUNDATION_EXPORT BOOL (*_MXEBlockCalled)(id block, void *frame);
