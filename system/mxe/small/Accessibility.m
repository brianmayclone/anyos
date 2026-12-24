// What a user prefers for the sake of access, and values for screen readers.
#import <Foundation/Foundation.h>
NSString *const AXPrefersNonBlinkingTextInsertionIndicatorDidChangeNotification = @"AXPrefersNonBlinkingTextInsertionIndicatorDidChangeNotification";
BOOL AXPrefersNonBlinkingTextInsertionIndicator(void) { return NO; }
BOOL AXPrefersHorizontalTextLayout(void) { return NO; }

@interface AXCustomContent : NSObject { NSString *_label, *_value; }
@property NSUInteger importance;
@end
@implementation AXCustomContent
@synthesize importance = _importance;
+ (id)customContentWithLabel:(NSString *)l value:(NSString *)v { AXCustomContent *c = [[[self alloc] init] autorelease]; c->_label = [l copy]; c->_value = [v copy]; return c; }
- (NSString *)label { return _label; }
- (NSString *)value { return _value; }
- (void)dealloc { [_label release]; [_value release]; [super dealloc]; }
@end
