// The older messages of programs on the desktop.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
NSString *const NSUserNotificationDefaultSoundName = @"DefaultSoundName", *const NSUserActivityTypeBrowsingWeb = @"NSUserActivityTypeBrowsingWeb";
@interface NSUserNotification : NSObject <NSCopying>
@property (copy) NSString *title, *subtitle, *informativeText, *actionButtonTitle, *otherButtonTitle, *soundName, *identifier, *responsePlaceholder; @property (copy) NSDictionary *userInfo; @property (copy) NSDate *deliveryDate; @property (retain) id contentImage; @property BOOL hasActionButton, hasReplyButton; @property (getter=isPresented) BOOL presented; @property NSInteger activationType; @property (copy) NSArray *additionalActions;
@end
@implementation NSUserNotification
- (void)dealloc { [_title release]; [_subtitle release]; [_informativeText release]; [_actionButtonTitle release]; [_otherButtonTitle release]; [_soundName release]; [_identifier release]; [_responsePlaceholder release]; [_userInfo release]; [_deliveryDate release]; [_contentImage release]; [_additionalActions release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
@end
@interface NSUserNotificationCenter : NSObject { NSMutableArray *_shown; } @property (assign) id delegate; @property (copy) NSArray *scheduledNotifications; @end
@implementation NSUserNotificationCenter
+ (NSUserNotificationCenter *)defaultUserNotificationCenter { static NSUserNotificationCenter *c; static dispatch_once_t once; dispatch_once(&once, ^{ c = [[self alloc] init]; c->_shown = [[NSMutableArray alloc] init]; }); return c; }
- (NSArray *)deliveredNotifications { return [NSArray arrayWithArray:_shown]; } - (void)removeDeliveredNotification:(NSUserNotification *)n { [_shown removeObject:n]; } - (void)removeAllDeliveredNotifications { [_shown removeAllObjects]; } - (void)removeScheduledNotification:(NSUserNotification *)n { }
// AppKit owns the way to the desktop.
- (void)deliverNotification:(NSUserNotification *)n { bool (*show)(const char *, const char *) = dlsym(RTLD_DEFAULT, "MXENotify"); if (!show || !n) return; NSMutableArray *a = [NSMutableArray array]; if ([n.subtitle length]) [a addObject:n.subtitle]; if ([n.informativeText length]) [a addObject:n.informativeText]; n.presented = show(n.title ? [n.title UTF8String] : "", [[a componentsJoinedByString:@"\n"] UTF8String]); [_shown addObject:n]; }
- (void)scheduleNotification:(NSUserNotification *)n { [self performSelector:@selector(deliverNotification:) withObject:n afterDelay:fmax(0, [n.deliveryDate timeIntervalSinceNow])]; }
@end

@interface NSUserNotificationAction : NSObject <NSCopying> { NSString *_identifier, *_title; }
@end
@implementation NSUserNotificationAction
+ (id)actionWithIdentifier:(NSString *)i title:(NSString *)t {
  NSUserNotificationAction *a = [[[self alloc] init] autorelease];
  a->_identifier = [i copy];
  a->_title = [t copy];
  return a;
}
- (NSString *)identifier { return _identifier; }
- (NSString *)title { return _title; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)dealloc {
  [_identifier release];
  [_title release];
  [super dealloc];
}
@end
