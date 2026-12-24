// Types of the contents of files by their names, as servers send them.
#import <Foundation/Foundation.h>
#include <dlfcn.h>
extern CFStringRef UTTypeCreatePreferredIdentifierForTag(CFStringRef, CFStringRef, CFStringRef), UTTypeCopyPreferredTagWithClass(CFStringRef, CFStringRef);
@interface NSURLFileTypeMappings : NSObject
@end
@implementation NSURLFileTypeMappings
+ (id)sharedMappings {
  static id only;
  static dispatch_once_t once;
  dispatch_once(&once, ^{ only = [[self alloc] init]; });
  return only;
}
static NSString *other(NSString *text, CFStringRef from, CFStringRef to) {
  // CoreServices knows the types, and is above Foundation.
  __typeof__(UTTypeCreatePreferredIdentifierForTag) *type = dlsym(RTLD_DEFAULT, "UTTypeCreatePreferredIdentifierForTag");
  __typeof__(UTTypeCopyPreferredTagWithClass) *tag = dlsym(RTLD_DEFAULT, "UTTypeCopyPreferredTagWithClass");
  CFStringRef t = text && type && tag ? type(from, (CFStringRef)text, NULL) : NULL, r = t ? tag(t, to) : NULL;
  if (t) CFRelease(t);
  return [(id)r autorelease];
}
#define NAME CFSTR("public.filename-extension")
#define MIME CFSTR("public.mime-type")
- (NSString *)MIMETypeForExtension:(NSString *)e { return other(e, NAME, MIME); }
- (NSString *)preferredExtensionForMIMEType:(NSString *)t { return other(t, MIME, NAME); }
- (NSArray *)extensionsForMIMEType:(NSString *)t {
  NSString *e = [self preferredExtensionForMIMEType:t];
  return e ? [NSArray arrayWithObject:e] : nil;
}
@end
