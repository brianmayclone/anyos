// The parts of an address, by RFC 3986.
#import "../private.h"
#include <ctype.h>

enum { SCHEME, USER, PASSWORD, HOST, PATH, QUERY, FRAGMENT };

@implementation NSURLQueryItem
- (id)initWithName:(NSString *)n value:(NSString *)v { if ((self = [super init])) { _name = n ? [n copy] : @""; _value = [v copy]; } return self; }
+ (id)queryItemWithName:(NSString *)n value:(NSString *)v { return [[[self alloc] initWithName:n value:v] autorelease]; }
- (void)dealloc { [_name release]; [_value release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (NSString *)name { return _name; }
- (NSString *)value { return _value; }
- (NSUInteger)hash { return [_name hash] ^ [_value hash]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSURLQueryItem class]] && [_name isEqual:[o name]] && (_value == [o value] || [_value isEqual:[o value]])); }
- (NSString *)description { return [NSString stringWithFormat:@"<NSURLQueryItem %p> {name = %@, value = %@}", self, _name, _value]; }
@end

static NSCharacterSet *allowed(int part) {
    switch (part) {
    case USER: return [NSCharacterSet URLUserAllowedCharacterSet];
    case PASSWORD: return [NSCharacterSet URLPasswordAllowedCharacterSet];
    case HOST: return [NSCharacterSet URLHostAllowedCharacterSet];
    case PATH: return [NSCharacterSet URLPathAllowedCharacterSet];
    default: return [NSCharacterSet URLQueryAllowedCharacterSet];
    }
}
static NSString *encoded(NSString *s, int part) { return [s stringByAddingPercentEncodingWithAllowedCharacters:allowed(part)]; }
// Only characters that may stand in an address, and % only before two digits.
static BOOL valid(NSString *s) {
    for (NSUInteger i = 0, n = [s length]; i < n; i++) {
        unichar c = [s characterAtIndex:i];
        if (c <= ' ' || c >= 127 || strchr("\"<>\\^`{|}", c)) return NO;
        if (c == '%' && (i + 2 >= n || !isxdigit([s characterAtIndex:i + 1]) || !isxdigit([s characterAtIndex:i + 2]))) return NO;
    }
    return YES;
}
static NSString *before(NSString **s, NSString *mark, BOOL last) {
    NSRange r = [*s rangeOfString:mark options:last ? NSBackwardsSearch : 0];
    if (r.location == NSNotFound) return nil;
    NSString *a = [*s substringToIndex:r.location];
    *s = [*s substringFromIndex:NSMaxRange(r)];
    return a;
}

