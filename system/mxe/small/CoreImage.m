// Core Image without filters. Programs that bring filters of their own find the class to build on; none of the filters of macOS exists here,
// and saying so lets programs use their own code.
#import <Foundation/Foundation.h>
#define NAME(k, v) NSString *const k = @v;
NAME(kCIActiveKeys, "activeKeys") NAME(kCIAttributeDefault, "CIAttributeDefault") NAME(kCIAttributeFilterCategories, "CIAttributeFilterCategories") NAME(kCIAttributeFilterDisplayName, "CIAttributeFilterDisplayName")
NAME(kCIAttributeIdentity, "CIAttributeIdentity") NAME(kCIAttributeMax, "CIAttributeMax") NAME(kCIAttributeMin, "CIAttributeMin") NAME(kCIAttributeSliderMax, "CIAttributeSliderMax") NAME(kCIAttributeSliderMin, "CIAttributeSliderMin")
NAME(kCIAttributeType, "CIAttributeType") NAME(kCIAttributeTypeScalar, "CIAttributeTypeScalar") NAME(kCICategoryColorAdjustment, "CICategoryColorAdjustment") NAME(kCICategoryInterlaced, "CICategoryInterlaced")
NAME(kCICategoryNonSquarePixels, "CICategoryNonSquarePixels") NAME(kCICategoryStillImage, "CICategoryStillImage") NAME(kCICategoryVideo, "CICategoryVideo") NAME(kCIInputBiasKey, "inputBias") NAME(kCIInputBoostKey, "inputBoost")
NAME(kCIInputBoostShadowAmountKey, "inputBoostShadowAmount") NAME(kCIInputEVKey, "inputEV") NAME(kCIInputEnableChromaticNoiseTrackingKey, "inputEnableNoiseTracking") NAME(kCIInputLinearSpaceFilter, "inputLinearSpaceFilter")
NAME(kCIInputNeutralChromaticityXKey, "inputNeutralChromaticityX") NAME(kCIInputNeutralChromaticityYKey, "inputNeutralChromaticityY") NAME(kCIOutputImageKey, "outputImage") NAME(kCIInputImageKey, "inputImage")
const int kCIFormatRGBAf = 34;

@interface CIFilter : NSObject <NSCopying> { NSString *_name; } @property (copy) NSString *name; @end
static NSMutableDictionary *own; // filters of the program: their makers by name
@implementation CIFilter
@synthesize name = _name;
+ (void)registerFilterName:(NSString *)n constructor:(id)c classAttributes:(NSDictionary *)a { @synchronized(self) { if (!own) own = [[NSMutableDictionary alloc] init]; if (n && c) [own setObject:c forKey:n]; } }
+ (CIFilter *)filterWithName:(NSString *)n { id c; @synchronized(self) { c = n ? [own objectForKey:n] : nil; } return [c performSelector:@selector(filterWithName:) withObject:n]; }
+ (CIFilter *)filterWithName:(NSString *)n withInputParameters:(NSDictionary *)p { CIFilter *f = [self filterWithName:n]; for (NSString *k in p) [f setValue:[p objectForKey:k] forKey:k]; return f; }
+ (NSArray *)filterNamesInCategory:(NSString *)c { return [NSArray array]; } + (NSArray *)filterNamesInCategories:(NSArray *)c { return [NSArray array]; }
+ (id)filterWithCVPixelBuffer:(void *)b properties:(NSDictionary *)p options:(NSDictionary *)o { return nil; } + (id)filterWithImageURL:(NSURL *)u options:(NSDictionary *)o { return nil; } + (id)filterWithImageData:(NSData *)d options:(NSDictionary *)o { return nil; }
+ (NSString *)localizedNameForFilterName:(NSString *)n { return n; } + (NSString *)localizedNameForCategory:(NSString *)n { return n; }
- (void)setDefaults { NSDictionary *a = [self attributes]; for (NSString *k in a) { id d = [a objectForKey:k]; if ([d isKindOfClass:[NSDictionary class]] && [d objectForKey:kCIAttributeDefault]) [self setValue:[d objectForKey:kCIAttributeDefault] forKey:k]; } }
- (NSDictionary *)attributes { return [NSDictionary dictionary]; } - (NSArray *)inputKeys { return [NSArray array]; } - (NSArray *)outputKeys { return [NSArray arrayWithObject:kCIOutputImageKey]; }
- (id)outputImage { return nil; } - (id)copyWithZone:(NSZone *)z { CIFilter *f = [[[self class] alloc] init]; f.name = _name; return f; } - (void)dealloc { [_name release]; [super dealloc]; }
@end

