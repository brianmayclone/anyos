// Properties of files by the functions of CoreFoundation. NSURL has them.
#include <CoreFoundation/CoreFoundation.h>
#import "private.h"
#define KEY(n) const CFStringRef kCFURL##n = CFSTR("NSURL" #n);
KEY(NameKey) KEY(LocalizedNameKey) KEY(IsRegularFileKey) KEY(IsDirectoryKey) KEY(IsSymbolicLinkKey) KEY(IsVolumeKey) KEY(IsPackageKey) KEY(IsHiddenKey) KEY(IsReadableKey) KEY(IsWritableKey) KEY(IsExecutableKey) KEY(CreationDateKey) KEY(ContentAccessDateKey) KEY(ContentModificationDateKey) KEY(AttributeModificationDateKey) KEY(LinkCountKey) KEY(TypeIdentifierKey) KEY(FileSizeKey) KEY(FileAllocatedSizeKey) KEY(TotalFileSizeKey) KEY(TotalFileAllocatedSizeKey) KEY(IsAliasFileKey) KEY(ParentDirectoryURLKey) KEY(FileResourceTypeKey)
KEY(VolumeURLKey) KEY(VolumeNameKey) KEY(VolumeLocalizedNameKey) KEY(VolumeTotalCapacityKey) KEY(VolumeAvailableCapacityKey) KEY(VolumeIsReadOnlyKey) KEY(VolumeSupportsCaseSensitiveNamesKey) KEY(VolumeIsLocalKey) KEY(VolumeIsRemovableKey) KEY(VolumeIsEjectableKey) KEY(VolumeIsInternalKey) KEY(VolumeIsBrowsableKey) KEY(VolumeUUIDStringKey)
const CFStringRef NSURLVolumeURLForRemountingKey = CFSTR("NSURLVolumeURLForRemountingKey"), kCFURLFileSecurityKey = CFSTR("NSURLFileSecurityKey"), kCFURLHasHiddenExtensionKey = CFSTR("NSURLHasHiddenExtensionKey"), kCFURLTagNamesKey = CFSTR("NSURLTagNamesKey");
const CFStringRef NSURLEffectiveIconKey = CFSTR("NSURLEffectiveIconKey"), NSURLHasHiddenExtensionKey = CFSTR("NSURLHasHiddenExtensionKey"), NSURLTagNamesKey = CFSTR("NSURLTagNamesKey"), NSURLVolumeIsInternalKey = CFSTR("NSURLVolumeIsInternalKey");
const CFStringRef NSURLVolumeIsLocalKey = CFSTR("NSURLVolumeIsLocalKey"), NSURLVolumeIsRemovableKey = CFSTR("NSURLVolumeIsRemovableKey"), NSURLVolumeLocalizedNameKey = CFSTR("NSURLVolumeLocalizedNameKey");
@interface NSObject (Resources)
- (BOOL)getResourceValue:(id *)v forKey:(id)k error:(id *)e; - (id)resourceValuesForKeys:(id)k error:(id *)e; + (id)defaultManager; - (id)mountedVolumeURLsIncludingResourceValuesForKeys:(id)k options:(unsigned long)o; - (id)retain; - (id)initWithData:(id)d; + (id)URLWithString:(id)s;
@end
Boolean CFURLCopyResourcePropertyForKey(CFURLRef u, CFStringRef k, void *out, CFErrorRef *e) { id v = nil, x = nil; BOOL ok = [(id)u getResourceValue:&v forKey:(id)k error:&x]; if (!ok && e) *e = (CFErrorRef)[x retain]; if (out) *(id *)out = [v retain]; return ok; }
CFDictionaryRef CFURLCopyResourcePropertiesForKeys(CFURLRef u, CFArrayRef k, CFErrorRef *e) { id x = nil, d = [(id)u resourceValuesForKeys:(id)k error:&x]; if (!d && e) *e = (CFErrorRef)[x retain]; return (CFDictionaryRef)[d retain]; }
// A bookmark is the address of the file as text. It does not follow the file when it moves.
CFDataRef CFURLCreateBookmarkData(CFAllocatorRef a, CFURLRef u, CFOptionFlags o, CFArrayRef k, CFURLRef r, CFErrorRef *e) { CFURLRef all = u ? CFURLCopyAbsoluteURL(u) : NULL; if (!all) return NULL; CFDataRef d = CFStringCreateExternalRepresentation(a, CFURLGetString(all), kCFStringEncodingUTF8, 0); CFRelease(all); return d; }
CFURLRef CFURLCreateByResolvingBookmarkData(CFAllocatorRef a, CFDataRef d, CFOptionFlags o, CFURLRef r, CFArrayRef k, Boolean *stale, CFErrorRef *e) { if (stale) *stale = false; CFURLRef u = d && CFDataGetLength(d) > 7 && !memcmp(CFDataGetBytePtr(d), "file://", 7) ? CFURLCreateWithBytes(a, CFDataGetBytePtr(d), CFDataGetLength(d), kCFStringEncodingUTF8, NULL) : NULL; if (!u && e) *e = CFErrorCreate(a, kCFErrorDomainCocoa, 259, NULL); return u; }
// Alias files of the Finder are not read.
CFDataRef CFURLCreateBookmarkDataFromFile(CFAllocatorRef a, CFURLRef u, CFErrorRef *e) { if (e) *e = CFErrorCreate(a, kCFErrorDomainCocoa, 259, NULL); return NULL; }
Boolean CFURLStartAccessingSecurityScopedResource(CFURLRef u) { return true; } void CFURLStopAccessingSecurityScopedResource(CFURLRef u) { }
// An enumerator is a list of the addresses and the number of the next one.
static CFTypeRef enumerator(CFAllocatorRef a, NSArray *all) {
  CFMutableArrayRef m = CFArrayCreateMutable(a, 2, &kCFTypeArrayCallBacks);
  CFArrayAppendValue(m, all ? all : [NSArray array]);
  CFArrayAppendValue(m, [NSNumber numberWithInt:0]);
  return m;
}
CFTypeRef CFURLEnumeratorCreateForMountedVolumes(CFAllocatorRef a, CFOptionFlags o, CFArrayRef k) { return enumerator(a, [[(id)objc_getClass("NSFileManager") defaultManager] mountedVolumeURLsIncludingResourceValuesForKeys:(id)k options:0]); }
CFIndex CFURLEnumeratorGetNextURL(CFTypeRef e, CFURLRef *u, CFErrorRef *x) { CFMutableArrayRef m = (CFMutableArrayRef)e; CFArrayRef v = CFArrayGetValueAtIndex(m, 0); int i = 0; CFNumberGetValue(CFArrayGetValueAtIndex(m, 1), kCFNumberIntType, &i); if (i >= CFArrayGetCount(v)) return 2; if (u) *u = CFArrayGetValueAtIndex(v, i); i++; CFNumberRef n = CFNumberCreate(NULL, kCFNumberIntType, &i); CFArraySetValueAtIndex(m, 1, n); CFRelease(n); return 1; }

