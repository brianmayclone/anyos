// What the user is doing, for other computers and the search of the system.
// Here a program can note it down, and nobody else reads it.
#import <Foundation/Foundation.h>
@interface NSUserActivity : NSObject {
  NSString *_type, *_title;
  NSDictionary *_info;
  NSURL *_page, *_referrer;
  NSSet *_words, *_required;
  id _delegate;
  BOOL _valid, _changed, _handoff, _search, _public;
}
@end
@implementation NSUserActivity
- (id)initWithActivityType:(NSString *)t {
  if ((self = [super init])) {
    _type = [t copy];
    _info = [[NSDictionary alloc] init];
    _valid = _handoff = YES;
  }
  return self;
}
- (id)init { return [self initWithActivityType:[[NSBundle mainBundle] bundleIdentifier]]; }
- (void)dealloc {
  for (id o in [NSArray arrayWithObjects:_type, nil]) [o release];
  [_title release];
  [_info release];
  [_page release];
  [_referrer release];
  [_words release];
  [_required release];
  [super dealloc];
}
- (NSString *)activityType { return _type; }
#define COPIED(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { [field autorelease]; field = [v copy]; }
COPIED(NSString *, title, setTitle, _title)
COPIED(NSDictionary *, userInfo, setUserInfo, _info)
COPIED(NSURL *, webpageURL, setWebpageURL, _page)
COPIED(NSURL *, referrerURL, setReferrerURL, _referrer)
COPIED(NSSet *, keywords, setKeywords, _words)
COPIED(NSSet *, requiredUserInfoKeys, setRequiredUserInfoKeys, _required)
#define PLAIN(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }
PLAIN(id, delegate, setDelegate, _delegate)
PLAIN(BOOL, needsSave, setNeedsSave, _changed)
PLAIN(BOOL, isEligibleForHandoff, setEligibleForHandoff, _handoff)
PLAIN(BOOL, isEligibleForSearch, setEligibleForSearch, _search)
PLAIN(BOOL, isEligibleForPublicIndexing, setEligibleForPublicIndexing, _public)
- (void)addUserInfoEntriesFromDictionary:(NSDictionary *)d {
  NSMutableDictionary *m = [NSMutableDictionary dictionaryWithDictionary:_info];
  [m addEntriesFromDictionary:d];
  [self setUserInfo:m];
}
- (void)becomeCurrent { }
- (void)resignCurrent { }
- (void)invalidate { _valid = NO; }
@end
