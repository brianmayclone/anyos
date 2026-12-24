// Requests and answers in archives, as they travel between processes.
#import "../private.h"
#import <Foundation/Foundation.h>

@implementation NSURLRequest (MXECoding)
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c {
  [c encodeObject:_url forKey:@"url"];
  [c encodeObject:_method forKey:@"method"];
  [c encodeObject:_fields forKey:@"fields"];
  [c encodeObject:_body forKey:@"body"];
  [c encodeDouble:_timeout forKey:@"timeout"];
  [c encodeInteger:(NSInteger)_policy forKey:@"policy"];
}
- (id)initWithCoder:(NSCoder *)c {
  NSURL *u = [c decodeObjectOfClass:[NSURL class] forKey:@"url"];
  if (!(self = [self initWithURL:u cachePolicy:(NSURLRequestCachePolicy)[c decodeIntegerForKey:@"policy"] timeoutInterval:[c decodeDoubleForKey:@"timeout"]])) return nil;
  NSString *m = [c decodeObjectOfClass:[NSString class] forKey:@"method"];
  if (m) {
    [_method release];
    _method = [m copy];
  }
  NSDictionary *f = [c decodePropertyListForKey:@"fields"];
  if ([f isKindOfClass:[NSDictionary class]]) [_fields setDictionary:f];
  _body = [[c decodeObjectOfClass:[NSData class] forKey:@"body"] copy];
  return self;
}
@end

@implementation NSURLResponse (MXECoding)
+ (BOOL)supportsSecureCoding { return YES; }
- (void)encodeWithCoder:(NSCoder *)c {
  [c encodeObject:_url forKey:@"url"];
  [c encodeObject:_type forKey:@"type"];
  [c encodeObject:_encoding forKey:@"encoding"];
  [c encodeInt64:_length forKey:@"length"];
}
- (id)initWithCoder:(NSCoder *)c {
  return [self initWithURL:[c decodeObjectOfClass:[NSURL class] forKey:@"url"] MIMEType:[c decodeObjectOfClass:[NSString class] forKey:@"type"]
     expectedContentLength:(NSInteger)[c decodeInt64ForKey:@"length"] textEncodingName:[c decodeObjectOfClass:[NSString class] forKey:@"encoding"]];
}
@end

@implementation NSHTTPURLResponse (MXECoding)
- (void)encodeWithCoder:(NSCoder *)c {
  [super encodeWithCoder:c];
  [c encodeInteger:_status forKey:@"status"];
  [c encodeObject:_fields forKey:@"fields"];
}
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super initWithCoder:c])) return nil;
  _status = [c decodeIntegerForKey:@"status"];
  NSDictionary *f = [c decodePropertyListForKey:@"fields"];
  _fields = [f isKindOfClass:[NSDictionary class]] ? [f copy] : [[NSDictionary alloc] init];
  return self;
}
@end
