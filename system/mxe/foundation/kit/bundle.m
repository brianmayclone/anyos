// NSBundle on CFBundle.
#import "../private.h"
#import <Foundation/NSFiles.h>
#include <limits.h>
#include <objc/runtime.h>
#include <pthread.h>
#define AUTO(o) [(id)(o) autorelease]

NSNotificationName const NSBundleDidLoadNotification = @"NSBundleDidLoadNotification";
NSString *const NSLoadedClasses = @"NSLoadedClasses";
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
// There is one object for each bundle, and it stays.
static CFMutableDictionaryRef known; // CFBundle to NSBundle
@implementation NSBundle
static NSBundle *of(CFBundleRef b) {
  if (!b) return nil;
  pthread_mutex_lock(&lock); if (!known) known = CFDictionaryCreateMutable(DEFAULT, 0, NULL, NULL);
  NSBundle *n = (NSBundle *)CFDictionaryGetValue(known, b);
  if (!n) { n = [[NSBundle allocWithZone:NULL] _initWith:b]; CFDictionarySetValue(known, b, n); }
  pthread_mutex_unlock(&lock); return n;
}
- (id)_initWith:(CFBundleRef)b { if ((self = [super init])) { _bundle = (CFBundleRef)CFRetain(b); CFURLRef u = CFBundleCopyBundleURL(b); _path = [[[(NSURL *)u absoluteURL] path] copy]; if (u) CFRelease(u); } return self; }
+ (NSBundle *)mainBundle { return of(CFBundleGetMainBundle()); }
- (id)initWithPath:(NSString *)p { return [self initWithURL:[p length] ? [NSURL fileURLWithPath:p isDirectory:YES] : nil]; }
- (id)initWithURL:(NSURL *)u {
  BOOL folder = NO; CFBundleRef b = u && [[NSFileManager defaultManager] fileExistsAtPath:[u path] isDirectory:&folder] && folder ? CFBundleCreate(DEFAULT, (CFURLRef)[NSURL fileURLWithPath:[[u path] stringByStandardizingPath] isDirectory:YES]) : NULL;
  [self release]; if (!b) return nil;
  NSBundle *n = [of(b) retain]; CFRelease(b); return n;
}
- (id)init { return [self initWithURL:nil]; }
+ (id)bundleWithPath:(NSString *)p { return [[[self alloc] initWithPath:p] autorelease]; }
+ (id)bundleWithURL:(NSURL *)u { return [[[self alloc] initWithURL:u] autorelease]; }
+ (NSBundle *)bundleWithIdentifier:(NSString *)i { return i ? of(CFBundleGetBundleWithIdentifier((CFStringRef)i)) : nil; }
// `Name.app/Contents/MacOS/x`, `Name.framework/Versions/A/x` and `Name.framework/x`.
static NSBundle *around(const char *image) {
  char real[PATH_MAX]; NSString *p = image ? [NSString stringWithUTF8String:realpath(image, real) ? real : image] : nil; NSString *f = [p stringByDeletingLastPathComponent];
  for (int i = 0; i < 4 && [f length] > 1; i++, f = [f stringByDeletingLastPathComponent]) { NSString *x = [f pathExtension]; if ([x length] && ([[NSFileManager defaultManager] fileExistsAtPath:[f stringByAppendingPathComponent:@"Contents"]] || [x isEqualToString:@"framework"] || [x isEqualToString:@"bundle"])) return [NSBundle bundleWithPath:f]; }
  return nil;
}
+ (NSBundle *)bundleForClass:(Class)c { NSBundle *b = c ? around(class_getImageName(c)) : nil; return b ? b : [self mainBundle]; }
static NSArray *some(BOOL frameworks) {
  NSMutableArray *a = [NSMutableArray array]; if (!frameworks) [a addObject:[NSBundle mainBundle]];
  for (id b in (NSArray *)CFBundleGetAllBundles()) { NSBundle *n = of((CFBundleRef)b); if ([[n->_path pathExtension] isEqualToString:@"framework"] == frameworks && ![a containsObject:n]) [a addObject:n]; }
  return a;
}
+ (NSArray *)allBundles { return some(NO); }
+ (NSArray *)allFrameworks { return some(YES); }
- (NSString *)description { return [NSString stringWithFormat:@"NSBundle <%@> (%@)", _path, [self isLoaded] ? @"loaded" : @"not yet loaded"]; }

