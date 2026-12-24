// More about the sources of input: only keyboard layouts exist, and every one
// can write ASCII. There is one document for input methods, always the active
// one, and its properties change nothing.
#include <CoreFoundation/CoreFoundation.h>
const CFStringRef kTISPropertyBundleID = CFSTR("TISPropertyBundleID");
const CFStringRef kTISPropertyInputSourceIsASCIICapable = CFSTR("TISPropertyInputSourceIsASCIICapable");
const CFStringRef kTISPropertyInputSourceIsEnabled = CFSTR("TISPropertyInputSourceIsEnabled");
const CFStringRef kTISPropertyInputSourceIsSelected = CFSTR("TISPropertyInputSourceIsSelected");
const CFStringRef kTISPropertyInputSourceIsEnableCapable = CFSTR("TISPropertyInputSourceIsEnableCapable");
const CFStringRef kTISPropertyInputSourceIsSelectCapable = CFSTR("TISPropertyInputSourceIsSelectCapable");
const CFStringRef kTISPropertyInputSourceType = CFSTR("TISPropertyInputSourceType");
const CFStringRef kTISPropertyInputSourceCategory = CFSTR("TISPropertyInputSourceCategory");
const CFStringRef kTISTypeKeyboardInputMode = CFSTR("TISTypeKeyboardInputMode");
const CFStringRef kTISTypeKeyboardLayout = CFSTR("TISTypeKeyboardLayout");
const CFStringRef kTISCategoryKeyboardInputSource = CFSTR("TISCategoryKeyboardInputSource");

// What all sources have in common: they are keyboard layouts, in use and right for ASCII.
void MXEDescribeSource(CFMutableDictionaryRef d) {
  const CFStringRef yes[] = {kTISPropertyInputSourceIsASCIICapable, kTISPropertyInputSourceIsEnabled, kTISPropertyInputSourceIsSelected,
      kTISPropertyInputSourceIsEnableCapable, kTISPropertyInputSourceIsSelectCapable};
  for (size_t i = 0; i < sizeof yes / sizeof *yes; i++) CFDictionarySetValue(d, yes[i], kCFBooleanTrue);
  CFDictionarySetValue(d, kTISPropertyInputSourceCategory, kTISCategoryKeyboardInputSource);
  CFDictionarySetValue(d, kTISPropertyInputSourceType, kTISTypeKeyboardLayout);
  CFDictionarySetValue(d, kTISPropertyBundleID, CFSTR("org.anyos.keylayout"));
}

extern CFTypeRef TISCopyCurrentKeyboardInputSource(void); extern CFArrayRef TISCreateInputSourceList(CFDictionaryRef, Boolean);
CFTypeRef TISCopyCurrentASCIICapableKeyboardLayoutInputSource(void) { return TISCopyCurrentKeyboardInputSource(); }
CFArrayRef TISCreateASCIICapableInputSourceList(void) { return TISCreateInputSourceList(NULL, false); }
UInt32 KBGetLayoutType(SInt16 keyboard) { return 'ISO '; }
enum { NO_DOCUMENT = -2500, NOT_FOUND = -2510 };
void *TSMGetActiveDocument(void) { static int document; return &document; }
OSStatus TSMSetDocumentProperty(void *d, UInt32 k, UInt32 n, const void *v) { return d ? 0 : NO_DOCUMENT; }
OSStatus TSMGetDocumentProperty(void *d, UInt32 k, UInt32 n, UInt32 *size, void *v) { return d ? NOT_FOUND : NO_DOCUMENT; }
OSStatus TSMRemoveDocumentProperty(void *d, UInt32 k) { return d ? 0 : NO_DOCUMENT; }
// Controls of the older toolbox are not drawn; AppKit draws those of programs.
OSStatus HIThemeDrawButton(const void *place, const void *info, void *context, UInt32 orientation, void *label) { return -4; }
