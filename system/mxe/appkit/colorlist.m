// Lists of named colours.
#import "kit.h"

@interface NSColorList : NSObject
- (NSColor *)colorWithKey:(NSString *)k;
- (void)setColor:(NSColor *)c forKey:(NSString *)k;
@end
@implementation NSColorList { NSString *_name; NSMutableArray *_keys; NSMutableDictionary *_colors; }
+ (NSArray *)availableColorLists { return [NSArray array]; }
+ (NSColorList *)colorListNamed:(NSString *)n { return nil; }
- (id)initWithName:(NSString *)n { if ((self = [super init])) { _name = [n copy]; _keys = [[NSMutableArray alloc] init]; _colors = [[NSMutableDictionary alloc] init]; } return self; }
- (id)initWithName:(NSString *)n fromFile:(NSString *)p { return [self initWithName:n]; }
- (id)init { return [self initWithName:@""]; }
- (void)dealloc { [_name release]; [_keys release]; [_colors release]; [super dealloc]; }
- (NSString *)name { return _name; }
- (NSArray *)allKeys { return [NSArray arrayWithArray:_keys]; }
- (BOOL)isEditable { return YES; }
- (NSColor *)colorWithKey:(NSString *)k { return [_colors objectForKey:k]; }
- (void)setColor:(NSColor *)c forKey:(NSString *)k { [self insertColor:c key:k atIndex:[_colors objectForKey:k] ? [_keys indexOfObject:k] : [_keys count]]; }
- (void)insertColor:(NSColor *)c key:(NSString *)k atIndex:(NSUInteger)i {
  if (!c || !k) return;
  [[k retain] autorelease];
  [_keys removeObject:k]; [_keys insertObject:k atIndex:MIN(i, [_keys count])]; [_colors setObject:c forKey:k];
}
- (void)removeColorWithKey:(NSString *)k { if (!k) return; [[k retain] autorelease]; [_keys removeObject:k]; [_colors removeObjectForKey:k]; }
@end
@implementation NSColorPanel (NSColorLists)
- (void)attachColorList:(NSColorList *)l { }
- (void)detachColorList:(NSColorList *)l { }
@end
