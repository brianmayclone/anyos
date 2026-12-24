// What the two sides of a connection can say to each other.
#import "xpc.h"
#import <objc/runtime.h>

@implementation NSXPCInterface {
  Protocol *_protocol;
  NSMutableDictionary *_classes, *_interfaces;
}
+ (NSXPCInterface *)interfaceWithProtocol:(Protocol *)p {
  NSXPCInterface *i = [[[self alloc] init] autorelease];
  i->_protocol = p;
  return i;
}
- (id)init {
  if ((self = [super init])) {
    _classes = [[NSMutableDictionary alloc] init];
    _interfaces = [[NSMutableDictionary alloc] init];
  }
  return self;
}
- (void)dealloc {
  [_classes release];
  [_interfaces release];
  [super dealloc];
}
- (Protocol *)protocol { return _protocol; }
- (void)setProtocol:(Protocol *)p { _protocol = p; }

static NSString *key(SEL s, NSUInteger n, BOOL reply) { return [NSString stringWithFormat:@"%s %lu %d", sel_getName(s), (unsigned long)n, reply]; }
- (void)setClasses:(NSSet *)c forSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y { [_classes setObject:c forKey:key(s, n, y)]; }
- (NSSet *)classesForSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y {
  NSSet *c = [_classes objectForKey:key(s, n, y)];
  return c ? c : [NSSet set];
}
- (void)setInterface:(NSXPCInterface *)i forSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y { [_interfaces setObject:i forKey:key(s, n, y)]; }
- (NSXPCInterface *)interfaceForSelector:(SEL)s argumentIndex:(NSUInteger)n ofReply:(BOOL)y { return [_interfaces objectForKey:key(s, n, y)]; }

- (const char *)_typesOf:(SEL)s {
  if (!_protocol) return NULL;
  struct objc_method_description d = protocol_getMethodDescription(_protocol, s, YES, YES);
  if (!d.types) d = protocol_getMethodDescription(_protocol, s, NO, YES);
  return d.types;
}
@end
