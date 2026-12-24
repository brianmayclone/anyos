// Blocks whose arguments are known only while the program runs: the one that a
// service calls with its answer, and calls of the one that waits for it.
#import "xpc.h"
#import "../invocation.h"
#include <Block_private.h>
#include <objc/runtime.h>

// What such a block does.
@interface MXEBlockWork : NSObject { @public NSMethodSignature *_signature; void (^_work)(NSInvocation *); }
@end
@implementation MXEBlockWork
- (void)dealloc {
  [_signature release];
  [_work release];
  [super dealloc];
}
@end

struct layout { void *isa; int flags, reserved; void *invoke, *descriptor; MXEBlockWork *work; };
extern void _MXEForwardEntry(void);

static BOOL called(id block, void *frame) {
  struct layout *l = (void *)block;
  if (l->invoke != (void *)_MXEForwardEntry) return NO;
  NSInvocation *i = [[NSInvocation alloc] _initWithSignature:l->work->_signature frame:frame];
  l->work->_work(i);
  [i release];
  return YES;
}
// An ordinary block that keeps its work. Only its function is another one.
id _MXEMakeBlock(const char *types, void (^does)(NSInvocation *)) {
  NSMethodSignature *signature = [NSMethodSignature signatureWithObjCTypes:types];
  if (!signature) return nil;
  MXEBlockWork *work = [[[MXEBlockWork alloc] init] autorelease];
  work->_signature = [signature retain];
  work->_work = [does copy];
  void (^b)(void) = [[^{ (void)[work self]; } copy] autorelease];
  ((struct layout *)b)->invoke = (void *)_MXEForwardEntry;
  _MXEBlockCalled = called;
  _MXEAnswerBlock = object_getClass(b);
  return (id)b;
}
void _MXECallBlock(id block, NSInvocation *i) { [i _callFunction:((struct layout *)block)->invoke of:block]; }