// Without a context, programs draw by themselves.
@interface CIContext : NSObject @end
@implementation CIContext
+ (id)contextWithOptions:(NSDictionary *)o { return nil; } + (id)context { return nil; } + (id)contextWithMTLDevice:(id)d { return nil; } + (id)contextWithMTLDevice:(id)d options:(NSDictionary *)o { return nil; } + (id)contextWithCGContext:(void *)c options:(NSDictionary *)o { return nil; }
+ (id)contextWithCGLContext:(void *)c pixelFormat:(void *)p colorSpace:(void *)s options:(NSDictionary *)o { return nil; } - (id)initWithOptions:(NSDictionary *)o { [self release]; return nil; }
@end
NAME(kCIAttributeClass, "CIAttributeClass") NAME(kCICategoryGenerator, "CICategoryGenerator") const int kCIFormatARGB8 = 23;
// A picture is a recipe here that nobody can draw, so none is made.
@interface CIImage : NSObject @end
@implementation CIImage + (id)imageWithCGImage:(void *)i { return nil; } + (id)imageWithData:(NSData *)d { return nil; } + (id)imageWithContentsOfURL:(NSURL *)u { return nil; } + (id)imageWithCVPixelBuffer:(void *)b { return nil; } + (id)imageWithCVImageBuffer:(void *)b { return nil; } + (id)emptyImage { return nil; } - (id)initWithCGImage:(void *)i { [self release]; return nil; } - (id)initWithData:(NSData *)d { [self release]; return nil; } - (id)initWithCVPixelBuffer:(void *)b { [self release]; return nil; } @end
@interface CIVector : NSObject { double _v[4]; size_t _n; } @end
@implementation CIVector
+ (id)vectorWithValues:(const double *)v count:(size_t)n { CIVector *c = [[[self alloc] init] autorelease]; c->_n = n; for (size_t i = 0; i < n && i < 4; i++) c->_v[i] = v[i]; return c; }
+ (id)vectorWithX:(double)x { return [self vectorWithValues:&x count:1]; } + (id)vectorWithX:(double)x Y:(double)y { double v[] = {x, y}; return [self vectorWithValues:v count:2]; } + (id)vectorWithX:(double)x Y:(double)y Z:(double)z { double v[] = {x, y, z}; return [self vectorWithValues:v count:3]; } + (id)vectorWithX:(double)x Y:(double)y Z:(double)z W:(double)w { double v[] = {x, y, z, w}; return [self vectorWithValues:v count:4]; }
- (double)X { return _v[0]; } - (double)Y { return _v[1]; } - (double)Z { return _v[2]; } - (double)W { return _v[3]; } - (size_t)count { return _n; } - (double)valueAtIndex:(size_t)i { return i < 4 ? _v[i] : 0; }
@end
@interface CIColor : NSObject @property (readonly) double red, green, blue, alpha; @end
@implementation CIColor
- (id)initWithRed:(double)r green:(double)g blue:(double)b alpha:(double)a { if ((self = [super init])) { _red = r; _green = g; _blue = b; _alpha = a; } return self; }
+ (id)colorWithRed:(double)r green:(double)g blue:(double)b alpha:(double)a { return [[[self alloc] initWithRed:r green:g blue:b alpha:a] autorelease]; } + (id)colorWithRed:(double)r green:(double)g blue:(double)b { return [self colorWithRed:r green:g blue:b alpha:1]; }
@end
