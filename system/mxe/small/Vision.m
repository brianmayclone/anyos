// Text in pictures. There is no recognition in anyOS yet, so each request
// ends with an error.
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
NSString *const VNErrorDomain = @"com.apple.vis";
enum { NOT_IMPLEMENTED = 6 };
@interface VNRequest : NSObject { @public void (^_done)(id, NSError *); }
@end
@implementation VNRequest
- (id)init { return [self initWithCompletionHandler:nil]; }
- (id)initWithCompletionHandler:(void (^)(id, NSError *))done { if ((self = [super init])) _done = [done copy]; return self; }
- (NSArray *)results { return nil; }
- (void)cancel {}
- (void)dealloc { [_done release]; [super dealloc]; }
@end
@interface VNRecognizeTextRequest : VNRequest
@property (copy) NSArray *recognitionLanguages, *customWords;
@property NSInteger recognitionLevel;
@property BOOL usesLanguageCorrection, automaticallyDetectsLanguage;
@end
@implementation VNRecognizeTextRequest
@synthesize recognitionLanguages = _recognitionLanguages, customWords = _customWords, recognitionLevel = _recognitionLevel, usesLanguageCorrection = _usesLanguageCorrection, automaticallyDetectsLanguage = _automaticallyDetectsLanguage;
- (NSArray *)supportedRecognitionLanguagesAndReturnError:(NSError **)e { return @[]; }
@end
@interface VNImageRequestHandler : NSObject
@end
@implementation VNImageRequestHandler
- (id)initWithCGImage:(CGImageRef)i options:(NSDictionary *)o { return [self init]; }
- (id)initWithCGImage:(CGImageRef)i orientation:(uint32_t)r options:(NSDictionary *)o { return [self init]; }
- (id)initWithURL:(NSURL *)u options:(NSDictionary *)o { return [self init]; }
- (id)initWithData:(NSData *)d options:(NSDictionary *)o { return [self init]; }
- (BOOL)performRequests:(NSArray *)all error:(NSError **)out {
  NSError *e = [NSError errorWithDomain:VNErrorDomain code:NOT_IMPLEMENTED userInfo:nil];
  for (VNRequest *r in all) if (r->_done) r->_done(r, e);
  if (out) *out = e;
  return NO;
}
@end
