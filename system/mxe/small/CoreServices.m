// The old names of file types, and small helpers.
#import <Foundation/Foundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kUTTypeItem, "public.item") NAME(kUTTypeData, "public.data") NAME(kUTTypeText, "public.text") NAME(kUTTypePlainText, "public.plain-text") NAME(kUTTypeUTF8PlainText, "public.utf8-plain-text") NAME(kUTTypeHTML, "public.html") NAME(kUTTypeRTF, "public.rtf") NAME(kUTTypeImage, "public.image") NAME(kUTTypePNG, "public.png") NAME(kUTTypeJPEG, "public.jpeg") NAME(kUTTypeTIFF, "public.tiff") NAME(kUTTypeGIF, "com.compuserve.gif") NAME(kUTTypePDF, "com.adobe.pdf") NAME(kUTTypeURL, "public.url") NAME(kUTTypeFileURL, "public.file-url") NAME(kUTTypeFolder, "public.folder") NAME(kUTTypeDirectory, "public.directory") NAME(kUTTypeBundle, "com.apple.bundle") NAME(kUTTypeApplication, "com.apple.application") NAME(kUTTypeApplicationBundle, "com.apple.application-bundle") NAME(kUTTypePackage, "com.apple.package") NAME(kUTTypeAudio, "public.audio") NAME(kUTTypeMovie, "public.movie") NAME(kUTTypeZipArchive, "public.zip-archive") NAME(kUTTypeArchive, "public.archive")
NAME(kUTTagClassFilenameExtension, "public.filename-extension") NAME(kUTTagClassMIMEType, "public.mime-type") NAME(kUTTagClassOSType, "com.apple.ostype")
NAME(kLSQuarantineTypeKey, "LSQuarantineType") NAME(kLSQuarantineAgentNameKey, "LSQuarantineAgentName") NAME(kLSQuarantineOriginURLKey, "LSQuarantineOriginURL") NAME(kLSQuarantineDataURLKey, "LSQuarantineDataURL") NAME(kLSQuarantineTypeWebDownload, "LSQuarantineTypeWebDownload") NAME(kLSQuarantineTypeOtherDownload, "LSQuarantineTypeOtherDownload")
OSStatus CSBackupSetItemExcluded(CFURLRef u, Boolean y, Boolean by) { return 0; }
Boolean CSBackupIsItemExcluded(CFURLRef u, Boolean *by) { if (by) *by = false; return false; }
Boolean UTTypeEqual(CFStringRef a, CFStringRef b) { return a && b && CFStringCompare(a, b, kCFCompareCaseInsensitive) == kCFCompareEqualTo; }
@interface NSObject (Types)
+ (id)typeWithIdentifier:(NSString *)n; + (id)typeWithFilenameExtension:(NSString *)x; + (id)typeWithMIMEType:(NSString *)m; - (BOOL)conformsToType:(id)t; - (NSString *)identifier; - (NSString *)preferredFilenameExtension; - (NSString *)preferredMIMEType;
@end
static id type(CFStringRef n) { return [NSClassFromString(@"UTType") typeWithIdentifier:(id)n]; }
Boolean UTTypeConformsTo(CFStringRef a, CFStringRef b) { return UTTypeEqual(a, b) || [type(a) conformsToType:type(b)]; }
CFStringRef UTTypeCreatePreferredIdentifierForTag(CFStringRef k, CFStringRef v, CFStringRef above) { Class c = NSClassFromString(@"UTType"); return (CFStringRef)[[(CFEqual(k, kUTTagClassMIMEType) ? [c typeWithMIMEType:(id)v] : [c typeWithFilenameExtension:(id)v]) identifier] copy]; }
CFStringRef UTTypeCopyPreferredTagWithClass(CFStringRef n, CFStringRef k) { return (CFStringRef)[(CFEqual(k, kUTTagClassMIMEType) ? [type(n) preferredMIMEType] : [type(n) preferredFilenameExtension]) copy]; }
