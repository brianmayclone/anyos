// Events of AppKit as those of CoreGraphics, and back.
#import "view.h"
#include <CoreGraphics/CGEvent.h>

// The character of a key in the layout of the desktop.
static NSString *typed(unsigned key, NSEventModifierFlags f) {
    static const struct { uint8_t key; unichar c; } fixed[] = {
        {36, 13}, {48, 9}, {51, 127}, {53, 27}, {76, 3}, {115, NSHomeFunctionKey}, {116, NSPageUpFunctionKey}, {117, NSDeleteFunctionKey}, {119, NSEndFunctionKey},
        {121, NSPageDownFunctionKey}, {123, NSLeftArrowFunctionKey}, {124, NSRightArrowFunctionKey}, {125, NSDownArrowFunctionKey}, {126, NSUpArrowFunctionKey}};
    unichar c = 0;
    for (size_t i = 0; i < sizeof fixed / sizeof *fixed; i++) if (fixed[i].key == key) c = fixed[i].c;
    if (key < 128 && !c) {
        const bool shift = f & NSEventModifierFlagShift, option = f & NSEventModifierFlagOption;
        const unichar low = MXEKeys.layer[0][key], high = MXEKeys.layer[1][key];
        c = MXEKeys.layer[(option ? 2 : 0) + (shift ? 1 : 0)][key];
        if (!c) c = low;
        if (f & NSEventModifierFlagCapsLock && low >= 'a' && low <= 'z') c = high;
        if (f & NSEventModifierFlagControl && c >= '@' && c < 0x7f) c &= 31;
    }
    return c ? [NSString stringWithCharacters:&c length:1] : @"";
}

@implementation NSEvent (NSCoreGraphics)
- (CGEventRef)CGEvent {
    CGEventRef e = CGEventCreate(NULL);
    CGEventSetType(e, (CGEventType)_type);
    CGEventSetFlags(e, _flags);
    CGEventSetTimestamp(e, (CGEventTimestamp)(_time * 1e9));
    if (_type == NSEventTypeKeyDown || _type == NSEventTypeKeyUp || _type == NSEventTypeFlagsChanged) {
        unichar text[20];
        const NSUInteger n = MIN([_text length], 20);
        [_text getCharacters:text range:NSMakeRange(0, n)];
        CGEventKeyboardSetUnicodeString(e, n, text);
        CGEventSetIntegerValueField(e, kCGKeyboardEventKeycode, _code);
        CGEventSetIntegerValueField(e, kCGKeyboardEventAutorepeat, _again);
    } else {
        NSWindow *w = [self window]; const NSPoint p = w ? [w convertPointToScreen:[self locationInWindow]] : [self locationInWindow];
        CGEventSetLocation(e, CGPointMake(p.x, NSMaxY([[[NSScreen screens] firstObject] frame]) - p.y));
        CGEventSetIntegerValueField(e, kCGMouseEventClickState, [self clickCount]);
        CGEventSetIntegerValueField(e, kCGMouseEventButtonNumber, [self buttonNumber]);
        CGEventSetDoubleValueField(e, kCGMouseEventDeltaX, _dx);
        CGEventSetDoubleValueField(e, kCGMouseEventDeltaY, _dy);
        if (_type == NSEventTypeScrollWheel) { CGEventSetDoubleValueField(e, kCGScrollWheelEventDeltaAxis1, _dy); CGEventSetDoubleValueField(e, kCGScrollWheelEventDeltaAxis2, _dx); }
    }
    return (CGEventRef)[(id)e autorelease];
}
+ (NSEvent *)eventWithCGEvent:(CGEventRef)e {
    if (!e) return nil;
    const NSEventType type = (NSEventType)CGEventGetType(e);
    const NSEventModifierFlags f = (NSEventModifierFlags)CGEventGetFlags(e);
    const NSTimeInterval time = (double)CGEventGetTimestamp(e) / 1e9;
    if (type == NSEventTypeKeyDown || type == NSEventTypeKeyUp || type == NSEventTypeFlagsChanged) {
        const unsigned key = (unsigned)CGEventGetIntegerValueField(e, kCGKeyboardEventKeycode);
        unichar text[20];
        unsigned long n = 0;
        CGEventKeyboardGetUnicodeString(e, 20, &n, text);
        NSString *words = n ? [NSString stringWithCharacters:text length:n] : typed(key, f), *plain = typed(key, f & NSEventModifierFlagShift);
        return [NSEvent keyEventWithType:type location:NSZeroPoint modifierFlags:f timestamp:time windowNumber:0 context:nil characters:words
             charactersIgnoringModifiers:[plain length] ? plain : words isARepeat:CGEventGetIntegerValueField(e, kCGKeyboardEventAutorepeat) != 0 keyCode:(unsigned short)key];
    }
    if (type < NSEventTypeLeftMouseDown || type > NSEventTypeOtherMouseDragged) return nil;
    const CGPoint p = CGEventGetLocation(e);
    return [NSEvent mouseEventWithType:type location:NSMakePoint(p.x, NSMaxY([[[NSScreen screens] firstObject] frame]) - p.y) modifierFlags:f timestamp:time windowNumber:0 context:nil
                           eventNumber:0 clickCount:(NSInteger)CGEventGetIntegerValueField(e, kCGMouseEventClickState) pressure:1];
}
@end
