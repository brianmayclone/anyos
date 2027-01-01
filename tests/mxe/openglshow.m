// OpenGL as a program with moving pictures uses it: a wheel of triangles turns
// in a window. Says who draws, how fast, and whether every 16th picture was right.
//   openglshow [SECONDS]
#import <AppKit/AppKit.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

typedef unsigned E; typedef int I; typedef float F;
extern void glClearColor(F, F, F, F), glClear(E), glReadPixels(I, I, I, I, E, E, void *), glMatrixMode(E), glLoadIdentity(void), glRotatef(F, F, F, F);
extern void glBegin(E), glEnd(void), glColor3f(F, F, F), glVertex2f(F, F), glGetIntegerv(E, I *), glViewport(I, I, I, I);
extern E glGetError(void);
extern const unsigned char *glGetString(E);

@interface NSOpenGLPixelFormat : NSObject
- (id)initWithAttributes:(const unsigned *)a;
@end
@interface NSOpenGLContext : NSObject
- (id)initWithFormat:(NSOpenGLPixelFormat *)f shareContext:(NSOpenGLContext *)other;
- (void)makeCurrentContext;
- (void)flushBuffer;
@end
@interface NSOpenGLView : NSView
- (id)initWithFrame:(NSRect)r pixelFormat:(NSOpenGLPixelFormat *)f;
- (NSOpenGLContext *)openGLContext;
@end

// The background tells the number of the picture, the wheel covers the middle.
static BOOL draw(NSOpenGLContext *c, unsigned n, double at) {
  unsigned char corner[4] = {0}, middle[4] = {0};
  I view[4];
  [c makeCurrentContext];
  glGetIntegerv(0x0BA2, view);
  glClearColor((n & 255) / 255.f, (n >> 8 & 255) / 255.f, .25f, 1);
  glClear(0x4000);
  glMatrixMode(0x1701);
  glLoadIdentity();
  glRotatef((F)(at * 90), 0, 0, 1);
  glBegin(4);
  for (int i = 0; i < 120; i++) {
    F a = i * (F)M_PI / 60, b = a + (F)M_PI / 60;
    glColor3f(1, 1, 1);
    glVertex2f(0, 0);
    glColor3f(i % 3 == 0, i % 3 == 1, i % 3 == 2);
    glVertex2f(.8f * cosf(a), .8f * sinf(a));
    glVertex2f(.8f * cosf(b), .8f * sinf(b));
  }
  glEnd();
  // Reading waits for the card, and programs do not do that in each picture.
  if (n % 16) {
    [c flushBuffer];
    return !glGetError();
  }
  glReadPixels(1, 1, 1, 1, 0x1908, 0x1401, corner);
  glReadPixels(view[2] / 2, view[3] / 2, 1, 1, 0x1908, 0x1401, middle);
  [c flushBuffer];
  return corner[0] == (n & 255) && corner[1] == (n >> 8 & 255) && corner[2] == 64 && middle[0] + middle[1] + middle[2] > 600 && !glGetError();
}

int main(int argc, char **argv) {
  @autoreleasepool {
    double seconds = argc > 1 ? atof(argv[1]) : 8;
    [NSApplication sharedApplication];
    [NSApp finishLaunching];
    unsigned wanted[] = {5, 73, 8, 24, 0};
    NSOpenGLPixelFormat *f = [[NSOpenGLPixelFormat alloc] initWithAttributes:wanted];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 300, 300) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSOpenGLView *view = [[NSOpenGLView alloc] initWithFrame:NSMakeRect(0, 0, 300, 300) pixelFormat:f];
    window.contentView = view;
    [window center];
    [window makeKeyAndOrderFront:nil];
    NSOpenGLContext *c = view.openGLContext;
    [c makeCurrentContext];
    const unsigned char *name = glGetString(0x1F01);
    if (!name) { puts("MXE_GL no context"); return 2; }
    window.title = @((const char *)name);
    printf("MXE_GL name=\"%s\"\n", name);
    fflush(stdout);
    unsigned pictures = 0, wrong = 0;
    uint64_t start = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW), now = start, longest = 0;
    while (now - start < seconds * 1e9) @autoreleasepool {
      NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:nil inMode:NSDefaultRunLoopMode dequeue:YES];
      if (event) [NSApp sendEvent:event];
      wrong += !draw(c, pictures, (now - start) * 1e-9);
      uint64_t end = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
      // The first picture also waits for the shaders.
      if (pictures++ && end - now > longest) longest = end - now;
      now = end;
    }
    printf("MXE_GL %.1f pictures per second, longest picture %.2f ms\n", pictures * 1e9 / (now - start), longest / 1e6);
    printf("MXE_GL pictures=%u failures=%u\n", pictures, wrong);
    if (wrong) {
      // The card may be gone. Then a program gets no further context, but lives.
      NSOpenGLContext *next = [[NSOpenGLContext alloc] initWithFormat:f shareContext:nil];
      printf("MXE_GL alive, another context: %s\n", next ? "yes" : "no");
    }
    return wrong || pictures < 2;
  }
}
