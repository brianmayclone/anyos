// Requests and responses.
#import "../private.h"
#import <Foundation/NSNetwork.h>

// Names of header fields are equal in any case. The dictionary keeps the first spelling.
static NSString *known(NSDictionary *d, NSString *f) { for (NSString *k in d) if ([k caseInsensitiveCompare:f] == NSOrderedSame) return k; return f; }
static NSString *safe(NSString *s) {
  // A line break would begin another field.
  return [s rangeOfCharacterFromSet:[NSCharacterSet newlineCharacterSet]].location == NSNotFound ? s : [[s componentsSeparatedByCharactersInSet:[NSCharacterSet newlineCharacterSet]] componentsJoinedByString:@" "];
}
@implementation NSURLRequest
+ (id)requestWithURL:(NSURL *)u { return [[[self alloc] initWithURL:u] autorelease]; }
+ (id)requestWithURL:(NSURL *)u cachePolicy:(NSURLRequestCachePolicy)p timeoutInterval:(NSTimeInterval)t { return [[[self alloc] initWithURL:u cachePolicy:p timeoutInterval:t] autorelease]; }
- (id)init { return [self initWithURL:nil]; }
- (id)initWithURL:(NSURL *)u { return [self initWithURL:u cachePolicy:NSURLRequestUseProtocolCachePolicy timeoutInterval:60]; }
- (id)initWithURL:(NSURL *)u cachePolicy:(NSURLRequestCachePolicy)p timeoutInterval:(NSTimeInterval)t {
  if ((self = [super init])) { _url = [u copy]; _policy = p; _timeout = t; _method = @"GET"; _fields = [[NSMutableDictionary alloc] init]; } return self;
}
- (void)dealloc { [_url release]; [_method release]; [_fields release]; [_body release]; [super dealloc]; }
- (id)_as:(Class)c { NSURLRequest *r = [[c alloc] initWithURL:_url cachePolicy:_policy timeoutInterval:_timeout]; r->_method = [_method copy]; [r->_fields setDictionary:_fields]; r->_body = [_body copy]; return r; }
- (id)copyWithZone:(NSZone *)z { return [self isMemberOfClass:[NSURLRequest class]] ? [self retain] : [self _as:[NSURLRequest class]]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [self _as:[NSMutableURLRequest class]]; }
- (NSURL *)URL { return _url; }
- (NSURLRequestCachePolicy)cachePolicy { return _policy; }
- (NSTimeInterval)timeoutInterval { return _timeout; }
- (NSString *)HTTPMethod { return _method; }
- (NSDictionary *)allHTTPHeaderFields { return [[_fields copy] autorelease]; }
- (NSData *)HTTPBody { return _body; }
- (NSString *)valueForHTTPHeaderField:(NSString *)f { return f ? [_fields objectForKey:known(_fields, f)] : nil; }
- (BOOL)isEqual:(id)o { if (o == self) return YES; if (![o isKindOfClass:[NSURLRequest class]]) return NO; NSURLRequest *r = o; return [_method isEqual:r->_method] && [_fields isEqual:r->_fields] && (_url == r->_url || [_url isEqual:r->_url]) && (_body == r->_body || [_body isEqual:r->_body]); }
- (NSUInteger)hash { return [_url hash]; }
- (NSString *)description { return [NSString stringWithFormat:@"%@ { URL: %@ }", [super description], _url]; }
@end
@implementation NSMutableURLRequest
@dynamic URL, cachePolicy, timeoutInterval, HTTPMethod, allHTTPHeaderFields, HTTPBody;
- (void)setURL:(NSURL *)u { if (u != _url) { [_url release]; _url = [u copy]; } }
- (void)setCachePolicy:(NSURLRequestCachePolicy)p { _policy = p; }
- (void)setTimeoutInterval:(NSTimeInterval)t { _timeout = t; }
- (void)setHTTPMethod:(NSString *)m { NSString *n = m ? [safe(m) copy] : @"GET"; [_method release]; _method = n; }
- (void)setHTTPBody:(NSData *)d { if (d != _body) { [_body release]; _body = [d copy]; } }
- (void)setAllHTTPHeaderFields:(NSDictionary *)d { [_fields removeAllObjects]; for (NSString *k in d) [self setValue:[d objectForKey:k] forHTTPHeaderField:k]; }
- (void)setValue:(NSString *)v forHTTPHeaderField:(NSString *)f { if (!f) return; NSString *k = known(_fields, safe(f)); if (v) [_fields setObject:safe(v) forKey:k]; else [_fields removeObjectForKey:k]; }
- (void)addValue:(NSString *)v forHTTPHeaderField:(NSString *)f { NSString *old = [self valueForHTTPHeaderField:f]; [self setValue:old ? [NSString stringWithFormat:@"%@,%@", old, v] : v forHTTPHeaderField:f]; }
@end

