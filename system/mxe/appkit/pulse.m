#import "kit.h"
#import "pulse.h"
#include <dlfcn.h>
#include <objc/runtime.h>

static unsigned long frames, layers, rounds;
void pulse_layer(void) { layers++; }
void pulse_drawn(void) { rounds++; }
void pulse_frame(void) { frames++; }
static struct { unsigned long asked; NSUInteger mask; double left; BOOL running, modal; } wait;
void pulse_waits(NSUInteger mask, double left, BOOL running, BOOL modal) { wait.asked++; wait.mask = mask; wait.left = left; wait.running = running; wait.modal = modal; }
void pulse_event(NSUInteger type, NSWindow *w, NSWindow *modal) {
  static int on = -1; if (on < 0) on = getenv("MXE_DEBUG") != NULL; if (!on || type == NSEventTypeMouseMoved || type == NSEventTypeApplicationDefined) return;
  fprintf(stderr, "MXE: event %lu for %s %p, modal %p\n", (unsigned long)type, w ? object_getClassName(w) : "no window", w, modal);
}
static void beat(CFRunLoopTimerRef t, void *i) {
  static void (*queue)(long *), (*link)(long *); static BOOL looked; long q[4] = {0}, l[3] = {0};
  if (!looked) { looked = YES; queue = dlsym(RTLD_DEFAULT, "_mxe_dispatch_state"); }
  if (!link) link = dlsym(RTLD_DEFAULT, "_MXEDisplayLinkState");
  if (queue) queue(q); if (link) link(l); CFStringRef mode = CFRunLoopCopyCurrentMode(CFRunLoopGetMain());
  fprintf(stderr, "MXE: pulse: %lu pictures, %lu layers, %lu rounds; main queue %ld waiting, %ld suspended, %ld busy, %ld done; display links %ld running, %ld beats, %ld starts; mode %s\n", frames, layers, rounds, q[0], q[1], q[2], q[3], l[0], l[1], l[2], mode ? [(NSString *)mode UTF8String] : "none"); if (mode) CFRelease(mode);
  fprintf(stderr, "MXE: pulse: asked %lu times, last for %lx with %.3g s, running %d, modal %d\n", wait.asked, (unsigned long)wait.mask, wait.left, wait.running, wait.modal);
}
void pulse_start(void) {
  if (!getenv("MXE_DEBUG")) return; CFRunLoopTimerRef t = CFRunLoopTimerCreate(NULL, CFAbsoluteTimeGetCurrent() + 5, 5, 0, 0, beat, NULL); CFRunLoopAddTimer(CFRunLoopGetMain(), t, kCFRunLoopCommonModes); CFRelease(t);
}
