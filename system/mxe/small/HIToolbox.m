// The little of Carbon that programs still use.
#import <AppKit/AppKit.h>
UInt32 GetCurrentKeyModifiers(void) { NSEventModifierFlags f = [NSEvent modifierFlags]; return (f & NSEventModifierFlagCommand ? 0x100 : 0) | (f & NSEventModifierFlagShift ? 0x200 : 0) | (f & NSEventModifierFlagCapsLock ? 0x400 : 0) | (f & NSEventModifierFlagOption ? 0x800 : 0) | (f & NSEventModifierFlagControl ? 0x1000 : 0); }
UInt32 GetCurrentEventKeyModifiers(void) { return GetCurrentKeyModifiers(); }

// The keyboard belongs to the desktop. Programs see one layout.
const CFStringRef kTISPropertyInputSourceID = CFSTR("TISPropertyInputSourceID"), kTISPropertyLocalizedName = CFSTR("TISPropertyLocalizedName"), kTISPropertyInputSourceLanguages = CFSTR("TISPropertyInputSourceLanguages"),
    kTISPropertyUnicodeKeyLayoutData = CFSTR("TISPropertyUnicodeKeyLayoutData"), kTISNotifySelectedKeyboardInputSourceChanged = CFSTR("AppleSelectedInputSourcesChangedNotification");
static CFTypeRef layout(void) { static NSDictionary *d; @synchronized([NSApplication class]) { if (!d) d = [[NSDictionary alloc] initWithObjectsAndKeys:@"org.anyos.keylayout.current", (id)kTISPropertyInputSourceID, @"anyOS", (id)kTISPropertyLocalizedName, [NSArray array], (id)kTISPropertyInputSourceLanguages, nil]; } return CFRetain((CFTypeRef)d); }
CFTypeRef TISCopyCurrentKeyboardInputSource(void) { return layout(); }
CFTypeRef TISCopyCurrentASCIICapableKeyboardInputSource(void) { return layout(); }
CFTypeRef TISCopyCurrentKeyboardLayoutInputSource(void) { return layout(); }
CFTypeRef TISCopyInputSourceForLanguage(CFStringRef l) { return layout(); }
void *TISGetInputSourceProperty(CFTypeRef s, CFStringRef k) { return s ? (void *)CFDictionaryGetValue((CFDictionaryRef)s, k) : NULL; }
OSStatus TISSelectInputSource(CFTypeRef s) { return 0; }
