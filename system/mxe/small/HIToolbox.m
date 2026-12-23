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
CFArrayRef TISCreateInputSourceList(CFDictionaryRef p, Boolean all) { CFTypeRef l = layout(); CFArrayRef a = CFArrayCreate(NULL, &l, 1, &kCFTypeArrayCallBacks); CFRelease(l); return a; } CFTypeRef TISCopyInputMethodKeyboardLayoutOverride(void) { return NULL; } UInt8 LMGetKbdType(void) { return 40; }

// Events of the Carbon kind never come. Keys for the whole desktop cannot be had yet, which a program learns.
void *GetApplicationEventTarget(void) { static int t; return &t; } void *GetEventDispatcherTarget(void) { return GetApplicationEventTarget(); } OSStatus InstallEventHandler(void *t, void *f, unsigned long n, const void *l, void *x, void **out) { static int h; if (out) *out = &h; return 0; } OSStatus RemoveEventHandler(void *h) { return 0; }
OSStatus GetEventParameter(void *e, UInt32 n, UInt32 t, UInt32 *was, unsigned long room, unsigned long *size, void *out) { return -9870; } UInt32 GetEventClass(void *e) { return 0; } UInt32 GetEventKind(void *e) { return 0; }
OSStatus RegisterEventHotKey(UInt32 k, UInt32 m, UInt64 id, void *t, UInt32 o, void **out) { if (out) *out = NULL; return -9878; } OSStatus UnregisterEventHotKey(void *h) { return 0; } OSStatus EnableSecureEventInput(void) { return 0; } OSStatus DisableSecureEventInput(void) { return 0; } Boolean IsSecureEventInputEnabled(void) { return false; }
