// Events as objects. AppKit changes its own into these and back. A program can
// make them but not send them, because the input belongs to the desktop.
#include "../foundation/type.h"
#include <CoreGraphics/CGEvent.h>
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
