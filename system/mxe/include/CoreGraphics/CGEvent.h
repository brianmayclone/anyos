/* Part of the macOS interface that MXE provides. Written from the documentation. */
#pragma once
#include <CoreGraphics/CoreGraphics.h>
__BEGIN_DECLS
typedef struct __CGEvent *CGEventRef;
typedef struct __CGEventSource *CGEventSourceRef;
typedef uint16_t CGKeyCode;
typedef uint64_t CGEventFlags, CGEventTimestamp;
/* The numbers are those of NSEventType. */
typedef uint32_t CGEventType, CGMouseButton, CGEventTapLocation, CGEventField;
enum : CGEventType { kCGEventNull, kCGEventLeftMouseDown, kCGEventLeftMouseUp, kCGEventRightMouseDown, kCGEventRightMouseUp, kCGEventMouseMoved, kCGEventLeftMouseDragged, kCGEventRightMouseDragged,
  kCGEventKeyDown = 10, kCGEventKeyUp, kCGEventFlagsChanged, kCGEventScrollWheel = 22, kCGEventOtherMouseDown = 25, kCGEventOtherMouseUp, kCGEventOtherMouseDragged };
enum : CGEventFlags { kCGEventFlagMaskAlphaShift = 0x10000, kCGEventFlagMaskShift = 0x20000, kCGEventFlagMaskControl = 0x40000, kCGEventFlagMaskAlternate = 0x80000, kCGEventFlagMaskCommand = 0x100000, kCGEventFlagMaskNumericPad = 0x200000, kCGEventFlagMaskSecondaryFn = 0x800000 };
enum : CGEventField { kCGMouseEventNumber, kCGMouseEventClickState, kCGMouseEventPressure, kCGMouseEventButtonNumber, kCGMouseEventDeltaX, kCGMouseEventDeltaY, kCGKeyboardEventAutorepeat = 8, kCGKeyboardEventKeycode, kCGScrollWheelEventDeltaAxis1 = 11, kCGScrollWheelEventDeltaAxis2 };
CFTypeID CGEventGetTypeID(void);
CGEventRef CGEventCreate(CGEventSourceRef);
CGEventRef CGEventCreateCopy(CGEventRef);
CGEventRef CGEventCreateKeyboardEvent(CGEventSourceRef, CGKeyCode, bool down);
CGEventRef CGEventCreateMouseEvent(CGEventSourceRef, CGEventType, CGPoint, CGMouseButton);
CGEventType CGEventGetType(CGEventRef);
void CGEventSetType(CGEventRef, CGEventType);
CGEventFlags CGEventGetFlags(CGEventRef);
void CGEventSetFlags(CGEventRef, CGEventFlags);
CGPoint CGEventGetLocation(CGEventRef);
void CGEventSetLocation(CGEventRef, CGPoint);
CGEventTimestamp CGEventGetTimestamp(CGEventRef);
void CGEventSetTimestamp(CGEventRef, CGEventTimestamp);
int64_t CGEventGetIntegerValueField(CGEventRef, CGEventField);
void CGEventSetIntegerValueField(CGEventRef, CGEventField, int64_t);
double CGEventGetDoubleValueField(CGEventRef, CGEventField);
void CGEventSetDoubleValueField(CGEventRef, CGEventField, double);
void CGEventKeyboardSetUnicodeString(CGEventRef, unsigned long length, const UniChar *);
void CGEventKeyboardGetUnicodeString(CGEventRef, unsigned long room, unsigned long *length, UniChar *);
void CGEventPost(CGEventTapLocation, CGEventRef);
void CGEventPostToPid(pid_t, CGEventRef);
__END_DECLS