// `LANG` holds the language of the desktop, like "de_DE.UTF-8".
__attribute__((visibility("hidden"))) CFPropertyListRef _MXECopySystemPreference(CFStringRef key) {
  bool all = CFEqual(key, CFSTR("AppleLanguages")); if (!all && !CFEqual(key, CFSTR("AppleLocale"))) return NULL; const char *l = getenv("LANG"); size_t n = l ? strcspn(l, ".@") : 0; if (n < 2 || n > 16 || !strncmp(l, "POSIX", 5)) { l = "en_US"; n = 5; }
  CFMutableStringRef s = CFStringCreateMutable(NULL, 0); for (size_t i = 0; i < n; i++) { UniChar c = all && l[i] == '_' ? '-' : (UniChar)l[i]; CFStringAppendCharacters(s, &c, 1); } if (!all) return s;
  const void *v[] = {s, CFSTR("en")}; CFArrayRef a = CFArrayCreate(NULL, v, l[0] == 'e' && l[1] == 'n' ? 1 : 2, &kCFTypeArrayCallBacks); CFRelease(s); return a;
}

const CFStringRef kCFURLIsApplicationKey = CFSTR("NSURLIsApplicationKey"), kCFURLQuarantinePropertiesKey = CFSTR("NSURLQuarantinePropertiesKey"), kCFLocaleCurrentLocaleDidChangeNotification = CFSTR("kCFLocaleCurrentLocaleDidChangeNotification");
Boolean CFURLSetResourcePropertyForKey(CFURLRef u, CFStringRef k, CFTypeRef v, CFErrorRef *e) {
  NSError *x = nil;
  BOOL ok = [(id)u setResourceValue:(id)v forKey:(id)k error:&x];
  if (!ok && e) *e = (CFErrorRef)[x retain];
  return ok;
}
Boolean CFURLResourceIsReachable(CFURLRef u, CFErrorRef *e) {
  NSError *x = nil;
  BOOL ok = [(id)u checkResourceIsReachableAndReturnError:&x];
  if (!ok && e) *e = (CFErrorRef)[x retain];
  return ok;
}
CFTypeRef CFURLEnumeratorCreateForDirectoryURL(CFAllocatorRef a, CFURLRef u, CFOptionFlags o, CFArrayRef k) {
  enum { DEEP = 1, NO_HIDDEN = 2 };
  NSMutableArray *all = [NSMutableArray array];
  for (NSURL *v in [[(id)objc_getClass("NSFileManager") defaultManager] enumeratorAtURL:(NSURL *)u includingPropertiesForKeys:nil options:(o & DEEP ? 0 : NSDirectoryEnumerationSkipsSubdirectoryDescendants) | (o & NO_HIDDEN ? NSDirectoryEnumerationSkipsHiddenFiles : 0) errorHandler:nil]) [all addObject:v];
  return enumerator(a, all);
}
