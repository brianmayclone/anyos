// Events as objects. AppKit changes its own into these and back. A program can
// make them but not send them, because the input belongs to the desktop.
#include "../foundation/type.h"
#include <CoreGraphics/CGEvent.h>
#include <stdarg.h>
#include <time.h>

enum { FIELDS = 200, MOST_TEXT = 20 };
struct __CGEvent {
    CFRuntimeBase base;
    CGEventType type;
    CGEventFlags flags;
    CGPoint place;
    CGEventTimestamp time;
    double fields[FIELDS];
    unsigned long length;
    UniChar text[MOST_TEXT];
};
CF_TYPE(CGEvent)

CGEventRef CGEventCreate(CGEventSourceRef source) {
    CGEventRef e = (CGEventRef)_CFRuntimeCreateInstance(NULL, CGEventGetTypeID(), sizeof *e - sizeof e->base, NULL);
    memset((char *)e + sizeof e->base, 0, sizeof *e - sizeof e->base);
    e->time = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    return e;
}
CGEventRef CGEventCreateCopy(CGEventRef old) {
    if (!old) return NULL;
    CGEventRef e = CGEventCreate(NULL);
    memcpy((char *)e + sizeof e->base, (char *)old + sizeof e->base, sizeof *e - sizeof e->base);
    return e;
}
CGEventRef CGEventCreateKeyboardEvent(CGEventSourceRef source, CGKeyCode key, bool down) {
    CGEventRef e = CGEventCreate(source);
    e->type = down ? kCGEventKeyDown : kCGEventKeyUp;
    e->fields[kCGKeyboardEventKeycode] = key;
    return e;
}
CGEventRef CGEventCreateMouseEvent(CGEventSourceRef source, CGEventType type, CGPoint p, CGMouseButton button) {
    CGEventRef e = CGEventCreate(source);
    e->type = type;
    e->place = p;
    e->fields[kCGMouseEventButtonNumber] = button;
    return e;
}
CGEventType CGEventGetType(CGEventRef e) { return e ? e->type : kCGEventNull; }
void CGEventSetType(CGEventRef e, CGEventType t) { if (e) e->type = t; }
CGEventFlags CGEventGetFlags(CGEventRef e) { return e ? e->flags : 0; }
void CGEventSetFlags(CGEventRef e, CGEventFlags f) { if (e) e->flags = f; }
CGPoint CGEventGetLocation(CGEventRef e) { return e ? e->place : CGPointZero; }
void CGEventSetLocation(CGEventRef e, CGPoint p) { if (e) e->place = p; }
CGEventTimestamp CGEventGetTimestamp(CGEventRef e) { return e ? e->time : 0; }
void CGEventSetTimestamp(CGEventRef e, CGEventTimestamp t) { if (e) e->time = t; }
double CGEventGetDoubleValueField(CGEventRef e, CGEventField f) { return e && f < FIELDS ? e->fields[f] : 0; }
void CGEventSetDoubleValueField(CGEventRef e, CGEventField f, double v) { if (e && f < FIELDS) e->fields[f] = v; }
int64_t CGEventGetIntegerValueField(CGEventRef e, CGEventField f) { return (int64_t)CGEventGetDoubleValueField(e, f); }
void CGEventSetIntegerValueField(CGEventRef e, CGEventField f, int64_t v) { CGEventSetDoubleValueField(e, f, (double)v); }
void CGEventKeyboardSetUnicodeString(CGEventRef e, unsigned long n, const UniChar *s) {
    if (!e) return;
    e->length = n < MOST_TEXT ? n : MOST_TEXT;
    memcpy(e->text, s, e->length * sizeof *s);
}
void CGEventKeyboardGetUnicodeString(CGEventRef e, unsigned long room, unsigned long *n, UniChar *s) {
    const unsigned long length = !e ? 0 : e->length < room ? e->length : room;
    if (length && s) memcpy(s, e->text, length * sizeof *s);
    if (n) *n = s ? length : e ? e->length : 0;
}
void CGEventPost(CGEventTapLocation place, CGEventRef e) {}
void CGEventPostToPid(pid_t pid, CGEventRef e) {}
void CGEventPostToPSN(void *program, CGEventRef e) {}
// Made events never reach the desktop, so there is nothing to combine or to hold back.
int32_t CGEnableEventStateCombining(boolean_t y) { return 0; }
int32_t CGSetLocalEventsSuppressionInterval(CFTimeInterval seconds) { return 0; }
int32_t CGSetLocalEventsFilterDuringSuppressionState(uint32_t which, uint32_t when) { return 0; }

CGEventRef CGEventCreateScrollWheelEvent2(CGEventSourceRef source, uint32_t unit, uint32_t count, int32_t a, int32_t b, int32_t c) {
    CGEventRef e = CGEventCreate(source);
    enum { LINES = 11, PIXELS = 96, POINTS = 10 }; // the fields for one direction; the others follow
    e->type = kCGEventScrollWheel;
    int32_t by[] = {a, b, c};
    for (uint32_t i = 0; i < 3 && i < count; i++) {
        e->fields[LINES + i] = unit ? by[i] : by[i] / POINTS;
        e->fields[PIXELS + i] = unit ? by[i] * POINTS : by[i];
    }
    return e;
}
CGEventRef CGEventCreateScrollWheelEvent(CGEventSourceRef source, uint32_t unit, uint32_t count, int32_t a, ...) {
    va_list l;
    va_start(l, a);
    int32_t b = count > 1 ? va_arg(l, int32_t) : 0, c = count > 2 ? va_arg(l, int32_t) : 0;
    va_end(l);
    return CGEventCreateScrollWheelEvent2(source, unit, count, a, b, c);
}
uint32_t CGEventSourceCounterForEventType(int32_t state, CGEventType type) { return 0; }
// All events have the same source.
// Made events never hold back those of the user here.
void CGEventSourceSetLocalEventsSuppressionInterval(CGEventSourceRef s, double seconds) { }
double CGEventSourceGetLocalEventsSuppressionInterval(CGEventSourceRef s) { return 0; }
CGEventSourceRef CGEventSourceCreate(int32_t state) { return (CGEventSourceRef)CFDataCreate(NULL, (const UInt8 *)&state, sizeof state); }
