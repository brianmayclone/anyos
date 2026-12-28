// Events between programs, their values, and scripts.
#import "../private.h"

enum { TEXT = 'utxt', NUMBER = 'long', TRUTH = 'bool', LIST = 'list', RECORD = 'reco', NOTHING = 'null' };

@implementation NSAppleEventDescriptor
- (id)_initWith:(id)v type:(DescType)t { if ((self = [super init])) { _value = [v copy]; _type = t; } return self; }
- (id)init { return [self _initWith:nil type:NOTHING]; }
- (id)initListDescriptor { if ((self = [self _initWith:nil type:LIST])) _list = [[NSMutableArray alloc] init]; return self; }
- (id)initRecordDescriptor { return [self _initWith:nil type:RECORD]; }
- (id)initWithAEDescNoCopy:(const struct AEDesc *)d { return [self init]; }
+ (id)nullDescriptor { return [[[self alloc] init] autorelease]; }
+ (id)listDescriptor { return [[[self alloc] initListDescriptor] autorelease]; }
+ (id)recordDescriptor { return [[[self alloc] initRecordDescriptor] autorelease]; }
+ (id)descriptorWithString:(NSString *)s { return [[[self alloc] _initWith:s type:TEXT] autorelease]; }
+ (id)descriptorWithInt32:(SInt32)n { return [[[self alloc] _initWith:[NSNumber numberWithInt:n] type:NUMBER] autorelease]; }
+ (id)descriptorWithBoolean:(Boolean)y { return [[[self alloc] _initWith:[NSNumber numberWithBool:y] type:TRUTH] autorelease]; }
- (void)dealloc { [_value release]; [_list release]; [_parts release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z {
    NSAppleEventDescriptor *d = [[[self class] alloc] _initWith:_value type:_type];
    d->_list = [_list mutableCopy];
    d->_parts = [_parts mutableCopy];
    return d;
}

+ (id)descriptorWithFileURL:(NSURL *)u { return [[[self alloc] _initWith:[u absoluteString] type:'furl'] autorelease]; }
- (NSURL *)fileURLValue { if (_type != 'furl') return nil; return [NSURL URLWithString:_value]; }
- (NSData *)data { return [[self stringValue] dataUsingEncoding:NSUTF8StringEncoding]; }
- (NSAppleEventDescriptor *)coerceToDescriptorType:(DescType)t { if (t == _type) return self; return t == TEXT || t == 'furl' ? [[[[self class] alloc] _initWith:[self stringValue] type:t] autorelease] : nil; }
- (DescType)descriptorType { return _type; }
- (NSString *)stringValue { return _type == TRUTH ? ([_value boolValue] ? @"true" : @"false") : [_value description]; }
- (SInt32)int32Value { return [_value intValue]; }
- (Boolean)booleanValue { return [_value boolValue]; }

// Items count from 1. A single value is its own first item.
- (NSInteger)numberOfItems { return _list ? (NSInteger)[_list count] : _type == RECORD ? (NSInteger)[_parts count] : _value ? 1 : 0; }
- (NSAppleEventDescriptor *)descriptorAtIndex:(NSInteger)i {
    if (!_list) return i == 1 && _value ? self : nil;
    return i >= 1 && i <= (NSInteger)[_list count] ? [_list objectAtIndex:(NSUInteger)i - 1] : nil;
}
- (void)insertDescriptor:(NSAppleEventDescriptor *)d atIndex:(NSInteger)i {
    if (!_list || !d) return;
    if (i >= 1 && i <= (NSInteger)[_list count]) [_list replaceObjectAtIndex:(NSUInteger)i - 1 withObject:d]; else [_list addObject:d];
}
- (void)removeDescriptorAtIndex:(NSInteger)i { if (i >= 1 && i <= (NSInteger)[_list count]) [_list removeObjectAtIndex:(NSUInteger)i - 1]; }

- (NSAppleEventDescriptor *)paramDescriptorForKeyword:(AEKeyword)k { return [_parts objectForKey:[NSNumber numberWithUnsignedInt:k]]; }
- (void)setParamDescriptor:(NSAppleEventDescriptor *)d forKeyword:(AEKeyword)k {
    if (!d) return;
    if (!_parts) _parts = [[NSMutableDictionary alloc] init];
    [_parts setObject:d forKey:[NSNumber numberWithUnsignedInt:k]];
}
- (NSAppleEventDescriptor *)descriptorForKeyword:(AEKeyword)k { return [self paramDescriptorForKeyword:k]; }
- (void)setDescriptor:(NSAppleEventDescriptor *)d forKeyword:(AEKeyword)k { [self setParamDescriptor:d forKeyword:k]; }
@end

@interface MXEEventHandler : NSObject { @public id object; SEL action; } @end
@implementation MXEEventHandler @end
@implementation NSAppleEventManager
+ (NSAppleEventManager *)sharedAppleEventManager { static NSAppleEventManager *m; static dispatch_once_t once; dispatch_once(&once, ^{ m = [[self alloc] init]; }); return m; }
- (id)init { if ((self = [super init])) _handlers = [[NSMutableDictionary alloc] init]; return self; }
static NSNumber *both(AEEventClass c, AEEventID i) { return [NSNumber numberWithUnsignedLongLong:(uint64_t)c << 32 | i]; }
- (void)setEventHandler:(id)o andSelector:(SEL)s forEventClass:(AEEventClass)c andEventID:(AEEventID)i { MXEEventHandler *h = [[MXEEventHandler alloc] init]; h->object = o; h->action = s; [_handlers setObject:h forKey:both(c, i)]; [h release]; }
- (void)removeEventHandlerForEventClass:(AEEventClass)c andEventID:(AEEventID)i { [_handlers removeObjectForKey:both(c, i)]; }
- (NSAppleEventDescriptor *)currentAppleEvent { return nil; }
- (NSAppleEventDescriptor *)currentReplyAppleEvent { return nil; }
// The documents to open, as addresses of files.
- (BOOL)_openFiles:(NSArray *)files {
  MXEEventHandler *h = [_handlers objectForKey:both('aevt', 'odoc')]; if (!h) return NO;
  NSAppleEventDescriptor *e = [[[NSAppleEventDescriptor alloc] init] autorelease], *r = [[[NSAppleEventDescriptor alloc] init] autorelease], *all = [NSAppleEventDescriptor listDescriptor];
  for (NSString *f in files) [all insertDescriptor:[NSAppleEventDescriptor descriptorWithFileURL:[NSURL fileURLWithPath:f]] atIndex:0];
  [e setParamDescriptor:all forKeyword:'----']; [h->object performSelector:h->action withObject:e withObject:r]; return YES;
}
// AppKit hands over an address that the program was started with.
- (BOOL)_open:(NSString *)address {
  MXEEventHandler *h = [_handlers objectForKey:both('GURL', 'GURL')]; if (!h) return NO; NSAppleEventDescriptor *e = [[[NSAppleEventDescriptor alloc] init] autorelease], *r = [[[NSAppleEventDescriptor alloc] init] autorelease];
  [e setParamDescriptor:[NSAppleEventDescriptor descriptorWithString:address] forKeyword:'----']; [h->object performSelector:h->action withObject:e withObject:r]; return YES;
}
@end

NSString *const NSAppleScriptErrorMessage = @"NSAppleScriptErrorMessage", *const NSAppleScriptErrorNumber = @"NSAppleScriptErrorNumber",
    *const NSAppleScriptErrorAppName = @"NSAppleScriptErrorAppName", *const NSAppleScriptErrorBriefMessage = @"NSAppleScriptErrorBriefMessage",
    *const NSAppleScriptErrorRange = @"NSAppleScriptErrorRange";
// Scripts control other Mac programs. Those are not there, and programs get the error that says so.
@implementation NSAppleScript
- (id)initWithSource:(NSString *)s { if ((self = [super init])) _source = [s copy]; return self; }
- (id)initWithContentsOfURL:(NSURL *)u error:(NSDictionary **)e {
    NSString *s = [NSString stringWithContentsOfURL:u encoding:NSUTF8StringEncoding error:NULL];
    if (s) return [self initWithSource:s];
    if (e) *e = [NSDictionary dictionaryWithObject:[NSNumber numberWithInt:-43] forKey:NSAppleScriptErrorNumber]; // fnfErr
    [self release];
    return nil;
}
- (void)dealloc { [_source release]; [super dealloc]; }
- (NSString *)source { return _source; }
- (BOOL)isCompiled { return NO; }
- (BOOL)_fail:(NSDictionary **)e {
    NSString *s = @"Scripts are not available.";
    if (e) *e = [NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithInt:-600], NSAppleScriptErrorNumber, s, NSAppleScriptErrorMessage, s, NSAppleScriptErrorBriefMessage, nil];
    return NO;
}
- (BOOL)compileAndReturnError:(NSDictionary **)e { return [self _fail:e]; }
- (NSAppleEventDescriptor *)executeAndReturnError:(NSDictionary **)e { [self _fail:e]; return nil; }
@end
