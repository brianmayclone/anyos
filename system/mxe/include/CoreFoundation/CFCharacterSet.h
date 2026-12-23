/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
__BEGIN_DECLS
typedef const struct CF_BRIDGED_TYPE(NSCharacterSet) __CFCharacterSet *CFCharacterSetRef;
typedef struct CF_BRIDGED_MUTABLE_TYPE(NSMutableCharacterSet) __CFCharacterSet *CFMutableCharacterSetRef;
typedef CF_ENUM(CFIndex, CFCharacterSetPredefinedSet) {
  kCFCharacterSetControl = 1, kCFCharacterSetWhitespace, kCFCharacterSetWhitespaceAndNewline, kCFCharacterSetDecimalDigit, kCFCharacterSetLetter,
  kCFCharacterSetLowercaseLetter, kCFCharacterSetUppercaseLetter, kCFCharacterSetNonBase, kCFCharacterSetDecomposable, kCFCharacterSetAlphaNumeric,
  kCFCharacterSetPunctuation, kCFCharacterSetIllegal, kCFCharacterSetCapitalizedLetter, kCFCharacterSetSymbol, kCFCharacterSetNewline
};
CFTypeID CFCharacterSetGetTypeID(void);
CFCharacterSetRef CFCharacterSetGetPredefined(CFCharacterSetPredefinedSet which);
CFCharacterSetRef CFCharacterSetCreateWithCharactersInRange(CFAllocatorRef a, CFRange r);
CFCharacterSetRef CFCharacterSetCreateWithCharactersInString(CFAllocatorRef a, CFStringRef s);
CFCharacterSetRef CFCharacterSetCreateWithBitmapRepresentation(CFAllocatorRef a, CFDataRef d);
CFCharacterSetRef CFCharacterSetCreateInvertedSet(CFAllocatorRef a, CFCharacterSetRef s);
CFCharacterSetRef CFCharacterSetCreateCopy(CFAllocatorRef a, CFCharacterSetRef s);
CFMutableCharacterSetRef CFCharacterSetCreateMutable(CFAllocatorRef a);
CFMutableCharacterSetRef CFCharacterSetCreateMutableCopy(CFAllocatorRef a, CFCharacterSetRef s);
Boolean CFCharacterSetIsSupersetOfSet(CFCharacterSetRef s, CFCharacterSetRef o);
Boolean CFCharacterSetHasMemberInPlane(CFCharacterSetRef s, CFIndex plane);
Boolean CFCharacterSetIsCharacterMember(CFCharacterSetRef s, UniChar c);
Boolean CFCharacterSetIsLongCharacterMember(CFCharacterSetRef s, UTF32Char c);
CFDataRef CFCharacterSetCreateBitmapRepresentation(CFAllocatorRef a, CFCharacterSetRef s);
void CFCharacterSetAddCharactersInRange(CFMutableCharacterSetRef s, CFRange r);
void CFCharacterSetRemoveCharactersInRange(CFMutableCharacterSetRef s, CFRange r);
void CFCharacterSetAddCharactersInString(CFMutableCharacterSetRef s, CFStringRef t);
void CFCharacterSetRemoveCharactersInString(CFMutableCharacterSetRef s, CFStringRef t);
void CFCharacterSetUnion(CFMutableCharacterSetRef s, CFCharacterSetRef o);
void CFCharacterSetIntersect(CFMutableCharacterSetRef s, CFCharacterSetRef o);
void CFCharacterSetInvert(CFMutableCharacterSetRef s);
Boolean CFStringFindCharacterFromSet(CFStringRef s, CFCharacterSetRef set, CFRange r, CFStringCompareFlags o, CFRange *found);
__END_DECLS