@implementation NSURLResponse
- (id)initWithURL:(NSURL *)u MIMEType:(NSString *)t expectedContentLength:(NSInteger)n textEncodingName:(NSString *)e { if ((self = [super init])) { _url = [u copy]; _type = [t copy]; _length = n; _encoding = [e copy]; } return self; }
- (void)dealloc { [_url release]; [_type release]; [_encoding release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSURL *)URL { return _url; }
- (NSString *)MIMEType { return _type; }
- (NSString *)textEncodingName { return _encoding; }
- (long long)expectedContentLength { return _length; }
- (NSString *)_named { return nil; }
- (NSString *)suggestedFilename {
  // The name comes from the server: only its last part, and never a hidden one or a folder.
  NSString *n = [[self _named] ?: [_url lastPathComponent] lastPathComponent]; while ([n hasPrefix:@"."]) n = [n substringFromIndex:1];
  n = [[n componentsSeparatedByCharactersInSet:[NSCharacterSet characterSetWithCharactersInString:@"/\\:"]] componentsJoinedByString:@"_"]; return [n length] && ![n isEqualToString:@"_"] ? n : [_url host] ?: @"unknown";
}
@end
@implementation NSHTTPURLResponse
- (id)initWithURL:(NSURL *)u statusCode:(NSInteger)s HTTPVersion:(NSString *)v headerFields:(NSDictionary *)f {
  NSString *type = [f objectForKey:known(f, @"Content-Type")], *size = [f objectForKey:known(f, @"Content-Length")], *name = nil; NSCharacterSet *blank = [NSCharacterSet characterSetWithCharactersInString:@" \t\""];
  NSArray *parts = [type componentsSeparatedByString:@";"]; for (NSString *p in parts) { NSString *q = [p stringByTrimmingCharactersInSet:blank]; if ([[q lowercaseString] hasPrefix:@"charset="]) name = [[[q substringFromIndex:8] stringByTrimmingCharactersInSet:blank] lowercaseString]; }
  type = [[[parts count] ? [parts objectAtIndex:0] : nil stringByTrimmingCharactersInSet:blank] lowercaseString]; long long n = [size longLongValue];
  if ((self = [super initWithURL:u MIMEType:type expectedContentLength:size && n >= 0 ? (NSInteger)n : -1 textEncodingName:name])) { _status = s; _fields = f ? [f copy] : [[NSDictionary alloc] init]; } return self;
}
- (void)dealloc { [_fields release]; [super dealloc]; }
- (NSInteger)statusCode { return _status; }
- (NSDictionary *)allHeaderFields { return _fields; }
- (NSString *)valueForHTTPHeaderField:(NSString *)f { return f ? [_fields objectForKey:known(_fields, f)] : nil; }
- (NSString *)_named {
  for (NSString *p in [[self valueForHTTPHeaderField:@"Content-Disposition"] componentsSeparatedByString:@";"]) { NSString *q = [p stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceCharacterSet]];
    if ([[q lowercaseString] hasPrefix:@"filename="]) return [[q substringFromIndex:9] stringByTrimmingCharactersInSet:[NSCharacterSet characterSetWithCharactersInString:@" \""]]; }
  return nil;
}
+ (NSString *)localizedStringForStatusCode:(NSInteger)s {
  switch (s) { case 200: return @"no error"; case 301: return @"moved permanently"; case 304: return @"not modified"; case 400: return @"bad request"; case 401: return @"unauthorized"; case 403: return @"forbidden"; case 404: return @"not found"; case 500: return @"internal server error"; case 503: return @"service unavailable"; }
  return s < 200 ? @"informational" : s < 300 ? @"success" : s < 400 ? @"redirected" : s < 500 ? @"client error" : @"server error";
}
- (NSString *)description { return [NSString stringWithFormat:@"%@ { URL: %@ } { Status Code: %ld, Headers %@ }", [super description], [self URL], (long)_status, _fields]; }
@end

// Hints for the network that change nothing here.
@implementation NSURLRequest (NSNetworkServiceType)
- (NSUInteger)networkServiceType { return 0; } - (BOOL)allowsCellularAccess { return YES; } - (BOOL)allowsExpensiveNetworkAccess { return YES; } - (BOOL)allowsConstrainedNetworkAccess { return YES; } - (BOOL)assumesHTTP3Capable { return NO; }
@end
@implementation NSMutableURLRequest (NSNetworkServiceType)
- (void)setNetworkServiceType:(NSUInteger)t { } - (void)setAllowsCellularAccess:(BOOL)y { } - (void)setAllowsExpensiveNetworkAccess:(BOOL)y { } - (void)setAllowsConstrainedNetworkAccess:(BOOL)y { } - (void)setAssumesHTTP3Capable:(BOOL)y { }
@end