- (BOOL)isLoaded { return self == [NSBundle mainBundle] || CFBundleIsExecutableLoaded(_bundle); }
- (BOOL)preflightAndReturnError:(NSError **)e { CFErrorRef x = NULL; BOOL r = [self isLoaded] || CFBundlePreflightExecutable(_bundle, &x); if (e) *e = AUTO(x); else if (x) CFRelease(x); return r; }
- (BOOL)loadAndReturnError:(NSError **)e {
  if ([self isLoaded]) return YES;
  CFErrorRef x = NULL; BOOL r = CFBundleLoadExecutableAndReturnError(_bundle, &x); if (e) *e = AUTO(x); else if (x) CFRelease(x);
  if (!r) return NO;
  unsigned n = 0; const char **c = objc_copyClassNamesForImage([[self executablePath] fileSystemRepresentation], &n); NSMutableArray *a = [NSMutableArray array]; for (unsigned i = 0; i < n; i++) [a addObject:[NSString stringWithUTF8String:c[i]]]; free(c);
  [[NSNotificationCenter defaultCenter] postNotificationName:NSBundleDidLoadNotification object:self userInfo:[NSDictionary dictionaryWithObject:a forKey:NSLoadedClasses]]; return YES;
}
- (BOOL)load { NSError *e = nil; BOOL r = [self loadAndReturnError:&e]; if (!r) NSLog(@"Error loading %@: %@", [self executablePath], e); return r; }
- (BOOL)unload { return NO; }

static NSURL *absolute(CFURLRef u) { return [AUTO(u) absoluteURL]; }
- (NSURL *)bundleURL { return absolute(CFBundleCopyBundleURL(_bundle)); }
- (NSURL *)resourceURL { return absolute(CFBundleCopyResourcesDirectoryURL(_bundle)); }
- (NSURL *)executableURL { return absolute(CFBundleCopyExecutableURL(_bundle)); }
- (NSURL *)privateFrameworksURL { return absolute(CFBundleCopyPrivateFrameworksURL(_bundle)); }
- (NSURL *)sharedFrameworksURL { return absolute(CFBundleCopySharedFrameworksURL(_bundle)); }
- (NSURL *)sharedSupportURL { return absolute(CFBundleCopySharedSupportURL(_bundle)); }
- (NSURL *)builtInPlugInsURL { return absolute(CFBundleCopyBuiltInPlugInsURL(_bundle)); }
- (NSURL *)appStoreReceiptURL { return [[self bundleURL] URLByAppendingPathComponent:@"Contents/_MASReceipt/receipt"]; }
- (NSURL *)URLForAuxiliaryExecutable:(NSString *)n { return n ? absolute(CFBundleCopyAuxiliaryExecutableURL(_bundle, (CFStringRef)n)) : nil; }
- (NSString *)bundlePath { return _path; }
- (NSString *)resourcePath { return [[self resourceURL] path]; }
- (NSString *)executablePath { return [[self executableURL] path]; }
- (NSString *)privateFrameworksPath { return [[self privateFrameworksURL] path]; }
- (NSString *)sharedFrameworksPath { return [[self sharedFrameworksURL] path]; }
- (NSString *)sharedSupportPath { return [[self sharedSupportURL] path]; }
- (NSString *)builtInPlugInsPath { return [[self builtInPlugInsURL] path]; }
- (NSString *)pathForAuxiliaryExecutable:(NSString *)n { return [[self URLForAuxiliaryExecutable:n] path]; }
- (NSString *)bundleIdentifier { return (NSString *)CFBundleGetIdentifier(_bundle); }
- (NSString *)developmentLocalization { return (NSString *)CFBundleGetDevelopmentRegion(_bundle); }
- (NSDictionary *)infoDictionary { return (NSDictionary *)CFBundleGetInfoDictionary(_bundle); }
- (NSDictionary *)localizedInfoDictionary { return (NSDictionary *)CFBundleGetLocalInfoDictionary(_bundle); }
- (id)objectForInfoDictionaryKey:(NSString *)k { return k ? (id)CFBundleGetValueForInfoDictionaryKey(_bundle, (CFStringRef)k) : nil; }