@implementation NSURLComponents
- (void)_set:(int)i to:(NSString *)s { s = [s copy]; [_part[i] release]; _part[i] = s; }
- (void)_check:(NSString *)s { if (s && !valid(s)) _MXERaise(NSInvalidArgumentException, @"*** -[NSURLComponents]: invalid characters in %@", s); }
- (id)initWithString:(NSString *)s {
    if (!(self = [super init])) return nil;
    if (!s || !valid(s)) { [self release]; return nil; }
    NSString *rest = s, *a;
    if ((a = before(&rest, @"#", NO))) { [self _set:FRAGMENT to:rest]; rest = a; }
    if ((a = before(&rest, @"?", NO))) { [self _set:QUERY to:rest]; rest = a; }
    NSUInteger colon = [rest rangeOfString:@":"].location, slash = [rest rangeOfString:@"/"].location;
    if (colon != NSNotFound && colon > 0 && colon < slash) {
        BOOL good = isalpha([rest characterAtIndex:0]);
        for (NSUInteger i = 0; i < colon; i++) { unichar c = [rest characterAtIndex:i]; good &= isalnum(c) || c == '+' || c == '-' || c == '.'; }
        if (!good) { [self release]; return nil; }
        [self _set:SCHEME to:[rest substringToIndex:colon]];
        rest = [rest substringFromIndex:colon + 1];
    }
    if ([rest hasPrefix:@"//"]) {
        rest = [rest substringFromIndex:2];
        NSUInteger end = [rest rangeOfString:@"/"].location;
        NSString *place = end == NSNotFound ? rest : [rest substringToIndex:end];
        rest = end == NSNotFound ? @"" : [rest substringFromIndex:end];
        if ((a = before(&place, @"@", YES))) {
            NSString *password = a, *user = before(&password, @":", NO);
            [self _set:USER to:user ? user : a];
            if (user) [self _set:PASSWORD to:password];
        }
        NSUInteger port = [place rangeOfString:@":" options:NSBackwardsSearch].location, bracket = [place rangeOfString:@"]"].location;
        if (port != NSNotFound && (bracket == NSNotFound || port > bracket)) {
            NSString *digits = [place substringFromIndex:port + 1];
            for (NSUInteger i = 0; i < [digits length]; i++) if (!isdigit([digits characterAtIndex:i])) { [self release]; return nil; }
            if ([digits length]) _port = [[NSNumber alloc] initWithInteger:[digits integerValue]];
            place = [place substringToIndex:port];
        }
        [self _set:HOST to:place];
    }
    [self _set:PATH to:rest];
    return self;
}
- (id)init { return [self initWithString:@""]; }
- (id)initWithURL:(NSURL *)u resolvingAgainstBaseURL:(BOOL)r { return [self initWithString:r ? [u absoluteString] : [u relativeString]]; }
+ (id)componentsWithString:(NSString *)s { return [[[self alloc] initWithString:s] autorelease]; }
+ (id)componentsWithURL:(NSURL *)u resolvingAgainstBaseURL:(BOOL)r { return [[[self alloc] initWithURL:u resolvingAgainstBaseURL:r] autorelease]; }
- (void)dealloc { for (int i = 0; i < 7; i++) [_part[i] release]; [_port release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSURLComponents *c = [[[self class] alloc] init]; for (int i = 0; i < 7; i++) [c _set:i to:_part[i]]; [c setPort:_port]; return c; }

- (NSString *)string {
    BOOL place = _part[HOST] || _part[USER] || _part[PASSWORD] || _port;
    NSString *path = _part[PATH] ? _part[PATH] : @"";
    if (place ? [path length] && ![path hasPrefix:@"/"] : [path hasPrefix:@"//"]) return nil;
    NSMutableString *s = [NSMutableString string];
    if (_part[SCHEME]) [s appendFormat:@"%@:", _part[SCHEME]];
    if (place) {
        [s appendString:@"//"];
        if (_part[USER] || _part[PASSWORD]) {
            [s appendString:_part[USER] ? _part[USER] : @""];
            if (_part[PASSWORD]) [s appendFormat:@":%@", _part[PASSWORD]];
            [s appendString:@"@"];
        }
        [s appendString:_part[HOST] ? _part[HOST] : @""];
        if (_port) [s appendFormat:@":%@", _port];
    }
    [s appendString:path];
    if (_part[QUERY]) [s appendFormat:@"?%@", _part[QUERY]];
    if (_part[FRAGMENT]) [s appendFormat:@"#%@", _part[FRAGMENT]];
    return s;
}
- (NSURL *)URL { return [self URLRelativeToURL:nil]; }
- (NSURL *)URLRelativeToURL:(NSURL *)base { NSString *s = [self string]; return s ? [NSURL URLWithString:s relativeToURL:base] : nil; }
- (NSString *)scheme { return _part[SCHEME]; }
- (void)setScheme:(NSString *)s { [self _check:s]; [self _set:SCHEME to:s]; }
- (NSNumber *)port { return _port; }
- (void)setPort:(NSNumber *)n { n = [n copy]; [_port release]; _port = n; }
#define PART(name, Name, i) \
- (NSString *)name { return [_part[i] stringByRemovingPercentEncoding]; } \
- (void)set##Name:(NSString *)s { [self _set:i to:encoded(s, i)]; } \
- (NSString *)percentEncoded##Name { return _part[i]; } \
- (void)setPercentEncoded##Name:(NSString *)s { [self _check:s]; [self _set:i to:s]; }
PART(user, User, USER) PART(password, Password, PASSWORD) PART(host, Host, HOST)
PART(path, Path, PATH) PART(query, Query, QUERY) PART(fragment, Fragment, FRAGMENT)

- (NSArray *)_items:(BOOL)raw {
    if (!_part[QUERY]) return nil;
    NSMutableArray *a = [NSMutableArray array];
    if (![_part[QUERY] length]) return a;
    for (NSString *s in [_part[QUERY] componentsSeparatedByString:@"&"]) {
        NSString *value = s, *name = before(&value, @"=", NO);
        if (!name) { name = s; value = nil; }
        [a addObject:[NSURLQueryItem queryItemWithName:raw ? name : [name stringByRemovingPercentEncoding] value:raw ? value : [value stringByRemovingPercentEncoding]]];
    }
    return a;
}
- (void)_setItems:(NSArray *)a raw:(BOOL)raw {
    NSMutableCharacterSet *plain = [[[NSCharacterSet URLQueryAllowedCharacterSet] mutableCopy] autorelease];
    [plain removeCharactersInString:@"&="];
    NSMutableArray *parts = [NSMutableArray array];
    for (NSURLQueryItem *i in a) {
        NSString *n = raw ? [i name] : [[i name] stringByAddingPercentEncodingWithAllowedCharacters:plain];
        NSString *v = raw ? [i value] : [[i value] stringByAddingPercentEncodingWithAllowedCharacters:plain];
        [self _check:n]; [self _check:v];
        [parts addObject:v ? [NSString stringWithFormat:@"%@=%@", n, v] : n];
    }
    [self _set:QUERY to:a ? [parts componentsJoinedByString:@"&"] : nil];
}
- (NSArray *)queryItems { return [self _items:NO]; }
- (void)setQueryItems:(NSArray *)a { [self _setItems:a raw:NO]; }
- (NSArray *)percentEncodedQueryItems { return [self _items:YES]; }
- (void)setPercentEncodedQueryItems:(NSArray *)a { [self _setItems:a raw:YES]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSURLComponents class]] && (_part[HOST] != nil) == ([o percentEncodedHost] != nil) && [[self description] isEqual:[o description]]); }
- (NSUInteger)hash { return [[self description] hash]; }
- (NSString *)description { NSString *s = [self string]; return s ? s : [NSString stringWithFormat:@"%@ %@ %@", _part[SCHEME], _part[HOST], _part[PATH]]; }
@end
