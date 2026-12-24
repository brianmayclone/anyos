// Notifications go to the ones of anyOS. Buttons in them and answers of the
// user are not passed back yet.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
NSString *const UNNotificationDefaultActionIdentifier = @"com.apple.UNNotificationDefaultActionIdentifier", *const UNNotificationDismissActionIdentifier = @"com.apple.UNNotificationDismissActionIdentifier", *const UNErrorDomain = @"UNErrorDomain";
@interface UNNotificationSound : NSObject
@end
@implementation UNNotificationSound
+ (id)defaultSound { return [[[self alloc] init] autorelease]; } + (id)soundNamed:(NSString *)n { return [self defaultSound]; } - (id)copyWithZone:(NSZone *)z { return [self retain]; }
@end
@interface UNNotificationContent : NSObject <NSCopying, NSMutableCopying> { NSString *_title, *_subtitle, *_body, *_category, *_thread; NSDictionary *_info; id _sound; NSNumber *_badge; NSArray *_extra; }
@property (copy) NSString *title, *subtitle, *body, *categoryIdentifier, *threadIdentifier;
@property (copy) NSDictionary *userInfo;
@property (copy) id sound;
@property (copy) NSNumber *badge;
@property (copy) NSArray *attachments;
@end
@interface UNMutableNotificationContent : UNNotificationContent
@end
@implementation UNNotificationContent
@synthesize title = _title, subtitle = _subtitle, body = _body, categoryIdentifier = _category, threadIdentifier = _thread, userInfo = _info, sound = _sound, badge = _badge, attachments = _extra;
- (id)init { if ((self = [super init])) { _title = _subtitle = _body = _category = _thread = @""; _info = [[NSDictionary alloc] init]; _extra = [[NSArray alloc] init]; } return self; } - (void)dealloc { [_title release]; [_subtitle release]; [_body release]; [_category release]; [_thread release]; [_info release]; [_sound release]; [_badge release]; [_extra release]; [super dealloc]; }
- (id)_as:(Class)k { UNNotificationContent *c = [[k alloc] init]; c.title = _title; c.subtitle = _subtitle; c.body = _body; c.categoryIdentifier = _category; c.threadIdentifier = _thread; c.userInfo = _info; c.sound = _sound; c.badge = _badge; c.attachments = _extra; return c; } - (id)copyWithZone:(NSZone *)z { return [self _as:[UNNotificationContent class]]; } - (id)mutableCopyWithZone:(NSZone *)z { return [self _as:[UNMutableNotificationContent class]]; }
@end
@implementation UNMutableNotificationContent
@end
@interface UNNotificationRequest : NSObject { NSString *_name; UNNotificationContent *_content; id _trigger; }
@end
@implementation UNNotificationRequest
+ (id)requestWithIdentifier:(NSString *)n content:(UNNotificationContent *)c trigger:(id)t { UNNotificationRequest *r = [[[self alloc] init] autorelease]; r->_name = [n copy]; r->_content = [c copy]; r->_trigger = [t retain]; return r; } - (void)dealloc { [_name release]; [_content release]; [_trigger release]; [super dealloc]; } - (NSString *)identifier { return _name; } - (UNNotificationContent *)content { return _content; } - (id)trigger { return _trigger; }
@end
@interface UNNotificationAction : NSObject { NSString *_name, *_title; NSUInteger _options; }
@end
@implementation UNNotificationAction
+ (id)actionWithIdentifier:(NSString *)n title:(NSString *)t options:(NSUInteger)o { UNNotificationAction *a = [[[self alloc] init] autorelease]; a->_name = [n copy]; a->_title = [t copy]; a->_options = o; return a; } - (void)dealloc { [_name release]; [_title release]; [super dealloc]; } - (NSString *)identifier { return _name; } - (NSString *)title { return _title; } - (NSUInteger)options { return _options; }
@end
@interface UNNotificationCategory : NSObject { NSString *_name; NSArray *_actions, *_intents; NSUInteger _options; }
@end
@implementation UNNotificationCategory
+ (id)categoryWithIdentifier:(NSString *)n actions:(NSArray *)a intentIdentifiers:(NSArray *)i options:(NSUInteger)o { UNNotificationCategory *c = [[[self alloc] init] autorelease]; c->_name = [n copy]; c->_actions = [a copy]; c->_intents = [i copy]; c->_options = o; return c; } - (void)dealloc { [_name release]; [_actions release]; [_intents release]; [super dealloc]; } - (NSString *)identifier { return _name; } - (NSArray *)actions { return _actions; }
@end
@interface UNUserNotificationCenter : NSObject { id _delegate; NSSet *_categories; }
@end
@implementation UNUserNotificationCenter
+ (UNUserNotificationCenter *)currentNotificationCenter { static UNUserNotificationCenter *c; static dispatch_once_t once; dispatch_once(&once, ^{ c = [[self alloc] init]; }); return c; } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (void)setNotificationCategories:(NSSet *)s { [_categories autorelease]; _categories = [s copy]; }
static bool (*show(void))(const char *, const char *) { static bool (*f)(const char *, const char *); static dispatch_once_t once; dispatch_once(&once, ^{ f = dlsym(RTLD_DEFAULT, "MXENotify"); }); return f; }
- (void)requestAuthorizationWithOptions:(NSUInteger)o completionHandler:(void (^)(BOOL, NSError *))b { if (!b) return; b = [[b copy] autorelease]; dispatch_async(dispatch_get_global_queue(0, 0), ^{ b(show() != NULL, nil); }); }
- (void)addNotificationRequest:(UNNotificationRequest *)r withCompletionHandler:(void (^)(NSError *))b {
  UNNotificationContent *c = [r content]; NSString *text = [c.subtitle length] ? [NSString stringWithFormat:@"%@\n%@", c.subtitle, c.body] : c.body; b = [[b copy] autorelease];
  dispatch_async(dispatch_get_main_queue(), ^{ bool y = show() && show()([c.title UTF8String], [text UTF8String]); if (b) b(y ? nil : [NSError errorWithDomain:UNErrorDomain code:1 userInfo:nil]); });
}
- (void)removeAllDeliveredNotifications { } - (void)removeAllPendingNotificationRequests { } - (void)removeDeliveredNotificationsWithIdentifiers:(NSArray *)a { } - (void)removePendingNotificationRequestsWithIdentifiers:(NSArray *)a { }
@end
@interface UNTextInputNotificationAction : UNNotificationAction { NSString *_button, *_hint; }
@end
@implementation UNTextInputNotificationAction
+ (id)actionWithIdentifier:(NSString *)n title:(NSString *)t options:(NSUInteger)o textInputButtonTitle:(NSString *)b textInputPlaceholder:(NSString *)p { UNTextInputNotificationAction *a = [self actionWithIdentifier:n title:t options:o]; a->_button = [b copy]; a->_hint = [p copy]; return a; }
- (NSString *)textInputButtonTitle { return _button; } - (NSString *)textInputPlaceholder { return _hint; } - (void)dealloc { [_button release]; [_hint release]; [super dealloc]; }
@end
@interface UNTimeIntervalNotificationTrigger : NSObject { @public NSTimeInterval _wait; BOOL _again; }
@end
@implementation UNTimeIntervalNotificationTrigger
+ (id)triggerWithTimeInterval:(NSTimeInterval)t repeats:(BOOL)y { UNTimeIntervalNotificationTrigger *r = [[[self alloc] init] autorelease]; r->_wait = t; r->_again = y; return r; } - (NSTimeInterval)timeInterval { return _wait; } - (BOOL)repeats { return _again; } - (id)copyWithZone:(NSZone *)z { return [self retain]; }
@end