#define TEXT(s) ((CFStringRef)([s length] ? s : nil))
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t subdirectory:(NSString *)d {
  // Without a name the first file of the type is meant.
  return [n length] ? absolute(CFBundleCopyResourceURL(_bundle, (CFStringRef)n, TEXT(t), TEXT(d))) : [[self URLsForResourcesWithExtension:t subdirectory:d] firstObject];
}
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t { return [self URLForResource:n withExtension:t subdirectory:nil]; }
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t subdirectory:(NSString *)d localization:(NSString *)l { return n ? absolute(CFBundleCopyResourceURLForLocalization(_bundle, (CFStringRef)n, TEXT(t), TEXT(d), (CFStringRef)l)) : nil; }
- (NSArray *)URLsForResourcesWithExtension:(NSString *)t subdirectory:(NSString *)d { NSMutableArray *a = [NSMutableArray array]; for (NSURL *u in AUTO(CFBundleCopyResourceURLsOfType(_bundle, TEXT(t), TEXT(d)))) [a addObject:[u absoluteURL]]; return a; }
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t { return [[self URLForResource:n withExtension:t] path]; }
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t inDirectory:(NSString *)d { return [[self URLForResource:n withExtension:t subdirectory:d] path]; }
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t inDirectory:(NSString *)d forLocalization:(NSString *)l { return [[self URLForResource:n withExtension:t subdirectory:d localization:l] path]; }
- (NSArray *)pathsForResourcesOfType:(NSString *)t inDirectory:(NSString *)d { return [[self URLsForResourcesWithExtension:t subdirectory:d] valueForKey:@"path"]; }
+ (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t inDirectory:(NSString *)d { NSString *p = [d stringByAppendingPathComponent:[t length] ? [n stringByAppendingPathExtension:t] : n]; return [[NSFileManager defaultManager] fileExistsAtPath:p] ? p : nil; }
+ (NSArray *)pathsForResourcesOfType:(NSString *)t inDirectory:(NSString *)d { NSMutableArray *a = [NSMutableArray array]; for (NSString *n in [[NSFileManager defaultManager] contentsOfDirectoryAtPath:d error:NULL]) if (![t length] || [[n pathExtension] isEqualToString:t]) [a addObject:[d stringByAppendingPathComponent:n]]; return a; }
- (NSString *)localizedStringForKey:(NSString *)k value:(NSString *)v table:(NSString *)t { return k ? AUTO(CFBundleCopyLocalizedString(_bundle, (CFStringRef)k, TEXT(v), TEXT(t))) : v ? v : @""; }
- (NSArray *)localizations { NSArray *a = AUTO(CFBundleCopyBundleLocalizations(_bundle)); return a ? a : [NSArray array]; }
- (NSArray *)preferredLocalizations { return AUTO(CFBundleCopyPreferredLocalizationsFromArray((CFArrayRef)[self localizations])); }
+ (NSArray *)preferredLocalizationsFromArray:(NSArray *)a { return AUTO(CFBundleCopyPreferredLocalizationsFromArray((CFArrayRef)a)); }
+ (NSArray *)preferredLocalizationsFromArray:(NSArray *)a forPreferences:(NSArray *)p { return AUTO(CFBundleCopyLocalizationsForPreferences((CFArrayRef)a, (CFArrayRef)p)); }
- (NSArray *)executableArchitectures { return AUTO(CFBundleCopyExecutableArchitectures(_bundle)); }
- (Class)classNamed:(NSString *)n { [self load]; Class c = NSClassFromString(n); return c && [NSBundle bundleForClass:c] == self ? c : Nil; }
- (Class)principalClass { if (!_principal && [self load]) { NSString *n = [self objectForInfoDictionaryKey:@"NSPrincipalClass"]; _principal = n ? NSClassFromString(n) : Nil; } return _principal; }
@end
