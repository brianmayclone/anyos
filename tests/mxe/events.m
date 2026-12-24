// Events of AppKit and those of CoreGraphics.
#import <AppKit/AppKit.h>
#include <CoreGraphics/CGEvent.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
int main(void) { @autoreleasepool {
    [NSApplication sharedApplication];
    NSEvent *e = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:NSEventModifierFlagShift timestamp:12.5 windowNumber:0 context:nil characters:@"\u00c4" charactersIgnoringModifiers:@"\u00c4" isARepeat:YES keyCode:39];
    CGEventRef c = e.CGEvent; UniChar text[4]; unsigned long n = 0; CGEventKeyboardGetUnicodeString(c, 4, &n, text);
    CHECK(CFGetTypeID(c) == CGEventGetTypeID() && CGEventGetType(c) == kCGEventKeyDown && CGEventGetFlags(c) == kCGEventFlagMaskShift && CGEventGetTimestamp(c) == 12500000000);
    CHECK(n == 1 && text[0] == 0xc4 && CGEventGetIntegerValueField(c, kCGKeyboardEventKeycode) == 39 && CGEventGetIntegerValueField(c, kCGKeyboardEventAutorepeat) == 1);
    NSEvent *back = [NSEvent eventWithCGEvent:c]; CHECK(back.type == e.type && back.keyCode == 39 && [back.characters isEqual:@"\u00c4"] && back.isARepeat);
    CGEventRef copy = CGEventCreateCopy(c); CGEventSetFlags(copy, kCGEventFlagMaskCommand); CHECK(CGEventGetFlags(c) == kCGEventFlagMaskShift && CGEventGetFlags(copy) == kCGEventFlagMaskCommand); CFRelease(copy);
    CGEventRef key = CGEventCreateKeyboardEvent(NULL, 36, true); CHECK([[NSEvent eventWithCGEvent:key].characters isEqual:@"\r"]); CFRelease(key);
    key = CGEventCreateKeyboardEvent(NULL, 126, false); back = [NSEvent eventWithCGEvent:key]; CHECK(back.type == NSEventTypeKeyUp && [back.characters characterAtIndex:0] == NSUpArrowFunctionKey); CFRelease(key);
    key = CGEventCreateKeyboardEvent(NULL, 49, true); CGEventSetFlags(key, kCGEventFlagMaskCommand); back = [NSEvent eventWithCGEvent:key]; CHECK(back.modifierFlags & NSEventModifierFlagCommand && back.characters); CFRelease(key);
    CGEventRef mouse = CGEventCreateMouseEvent(NULL, kCGEventLeftMouseDown, CGPointMake(30, 40), 0); CGEventSetIntegerValueField(mouse, kCGMouseEventClickState, 2); back = [NSEvent eventWithCGEvent:mouse];
    CHECK(back.type == NSEventTypeLeftMouseDown && back.clickCount == 2 && back.locationInWindow.x == 30); CGPoint p = CGEventGetLocation(back.CGEvent); CHECK(p.x == 30 && p.y == 40); CFRelease(mouse);
    CHECK(![NSEvent eventWithCGEvent:NULL] && CGEventGetFlags(NULL) == 0);
    printf("events: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
