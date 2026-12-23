// The little of Carbon that programs still use.
#import <AppKit/AppKit.h>
UInt32 GetCurrentKeyModifiers(void) { NSEventModifierFlags f = [NSEvent modifierFlags]; return (f & NSEventModifierFlagCommand ? 0x100 : 0) | (f & NSEventModifierFlagShift ? 0x200 : 0) | (f & NSEventModifierFlagCapsLock ? 0x400 : 0) | (f & NSEventModifierFlagOption ? 0x800 : 0) | (f & NSEventModifierFlagControl ? 0x1000 : 0); }
UInt32 GetCurrentEventKeyModifiers(void) { return GetCurrentKeyModifiers(); }
